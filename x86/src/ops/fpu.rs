use super::helpers::*;
use crate::{fpu, registers::Flags, x86::CPU};
use extended::Extended;
use iced_x86::{Instruction, Register};
use memory::{Extensions, ExtensionsMut, Mem};
use std::num::FpCategory;

/// finit: Initialize Floating-Point Unit
pub fn finit(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    cpu.fpu.st_top = 8;
    cpu.fpu.status = fpu::Status::empty();
}

/// Compare two values and set floating-point comparison flags.
fn fcom<T: std::cmp::PartialOrd>(cpu: &mut CPU, x: T, y: T) {
    if x > y {
        cpu.fpu.status.set(fpu::Status::C3, false);
        cpu.fpu.status.set(fpu::Status::C2, false);
        cpu.fpu.status.set(fpu::Status::C0, false);
    } else if x < y {
        cpu.fpu.status.set(fpu::Status::C3, false);
        cpu.fpu.status.set(fpu::Status::C2, false);
        cpu.fpu.status.set(fpu::Status::C0, true);
    } else if x == y {
        cpu.fpu.status.set(fpu::Status::C3, true);
        cpu.fpu.status.set(fpu::Status::C2, false);
        cpu.fpu.status.set(fpu::Status::C0, false);
    } else {
        cpu.fpu.status.set(fpu::Status::C3, true);
        cpu.fpu.status.set(fpu::Status::C2, true);
        cpu.fpu.status.set(fpu::Status::C0, true);
    };
}

/// fld1: Load Constant
pub fn fld1(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    cpu.fpu.push(1.0);
}

/// fldz: Load Constant
pub fn fldz(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    cpu.fpu.push(0.0);
}

/// fldpi: Load Constant
pub fn fldpi(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    cpu.fpu.push(std::f64::consts::PI);
}

/// fldl2e: Load Constant
pub fn fldl2e(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    cpu.fpu.push(std::f64::consts::LOG2_E);
}

/// fldln2: Load Constant
pub fn fldln2(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    cpu.fpu.push(std::f64::consts::LN_2);
}

/// fld: Load Floating-Point Value
pub fn fld_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let x = *cpu.fpu.get(instr.op0_register());
    cpu.fpu.push(x);
}

/// fld: Load Floating-Point Value
pub fn fld_m80fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let x_bytes = mem.get_pod::<[u8; 10]>(x86_addr(cpu, instr));
    cpu.fpu.push(Extended::from_le_bytes(x_bytes).to_f64());
}

/// fld: Load Floating-Point Value
pub fn fld_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cpu.fpu.push(mem.get_pod::<f64>(x86_addr(cpu, instr)));
}

/// fld: Load Floating-Point Value
pub fn fld_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cpu.fpu
        .push(mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64);
}

/// fild: Load Integer
pub fn fild_m64int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cpu.fpu
        .push(mem.get_pod::<i64>(x86_addr(cpu, instr)) as f64);
}

/// fild: Load Integer
pub fn fild_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cpu.fpu
        .push(mem.get_pod::<i32>(x86_addr(cpu, instr)) as f64);
}

/// fild: Load Integer
pub fn fild_m16int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    cpu.fpu
        .push(mem.get_pod::<i16>(x86_addr(cpu, instr)) as f64);
}

/// fst: Store Floating-Point Value
pub fn fst_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let f = *cpu.fpu.st0();
    mem.put_pod::<f64>(x86_addr(cpu, instr), f);
}

/// fst: Store Floating-Point Value
pub fn fst_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let f = *cpu.fpu.st0();
    mem.put_pod::<f32>(x86_addr(cpu, instr), f as f32);
}

/// fstp: Store Floating-Point Value
pub fn fstp_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fst_m64fp(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fstp: Store Floating-Point Value
pub fn fstp_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fst_m32fp(cpu, mem, instr);
    cpu.fpu.pop();
}

/// `fstp m80fp`: store an extended-precision value and pop the x87 stack.
pub fn fstp_m80fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let address = x86_addr(cpu, instr);
    if mem.is_oob::<[u8; 10]>(address) {
        cpu.err(format!("oob at {address:x}+a"));
        return;
    }
    let bytes = Extended::from(*cpu.fpu.st0()).to_le_bytes();
    mem.sub32_mut(address, 10).copy_from_slice(&bytes);
    cpu.fpu.pop();
}

