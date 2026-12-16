//! For performance, we cache decoded CPU instructions in basic blocks,
//! so when executing we always know we'll execute a full basic block in
//! linear order before making any jumps.
//!
//! Because of this, we cannot represent a CPU state that is partway through
//! a basic block.  To implement single-stepping and breakpoints, we break
//! any affected basic block into smaller pieces to maintain the invariant of
//! always executing through a basic block's end.
//!
//! Some good notes on how to make this kind of thing perform well:
//! http://www.emulators.com/docs/nx25_nostradamus.htm

use memory::Mem;

use crate::ops::Op;

const CACHE_LINES: usize = 2 << 10;
// Return to the machine loop regularly even when guest memory contains a long
// straight-line sequence (including zero-filled memory). This bounds decoding
// work and lets the machine's instruction budget take effect between blocks.
const MAX_BLOCK_OPS: usize = 256;

#[derive(Default)]
pub struct BasicBlock {
    /// Number of x86 instruction bytes covered by this block.
    pub len: u32,
    pub ops: Vec<Op>,
}

impl BasicBlock {
    fn decode(buf: &[u8], ip: u32, single_step: bool) -> Option<Self> {
        let mut ops = Vec::new();
        let mut decoder =
            iced_x86::Decoder::with_ip(32, buf, ip as u64, iced_x86::DecoderOptions::NONE);
        let mut len = 0;
        while decoder.can_decode() {
            let instr = decoder.decode();
            if instr.code() == iced_x86::Code::INVALID {
                // We can hit invalid instruction when decoding confusing control flows.
                // For example, this UPX code
                // https://github.com/upx/upx/blob/d615985b8a1b68bbdc0f31e0e6e648f93c434095/src/stub/src/i386-win32.pe.S#L136-L142
                // encodes as byte sequence b9 57 48 f2 ae, which is
                //   mov ecx,0xaef24857
                // but if you jmp into one byte within it, it's instead
                //   push edi
                //   dec eax
                //   repne scasb
                if len > 0 {
                    // By truncating this BasicBlock at the invalid instruction, we give the surrounding
                    // logic a chance to generate smaller basic blocks that will be able to toggle between
                    // the two interpretations.
                    break;
                } else {
                    // Otherwise the caller must repair this.
                    return None;
                }
            }
            let op = crate::ops::decode(&instr).unwrap_or_else(|| {
                todo!(
                    "{ip:x} {instr} ({code:?})",
                    ip = decoder.ip() as u32,
                    instr = instr,
                    code = instr.code()
                )
            });
            ops.push(op);
            len += instr.len() as u32;
            if instr.flow_control() != iced_x86::FlowControl::Next
                || single_step
                || ops.len() >= MAX_BLOCK_OPS
            {
                break;
            }
        }
        Some(BasicBlock { ops, len })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_straight_line_code_is_split_into_bounded_blocks() {
        let mut bytes = vec![0; 0x2000];
        // 00 00 is a two-byte ADD instruction. The next block starts with RET.
        bytes[0x1200] = 0xc3;
        let memory = Mem::from_slice(&bytes);
        let mut cache = InstrCache::default();

        let first = cache.get_block(memory, 0x1000);
        assert_eq!(first.ops.len(), MAX_BLOCK_OPS);
        assert_eq!(first.len, 0x200);

        let second = cache.get_block(memory, 0x1200);
        assert_eq!(second.ops.len(), 1);
        assert_eq!(second.len, 1);
    }

    #[test]
    fn cached_block_is_redecoded_after_guest_changes_its_entry() {
        let mut bytes = vec![0; 0x1004];
        bytes[0x1000..].copy_from_slice(&[0xeb, 0x01, 0x90, 0xc3]);
        let mut cache = InstrCache::default();

        let first = cache.get_block(Mem::from_slice(&bytes), 0x1000);
        assert_eq!(first.len, 2);
        assert_eq!(first.ops.len(), 1);

        // A packer can replace its entry jump after the first invocation.
        bytes[0x1000..0x1002].copy_from_slice(&[0x90, 0x90]);
        let second = cache.get_block(Mem::from_slice(&bytes), 0x1000);
        assert_eq!(second.len, 4);
        assert_eq!(second.ops.len(), 4);
    }

    #[test]
    fn cached_block_is_redecoded_after_guest_changes_a_later_instruction() {
        let mut bytes = vec![0; 0x1003];
        bytes[0x1000..].copy_from_slice(&[0x90, 0x90, 0xc3]);
        let mut cache = InstrCache::default();
        assert_eq!(cache.get_block(Mem::from_slice(&bytes), 0x1000).len, 3);

        bytes[0x1001] = 0xc3;
        let updated = cache.get_block(Mem::from_slice(&bytes), 0x1000);
        assert_eq!(updated.len, 2);
        assert_eq!(updated.ops.len(), 2);
    }
}

#[derive(Default)]
struct CacheLine {
    ip: u32,
    block: BasicBlock,
    /// Original guest bytes for this decoded block. Guest writes bypass this
    /// cache, so validate the bytes before reusing a block.
    bytes: Vec<u8>,
}

/// Cache of decoded instructions as basic blocks.
pub struct InstrCache {
    lines: Box<[CacheLine; CACHE_LINES]>,
    hit: usize,
    miss: usize,
}

impl Default for InstrCache {
    fn default() -> Self {
        let mut lines = Vec::with_capacity(CACHE_LINES);
        lines.resize_with(CACHE_LINES, || Default::default());
        InstrCache {
            lines: lines.try_into().unwrap_or_else(|_| panic!()),
            hit: 0,
            miss: 0,
        }
    }
}

impl InstrCache {
    pub fn stats(&self) -> String {
        let total = self.hit + self.miss;
        let percent = if total > 0 { self.hit * 100 / total } else { 0 };
        format!(
            "{} hit, {} miss, {}% hit rate",
            self.hit, self.miss, percent
        )
    }

