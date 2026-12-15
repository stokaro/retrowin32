use super::helpers::x86_addr;
use crate::{registers::Flags, x86::CPU};
use iced_x86::{Instruction, OpKind};
use memory::{Extensions, ExtensionsMut, Mem};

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

fn aligned_memory_address(cpu: &mut CPU, instruction: &Instruction) -> Option<u32> {
    let address = x86_addr(cpu, instruction);
    if address % 16 != 0 {
        cpu.err(format!("unaligned 128-bit operand at {address:x}"));
        return None;
    }
    Some(address)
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

/// `pxor xmm,xmm/m128`: bitwise exclusive OR of two packed integer operands.
pub fn pxor_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    xorps_xmm_xmmm128(cpu, mem, instruction);
}

/// `andps xmm,xmm/m128`: bitwise AND of two packed 128-bit operands.
pub fn andps_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    pand_xmm_xmmm128(cpu, mem, instruction);
}

/// `pcmpeqb xmm,xmm/m128`: compare sixteen packed bytes for equality.
pub fn pcmpeqb_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let Some(source) = op1_xmmm128(cpu, mem, instruction) else {
        return;
    };
    let destination = instruction.op0_register();
    let destination_bytes = cpu.regs.get128(destination).to_le_bytes();
    let source_bytes = source.to_le_bytes();
    let mut result = [0_u8; 16];
    for (result, (left, right)) in result
        .iter_mut()
        .zip(destination_bytes.into_iter().zip(source_bytes))
    {
        *result = if left == right { u8::MAX } else { 0 };
    }
    cpu.regs.set128(destination, u128::from_le_bytes(result));
}

/// `pand xmm,xmm/m128`: bitwise AND of two packed integer operands.
pub fn pand_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let Some(source) = op1_xmmm128(cpu, mem, instruction) else {
        return;
    };
    let destination = instruction.op0_register();
    cpu.regs
        .set128(destination, cpu.regs.get128(destination) & source);
}

/// `pandn xmm,xmm/m128`: invert the destination, then AND it with the source.
pub fn pandn_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let Some(source) = op1_xmmm128(cpu, mem, instruction) else {
        return;
    };
    let destination = instruction.op0_register();
    cpu.regs
        .set128(destination, !cpu.regs.get128(destination) & source);
}

/// `por xmm,xmm/m128`: bitwise OR of two packed integer operands.
pub fn por_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let Some(source) = op1_xmmm128(cpu, mem, instruction) else {
        return;
    };
    let destination = instruction.op0_register();
    cpu.regs
        .set128(destination, cpu.regs.get128(destination) | source);
}

/// `shufps xmm,xmm/m128,imm8`: select two source lanes from each operand.
pub fn shufps_xmm_xmmm128_imm8(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let Some(source) = op1_xmmm128(cpu, mem, instruction) else {
        return;
    };
    let destination = instruction.op0_register();
    let destination_value = cpu.regs.get128(destination);
    let control = instruction.immediate8();
    let operands = [destination_value, destination_value, source, source];
    let mut result = 0_u128;
    for (lane, operand) in operands.into_iter().enumerate() {
        let selection = usize::from((control >> (lane * 2)) & 3);
        let value = (operand >> (selection * 32)) & u128::from(u32::MAX);
        result |= value << (lane * 32);
    }
    cpu.regs.set128(destination, result);
}

/// `movaps xmm,xmm/m128`: copy four packed single-precision values.
///
/// Unlike `movups`, a memory operand must be aligned on a 16-byte boundary.
pub fn movaps_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()),
        OpKind::Memory => {
            let Some(address) = aligned_memory_address(cpu, instruction) else {
                return;
            };
            if address.checked_add(16).is_none_or(|end| end > mem.len()) {
                cpu.err(format!("oob at {address:x}+10"));
                return;
            }
            u128::from_le_bytes(
                mem.sub32(address, 16)
                    .try_into()
                    .expect("a 128-bit memory operand has 16 bytes"),
            )
        }
        _ => unreachable!(),
    };
    cpu.regs.set128(instruction.op0_register(), source);
}

/// `movaps xmm/m128,xmm`: copy four packed single-precision values.
///
/// Unlike `movups`, a memory operand must be aligned on a 16-byte boundary.
pub fn movaps_xmmm128_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = cpu.regs.get128(instruction.op1_register());
    match instruction.op0_kind() {
        OpKind::Register => cpu.regs.set128(instruction.op0_register(), source),
        OpKind::Memory => {
            let Some(address) = aligned_memory_address(cpu, instruction) else {
                return;
            };
            if address.checked_add(16).is_none_or(|end| end > mem.len()) {
                cpu.err(format!("oob at {address:x}+10"));
                return;
            }
            mem.sub32_mut(address, 16)
                .copy_from_slice(&source.to_le_bytes());
        }
        _ => unreachable!(),
    }
}

/// `movups xmm,xmm/m128`: copy four packed single-precision values.
///
/// Memory operands may start at any byte boundary.
pub fn movups_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let Some(source) = op1_xmmm128(cpu, mem, instruction) else {
        return;
    };
    cpu.regs.set128(instruction.op0_register(), source);
}