/// fstp: Store Floating-Point Value
pub fn fstp_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let f = *cpu.fpu.st0();
    *cpu.fpu.get(instr.op0_register()) = f;
    cpu.fpu.pop();
}

/// fistp: Store Integer
pub fn fistp_m64int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let f = *cpu.fpu.st0();
    mem.put_pod::<i64>(x86_addr(cpu, instr), f as i64);
    cpu.fpu.pop();
}

/// fist: Store Integer
pub fn fist_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let f = *cpu.fpu.st0();
    mem.put_pod::<i32>(x86_addr(cpu, instr), f as i32);
}

/// fistp: Store Integer
pub fn fistp_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fist_m32int(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fistp: Store Integer
pub fn fistp_m16int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let f = *cpu.fpu.st0();
    mem.put_pod::<i16>(x86_addr(cpu, instr), f as i16);
    cpu.fpu.pop();
}

/// fchs: Change Sign
pub fn fchs(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    *cpu.fpu.st0() = -*cpu.fpu.st0();
}

/// fabs: Absolute Value
pub fn fabs(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    *cpu.fpu.st0() = cpu.fpu.st0().abs();
}

/// fcos: Cosine
pub fn fcos(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let reg = cpu.fpu.st0();
    *reg = reg.cos();
}

/// fsin: Sine
pub fn fsin(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let reg = cpu.fpu.st0();
    *reg = reg.sin();
}

/// fsincos: Sine and Cosine
pub fn fsincos(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let val = *cpu.fpu.st0();
    *cpu.fpu.st0() = val.sin();
    cpu.fpu.push(val.cos());
}

/// fpatan: Partial Arctangent
pub fn fpatan(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let x = *cpu.fpu.st0();
    cpu.fpu.pop();
    let reg = cpu.fpu.st0();
    *reg = reg.atan2(x);
}

/// fsqrt: Square Root
pub fn fsqrt(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let reg = cpu.fpu.st0();
    *reg = reg.sqrt();
}

/// fadd: Add
pub fn fadd_sti_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let y = *cpu.fpu.get(instr.op1_register());
    let x = cpu.fpu.get(instr.op0_register());
    *x += y;
}

/// faddp: Add
pub fn faddp_sti_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fadd_sti_sti(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fadd: Add
pub fn fadd_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f64>(x86_addr(cpu, instr));
    *cpu.fpu.st0() += y;
}

/// fadd: Add
pub fn fadd_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() += y;
}

/// fiadd: Add
pub fn fiadd_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i32>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() += y;
}

/// fiadd: Add
pub fn fiadd_m16int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i16>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() += y;
}

/// fsub: Subtract
pub fn fsub_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f64>(x86_addr(cpu, instr));
    let x = cpu.fpu.st0();
    *x -= y;
}

/// fsub: Subtract
pub fn fsub_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64;
    let x = cpu.fpu.st0();
    *x -= y;
}

/// fsub: Subtract
pub fn fsub_sti_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let y = *cpu.fpu.get(instr.op1_register());
    let x = cpu.fpu.get(instr.op0_register());
    *x -= y;
}

/// fsubp: Subtract
pub fn fsubp_sti_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fsub_sti_sti(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fisub: Subtract
pub fn fisub_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i32>(x86_addr(cpu, instr)) as f64;
    let x = cpu.fpu.st0();
    *x = *x - y;
}

/// fsubr: Reverse Subtract
pub fn fsubr_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f64>(x86_addr(cpu, instr));
    let x = cpu.fpu.st0();
    *x = y - *x;
}

/// fsubr: Reverse Subtract
pub fn fsubr_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64;
    let x = cpu.fpu.st0();
    *x = y - *x;
}

/// fsubr: Reverse Subtract
pub fn fsubr_sti_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let y = *cpu.fpu.get(instr.op1_register());
    let x = cpu.fpu.get(instr.op0_register());
    *x = y - *x;
}

/// fsubrp: Reverse Subtract
pub fn fsubrp_sti_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fsubr_sti_sti(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fmul: Multiply
pub fn fmul_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f64>(x86_addr(cpu, instr));
    *cpu.fpu.st0() *= y;
}

