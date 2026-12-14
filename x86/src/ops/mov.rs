use super::helpers::*;
use crate::{registers::Flags, x86::CPU};
use iced_x86::{Instruction, Register};
use memory::{Extensions, ExtensionsMut, Mem};

/// mov: Move
pub fn mov_rm32_imm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let x = rm32(cpu, mem, instr);
    x.set(instr.immediate32());
}

/// mov: Move
pub fn mov_rm32_r32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let value = cpu.regs.get32(instr.op1_register());
    let x = rm32(cpu, mem, instr);
    x.set(value);
}

/// mov: Move
pub fn mov_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let value = op1_rm32(cpu, mem, instr);
    cpu.regs.set32(instr.op0_register(), value);
}

/// mov: Move
pub fn mov_r16_rm16(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let value = op1_rm16(cpu, mem, instr);
    cpu.regs.set16(instr.op0_register(), value);
}

/// mov: Move
pub fn mov_rm16_r16(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = cpu.regs.get16(instr.op1_register());
    let x = rm16(cpu, mem, instr);
    x.set(y);
}

/// mov: Move
pub fn mov_rm16_imm16(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = instr.immediate16();
    let x = rm16(cpu, mem, instr);
    x.set(y);
}

/// mov: Move
pub fn mov_r8_rm8(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let value = op1_rm8(cpu, mem, instr);
    cpu.regs.set8(instr.op0_register(), value);
}

/// mov: Move
pub fn mov_rm8_r8(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = cpu.regs.get8(instr.op1_register());
    let x = rm8(cpu, mem, instr);
    x.set(y);
}

/// mov: Move
pub fn mov_rm8_imm8(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = instr.immediate8();
    let x = rm8(cpu, mem, instr);
    x.set(y);
}

/// mov: Move
pub fn mov_moffs8_al(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let addr = x86_addr(cpu, instr);
    mem.put_pod::<u8>(addr, cpu.regs.get8(Register::AL));
}

/// mov: Move
pub fn mov_r32m16_sreg(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    // This weirdly is either a 16-bit or 32-write, so we must match to determine.
    let y = cpu.regs.get16(instr.op1_register());
    match instr.op0_kind() {
        iced_x86::OpKind::Register => cpu.regs.set32(instr.op0_register(), y as u32),
        iced_x86::OpKind::Memory => {
            let addr = x86_addr(cpu, instr);
            mem.put_pod::<u16>(addr, y)
        }
        _ => unimplemented!(),
    }
}

/// mov: Move
pub fn mov_sreg_r32m16(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    // This weirdly is either a 16-bit or 32-write, so we must match to determine.
    // TODO: this is supposed to do segment selector validation stuff.
    let y = match instr.op1_kind() {
        iced_x86::OpKind::Register => cpu.regs.get32(instr.op1_register()) as u16,
        iced_x86::OpKind::Memory => mem.get_pod::<u16>(x86_addr(cpu, instr)),
        _ => unimplemented!(),
    };
    cpu.regs.set16(instr.op0_register(), y);
}

/// movsx: Move With Sign-Extension
pub fn movsx_r32_rm16(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = op1_rm16(cpu, mem, instr) as i16 as u32;
    let x = rm32(cpu, mem, instr);
    x.set(y);
}

/// movsx: Move With Sign-Extension
pub fn movsx_r32_rm8(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = op1_rm8(cpu, mem, instr) as i8 as u32;
    let x = rm32(cpu, mem, instr);
    x.set(y);
}

/// movsx: Move With Sign-Extension
pub fn movsx_r16_rm8(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = op1_rm8(cpu, mem, instr) as i8 as u16;
    let x = rm16(cpu, mem, instr);
    x.set(y);
}

/// movzx: Move With Zero-Extend
pub fn movzx_r32_rm16(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = op1_rm16(cpu, mem, instr) as u32;
    let x = rm32(cpu, mem, instr);
    x.set(y);
}

/// movzx: Move With Zero-Extend
pub fn movzx_r32_rm8(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = op1_rm8(cpu, mem, instr) as u32;
    let x = rm32(cpu, mem, instr);
    x.set(y);
}

/// movzx: Move With Zero-Extend
pub fn movzx_r16_rm8(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = op1_rm8(cpu, mem, instr) as u16;
    let x = rm16(cpu, mem, instr);
    x.set(y);
}

fn cmov_r32_rm32(condition: bool, cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = op1_rm32(cpu, mem, instr);
    let x = rm32(cpu, mem, instr);
    if condition {
        x.set(y);
    }
}

/// cmovo: Conditional Move
pub fn cmovo_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(cpu.flags.contains(Flags::OF), cpu, mem, instr);
}

/// cmovno: Conditional Move
pub fn cmovno_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(!cpu.flags.contains(Flags::OF), cpu, mem, instr);
}

/// cmovb: Conditional Move
pub fn cmovb_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(cpu.flags.contains(Flags::CF), cpu, mem, instr);
}

/// cmovae: Conditional Move
pub fn cmovae_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(!cpu.flags.contains(Flags::CF), cpu, mem, instr);
}

/// cmove: Conditional Move
pub fn cmove_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(cpu.flags.contains(Flags::ZF), cpu, mem, instr);
}

/// cmovne: Conditional Move
pub fn cmovne_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(!cpu.flags.contains(Flags::ZF), cpu, mem, instr);
}