/// `movups xmm/m128,xmm`: copy four packed single-precision values.
///
/// Memory operands may start at any byte boundary.
pub fn movups_xmmm128_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = cpu.regs.get128(instruction.op1_register());
    match instruction.op0_kind() {
        OpKind::Register => cpu.regs.set128(instruction.op0_register(), source),
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if address.checked_add(16).is_none_or(|end| end > mem.len()) {
                cpu.err(format!("oob at {address:x}+10"));
                return;
            }
            mem.sub32_mut(address, 16)
                .copy_from_slice(&source.to_le_bytes());
        }
        _ => unreachable!(),
    }
}

/// `movdqa xmm,xmm/m128`: copy one aligned 128-bit integer operand.
pub fn movdqa_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    movaps_xmm_xmmm128(cpu, mem, instruction);
}

/// `movdqa xmm/m128,xmm`: store one aligned 128-bit integer operand.
pub fn movdqa_xmmm128_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    movaps_xmmm128_xmm(cpu, mem, instruction);
}

/// `movdqu xmm,xmm/m128`: copy one unaligned 128-bit integer operand.
pub fn movdqu_xmm_xmmm128(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    movups_xmm_xmmm128(cpu, mem, instruction);
}

/// `movdqu xmm/m128,xmm`: store one unaligned 128-bit integer operand.
pub fn movdqu_xmmm128_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    movups_xmmm128_xmm(cpu, mem, instruction);
}

/// `movd xmm,r/m32`: copy a doubleword and clear the upper 96 bits.
pub fn movd_xmm_rm32(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get32(instruction.op1_register()),
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if address.checked_add(4).is_none_or(|end| end > mem.len()) {
                cpu.err(format!("oob at {address:x}+4"));
                return;
            }
            mem.get_pod::<u32>(address)
        }
        _ => unreachable!(),
    };
    cpu.regs
        .set128(instruction.op0_register(), u128::from(source));
}

/// `movd r/m32,xmm`: copy the low doubleword of an XMM register.
pub fn movd_rm32_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = cpu.regs.get128(instruction.op1_register()) as u32;
    match instruction.op0_kind() {
        OpKind::Register => cpu.regs.set32(instruction.op0_register(), source),
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if address.checked_add(4).is_none_or(|end| end > mem.len()) {
                cpu.err(format!("oob at {address:x}+4"));
                return;
            }
            mem.put_pod::<u32>(address, source);
        }
        _ => unreachable!(),
    }
}

/// `pinsrw xmm,r32/m16,imm8`: insert a 16-bit value into one of eight words.
pub fn pinsrw_xmm_r32m16_imm8(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get32(instruction.op1_register()) as u16,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if address.checked_add(2).is_none_or(|end| end > mem.len()) {
                cpu.err(format!("oob at {address:x}+2"));
                return;
            }
            mem.get_pod::<u16>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let shift = u32::from(instruction.immediate8() & 7) * 16;
    let mask = !(u128::from(u16::MAX) << shift);
    let value = (cpu.regs.get128(destination) & mask) | (u128::from(source) << shift);
    cpu.regs.set128(destination, value);
}

/// `movlpd xmm,m64`: replace the low 64 bits of an XMM register from memory.
pub fn movlpd_xmm_m64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let address = x86_addr(cpu, instruction);
    if mem.is_oob::<u64>(address) {
        cpu.err(format!("oob at {address:x}+8"));
        return;
    }
    let register = instruction.op0_register();
    let high = cpu.regs.get128(register) & (u128::from(u64::MAX) << 64);
    cpu.regs
        .set128(register, high | u128::from(mem.get_pod::<u64>(address)));
}

/// `movlpd m64,xmm`: store the low 64 bits of an XMM register to memory.
pub fn movlpd_m64_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let address = x86_addr(cpu, instruction);
    if mem.is_oob::<u64>(address) {
        cpu.err(format!("oob at {address:x}+8"));
        return;
    }
    mem.put_pod::<u64>(address, cpu.regs.get128(instruction.op1_register()) as u64);
}

/// `movlhps xmm,xmm`: copy the low 64 source bits into the high destination half.
pub fn movlhps_xmm_xmm(cpu: &mut CPU, _mem: Mem, instruction: &Instruction) {
    let destination = instruction.op0_register();
    let low = cpu.regs.get128(destination) & u128::from(u64::MAX);
    let high = (cpu.regs.get128(instruction.op1_register()) & u128::from(u64::MAX)) << 64;
    cpu.regs.set128(destination, high | low);
}

/// `movsd xmm,xmm/m64`: copy one scalar double into the low 64 bits.
pub fn movsd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let destination = instruction.op0_register();
    let (source, high) = match instruction.op1_kind() {
        OpKind::Register => (
            cpu.regs.get128(instruction.op1_register()) as u64,
            cpu.regs.get128(destination) & (u128::from(u64::MAX) << 64),
        ),
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            (mem.get_pod::<u64>(address), 0)
        }
        _ => unreachable!(),
    };
    cpu.regs.set128(destination, high | u128::from(source));
}