/// fmul: Multiply
pub fn fmul_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() *= y;
}

/// fimul: Multiply
pub fn fimul_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i32>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() *= y;
}

/// fimul: Multiply
pub fn fimul_m16int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i16>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() *= y;
}

/// fmul: Multiply
pub fn fmul_sti_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let y = *cpu.fpu.get(instr.op1_register());
    let x = cpu.fpu.get(instr.op0_register());
    *x *= y;
}

/// fmulp: Multiply
pub fn fmulp_sti_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fmul_sti_sti(cpu, mem, instr);
    cpu.fpu.pop();
}

/// f2xm1: Compute 2x–1
pub fn f2xm1(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let x = cpu.fpu.st0();
    *x = 2.0_f64.powf(*x) - 1.0;
}

/// fyl2x: Compute y ∗ log2x
pub fn fyl2x(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let x = *cpu.fpu.st0();
    cpu.fpu.pop();
    let y = cpu.fpu.st0();
    *y = *y * x.log2();
}

/// fscale: Scale
pub fn fscale(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let y = *cpu.fpu.get(iced_x86::Register::ST1);
    let x = cpu.fpu.st0();
    *x = *x * 2f64.powf(y.round());
}

/// fdiv: Divide
pub fn fdiv_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f64>(x86_addr(cpu, instr));
    *cpu.fpu.st0() /= y;
}

/// fdiv: Divide
pub fn fdiv_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() /= y;
}

/// fdiv: Divide
pub fn fdiv_sti_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let y = *cpu.fpu.get(instr.op1_register());
    let x = cpu.fpu.get(instr.op0_register());
    *x = *x / y;
}

/// fdivp: Divide
pub fn fdivp_sti_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fdiv_sti_sti(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fidiv: Divide
pub fn fidiv_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i32>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() /= y;
}

/// fidiv: Divide
pub fn fidiv_m16int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i16>(x86_addr(cpu, instr)) as f64;
    *cpu.fpu.st0() /= y;
}

/// fdivr: Reverse Divide
pub fn fdivr_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f64>(x86_addr(cpu, instr));
    let x = cpu.fpu.st0();
    *x = y / *x;
}

/// fdivr: Reverse Divide
pub fn fdivr_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64;
    let x = cpu.fpu.st0();
    *x = y / *x;
}

/// fdivr: Reverse Divide
pub fn fdivr_sti_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let y = *cpu.fpu.get(instr.op1_register());
    let x = cpu.fpu.get(instr.op0_register());
    *x = y / *x;
}

/// fdivrp: Reverse Divide
pub fn fdivrp_sti_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fdivr_sti_sti(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fidivr: Reverse Divide
pub fn fidivr_m32int(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let y = mem.get_pod::<i32>(x86_addr(cpu, instr)) as f64;
    let x = cpu.fpu.st0();
    *x = y / *x;
}

/// fprem: Partial Remainder
pub fn fprem(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let y = *cpu.fpu.get(iced_x86::Register::ST1);
    let x = cpu.fpu.st0();
    *x = *x % y;
}

/// fxch: Exchange Register Contents
pub fn fxch_st0_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    cpu.fpu.swap(instr.op0_register(), instr.op1_register());
}

/// ftst: TEST
pub fn ftst(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let x = *cpu.fpu.st0();
    fcom(cpu, x, 0.0);
}

/// fxam: Examine Floating-Point Value
pub fn fxam(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let (category, negative) = if cpu.fpu.st_top == 8 {
        (None, false)
    } else {
        let value = *cpu.fpu.st0();
        (Some(value.classify()), value.is_sign_negative())
    };
    let (c3, c2, c0) = match category {
        None => (true, false, true),
        Some(FpCategory::Nan) => (false, false, true),
        Some(FpCategory::Normal) => (false, true, false),
        Some(FpCategory::Infinite) => (false, true, true),
        Some(FpCategory::Zero) => (true, false, false),
        Some(FpCategory::Subnormal) => (true, true, false),
    };
    cpu.fpu.status.set(fpu::Status::C3, c3);
    cpu.fpu.status.set(fpu::Status::C2, c2);
    cpu.fpu.status.set(fpu::Status::C1, negative);
    cpu.fpu.status.set(fpu::Status::C0, c0);
}