/// cmovbe: Conditional Move
pub fn cmovbe_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(cpu.flags.intersects(Flags::CF | Flags::ZF), cpu, mem, instr);
}

/// cmova: Conditional Move
pub fn cmova_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(
        !cpu.flags.intersects(Flags::CF | Flags::ZF),
        cpu,
        mem,
        instr,
    );
}

/// cmovs: Conditional Move
pub fn cmovs_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(cpu.flags.contains(Flags::SF), cpu, mem, instr);
}

/// cmovns: Conditional Move
pub fn cmovns_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(!cpu.flags.contains(Flags::SF), cpu, mem, instr);
}

/// cmovp: Conditional Move
pub fn cmovp_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(cpu.flags.contains(Flags::PF), cpu, mem, instr);
}

/// cmovnp: Conditional Move
pub fn cmovnp_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(!cpu.flags.contains(Flags::PF), cpu, mem, instr);
}

/// cmovl: Conditional Move
pub fn cmovl_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(
        cpu.flags.contains(Flags::SF) != cpu.flags.contains(Flags::OF),
        cpu,
        mem,
        instr,
    );
}

/// cmovge: Conditional Move
pub fn cmovge_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(
        cpu.flags.contains(Flags::SF) == cpu.flags.contains(Flags::OF),
        cpu,
        mem,
        instr,
    );
}

/// cmovle: Conditional Move
pub fn cmovle_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(
        cpu.flags.contains(Flags::ZF)
            || cpu.flags.contains(Flags::SF) != cpu.flags.contains(Flags::OF),
        cpu,
        mem,
        instr,
    );
}

/// cmovg: Conditional Move
pub fn cmovg_r32_rm32(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cmov_r32_rm32(
        !cpu.flags.contains(Flags::ZF)
            && cpu.flags.contains(Flags::SF) == cpu.flags.contains(Flags::OF),
        cpu,
        mem,
        instr,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_x86::{Decoder, DecoderOptions};

    fn execute(bytes: &[u8], cpu: &mut CPU, memory: &mut [u8]) {
        let mut decoder = Decoder::with_ip(32, bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let operation =
            crate::ops::decode(&instruction).unwrap_or_else(|| panic!("missing {instruction}"));
        operation.execute(cpu, Mem::from_slice(memory));
    }

    fn flags(bits: u8) -> Flags {
        let mut flags = Flags::empty();
        for (bit, flag) in [Flags::CF, Flags::PF, Flags::ZF, Flags::SF, Flags::OF]
            .into_iter()
            .enumerate()
        {
            flags.set(flag, bits & (1 << bit) != 0);
        }
        flags
    }

    fn condition(index: u8, flags: Flags) -> bool {
        match index {
            0x0 => flags.contains(Flags::OF),
            0x1 => !flags.contains(Flags::OF),
            0x2 => flags.contains(Flags::CF),
            0x3 => !flags.contains(Flags::CF),
            0x4 => flags.contains(Flags::ZF),
            0x5 => !flags.contains(Flags::ZF),
            0x6 => flags.intersects(Flags::CF | Flags::ZF),
            0x7 => !flags.intersects(Flags::CF | Flags::ZF),
            0x8 => flags.contains(Flags::SF),
            0x9 => !flags.contains(Flags::SF),
            0xA => flags.contains(Flags::PF),
            0xB => !flags.contains(Flags::PF),
            0xC => flags.contains(Flags::SF) != flags.contains(Flags::OF),
            0xD => flags.contains(Flags::SF) == flags.contains(Flags::OF),
            0xE => {
                flags.contains(Flags::ZF) || flags.contains(Flags::SF) != flags.contains(Flags::OF)
            }
            0xF => {
                !flags.contains(Flags::ZF) && flags.contains(Flags::SF) == flags.contains(Flags::OF)
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn every_cmovcc_condition_decodes_and_follows_its_flags() {
        for index in 0..=0xF {
            let bytes = [0x0F, 0x40 + index, 0xC1]; // cmovcc eax,ecx
            for flag_bits in 0..32 {
                let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
                let instruction = decoder.decode();
                let operation = crate::ops::decode(&instruction)
                    .unwrap_or_else(|| panic!("missing {instruction}"));
                let mut cpu = CPU::default();
                cpu.flags = flags(flag_bits);
                cpu.regs.set32(Register::EAX, 0x1111_1111);
                cpu.regs.set32(Register::ECX, 0x2222_2222);

                operation.execute(&mut cpu, Mem::from_slice(&bytes));

                let expected = if condition(index, cpu.flags) {
                    0x2222_2222
                } else {
                    0x1111_1111
                };
                assert_eq!(cpu.regs.get32(Register::EAX), expected);
            }
        }
    }

    #[test]
    fn out_of_bounds_integer_operands_stop_without_panicking_or_writing() {
        for bytes in [
            &[0x89, 0x08][..],       // mov [eax], ecx
            &[0x66, 0x89, 0x08][..], // mov [eax], cx
            &[0x8A, 0x08][..],       // mov cl, [eax]
            &[0x66, 0x8B, 0x08][..], // mov cx, [eax]
        ] {
            let mut cpu = CPU::default();
            cpu.regs.set32(Register::EAX, 8);
            cpu.regs.set32(Register::ECX, 0x1122_3344);
            let mut memory = [0xA5; 8];

            execute(bytes, &mut cpu, &mut memory);

            assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8".into()));
            assert_eq!(memory, [0xA5; 8]);
        }
    }
}