/// `movsd xmm/m64,xmm`: copy the low 64 bits to a register or memory.
pub fn movsd_xmmm64_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = cpu.regs.get128(instruction.op1_register()) as u64;
    match instruction.op0_kind() {
        OpKind::Register => {
            let destination = instruction.op0_register();
            let high = cpu.regs.get128(destination) & (u128::from(u64::MAX) << 64);
            cpu.regs.set128(destination, high | u128::from(source));
        }
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.put_pod::<u64>(address, source);
        }
        _ => unreachable!(),
    }
}

/// `movss xmm,xmm/m32`: copy one scalar single into the low 32 bits.
pub fn movss_xmm_xmmm32(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let destination = instruction.op0_register();
    let (source, high) = match instruction.op1_kind() {
        OpKind::Register => (
            cpu.regs.get128(instruction.op1_register()) as u32,
            cpu.regs.get128(destination) & (u128::MAX << 32),
        ),
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u32>(address) {
                cpu.err(format!("oob at {address:x}+4"));
                return;
            }
            (mem.get_pod::<u32>(address), 0)
        }
        _ => unreachable!(),
    };
    cpu.regs.set128(destination, high | u128::from(source));
}

/// `movss xmm/m32,xmm`: copy the low scalar single to a register or memory.
pub fn movss_xmmm32_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = cpu.regs.get128(instruction.op1_register()) as u32;
    match instruction.op0_kind() {
        OpKind::Register => {
            let destination = instruction.op0_register();
            let high = cpu.regs.get128(destination) & (u128::MAX << 32);
            cpu.regs.set128(destination, high | u128::from(source));
        }
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u32>(address) {
                cpu.err(format!("oob at {address:x}+4"));
                return;
            }
            mem.put_pod::<u32>(address, source);
        }
        _ => unreachable!(),
    }
}

/// `movq xmm,xmm/m64`: copy one 64-bit integer and clear the upper half.
pub fn movq_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    cpu.regs
        .set128(instruction.op0_register(), u128::from(source));
}

/// `movq xmm/m64,xmm`: copy the low 64-bit integer operand.
pub fn movq_xmmm64_xmm(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = cpu.regs.get128(instruction.op1_register()) as u64;
    match instruction.op0_kind() {
        OpKind::Register => cpu
            .regs
            .set128(instruction.op0_register(), u128::from(source)),
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.put_pod::<u64>(address, source);
        }
        _ => unreachable!(),
    }
}

/// `cvtdq2pd xmm,xmm/m64`: convert two signed doublewords to packed doubles.
pub fn cvtdq2pd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let low = f64::from(source as u32 as i32).to_bits();
    let high = f64::from((source >> 32) as u32 as i32).to_bits();
    cpu.regs.set128(
        instruction.op0_register(),
        u128::from(low) | (u128::from(high) << 64),
    );
}

/// `cvtsi2sd xmm,r/m32`: convert one signed doubleword to a scalar double.
pub fn cvtsi2sd_xmm_rm32(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get32(instruction.op1_register()) as i32,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<i32>(address) {
                cpu.err(format!("oob at {address:x}+4"));
                return;
            }
            mem.get_pod::<i32>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let current = cpu.regs.get128(destination);
    cpu.regs.set128(
        destination,
        (current & (u128::from(u64::MAX) << 64)) | u128::from(f64::from(source).to_bits()),
    );
}

/// `cvttsd2si r32,xmm/m64`: truncate one scalar double to a signed doubleword.
pub fn cvttsd2si_r32_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let bits = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let value = f64::from_bits(bits).trunc();
    let result =
        if value.is_finite() && value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX) {
            value as i32
        } else {
            i32::MIN
        };
    cpu.regs.set32(instruction.op0_register(), result as u32);
}

/// `ucomisd xmm,xmm/m64`: compare scalar doubles and set integer flags.
pub fn ucomisd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let left = f64::from_bits(cpu.regs.get128(instruction.op0_register()) as u64);
    let right = f64::from_bits(source);
    let (zero, parity, carry) = match left.partial_cmp(&right) {
        Some(std::cmp::Ordering::Greater) => (false, false, false),
        Some(std::cmp::Ordering::Less) => (false, false, true),
        Some(std::cmp::Ordering::Equal) => (true, false, false),
        None => (true, true, true),
    };
    cpu.flags.set(Flags::ZF, zero);
    cpu.flags.set(Flags::PF, parity);
    cpu.flags.set(Flags::CF, carry);
    // Intel also clears AF, which this CPU model does not represent.
    cpu.flags.remove(Flags::OF | Flags::SF);
}

/// `comisd xmm,xmm/m64`: compare scalar doubles and set integer flags.
///
/// COMISD and UCOMISD differ only in which NaNs raise an invalid-operation
/// exception. This CPU model does not yet represent MXCSR exceptions, so their
/// observable flags are identical here.
pub fn comisd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    ucomisd_xmm_xmmm64(cpu, mem, instruction);
}

/// `addsd xmm,xmm/m64`: add one scalar double and preserve the upper half.
pub fn addsd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let current = cpu.regs.get128(destination);
    let sum = f64::from_bits(current as u64) + f64::from_bits(source);
    cpu.regs.set128(
        destination,
        (current & (u128::from(u64::MAX) << 64)) | u128::from(sum.to_bits()),
    );
}