/// fcom: Compare Floating-Point Values
pub fn fcom_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let x = *cpu.fpu.st0();
    let y = mem.get_pod::<f64>(x86_addr(cpu, instr));
    fcom(cpu, x, y);
}

/// fcom: Compare Floating-Point Values
pub fn fcom_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let x = *cpu.fpu.st0();
    let y = mem.get_pod::<f32>(x86_addr(cpu, instr)) as f64;
    fcom(cpu, x, y);
}

/// fcom: Compare Floating-Point Values
pub fn fcom_st0_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let x = *cpu.fpu.st0();
    let y = *cpu.fpu.get(instr.op1_register());
    fcom(cpu, x, y);
}

/// fcomp: Compare Floating-Point Values
pub fn fcomp_m32fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fcom_m32fp(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fcomp: Compare Floating-Point Values
pub fn fcomp_m64fp(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fcom_m64fp(cpu, mem, instr);
    cpu.fpu.pop();
}

/// fcomp: Compare Floating-Point Values
pub fn fcomp_st0_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let x = *cpu.fpu.st0();
    let y = *cpu.fpu.get(instr.op1_register());
    fcom(cpu, x, y);
    cpu.fpu.pop();
}

/// fcompp: Compare Floating-Point Values
pub fn fcompp(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let x = *cpu.fpu.st0();
    let y = *cpu.fpu.get(iced_x86::Register::ST1);
    fcom(cpu, x, y);
    cpu.fpu.pop();
    cpu.fpu.pop();
}

/// fucom: Unordered Compare Floating-Point Values
pub fn fucom_st0_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fcom_st0_sti(cpu, mem, instr);
    // TODO: raise the invalid-arithmetic-operand exception when appropriate.
}

/// fucomp: Unordered Compare Floating-Point Values
pub fn fucomp_st0_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fcomp_st0_sti(cpu, mem, instr);
    // TODO: raise the invalid-arithmetic-operand exception when appropriate.
}

/// fcomi: Compare Floating-Point Values and Set EFLAGS
pub fn fcomi_st0_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    let x = *cpu.fpu.st0();
    let y = *cpu.fpu.get(instr.op1_register());
    cpu.flags.set(Flags::PF, false);
    if x > y {
        cpu.flags.set(Flags::ZF, false);
        cpu.flags.set(Flags::CF, false);
    } else if x < y {
        cpu.flags.set(Flags::ZF, false);
        cpu.flags.set(Flags::CF, true);
    } else {
        cpu.flags.set(Flags::ZF, true);
        cpu.flags.set(Flags::CF, false);
    }

    cpu.flags.set(Flags::OF, false);
    cpu.flags.set(Flags::SF, false);
}

/// fucomi: Compare Floating-Point Values and Set EFLAGS
pub fn fucomi_st0_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fcomi_st0_sti(cpu, mem, instr);
    // TODO: raise the invalid-arithmetic-operand exception when appropriate.
}

/// fucomip: Compare Floating-Point Values and Set EFLAGS
pub fn fucomip_st0_sti(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    fucomi_st0_sti(cpu, mem, instr);
    cpu.fpu.pop();
}

/// frndint: Round to Integer
pub fn frndint(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    let x = cpu.fpu.st0();
    *x = x.round();
}

/// fnstsw: Store x87 FPU Status Word
pub fn fnstsw_ax(cpu: &mut CPU, _mem: Mem, _instr: &Instruction) {
    cpu.regs.set32(Register::EAX, cpu.fpu.status() as u32);
}

/// fnstsw: Store x87 FPU Status Word
pub fn fnstsw_m2byte(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    let addr = x86_addr(cpu, instr);
    mem.put_pod::<u16>(addr, cpu.fpu.status() as u16);
}

/// fnstcw: Store x87 FPU Control Word
pub fn fnstcw_m2byte(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    // "When the x87 FPU is initialized with either an FINIT/FNINIT or FSAVE/FNSAVE
    // instruction, the x87 FPU control word is set to 037FH, which masks all
    // floating-point exceptions, sets rounding to nearest, and sets the x87 FPU
    // precision to 64 bits."
    let control_word = 0x37fu16;
    let addr = x86_addr(cpu, instr);
    mem.put_pod::<u16>(addr, control_word);
}

