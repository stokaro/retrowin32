use super::helpers::x86_addr;
use crate::x86::CPU;
use iced_x86::{Instruction, OpKind};
use memory::{Extensions, Mem};

fn op1_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) -> Option<u128> {
    match instruction.op1_kind() {
        OpKind::Register => Some(cpu.regs.get128(instruction.op1_register())),
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if address.checked_add(16).is_none_or(|end| end > mem.len()) {
                cpu.err(format!("oob at {address:x}+10"));
                return None;
            }
            Some(u128::from_le_bytes(
                mem.sub32(address, 16)
                    .try_into()
                    .expect("a 128-bit memory operand has 16 bytes"),
            ))
        }
        _ => unreachable!(),
    }
}

/// `xorps`: bitwise exclusive OR of two packed 128-bit operands.
pub fn xorps_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let Some(source) = op1_xmmm128(cpu, mem, instruction) else {
        return;
    };
    let destination = instruction.op0_register();
    cpu.regs
        .set128(destination, cpu.regs.get128(destination) ^ source);
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_x86::{Decoder, DecoderOptions, Register};

    #[test]
    fn xorps_can_zero_an_xmm_register() {
        let bytes = [0x0F, 0x57, 0xC0]; // xorps xmm0,xmm0
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF);

        xorps_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM0), 0);
    }

    #[test]
    fn xorps_reads_a_128_bit_memory_operand() {
        let mut bytes = vec![0; 32];
        bytes[..7].copy_from_slice(&[0x0F, 0x57, 0x05, 0x10, 0, 0, 0]);
        bytes[16..].copy_from_slice(&0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF_u128.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set128(Register::XMM0, u128::MAX);

        xorps_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            0x0123_4567_89AB_CDEF_FEDC_BA98_7654_3210
        );
    }
}