    /// Remove any cache line that covers ip.
    pub fn clear_cache(&mut self, ip: u32) {
        for line in self.lines.iter_mut() {
            if line.ip <= ip && line.ip + line.block.len > ip {
                line.ip = 0;
                return;
            }
        }
    }

    /// Decode the instructions starting at ip and save in self.lines.
    fn decode_block(&mut self, mem: Mem, ip: u32, single_step: bool) -> &BasicBlock {
        let block = match BasicBlock::decode(mem.slice(ip..), ip, single_step) {
            Some(block) => block,
            None => unreachable!(),
        };
        // log::info!("added block {:x}..{:x}", ip, ip + block.len);
        // if block.len == 1 {
        //     log::info!(
        //         "{}",
        //         block
        //             .instrs
        //             .iter()
        //             .map(|i| i.to_string())
        //             .collect::<Vec<_>>()
        //             .join("; ")
        //     );
        // }
        let index = ip as usize % self.lines.len();
        let bytes = mem.slice(ip..ip + block.len).to_vec();
        self.lines[index] = CacheLine { ip, block, bytes };
        &self.lines[index].block
    }

    /// Gets basic block starting at a given ip.
    pub fn get_block<'a>(&'a mut self, mem: Mem, ip: u32) -> &'a BasicBlock {
        let index = ip as usize % self.lines.len();
        let line = &self.lines[index];
        if line.ip == ip
            && ip
                .checked_add(line.block.len)
                .is_some_and(|end| end <= mem.len())
            && mem.slice(ip..ip + line.block.len) == line.bytes
        {
            self.hit += 1;
            return &self.lines[index].block;
        } else {
            self.miss += 1;
            self.decode_block(mem, ip, false)
        }
    }

    /// Change cache such that there's a single basic block at ip.
    /// This means the next get_block() will get a block with a single instruction.
    pub fn make_single_step(&mut self, mem: Mem, ip: u32) {
        self.decode_block(mem, ip, true);
    }
}