/// `subsd xmm,xmm/m64`: subtract one scalar double and preserve the upper half.
pub fn subsd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let current = cpu.regs.get128(destination);
    let difference = f64::from_bits(current as u64) - f64::from_bits(source);
    cpu.regs.set128(
        destination,
        (current & (u128::from(u64::MAX) << 64)) | u128::from(difference.to_bits()),
    );
}

/// `mulsd xmm,xmm/m64`: multiply one scalar double and preserve the upper half.
pub fn mulsd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let current = cpu.regs.get128(destination);
    let product = f64::from_bits(current as u64) * f64::from_bits(source);
    cpu.regs.set128(
        destination,
        (current & (u128::from(u64::MAX) << 64)) | u128::from(product.to_bits()),
    );
}

/// `divsd xmm,xmm/m64`: divide one scalar double and preserve the upper half.
pub fn divsd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let current = cpu.regs.get128(destination);
    let quotient = f64::from_bits(current as u64) / f64::from_bits(source);
    cpu.regs.set128(
        destination,
        (current & (u128::from(u64::MAX) << 64)) | u128::from(quotient.to_bits()),
    );
}

/// `minsd xmm,xmm/m64`: select the smaller scalar double.
pub fn minsd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let current = cpu.regs.get128(destination);
    let left = f64::from_bits(current as u64);
    let right = f64::from_bits(source);
    // Intel selects the second operand for equal values and unordered
    // comparisons, which also preserves its signed-zero and NaN payload.
    let minimum = if left < right { left.to_bits() } else { source };
    cpu.regs.set128(
        destination,
        (current & (u128::from(u64::MAX) << 64)) | u128::from(minimum),
    );
}