/// fldcw: Load x87 FPU Control Word
pub fn fldcw_m2byte(cpu: &mut CPU, mem: Mem, instr: &Instruction) {
    // TODO: control word
    mem.get_pod::<u16>(x86_addr(cpu, instr));
}

/// fcmovnbe: Floating-Point Conditional Move
pub fn fcmovnbe_st0_sti(cpu: &mut CPU, _mem: Mem, instr: &Instruction) {
    if !cpu.flags.contains(Flags::CF) && !cpu.flags.contains(Flags::ZF) {
        let y = *cpu.fpu.get(instr.op1_register());
        *cpu.fpu.st0() = y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_x86::{Decoder, DecoderOptions};

    #[test]
    fn fstp_m80fp_stores_extended_values_and_pops_the_stack() {
        let cases = [
            0.0,
            -0.0,
            1.5,
            -2.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ];
        for value in cases {
            let mut bytes = vec![0xA5; 32];
            bytes[..6].copy_from_slice(&[0xDB, 0x3D, 0x10, 0, 0, 0]);
            let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
            let instruction = decoder.decode();
            let mut cpu = CPU::default();
            cpu.fpu.push(value);
            let mem = Mem::from_slice(&bytes);

            fstp_m80fp(&mut cpu, mem, &instruction);

            assert_eq!(mem.sub32(16, 10), Extended::from(value).to_le_bytes());
            assert_eq!(cpu.fpu.st_top, 8);
            assert_eq!(cpu.state, crate::x86::CPUState::Running);
        }
    }

    #[test]
    fn fstp_m80fp_rejects_an_out_of_bounds_write_without_popping() {
        let bytes = [0xDB, 0x3D, 0x08, 0, 0, 0, 0, 0];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.fpu.push(1.5);

        fstp_m80fp(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.fpu.st_top, 7);
        assert_eq!(cpu.state, crate::x86::CPUState::Error("oob at 8+a".into()));
    }

    #[test]
    fn fucom_compares_without_popping_the_stack() {
        let bytes = [0xDD, 0xE1]; // fucom st0, st1
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let mut cpu = CPU::default();
        cpu.fpu.push(2.0);
        cpu.fpu.push(1.0);
        let stack_before = cpu.fpu.st;
        let top_before = cpu.fpu.st_top;

        fucom_st0_sti(&mut cpu, Mem::from_slice(&bytes), &instruction);

        assert_eq!(cpu.fpu.st_top, top_before);
        assert_eq!(cpu.fpu.st, stack_before);
        assert!(cpu.fpu.status.contains(fpu::Status::C0));
        assert!(!cpu.fpu.status.contains(fpu::Status::C2));
        assert!(!cpu.fpu.status.contains(fpu::Status::C3));
    }

    #[test]
    fn fxam_classifies_values_without_changing_the_stack() {
        let bytes = [0xD9, 0xE5]; // fxam
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let cases = [
            (1.0, fpu::Status::C2),
            (-0.0, fpu::Status::C3 | fpu::Status::C1),
            (f64::from_bits(1), fpu::Status::C3 | fpu::Status::C2),
            (f64::INFINITY, fpu::Status::C2 | fpu::Status::C0),
            (f64::NAN, fpu::Status::C0),
        ];

        for (value, expected) in cases {
            let mut cpu = CPU::default();
            cpu.fpu.push(value);
            let top_before = cpu.fpu.st_top;
            let value_before = cpu.fpu.st[top_before].to_bits();

            fxam(&mut cpu, Mem::from_slice(&bytes), &instruction);

            assert_eq!(cpu.fpu.st_top, top_before);
            assert_eq!(cpu.fpu.st[top_before].to_bits(), value_before);
            assert_eq!(cpu.fpu.status.bits(), expected.bits());
        }

        let mut cpu = CPU::default();
        fxam(&mut cpu, Mem::from_slice(&bytes), &instruction);
        assert_eq!(cpu.fpu.st_top, 8);
        assert_eq!(
            cpu.fpu.status.bits(),
            (fpu::Status::C3 | fpu::Status::C0).bits()
        );
    }
}