/// `maxsd xmm,xmm/m64`: select the larger scalar double.
pub fn maxsd_xmm_xmmm64(cpu: &mut CPU, mem: Mem, instruction: &Instruction) {
    let source = match instruction.op1_kind() {
        OpKind::Register => cpu.regs.get128(instruction.op1_register()) as u64,
        OpKind::Memory => {
            let address = x86_addr(cpu, instruction);
            if mem.is_oob::<u64>(address) {
                cpu.err(format!("oob at {address:x}+8"));
                return;
            }
            mem.get_pod::<u64>(address)
        }
        _ => unreachable!(),
    };
    let destination = instruction.op0_register();
    let current = cpu.regs.get128(destination);
    let left = f64::from_bits(current as u64);
    let right = f64::from_bits(source);
    // Intel selects the second operand for equal values and unordered
    // comparisons, which also preserves its signed-zero and NaN payload.
    let maximum = if left > right { left.to_bits() } else { source };
    cpu.regs.set128(
        destination,
        (current & (u128::from(u64::MAX) << 64)) | u128::from(maximum),
    );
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

    #[test]
    fn pxor_can_zero_an_xmm_register() {
        let bytes = [0x66, 0x0F, 0xEF, 0xC0]; // pxor xmm0,xmm0
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF);

        pxor_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM0), 0);
    }

    #[test]
    fn andps_masks_an_xmm_register() {
        let bytes = [0x0F, 0x54, 0xD9]; // andps xmm3,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM3, 0xFFFF_0000_FFFF_0000_FFFF_0000_FFFF_0000);
        cpu.regs
            .set128(Register::XMM1, 0xFFFF_FFFF_0000_0000_FFFF_FFFF_0000_0000);

        andps_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM3),
            0xFFFF_0000_0000_0000_FFFF_0000_0000_0000
        );
    }

    #[test]
    fn pcmpeqb_compares_each_packed_byte() {
        let bytes = [0x66, 0x0F, 0x74, 0xD8]; // pcmpeqb xmm3,xmm0
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set128(
            Register::XMM3,
            u128::from_le_bytes([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]),
        );
        cpu.regs.set128(
            Register::XMM0,
            u128::from_le_bytes([0, 9, 2, 9, 4, 9, 6, 9, 8, 9, 10, 9, 12, 9, 14, 9]),
        );

        pcmpeqb_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM3).to_le_bytes(),
            [
                255, 0, 255, 0, 255, 0, 255, 0, 255, 255, 255, 0, 255, 0, 255, 0
            ]
        );
    }

    #[test]
    fn pand_masks_an_xmm_register() {
        let bytes = [0x66, 0x0F, 0xDB, 0xD9]; // pand xmm3,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM3, 0xFFFF_0000_FFFF_0000_FFFF_0000_FFFF_0000);
        cpu.regs
            .set128(Register::XMM1, 0xFFFF_FFFF_0000_0000_FFFF_FFFF_0000_0000);

        pand_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM3),
            0xFFFF_0000_0000_0000_FFFF_0000_0000_0000
        );
    }

    #[test]
    fn pandn_inverts_then_masks_an_xmm_register() {
        let bytes = [0x66, 0x0F, 0xDF, 0xE2]; // pandn xmm4,xmm2
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM4, 0xFFFF_0000_FFFF_0000_FFFF_0000_FFFF_0000);
        cpu.regs
            .set128(Register::XMM2, 0xFFFF_FFFF_0000_0000_FFFF_FFFF_0000_0000);

        pandn_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM4),
            0x0000_FFFF_0000_0000_0000_FFFF_0000_0000
        );
    }

    #[test]
    fn por_combines_two_xmm_registers() {
        let bytes = [0x66, 0x0F, 0xEB, 0xDC]; // por xmm3,xmm4
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM3, 0xFFFF_0000_FFFF_0000_FFFF_0000_FFFF_0000);
        cpu.regs
            .set128(Register::XMM4, 0xFFFF_FFFF_0000_0000_FFFF_FFFF_0000_0000);

        por_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM3),
            0xFFFF_FFFF_FFFF_0000_FFFF_FFFF_FFFF_0000
        );
    }

    #[test]
    fn shufps_selects_two_lanes_from_each_operand() {
        let bytes = [0x0F, 0xC6, 0xE9, 0x28]; // shufps xmm5,xmm1,28h
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM5, 0xD3D3_D3D3_D2D2_D2D2_D1D1_D1D1_D0D0_D0D0);
        cpu.regs
            .set128(Register::XMM1, 0xA3A3_A3A3_A2A2_A2A2_A1A1_A1A1_A0A0_A0A0);

        shufps_xmm_xmmm128_imm8(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM5),
            0xA0A0_A0A0_A2A2_A2A2_D2D2_D2D2_D0D0_D0D0
        );
    }

    #[test]
    fn movlpd_stores_the_low_half_of_an_xmm_register() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0x66, 0x0F, 0x13, 0x05, 0x10, 0, 0, 0]);
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF);
        let mem = Mem::from_slice(&bytes);

        movlpd_m64_xmm(&mut cpu, mem, &instruction);

        assert_eq!(mem.get_pod::<u64>(16), 0x0123_4567_89AB_CDEF);
    }

    #[test]
    fn movlhps_replaces_only_the_high_destination_half() {
        let bytes = [0x0F, 0x16, 0xC8]; // movlhps xmm1,xmm0
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0x1111_2222_3333_4444_0123_4567_89AB_CDEF);
        cpu.regs
            .set128(Register::XMM1, 0xFEDC_BA98_7654_3210_5555_6666_7777_8888);

        movlhps_xmm_xmm(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM1),
            0x0123_4567_89AB_CDEF_5555_6666_7777_8888
        );
    }

    #[test]
    fn movaps_stores_an_aligned_128_bit_memory_operand() {
        let mut bytes = vec![0; 32];
        bytes[..7].copy_from_slice(&[0x0F, 0x29, 0x05, 0x10, 0, 0, 0]);
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let value = 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF;
        cpu.regs.set128(Register::XMM0, value);
        let mem = Mem::from_slice(&bytes);

        movaps_xmmm128_xmm(&mut cpu, mem, &instruction);

        assert_eq!(mem.sub32(16, 16), value.to_le_bytes());
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn movaps_rejects_an_unaligned_memory_operand_without_writing() {
        let mut bytes = vec![0xA5; 32];
        bytes[..7].copy_from_slice(&[0x0F, 0x29, 0x05, 0x0F, 0, 0, 0]);
        let before = bytes[15..31].to_vec();
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set128(Register::XMM0, u128::MAX);
        let mem = Mem::from_slice(&bytes);

        movaps_xmmm128_xmm(&mut cpu, mem, &instruction);

        assert_eq!(mem.sub32(15, 16), before);
        assert_eq!(
            cpu.state,
            crate::x86::CPUState::Error("unaligned 128-bit operand at f".into())
        );
    }

    #[test]
    fn movups_loads_an_unaligned_128_bit_memory_operand() {
        let mut bytes = vec![0; 32];
        bytes[..7].copy_from_slice(&[0x0F, 0x10, 0x05, 0x0F, 0, 0, 0]);
        let value = 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF_u128;
        bytes[15..31].copy_from_slice(&value.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        movups_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM0), value);
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn movups_stores_an_unaligned_128_bit_memory_operand() {
        let mut bytes = vec![0; 32];
        bytes[..7].copy_from_slice(&[0x0F, 0x11, 0x05, 0x0F, 0, 0, 0]);
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let value = 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF_u128;
        cpu.regs.set128(Register::XMM0, value);
        let mem = Mem::from_slice(&bytes);

        movups_xmmm128_xmm(&mut cpu, mem, &instruction);

        assert_eq!(mem.sub32(15, 16), value.to_le_bytes());
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn movdqa_loads_an_aligned_128_bit_memory_operand() {
        let mut bytes = vec![0; 32];
        bytes[..8].copy_from_slice(&[0x66, 0x0F, 0x6F, 0x0D, 0x10, 0, 0, 0]);
        let value = 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF_u128;
        bytes[16..].copy_from_slice(&value.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        movdqa_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM1), value);
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn movdqu_loads_an_unaligned_128_bit_memory_operand() {
        let mut bytes = vec![0; 32];
        bytes[..8].copy_from_slice(&[0xF3, 0x0F, 0x6F, 0x15, 0x0F, 0, 0, 0]);
        let value = 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF_u128;
        bytes[15..31].copy_from_slice(&value.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        movdqu_xmm_xmmm128(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM2), value);
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn movd_from_a_register_clears_the_upper_xmm_bits() {
        let bytes = [0x66, 0x0F, 0x6E, 0xC0]; // movd xmm0,eax
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set32(Register::EAX, 0x89AB_CDEF);
        cpu.regs.set128(Register::XMM0, u128::MAX);

        movd_xmm_rm32(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM0), 0x89AB_CDEF);
    }

    #[test]
    fn movd_stores_the_low_xmm_doubleword_to_memory() {
        let mut bytes = vec![0; 20];
        bytes[..8].copy_from_slice(&[0x66, 0x0F, 0x7E, 0x05, 0x10, 0, 0, 0]);
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF);
        let mem = Mem::from_slice(&bytes);

        movd_rm32_xmm(&mut cpu, mem, &instruction);

        assert_eq!(mem.get_pod::<u32>(16), 0x89AB_CDEF);
    }

    #[test]
    fn pinsrw_replaces_only_the_selected_xmm_word() {
        let bytes = [0x66, 0x0F, 0xC4, 0xC0, 0x09]; // pinsrw xmm0,eax,9 (word 1)
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set32(Register::EAX, 0xDEAD_BEEF);
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF);

        pinsrw_xmm_r32m16_imm8(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            0xFEDC_BA98_7654_3210_0123_4567_BEEF_CDEF
        );
    }

    #[test]
    fn movsd_memory_load_clears_the_high_half() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x10, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&0x0123_4567_89AB_CDEF_u64.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set128(Register::XMM0, u128::MAX);

        movsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM0), 0x0123_4567_89AB_CDEF);
    }

    #[test]
    fn movsd_register_move_preserves_the_high_half() {
        let bytes = [0xF2, 0x0F, 0x10, 0xC1]; // movsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0000_0000_0000_0000);
        cpu.regs
            .set128(Register::XMM1, 0x1111_2222_3333_4444_0123_4567_89AB_CDEF);

        movsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF
        );
    }

    #[test]
    fn movsd_stores_the_low_half_to_memory() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x11, 0x05, 0x10, 0, 0, 0]);
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF);
        let mem = Mem::from_slice(&bytes);

        movsd_xmmm64_xmm(&mut cpu, mem, &instruction);

        assert_eq!(mem.get_pod::<u64>(16), 0x0123_4567_89AB_CDEF);
    }

    #[test]
    fn movss_memory_load_clears_the_upper_xmm_bits() {
        let mut bytes = vec![0; 20];
        bytes[..8].copy_from_slice(&[0xF3, 0x0F, 0x10, 0x05, 0x10, 0, 0, 0]);
        bytes[16..20].copy_from_slice(&0x89AB_CDEF_u32.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set128(Register::XMM0, u128::MAX);

        movss_xmm_xmmm32(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM0), 0x89AB_CDEF);
    }

    #[test]
    fn movss_register_move_preserves_the_upper_xmm_bits() {
        let bytes = [0xF3, 0x0F, 0x10, 0xC1]; // movss xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_0000_0000);
        cpu.regs
            .set128(Register::XMM1, 0x1111_2222_3333_4444_5555_6666_89AB_CDEF);

        movss_xmm_xmmm32(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF
        );
    }

    #[test]
    fn movq_memory_load_clears_the_upper_xmm_half() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF3, 0x0F, 0x7E, 0x15, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&0x0123_4567_89AB_CDEF_u64.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set128(Register::XMM2, u128::MAX);

        movq_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get128(Register::XMM2), 0x0123_4567_89AB_CDEF);
    }

    #[test]
    fn movq_stores_the_low_xmm_half_to_memory() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0x66, 0x0F, 0xD6, 0x05, 0x10, 0, 0, 0]);
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, 0xFEDC_BA98_7654_3210_0123_4567_89AB_CDEF);
        let mem = Mem::from_slice(&bytes);

        movq_xmmm64_xmm(&mut cpu, mem, &instruction);

        assert_eq!(mem.get_pod::<u64>(16), 0x0123_4567_89AB_CDEF);
    }

    #[test]
    fn cvtdq2pd_converts_two_signed_register_lanes() {
        let bytes = [0xF3, 0x0F, 0xE6, 0xC1]; // cvtdq2pd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM1, u128::from(0x7FFF_FFFF_FFFF_FFFD_u64));

        cvtdq2pd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        let result = cpu.regs.get128(Register::XMM0);
        assert_eq!(result as u64, (-3.0_f64).to_bits());
        assert_eq!((result >> 64) as u64, f64::from(i32::MAX).to_bits());
    }

    #[test]
    fn cvtdq2pd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF3, 0x0F, 0xE6, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&0xFFFF_FFFE_0000_0004_u64.to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        cvtdq2pd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        let result = cpu.regs.get128(Register::XMM0);
        assert_eq!(result as u64, 4.0_f64.to_bits());
        assert_eq!((result >> 64) as u64, (-2.0_f64).to_bits());
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn cvtdq2pd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF3, 0x0F, 0xE6, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        cvtdq2pd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn cvtsi2sd_converts_a_signed_register_and_preserves_the_upper_half() {
        let bytes = [0xF2, 0x0F, 0x2A, 0xCA]; // cvtsi2sd xmm1,edx
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs.set32(Register::EDX, (-3_i32) as u32);
        let upper = 0xFEDC_BA98_7654_3210_u128 << 64;
        cpu.regs.set128(Register::XMM1, upper);

        cvtsi2sd_xmm_rm32(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM1),
            upper | u128::from((-3.0_f64).to_bits())
        );
    }

    #[test]
    fn cvtsi2sd_reads_a_bounded_signed_memory_operand() {
        let mut bytes = vec![0; 20];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x2A, 0x0D, 0x10, 0, 0, 0]);
        bytes[16..20].copy_from_slice(&(-2_i32).to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        cvtsi2sd_xmm_rm32(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM1),
            u128::from((-2.0_f64).to_bits())
        );
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn cvtsi2sd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x2A, 0x0D, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        cvtsi2sd_xmm_rm32(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+4".into()));
    }

    #[test]
    fn cvttsd2si_truncates_signed_register_values() {
        let bytes = [0xF2, 0x0F, 0x2C, 0xC1]; // cvttsd2si eax,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        for (value, expected) in [(3.75_f64, 3_i32), (-3.75_f64, -3_i32)] {
            cpu.regs.set128(Register::XMM1, u128::from(value.to_bits()));
            cvttsd2si_r32_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);
            assert_eq!(cpu.regs.get32(Register::EAX), expected as u32);
        }
    }

    #[test]
    fn cvttsd2si_returns_the_indefinite_integer_for_invalid_values() {
        let bytes = [0xF2, 0x0F, 0x2C, 0xC1]; // cvttsd2si eax,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        for value in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            2_147_483_648.0,
            -2_147_483_649.0,
        ] {
            cpu.regs.set128(Register::XMM1, u128::from(value.to_bits()));
            cvttsd2si_r32_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);
            assert_eq!(cpu.regs.get32(Register::EAX), i32::MIN as u32);
        }
    }

    #[test]
    fn cvttsd2si_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x2C, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&(-2.75_f64).to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        cvttsd2si_r32_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.regs.get32(Register::EAX), (-2_i32) as u32);
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn cvttsd2si_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x2C, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        cvttsd2si_r32_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn ucomisd_sets_flags_for_every_comparison_outcome() {
        let bytes = [0x66, 0x0F, 0x2E, 0xC1]; // ucomisd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let cases = [
            (2.0_f64, 1.0_f64, (false, false, false)),
            (1.0, 2.0, (false, false, true)),
            (2.0, 2.0, (true, false, false)),
            (f64::NAN, 2.0, (true, true, true)),
        ];

        for (left, right, expected) in cases {
            cpu.regs.set128(Register::XMM0, u128::from(left.to_bits()));
            cpu.regs.set128(Register::XMM1, u128::from(right.to_bits()));
            cpu.flags.insert(Flags::OF | Flags::SF);

            ucomisd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

            assert_eq!(
                (
                    cpu.flags.contains(Flags::ZF),
                    cpu.flags.contains(Flags::PF),
                    cpu.flags.contains(Flags::CF)
                ),
                expected
            );
            assert!(!cpu.flags.intersects(Flags::OF | Flags::SF));
        }
    }

    #[test]
    fn ucomisd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0x66, 0x0F, 0x2E, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&2.0_f64.to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(1.0_f64.to_bits()));

        ucomisd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert!(cpu.flags.contains(Flags::CF));
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn ucomisd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0x66, 0x0F, 0x2E, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        ucomisd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn comisd_sets_unordered_flags_for_nan() {
        let bytes = [0x66, 0x0F, 0x2F, 0xC1]; // comisd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(f64::NAN.to_bits()));
        cpu.regs
            .set128(Register::XMM1, u128::from(1.0_f64.to_bits()));

        comisd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert!(cpu.flags.contains(Flags::ZF | Flags::PF | Flags::CF));
    }

    #[test]
    fn addsd_adds_the_low_lane_and_preserves_the_upper_half() {
        let bytes = [0xF2, 0x0F, 0x58, 0xC1]; // addsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let upper = 0xFEDC_BA98_7654_3210_u128 << 64;
        cpu.regs
            .set128(Register::XMM0, upper | u128::from(1.25_f64.to_bits()));
        cpu.regs
            .set128(Register::XMM1, u128::from(2.5_f64.to_bits()));

        addsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            upper | u128::from(3.75_f64.to_bits())
        );
    }

    #[test]
    fn addsd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x58, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&2.5_f64.to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(1.25_f64.to_bits()));

        addsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            u128::from(3.75_f64.to_bits())
        );
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn addsd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x58, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        addsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn subsd_subtracts_the_low_lane_and_preserves_the_upper_half() {
        let bytes = [0xF2, 0x0F, 0x5C, 0xC1]; // subsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let upper = 0xFEDC_BA98_7654_3210_u128 << 64;
        cpu.regs
            .set128(Register::XMM0, upper | u128::from(1.25_f64.to_bits()));
        cpu.regs
            .set128(Register::XMM1, u128::from(2.5_f64.to_bits()));

        subsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            upper | u128::from((-1.25_f64).to_bits())
        );
    }

    #[test]
    fn subsd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x5C, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&2.5_f64.to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(3.75_f64.to_bits()));

        subsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            u128::from(1.25_f64.to_bits())
        );
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn subsd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x5C, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        subsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn mulsd_multiplies_the_low_lane_and_preserves_the_upper_half() {
        let bytes = [0xF2, 0x0F, 0x59, 0xC1]; // mulsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let upper = 0xFEDC_BA98_7654_3210_u128 << 64;
        cpu.regs
            .set128(Register::XMM0, upper | u128::from((-1.5_f64).to_bits()));
        cpu.regs
            .set128(Register::XMM1, u128::from(2.5_f64.to_bits()));

        mulsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            upper | u128::from((-3.75_f64).to_bits())
        );
    }

    #[test]
    fn mulsd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x59, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&2.5_f64.to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(1.5_f64.to_bits()));

        mulsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            u128::from(3.75_f64.to_bits())
        );
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn mulsd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x59, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        mulsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn divsd_divides_the_low_lane_and_preserves_the_upper_half() {
        let bytes = [0xF2, 0x0F, 0x5E, 0xC1]; // divsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let upper = 0xFEDC_BA98_7654_3210_u128 << 64;
        cpu.regs
            .set128(Register::XMM0, upper | u128::from((-7.5_f64).to_bits()));
        cpu.regs
            .set128(Register::XMM1, u128::from(2.0_f64.to_bits()));

        divsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            upper | u128::from((-3.75_f64).to_bits())
        );
    }

    #[test]
    fn divsd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x5E, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&2.0_f64.to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(7.5_f64.to_bits()));

        divsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            u128::from(3.75_f64.to_bits())
        );
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn divsd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x5E, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        divsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn minsd_selects_the_low_lane_and_preserves_the_upper_half() {
        let bytes = [0xF2, 0x0F, 0x5D, 0xC1]; // minsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let upper = 0xFEDC_BA98_7654_3210_u128 << 64;
        cpu.regs
            .set128(Register::XMM0, upper | u128::from(1.25_f64.to_bits()));
        cpu.regs
            .set128(Register::XMM1, u128::from((-2.5_f64).to_bits()));

        minsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            upper | u128::from((-2.5_f64).to_bits())
        );
    }

    #[test]
    fn minsd_uses_the_second_operand_for_equal_and_unordered_values() {
        let bytes = [0xF2, 0x0F, 0x5D, 0xC1]; // minsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        for (left, right) in [
            (0.0_f64.to_bits(), (-0.0_f64).to_bits()),
            (1.0_f64.to_bits(), 0x7FF8_0000_0000_0042),
            (f64::NAN.to_bits(), 2.0_f64.to_bits()),
        ] {
            let mut cpu = CPU::default();
            cpu.regs.set128(Register::XMM0, u128::from(left));
            cpu.regs.set128(Register::XMM1, u128::from(right));

            minsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

            assert_eq!(cpu.regs.get128(Register::XMM0), u128::from(right));
        }
    }

    #[test]
    fn minsd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x5D, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&(-2.5_f64).to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(1.25_f64.to_bits()));

        minsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            u128::from((-2.5_f64).to_bits())
        );
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn minsd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x5D, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        minsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }

    #[test]
    fn maxsd_selects_the_low_lane_and_preserves_the_upper_half() {
        let bytes = [0xF2, 0x0F, 0x5F, 0xC1]; // maxsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        let upper = 0xFEDC_BA98_7654_3210_u128 << 64;
        cpu.regs
            .set128(Register::XMM0, upper | u128::from(1.25_f64.to_bits()));
        cpu.regs
            .set128(Register::XMM1, u128::from(2.5_f64.to_bits()));

        maxsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            upper | u128::from(2.5_f64.to_bits())
        );
    }

    #[test]
    fn maxsd_uses_the_second_operand_for_equal_and_unordered_values() {
        let bytes = [0xF2, 0x0F, 0x5F, 0xC1]; // maxsd xmm0,xmm1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        for (left, right) in [
            (0.0_f64.to_bits(), (-0.0_f64).to_bits()),
            (1.0_f64.to_bits(), 0x7FF8_0000_0000_0042),
            (f64::NAN.to_bits(), 2.0_f64.to_bits()),
        ] {
            let mut cpu = CPU::default();
            cpu.regs.set128(Register::XMM0, u128::from(left));
            cpu.regs.set128(Register::XMM1, u128::from(right));

            maxsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

            assert_eq!(cpu.regs.get128(Register::XMM0), u128::from(right));
        }
    }

    #[test]
    fn maxsd_reads_a_bounded_memory_operand() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(&[0xF2, 0x0F, 0x5F, 0x05, 0x10, 0, 0, 0]);
        bytes[16..24].copy_from_slice(&2.5_f64.to_bits().to_le_bytes());
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.regs
            .set128(Register::XMM0, u128::from(1.25_f64.to_bits()));

        maxsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(
            cpu.regs.get128(Register::XMM0),
            u128::from(2.5_f64.to_bits())
        );
        assert_eq!(cpu.state, crate::x86::CPUState::Running);
    }

    #[test]
    fn maxsd_rejects_an_out_of_bounds_memory_operand() {
        let bytes = [0xF2, 0x0F, 0x5F, 0x05, 0x08, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();

        maxsd_xmm_xmmm64(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+8".into()));
    }
}
