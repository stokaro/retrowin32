//! Efficiently maps an iced_x86::Code (roughly x86 opcode) to a implementation of the op.

use crate::x86::CPU;
use iced_x86::Instruction;
use memory::Mem;

/// The type of all operations defined in the ops module.
type OpImp = fn(&mut CPU, Mem, &Instruction);

// Note that Some(OpImp) is the same size as OpImp, so wrapping it in Option here is just
// for clarity.
const OP_TAB: [Option<OpImp>; 2553] = {
    let mut tab: [Option<OpImp>; 2553] = [None; 2553];

    use super::{
        basic::*, bits::*, control::*, cpuid::*, flags::*, fpu::*, math::*, mmx::*, mov::*, sse::*,
        stack::*, string::*, test::*,
    };

    tab[iced_x86::Code::Enterd_imm16_imm8 as usize] = Some(enterd_imm16_imm8);
    tab[iced_x86::Code::Leaved as usize] = Some(leaved);
    tab[iced_x86::Code::Call_rel32_32 as usize] = Some(call);
    tab[iced_x86::Code::Call_rm32 as usize] = Some(call_rm32);
    tab[iced_x86::Code::Retnd as usize] = Some(retnd);
    tab[iced_x86::Code::Retnd_imm16 as usize] = Some(retnd_imm16);
    tab[iced_x86::Code::Jmp_rel32_32 as usize] = Some(jmp);
    tab[iced_x86::Code::Jmp_rel8_32 as usize] = Some(jmp);
    tab[iced_x86::Code::Jmp_rm32 as usize] = Some(jmp_rm32);
    tab[iced_x86::Code::Ja_rel32_32 as usize] = Some(ja);
    tab[iced_x86::Code::Ja_rel8_32 as usize] = Some(ja);
    tab[iced_x86::Code::Jae_rel32_32 as usize] = Some(jae);
    tab[iced_x86::Code::Jae_rel8_32 as usize] = Some(jae);
    tab[iced_x86::Code::Jb_rel32_32 as usize] = Some(jb);
    tab[iced_x86::Code::Jb_rel8_32 as usize] = Some(jb);
    tab[iced_x86::Code::Jbe_rel32_32 as usize] = Some(jbe);
    tab[iced_x86::Code::Jbe_rel8_32 as usize] = Some(jbe);
    tab[iced_x86::Code::Je_rel32_32 as usize] = Some(je);
    tab[iced_x86::Code::Je_rel8_32 as usize] = Some(je);
    tab[iced_x86::Code::Jecxz_rel8_32 as usize] = Some(jecxz);
    tab[iced_x86::Code::Jne_rel32_32 as usize] = Some(jne);
    tab[iced_x86::Code::Jne_rel8_32 as usize] = Some(jne);
    tab[iced_x86::Code::Jno_rel32_32 as usize] = Some(jno);
    tab[iced_x86::Code::Jno_rel8_32 as usize] = Some(jno);
    tab[iced_x86::Code::Jnp_rel32_32 as usize] = Some(jnp);
    tab[iced_x86::Code::Jnp_rel8_32 as usize] = Some(jnp);
    tab[iced_x86::Code::Jns_rel32_32 as usize] = Some(jns);
    tab[iced_x86::Code::Jns_rel8_32 as usize] = Some(jns);
    tab[iced_x86::Code::Jo_rel32_32 as usize] = Some(jo);
    tab[iced_x86::Code::Jo_rel8_32 as usize] = Some(jo);
    tab[iced_x86::Code::Jp_rel8_32 as usize] = Some(jp);
    tab[iced_x86::Code::Jg_rel32_32 as usize] = Some(jg);
    tab[iced_x86::Code::Jg_rel8_32 as usize] = Some(jg);
    tab[iced_x86::Code::Jge_rel32_32 as usize] = Some(jge);
    tab[iced_x86::Code::Jge_rel8_32 as usize] = Some(jge);
    tab[iced_x86::Code::Jle_rel32_32 as usize] = Some(jle);
    tab[iced_x86::Code::Jle_rel8_32 as usize] = Some(jle);
    tab[iced_x86::Code::Jl_rel32_32 as usize] = Some(jl);
    tab[iced_x86::Code::Jl_rel8_32 as usize] = Some(jl);
    tab[iced_x86::Code::Js_rel32_32 as usize] = Some(js);
    tab[iced_x86::Code::Js_rel8_32 as usize] = Some(js);

    tab[iced_x86::Code::Loop_rel8_32_ECX as usize] = Some(loop_);

    tab[iced_x86::Code::Pushd_DS as usize] = Some(pushd_r16);
    tab[iced_x86::Code::Pushd_ES as usize] = Some(pushd_r16);
    tab[iced_x86::Code::Pushd_FS as usize] = Some(pushd_r16);
    tab[iced_x86::Code::Pushd_GS as usize] = Some(pushd_r16);
    tab[iced_x86::Code::Pushd_imm8 as usize] = Some(pushd_imm8);
    tab[iced_x86::Code::Pushd_imm32 as usize] = Some(pushd_imm32);
    tab[iced_x86::Code::Push_r32 as usize] = Some(push_r32);
    tab[iced_x86::Code::Push_rm32 as usize] = Some(push_rm32);
    tab[iced_x86::Code::Push_rm16 as usize] = Some(push_rm16);
    tab[iced_x86::Code::Push_r16 as usize] = Some(push_rm16);

    tab[iced_x86::Code::Popd_DS as usize] = Some(popd_r16);
    tab[iced_x86::Code::Popd_ES as usize] = Some(popd_r16);
    tab[iced_x86::Code::Popd_FS as usize] = Some(popd_r16);
    tab[iced_x86::Code::Popd_GS as usize] = Some(popd_r16);
    tab[iced_x86::Code::Pop_r32 as usize] = Some(pop_rm32);
    tab[iced_x86::Code::Pop_rm32 as usize] = Some(pop_rm32);
    tab[iced_x86::Code::Pop_r16 as usize] = Some(pop_rm16);
    tab[iced_x86::Code::Pop_rm16 as usize] = Some(pop_rm16);

    tab[iced_x86::Code::Mov_rm32_imm32 as usize] = Some(mov_rm32_imm32);
    tab[iced_x86::Code::Mov_r32_imm32 as usize] = Some(mov_rm32_imm32);
    tab[iced_x86::Code::Mov_moffs32_EAX as usize] = Some(mov_rm32_r32);
    tab[iced_x86::Code::Mov_rm32_r32 as usize] = Some(mov_rm32_r32);
    tab[iced_x86::Code::Mov_r32_rm32 as usize] = Some(mov_r32_rm32);
    tab[iced_x86::Code::Mov_EAX_moffs32 as usize] = Some(mov_r32_rm32);
    tab[iced_x86::Code::Mov_r16_rm16 as usize] = Some(mov_r16_rm16);
    tab[iced_x86::Code::Mov_AX_moffs16 as usize] = Some(mov_r16_rm16);
    tab[iced_x86::Code::Mov_rm16_r16 as usize] = Some(mov_rm16_r16);
    tab[iced_x86::Code::Mov_moffs16_AX as usize] = Some(mov_rm16_r16);
    tab[iced_x86::Code::Mov_rm16_imm16 as usize] = Some(mov_rm16_imm16);
    tab[iced_x86::Code::Mov_r16_imm16 as usize] = Some(mov_rm16_imm16);
    tab[iced_x86::Code::Mov_r8_rm8 as usize] = Some(mov_r8_rm8);
    tab[iced_x86::Code::Mov_AL_moffs8 as usize] = Some(mov_r8_rm8);
    tab[iced_x86::Code::Mov_rm8_r8 as usize] = Some(mov_rm8_r8);
    tab[iced_x86::Code::Mov_r8_imm8 as usize] = Some(mov_rm8_imm8);
    tab[iced_x86::Code::Mov_rm8_imm8 as usize] = Some(mov_rm8_imm8);
    tab[iced_x86::Code::Mov_moffs8_AL as usize] = Some(mov_moffs8_al);
    tab[iced_x86::Code::Mov_r32m16_Sreg as usize] = Some(mov_r32m16_sreg);
    tab[iced_x86::Code::Mov_Sreg_r32m16 as usize] = Some(mov_sreg_r32m16);

    tab[iced_x86::Code::Movsx_r32_rm16 as usize] = Some(movsx_r32_rm16);
    tab[iced_x86::Code::Movsx_r32_rm8 as usize] = Some(movsx_r32_rm8);
    tab[iced_x86::Code::Movsx_r16_rm8 as usize] = Some(movsx_r16_rm8);

    tab[iced_x86::Code::Movzx_r32_rm16 as usize] = Some(movzx_r32_rm16);
    tab[iced_x86::Code::Movzx_r32_rm8 as usize] = Some(movzx_r32_rm8);
    tab[iced_x86::Code::Movzx_r16_rm8 as usize] = Some(movzx_r16_rm8);

    tab[iced_x86::Code::Cmovo_r32_rm32 as usize] = Some(cmovo_r32_rm32);
    tab[iced_x86::Code::Cmovno_r32_rm32 as usize] = Some(cmovno_r32_rm32);
    tab[iced_x86::Code::Cmovb_r32_rm32 as usize] = Some(cmovb_r32_rm32);
    tab[iced_x86::Code::Cmovae_r32_rm32 as usize] = Some(cmovae_r32_rm32);
    tab[iced_x86::Code::Cmove_r32_rm32 as usize] = Some(cmove_r32_rm32);
    tab[iced_x86::Code::Cmovne_r32_rm32 as usize] = Some(cmovne_r32_rm32);
    tab[iced_x86::Code::Cmovbe_r32_rm32 as usize] = Some(cmovbe_r32_rm32);
    tab[iced_x86::Code::Cmova_r32_rm32 as usize] = Some(cmova_r32_rm32);
    tab[iced_x86::Code::Cmovs_r32_rm32 as usize] = Some(cmovs_r32_rm32);
    tab[iced_x86::Code::Cmovns_r32_rm32 as usize] = Some(cmovns_r32_rm32);
    tab[iced_x86::Code::Cmovp_r32_rm32 as usize] = Some(cmovp_r32_rm32);
    tab[iced_x86::Code::Cmovnp_r32_rm32 as usize] = Some(cmovnp_r32_rm32);
    tab[iced_x86::Code::Cmovl_r32_rm32 as usize] = Some(cmovl_r32_rm32);
    tab[iced_x86::Code::Cmovge_r32_rm32 as usize] = Some(cmovge_r32_rm32);
    tab[iced_x86::Code::Cmovle_r32_rm32 as usize] = Some(cmovle_r32_rm32);
    tab[iced_x86::Code::Cmovg_r32_rm32 as usize] = Some(cmovg_r32_rm32);

    tab[iced_x86::Code::Xchg_rm32_r32 as usize] = Some(xchg_rm32_r32);
    tab[iced_x86::Code::Xchg_r32_EAX as usize] = Some(xchg_rm32_r32);
    tab[iced_x86::Code::Xchg_r16_AX as usize] = Some(xchg_rm16_r16);
    tab[iced_x86::Code::Xchg_rm8_r8 as usize] = Some(xchg_rm8_r8);

    tab[iced_x86::Code::Cmpxchg8b_m64 as usize] = Some(cmpxchg8b_m64);
    tab[iced_x86::Code::Cmpxchg_rm32_r32 as usize] = Some(cmpxchg_rm32_r32);
    tab[iced_x86::Code::Cmpxchg_rm8_r8 as usize] = Some(cmpxchg_rm8_r8);

    tab[iced_x86::Code::Xadd_rm32_r32 as usize] = Some(xadd_rm32_r32);

    tab[iced_x86::Code::Cmpsd_m32_m32 as usize] = Some(cmpsd);
    tab[iced_x86::Code::Cmpsw_m16_m16 as usize] = Some(cmpsw);
    tab[iced_x86::Code::Cmpsb_m8_m8 as usize] = Some(cmpsb);
    tab[iced_x86::Code::Movsd_m32_m32 as usize] = Some(movsd);
    tab[iced_x86::Code::Movsw_m16_m16 as usize] = Some(movsw);
    tab[iced_x86::Code::Movsb_m8_m8 as usize] = Some(movsb);
    tab[iced_x86::Code::Scasd_EAX_m32 as usize] = Some(scasd);
    tab[iced_x86::Code::Scasw_AX_m16 as usize] = Some(scasw);
    tab[iced_x86::Code::Scasb_AL_m8 as usize] = Some(scasb);
    tab[iced_x86::Code::Stosd_m32_EAX as usize] = Some(stosd);
    tab[iced_x86::Code::Stosw_m16_AX as usize] = Some(stosw);
    tab[iced_x86::Code::Stosb_m8_AL as usize] = Some(stosb);
    tab[iced_x86::Code::Lodsd_EAX_m32 as usize] = Some(lodsd);
    tab[iced_x86::Code::Lodsw_AX_m16 as usize] = Some(lodsw);
    tab[iced_x86::Code::Lodsb_AL_m8 as usize] = Some(lodsb);

    tab[iced_x86::Code::And_rm32_imm32 as usize] = Some(and_rm32_imm32);
    tab[iced_x86::Code::And_EAX_imm32 as usize] = Some(and_rm32_imm32);
    tab[iced_x86::Code::And_rm32_imm8 as usize] = Some(and_rm32_imm8);
    tab[iced_x86::Code::And_rm32_r32 as usize] = Some(and_rm32_r32);
    tab[iced_x86::Code::And_r32_rm32 as usize] = Some(and_r32_rm32);
    tab[iced_x86::Code::And_rm16_imm8 as usize] = Some(and_rm16_imm8);
    tab[iced_x86::Code::And_rm16_imm16 as usize] = Some(and_rm16_imm16);
    tab[iced_x86::Code::And_AX_imm16 as usize] = Some(and_rm16_imm16);
    tab[iced_x86::Code::And_rm16_r16 as usize] = Some(and_rm16_r16);
    tab[iced_x86::Code::And_r16_rm16 as usize] = Some(and_r16_rm16);
    tab[iced_x86::Code::And_rm8_r8 as usize] = Some(and_rm8_rm8);
    tab[iced_x86::Code::And_r8_rm8 as usize] = Some(and_rm8_rm8);
    tab[iced_x86::Code::And_rm8_imm8 as usize] = Some(and_rm8_imm8);
    tab[iced_x86::Code::And_AL_imm8 as usize] = Some(and_rm8_imm8);

    tab[iced_x86::Code::Or_rm32_r32 as usize] = Some(or_rm32_rm32);
    tab[iced_x86::Code::Or_r32_rm32 as usize] = Some(or_rm32_rm32);
    tab[iced_x86::Code::Or_rm32_imm32 as usize] = Some(or_rm32_imm32);
    tab[iced_x86::Code::Or_EAX_imm32 as usize] = Some(or_rm32_imm32);
    tab[iced_x86::Code::Or_rm32_imm8 as usize] = Some(or_rm32_imm8);
    tab[iced_x86::Code::Or_rm16_imm16 as usize] = Some(or_rm16_imm16);
    tab[iced_x86::Code::Or_rm16_imm8 as usize] = Some(or_rm16_imm8);
    tab[iced_x86::Code::Or_rm16_r16 as usize] = Some(or_rm16_rm16);
    tab[iced_x86::Code::Or_r16_rm16 as usize] = Some(or_rm16_rm16);
    tab[iced_x86::Code::Or_rm8_r8 as usize] = Some(or_rm8_rm8);
    tab[iced_x86::Code::Or_rm8_imm8 as usize] = Some(or_rm8_imm8);
    tab[iced_x86::Code::Or_r8_rm8 as usize] = Some(or_r8_rm8);
    tab[iced_x86::Code::Or_AL_imm8 as usize] = Some(or_rm8_imm8);
    tab[iced_x86::Code::Or_AX_imm16 as usize] = Some(or_rm16_imm16);

    tab[iced_x86::Code::Shl_rm32_imm8 as usize] = Some(shl_rm32_imm8);
    tab[iced_x86::Code::Shl_rm32_1 as usize] = Some(shl_rm32_imm8);
    tab[iced_x86::Code::Shl_rm32_CL as usize] = Some(shl_rm32_cl);
    tab[iced_x86::Code::Shl_rm16_imm8 as usize] = Some(shl_rm16_imm8);
    tab[iced_x86::Code::Shl_rm16_1 as usize] = Some(shl_rm16_imm8);
    tab[iced_x86::Code::Shl_rm8_CL as usize] = Some(shl_rm8_cl);
    tab[iced_x86::Code::Shl_rm8_imm8 as usize] = Some(shl_rm8_imm8);
    tab[iced_x86::Code::Shl_rm8_1 as usize] = Some(shl_rm8_1);

    tab[iced_x86::Code::Shld_rm32_r32_imm8 as usize] = Some(shld_rm32_r32_imm8);
    tab[iced_x86::Code::Shld_rm32_r32_CL as usize] = Some(shld_rm32_r32_cl);

    tab[iced_x86::Code::Shr_rm32_CL as usize] = Some(shr_rm32_cl);
    tab[iced_x86::Code::Shr_rm32_1 as usize] = Some(shr_rm32_1);
    tab[iced_x86::Code::Shr_rm32_imm8 as usize] = Some(shr_rm32_imm8);
    tab[iced_x86::Code::Shr_rm16_imm8 as usize] = Some(shr_rm16_imm8);
    tab[iced_x86::Code::Shr_rm16_1 as usize] = Some(shr_rm16_1);
    tab[iced_x86::Code::Shr_rm8_imm8 as usize] = Some(shr_rm8_imm8);
    tab[iced_x86::Code::Shr_rm8_1 as usize] = Some(shr_rm8_imm8);
    tab[iced_x86::Code::Shr_rm8_CL as usize] = Some(shr_rm8_cl);

    tab[iced_x86::Code::Shrd_rm32_r32_imm8 as usize] = Some(shrd_rm32_r32_imm8);
    tab[iced_x86::Code::Shrd_rm32_r32_CL as usize] = Some(shrd_rm32_r32_cl);

    tab[iced_x86::Code::Sar_rm32_imm8 as usize] = Some(sar_rm32_imm8);
    tab[iced_x86::Code::Sar_rm32_1 as usize] = Some(sar_rm32_imm8);
    tab[iced_x86::Code::Sar_rm32_CL as usize] = Some(sar_rm32_cl);
    tab[iced_x86::Code::Sar_rm8_imm8 as usize] = Some(sar_rm8_imm8);
    tab[iced_x86::Code::Sar_rm8_1 as usize] = Some(sar_rm8_imm8);
    tab[iced_x86::Code::Sar_rm8_CL as usize] = Some(sar_rm8_cl);

    tab[iced_x86::Code::Rol_rm32_CL as usize] = Some(rol_rm32_cl);
    tab[iced_x86::Code::Rol_rm32_imm8 as usize] = Some(rol_rm32_imm8);
    tab[iced_x86::Code::Rol_rm16_imm8 as usize] = Some(rol_rm16_imm8);
    tab[iced_x86::Code::Rol_rm8_imm8 as usize] = Some(rol_rm8_imm8);
    tab[iced_x86::Code::Rol_rm8_1 as usize] = Some(rol_rm8_imm8);
    tab[iced_x86::Code::Rol_rm8_CL as usize] = Some(rol_rm8_cl);
    tab[iced_x86::Code::Ror_rm32_CL as usize] = Some(ror_rm32_cl);
    tab[iced_x86::Code::Ror_rm32_imm8 as usize] = Some(ror_rm32_imm8);
    tab[iced_x86::Code::Ror_rm8_imm8 as usize] = Some(ror_rm8_imm8);
    tab[iced_x86::Code::Ror_rm8_1 as usize] = Some(ror_rm8_imm8);
    tab[iced_x86::Code::Ror_rm8_CL as usize] = Some(ror_rm8_cl);
    tab[iced_x86::Code::Rcl_rm32_CL as usize] = Some(rcl_rm32_cl);
    tab[iced_x86::Code::Rcl_rm32_imm8 as usize] = Some(rcl_rm32_imm8);
    tab[iced_x86::Code::Rcl_rm8_CL as usize] = Some(rcl_rm8_cl);
    tab[iced_x86::Code::Rcl_rm8_imm8 as usize] = Some(rcl_rm8_imm8);
    tab[iced_x86::Code::Rcl_rm8_1 as usize] = Some(rcl_rm8_1);

    tab[iced_x86::Code::Xor_rm32_r32 as usize] = Some(xor_rm32_rm32);
    tab[iced_x86::Code::Xor_r32_rm32 as usize] = Some(xor_rm32_rm32);
    tab[iced_x86::Code::Xor_rm32_imm32 as usize] = Some(xor_rm32_imm32);
    tab[iced_x86::Code::Xor_EAX_imm32 as usize] = Some(xor_rm32_imm32);
    tab[iced_x86::Code::Xor_rm32_imm8 as usize] = Some(xor_rm32_imm8);
    tab[iced_x86::Code::Xor_r16_rm16 as usize] = Some(xor_rm16_rm16);
    tab[iced_x86::Code::Xor_rm16_r16 as usize] = Some(xor_rm16_rm16);
    tab[iced_x86::Code::Xor_rm16_imm8 as usize] = Some(xor_rm16_imm8);
    tab[iced_x86::Code::Xor_rm8_imm8 as usize] = Some(xor_rm8_imm8);
    tab[iced_x86::Code::Xor_AL_imm8 as usize] = Some(xor_rm8_imm8);
    tab[iced_x86::Code::Xor_r8_rm8 as usize] = Some(xor_r8_rm8);
    tab[iced_x86::Code::Xor_rm8_r8 as usize] = Some(xor_rm8_r8);
    tab[iced_x86::Code::Add_r32_rm32 as usize] = Some(add_r32_rm32);
    tab[iced_x86::Code::Add_rm32_r32 as usize] = Some(add_rm32_r32);
    tab[iced_x86::Code::Add_rm32_imm32 as usize] = Some(add_rm32_imm32);
    tab[iced_x86::Code::Add_EAX_imm32 as usize] = Some(add_rm32_imm32);
    tab[iced_x86::Code::Add_rm32_imm8 as usize] = Some(add_rm32_imm8);
    tab[iced_x86::Code::Add_rm16_imm16 as usize] = Some(add_rm16_imm16);
    tab[iced_x86::Code::Add_AX_imm16 as usize] = Some(add_rm16_imm16);
    tab[iced_x86::Code::Add_rm16_imm8 as usize] = Some(add_rm16_imm8);
    tab[iced_x86::Code::Add_rm16_r16 as usize] = Some(add_rm16_rm16);
    tab[iced_x86::Code::Add_r16_rm16 as usize] = Some(add_rm16_rm16);
    tab[iced_x86::Code::Add_rm8_r8 as usize] = Some(add_rm8_r8);
    tab[iced_x86::Code::Add_rm8_imm8 as usize] = Some(add_rm8_imm8);
    tab[iced_x86::Code::Add_AL_imm8 as usize] = Some(add_rm8_imm8);
    tab[iced_x86::Code::Add_r8_rm8 as usize] = Some(add_r8_rm8);
    tab[iced_x86::Code::Adc_rm32_r32 as usize] = Some(adc_rm32_rm32);
    tab[iced_x86::Code::Adc_r32_rm32 as usize] = Some(adc_rm32_rm32);
    tab[iced_x86::Code::Adc_rm32_imm32 as usize] = Some(adc_rm32_imm32);
    tab[iced_x86::Code::Adc_rm32_imm8 as usize] = Some(adc_rm32_imm8);
    tab[iced_x86::Code::Adc_r16_rm16 as usize] = Some(adc_r16_rm16);
    tab[iced_x86::Code::Adc_rm16_imm8 as usize] = Some(adc_rm16_imm8);
    tab[iced_x86::Code::Adc_rm8_r8 as usize] = Some(adc_rm8_rm8);
    tab[iced_x86::Code::Adc_r8_rm8 as usize] = Some(adc_rm8_rm8);
    tab[iced_x86::Code::Adc_rm8_imm8 as usize] = Some(adc_rm8_imm8);
    tab[iced_x86::Code::Adc_AL_imm8 as usize] = Some(adc_rm8_imm8);
    tab[iced_x86::Code::Sub_rm32_imm8 as usize] = Some(sub_rm32_imm8);
    tab[iced_x86::Code::Sub_EAX_imm32 as usize] = Some(sub_rm32_imm32);
    tab[iced_x86::Code::Sub_rm32_imm32 as usize] = Some(sub_rm32_imm32);
    tab[iced_x86::Code::Sub_rm32_r32 as usize] = Some(sub_rm32_r32);
    tab[iced_x86::Code::Sub_r32_rm32 as usize] = Some(sub_r32_rm32);
    tab[iced_x86::Code::Sub_r16_rm16 as usize] = Some(sub_rm16_rm16);
    tab[iced_x86::Code::Sub_rm16_r16 as usize] = Some(sub_rm16_rm16);
    tab[iced_x86::Code::Sub_rm16_imm16 as usize] = Some(sub_rm16_imm16);
    tab[iced_x86::Code::Sub_AX_imm16 as usize] = Some(sub_rm16_imm16);
    tab[iced_x86::Code::Sub_rm16_imm8 as usize] = Some(sub_rm16_imm8);
    tab[iced_x86::Code::Sub_r8_rm8 as usize] = Some(sub_rm8_rm8);
    tab[iced_x86::Code::Sub_rm8_r8 as usize] = Some(sub_rm8_rm8);
    tab[iced_x86::Code::Sub_rm8_imm8 as usize] = Some(sub_rm8_imm8);
    tab[iced_x86::Code::Sub_AL_imm8 as usize] = Some(sub_rm8_imm8);
    tab[iced_x86::Code::Sbb_r32_rm32 as usize] = Some(sbb_r32_rm32);
    tab[iced_x86::Code::Sbb_rm32_r32 as usize] = Some(sbb_rm32_r32);
    tab[iced_x86::Code::Sbb_rm32_imm8 as usize] = Some(sbb_rm32_imm8);
    tab[iced_x86::Code::Sbb_rm32_imm32 as usize] = Some(sbb_rm32_imm32);
    tab[iced_x86::Code::Sbb_r8_rm8 as usize] = Some(sbb_rm8_rm8);
    tab[iced_x86::Code::Sbb_rm8_r8 as usize] = Some(sbb_rm8_rm8);
    tab[iced_x86::Code::Sbb_rm8_imm8 as usize] = Some(sbb_rm8_imm8);
    tab[iced_x86::Code::Sbb_AL_imm8 as usize] = Some(sbb_rm8_imm8);
    tab[iced_x86::Code::Mul_rm32 as usize] = Some(mul_rm32);
    tab[iced_x86::Code::Mul_rm16 as usize] = Some(mul_rm16);
    tab[iced_x86::Code::Mul_rm8 as usize] = Some(mul_rm8);
    tab[iced_x86::Code::Imul_rm32 as usize] = Some(imul_rm32);
    tab[iced_x86::Code::Imul_rm16 as usize] = Some(imul_rm16);
    tab[iced_x86::Code::Imul_rm8 as usize] = Some(imul_rm8);
    tab[iced_x86::Code::Imul_r32_rm32 as usize] = Some(imul_r32_rm32);
    tab[iced_x86::Code::Imul_r32_rm32_imm32 as usize] = Some(imul_r32_rm32_imm32);
    tab[iced_x86::Code::Imul_r32_rm32_imm8 as usize] = Some(imul_r32_rm32_imm8);
    tab[iced_x86::Code::Imul_r16_rm16 as usize] = Some(imul_r16_rm16);
    tab[iced_x86::Code::Idiv_rm32 as usize] = Some(idiv_rm32);
    tab[iced_x86::Code::Idiv_rm16 as usize] = Some(idiv_rm16);
    tab[iced_x86::Code::Idiv_rm8 as usize] = Some(idiv_rm8);
    tab[iced_x86::Code::Div_rm32 as usize] = Some(div_rm32);
    tab[iced_x86::Code::Div_rm16 as usize] = Some(div_rm16);
    tab[iced_x86::Code::Div_rm8 as usize] = Some(div_rm8);
    tab[iced_x86::Code::Dec_r32 as usize] = Some(dec_rm32);
    tab[iced_x86::Code::Dec_rm32 as usize] = Some(dec_rm32);
    tab[iced_x86::Code::Dec_r16 as usize] = Some(dec_rm16);
    tab[iced_x86::Code::Dec_rm16 as usize] = Some(dec_rm16);
    tab[iced_x86::Code::Dec_rm8 as usize] = Some(dec_rm8);
    tab[iced_x86::Code::Inc_r32 as usize] = Some(inc_rm32);
    tab[iced_x86::Code::Inc_rm32 as usize] = Some(inc_rm32);
    tab[iced_x86::Code::Inc_rm16 as usize] = Some(inc_rm16);
    tab[iced_x86::Code::Inc_r16 as usize] = Some(inc_rm16);
    tab[iced_x86::Code::Inc_rm8 as usize] = Some(inc_rm8);
    tab[iced_x86::Code::Neg_rm32 as usize] = Some(neg_rm32);
    tab[iced_x86::Code::Neg_rm16 as usize] = Some(neg_rm16);
    tab[iced_x86::Code::Neg_rm8 as usize] = Some(neg_rm8);
    tab[iced_x86::Code::Not_rm32 as usize] = Some(not_rm32);
    tab[iced_x86::Code::Not_rm16 as usize] = Some(not_rm16);
    tab[iced_x86::Code::Not_rm8 as usize] = Some(not_rm8);

    tab[iced_x86::Code::Lea_r32_m as usize] = Some(lea_r32_m);

    tab[iced_x86::Code::Cmp_rm32_r32 as usize] = Some(cmp_rm32_r32);
    tab[iced_x86::Code::Cmp_r32_rm32 as usize] = Some(cmp_r32_rm32);
    tab[iced_x86::Code::Cmp_EAX_imm32 as usize] = Some(cmp_rm32_imm32);
    tab[iced_x86::Code::Cmp_rm32_imm32 as usize] = Some(cmp_rm32_imm32);

    tab[iced_x86::Code::Cmp_rm32_imm8 as usize] = Some(cmp_rm32_imm8);
    tab[iced_x86::Code::Cmp_rm16_r16 as usize] = Some(cmp_rm16_rm16);
    tab[iced_x86::Code::Cmp_r16_rm16 as usize] = Some(cmp_rm16_rm16);

    tab[iced_x86::Code::Cmp_rm16_imm16 as usize] = Some(cmp_rm16_imm16);
    tab[iced_x86::Code::Cmp_AX_imm16 as usize] = Some(cmp_rm16_imm16);
    tab[iced_x86::Code::Cmp_rm16_imm8 as usize] = Some(cmp_rm16_imm8);
    tab[iced_x86::Code::Cmp_rm8_imm8 as usize] = Some(cmp_rm8_imm8);
    tab[iced_x86::Code::Cmp_AL_imm8 as usize] = Some(cmp_rm8_imm8);

    tab[iced_x86::Code::Cmp_rm8_r8 as usize] = Some(cmp_rm8_r8);
    tab[iced_x86::Code::Cmp_r8_rm8 as usize] = Some(cmp_r8_rm8);
    tab[iced_x86::Code::Test_rm32_r32 as usize] = Some(test_rm32_r32);
    tab[iced_x86::Code::Test_rm32_imm32 as usize] = Some(test_rm32_imm32);
    tab[iced_x86::Code::Test_EAX_imm32 as usize] = Some(test_rm32_imm32);

    tab[iced_x86::Code::Test_rm16_r16 as usize] = Some(test_rm16_r16);
    tab[iced_x86::Code::Test_rm16_imm16 as usize] = Some(test_rm16_imm16);
    tab[iced_x86::Code::Test_AX_imm16 as usize] = Some(test_rm16_imm16);
    tab[iced_x86::Code::Test_rm8_r8 as usize] = Some(test_rm8_r8);
    tab[iced_x86::Code::Test_rm8_imm8 as usize] = Some(test_rm8_imm8);
    tab[iced_x86::Code::Test_AL_imm8 as usize] = Some(test_rm8_imm8);

    tab[iced_x86::Code::Bt_rm32_r32 as usize] = Some(bt_rm32_r32);
    tab[iced_x86::Code::Bt_rm32_imm8 as usize] = Some(bt_rm32_imm8);
    tab[iced_x86::Code::Btr_rm32_imm8 as usize] = Some(btr_rm32_imm8);
    tab[iced_x86::Code::Bsf_r32_rm32 as usize] = Some(bsf_r32_rm32);
    tab[iced_x86::Code::Bsr_r32_rm32 as usize] = Some(bsr_r32_rm32);

    tab[iced_x86::Code::Seta_rm8 as usize] = Some(seta_rm8);
    tab[iced_x86::Code::Setae_rm8 as usize] = Some(setae_rm8);
    tab[iced_x86::Code::Setb_rm8 as usize] = Some(setb_rm8);
    tab[iced_x86::Code::Setbe_rm8 as usize] = Some(setbe_rm8);
    tab[iced_x86::Code::Sete_rm8 as usize] = Some(sete_rm8);
    tab[iced_x86::Code::Setg_rm8 as usize] = Some(setg_rm8);
    tab[iced_x86::Code::Setl_rm8 as usize] = Some(setl_rm8);
    tab[iced_x86::Code::Setle_rm8 as usize] = Some(setle_rm8);
    tab[iced_x86::Code::Setne_rm8 as usize] = Some(setne_rm8);
    tab[iced_x86::Code::Setge_rm8 as usize] = Some(setge_rm8);
    tab[iced_x86::Code::Sets_rm8 as usize] = Some(sets_rm8);
    tab[iced_x86::Code::Seto_rm8 as usize] = Some(seto_rm8);
    tab[iced_x86::Code::Setno_rm8 as usize] = Some(setno_rm8);
    tab[iced_x86::Code::Setns_rm8 as usize] = Some(setns_rm8);
    tab[iced_x86::Code::Setp_rm8 as usize] = Some(setp_rm8);
    tab[iced_x86::Code::Setnp_rm8 as usize] = Some(setnp_rm8);

    tab[iced_x86::Code::Finit as usize] = Some(finit);
    tab[iced_x86::Code::Fninit as usize] = Some(finit);

    tab[iced_x86::Code::Fld1 as usize] = Some(fld1);
    tab[iced_x86::Code::Fldz as usize] = Some(fldz);
    tab[iced_x86::Code::Fldpi as usize] = Some(fldpi);
    tab[iced_x86::Code::Fldl2e as usize] = Some(fldl2e);
    tab[iced_x86::Code::Fldln2 as usize] = Some(fldln2);

    tab[iced_x86::Code::Fld_sti as usize] = Some(fld_sti);
    tab[iced_x86::Code::Fld_m80fp as usize] = Some(fld_m80fp);
    tab[iced_x86::Code::Fld_m64fp as usize] = Some(fld_m64fp);
    tab[iced_x86::Code::Fld_m32fp as usize] = Some(fld_m32fp);
    tab[iced_x86::Code::Fild_m64int as usize] = Some(fild_m64int);
    tab[iced_x86::Code::Fild_m32int as usize] = Some(fild_m32int);
    tab[iced_x86::Code::Fild_m16int as usize] = Some(fild_m16int);
    tab[iced_x86::Code::Fst_m64fp as usize] = Some(fst_m64fp);
    tab[iced_x86::Code::Fst_m32fp as usize] = Some(fst_m32fp);
    tab[iced_x86::Code::Fstp_m64fp as usize] = Some(fstp_m64fp);
    tab[iced_x86::Code::Fstp_m32fp as usize] = Some(fstp_m32fp);
    tab[iced_x86::Code::Fstp_m80fp as usize] = Some(fstp_m80fp);
    tab[iced_x86::Code::Fstp_sti as usize] = Some(fstp_sti);
    tab[iced_x86::Code::Fistp_m64int as usize] = Some(fistp_m64int);
    tab[iced_x86::Code::Fistp_m32int as usize] = Some(fistp_m32int);
    tab[iced_x86::Code::Fistp_m16int as usize] = Some(fistp_m16int);
    // tab[iced_x86::Code::Fisp_m64int as usize] = Some(fist_m64int);
    tab[iced_x86::Code::Fist_m32int as usize] = Some(fist_m32int);
    // tab[iced_x86::Code::Fist_m16int as usize] = Some(fist_m16int);

    tab[iced_x86::Code::Fchs as usize] = Some(fchs);
    tab[iced_x86::Code::Fabs as usize] = Some(fabs);
    tab[iced_x86::Code::Fcos as usize] = Some(fcos);
    tab[iced_x86::Code::Fsin as usize] = Some(fsin);
    tab[iced_x86::Code::Fsincos as usize] = Some(fsincos);
    tab[iced_x86::Code::Fpatan as usize] = Some(fpatan);
    tab[iced_x86::Code::Fsqrt as usize] = Some(fsqrt);

    tab[iced_x86::Code::Fadd_st0_sti as usize] = Some(fadd_sti_sti);
    tab[iced_x86::Code::Fadd_sti_st0 as usize] = Some(fadd_sti_sti);
    tab[iced_x86::Code::Faddp_sti_st0 as usize] = Some(faddp_sti_sti);
    tab[iced_x86::Code::Fadd_m64fp as usize] = Some(fadd_m64fp);
    tab[iced_x86::Code::Fadd_m32fp as usize] = Some(fadd_m32fp);
    tab[iced_x86::Code::Fiadd_m32int as usize] = Some(fiadd_m32int);
    tab[iced_x86::Code::Fiadd_m16int as usize] = Some(fiadd_m16int);

    tab[iced_x86::Code::Fsub_m64fp as usize] = Some(fsub_m64fp);
    tab[iced_x86::Code::Fsub_m32fp as usize] = Some(fsub_m32fp);
    tab[iced_x86::Code::Fsub_st0_sti as usize] = Some(fsub_sti_sti);
    tab[iced_x86::Code::Fsub_sti_st0 as usize] = Some(fsub_sti_sti);
    tab[iced_x86::Code::Fsubp_sti_st0 as usize] = Some(fsubp_sti_sti);
    tab[iced_x86::Code::Fisub_m32int as usize] = Some(fisub_m32int);

    tab[iced_x86::Code::Fsubr_m64fp as usize] = Some(fsubr_m64fp);
    tab[iced_x86::Code::Fsubr_m32fp as usize] = Some(fsubr_m32fp);
    tab[iced_x86::Code::Fsubr_st0_sti as usize] = Some(fsubr_sti_sti);
    tab[iced_x86::Code::Fsubr_sti_st0 as usize] = Some(fsubr_sti_sti);
    tab[iced_x86::Code::Fsubrp_sti_st0 as usize] = Some(fsubrp_sti_sti);

    tab[iced_x86::Code::Fmul_m64fp as usize] = Some(fmul_m64fp);
    tab[iced_x86::Code::Fmul_m32fp as usize] = Some(fmul_m32fp);
    tab[iced_x86::Code::Fimul_m32int as usize] = Some(fimul_m32int);
    tab[iced_x86::Code::Fimul_m16int as usize] = Some(fimul_m16int);
    tab[iced_x86::Code::Fmul_st0_sti as usize] = Some(fmul_sti_sti);
    tab[iced_x86::Code::Fmul_sti_st0 as usize] = Some(fmul_sti_sti);
    tab[iced_x86::Code::Fmulp_sti_st0 as usize] = Some(fmulp_sti_sti);

    tab[iced_x86::Code::F2xm1 as usize] = Some(f2xm1);
    tab[iced_x86::Code::Fyl2x as usize] = Some(fyl2x);
    tab[iced_x86::Code::Fscale as usize] = Some(fscale);

    tab[iced_x86::Code::Fdiv_m64fp as usize] = Some(fdiv_m64fp);
    tab[iced_x86::Code::Fdiv_m32fp as usize] = Some(fdiv_m32fp);
    tab[iced_x86::Code::Fdiv_sti_st0 as usize] = Some(fdiv_sti_sti);
    tab[iced_x86::Code::Fdiv_st0_sti as usize] = Some(fdiv_sti_sti);
    tab[iced_x86::Code::Fdivp_sti_st0 as usize] = Some(fdivp_sti_sti);
    tab[iced_x86::Code::Fidiv_m32int as usize] = Some(fidiv_m32int);
    tab[iced_x86::Code::Fidiv_m16int as usize] = Some(fidiv_m16int);

    tab[iced_x86::Code::Fdivr_m64fp as usize] = Some(fdivr_m64fp);
    tab[iced_x86::Code::Fdivr_m32fp as usize] = Some(fdivr_m32fp);
    tab[iced_x86::Code::Fdivr_st0_sti as usize] = Some(fdivr_sti_sti);
    tab[iced_x86::Code::Fdivrp_sti_st0 as usize] = Some(fdivrp_sti_sti);
    tab[iced_x86::Code::Fidivr_m32int as usize] = Some(fidivr_m32int);

    tab[iced_x86::Code::Fprem as usize] = Some(fprem);

    tab[iced_x86::Code::Fxch_st0_sti as usize] = Some(fxch_st0_sti);
    tab[iced_x86::Code::Ftst as usize] = Some(ftst);
    tab[iced_x86::Code::Fxam as usize] = Some(fxam);
    tab[iced_x86::Code::Fcom_m64fp as usize] = Some(fcom_m32fp);
    tab[iced_x86::Code::Fcom_m32fp as usize] = Some(fcom_m32fp);
    tab[iced_x86::Code::Fcom_st0_sti as usize] = Some(fcom_st0_sti);
    tab[iced_x86::Code::Fcomp_m32fp as usize] = Some(fcomp_m32fp);
    tab[iced_x86::Code::Fcomp_m64fp as usize] = Some(fcomp_m64fp);
    tab[iced_x86::Code::Fcomp_st0_sti as usize] = Some(fcomp_st0_sti);
    tab[iced_x86::Code::Fcompp as usize] = Some(fcompp);
    tab[iced_x86::Code::Fucom_st0_sti as usize] = Some(fucom_st0_sti);
    tab[iced_x86::Code::Fucomp_st0_sti as usize] = Some(fucomp_st0_sti);
    tab[iced_x86::Code::Fcomi_st0_sti as usize] = Some(fcomi_st0_sti);
    tab[iced_x86::Code::Fucomi_st0_sti as usize] = Some(fucomi_st0_sti);
    tab[iced_x86::Code::Fucomip_st0_sti as usize] = Some(fucomip_st0_sti);

    tab[iced_x86::Code::Frndint as usize] = Some(frndint);
    tab[iced_x86::Code::Fnstsw_AX as usize] = Some(fnstsw_ax);
    tab[iced_x86::Code::Fnstsw_m2byte as usize] = Some(fnstsw_m2byte);
    tab[iced_x86::Code::Fnstcw_m2byte as usize] = Some(fnstcw_m2byte);
    tab[iced_x86::Code::Fldcw_m2byte as usize] = Some(fldcw_m2byte);
    tab[iced_x86::Code::Fclex as usize] = Some(nop);
    tab[iced_x86::Code::Fnclex as usize] = Some(nop);
    tab[iced_x86::Code::Fnsave_m108byte as usize] = Some(nop);
    tab[iced_x86::Code::Frstor_m108byte as usize] = Some(nop);

    tab[iced_x86::Code::Fcmovnbe_st0_sti as usize] = Some(fcmovnbe_st0_sti);

    tab[iced_x86::Code::Wait as usize] = Some(nop);

    tab[iced_x86::Code::Pushad as usize] = Some(pushad);
    tab[iced_x86::Code::Popad as usize] = Some(popad);
    tab[iced_x86::Code::Pushfd as usize] = Some(pushfd);
    tab[iced_x86::Code::Pushfw as usize] = Some(pushfw);
    tab[iced_x86::Code::Popfd as usize] = Some(popfd);
    tab[iced_x86::Code::Popfw as usize] = Some(popfw);
    tab[iced_x86::Code::Sahf as usize] = Some(sahf);
    tab[iced_x86::Code::Lahf as usize] = Some(lahf);

    tab[iced_x86::Code::Salc as usize] = Some(salc);
    tab[iced_x86::Code::Std as usize] = Some(std);
    tab[iced_x86::Code::Cld as usize] = Some(cld);
    tab[iced_x86::Code::Stc as usize] = Some(stc);
    tab[iced_x86::Code::Clc as usize] = Some(clc);
    tab[iced_x86::Code::Cmc as usize] = Some(cmc);
    tab[iced_x86::Code::Cwde as usize] = Some(cwde);
    tab[iced_x86::Code::Cdq as usize] = Some(cdq);

    tab[iced_x86::Code::Por_mm_mmm64 as usize] = Some(por_mm_mmm64);
    tab[iced_x86::Code::Pxor_mm_mmm64 as usize] = Some(pxor_mm_mmm64);
    tab[iced_x86::Code::Xorps_xmm_xmmm128 as usize] = Some(xorps_xmm_xmmm128);
    tab[iced_x86::Code::Andps_xmm_xmmm128 as usize] = Some(andps_xmm_xmmm128);
    tab[iced_x86::Code::Pxor_xmm_xmmm128 as usize] = Some(pxor_xmm_xmmm128);
    tab[iced_x86::Code::Pcmpeqb_xmm_xmmm128 as usize] = Some(pcmpeqb_xmm_xmmm128);
    tab[iced_x86::Code::Pand_xmm_xmmm128 as usize] = Some(pand_xmm_xmmm128);
    tab[iced_x86::Code::Pandn_xmm_xmmm128 as usize] = Some(pandn_xmm_xmmm128);
    tab[iced_x86::Code::Por_xmm_xmmm128 as usize] = Some(por_xmm_xmmm128);
    tab[iced_x86::Code::Shufps_xmm_xmmm128_imm8 as usize] = Some(shufps_xmm_xmmm128_imm8);
    tab[iced_x86::Code::Movaps_xmm_xmmm128 as usize] = Some(movaps_xmm_xmmm128);
    tab[iced_x86::Code::Movaps_xmmm128_xmm as usize] = Some(movaps_xmmm128_xmm);
    tab[iced_x86::Code::Movups_xmm_xmmm128 as usize] = Some(movups_xmm_xmmm128);
    tab[iced_x86::Code::Movups_xmmm128_xmm as usize] = Some(movups_xmmm128_xmm);
    tab[iced_x86::Code::Movdqa_xmm_xmmm128 as usize] = Some(movdqa_xmm_xmmm128);
    tab[iced_x86::Code::Movdqa_xmmm128_xmm as usize] = Some(movdqa_xmmm128_xmm);
    tab[iced_x86::Code::Movdqu_xmm_xmmm128 as usize] = Some(movdqu_xmm_xmmm128);
    tab[iced_x86::Code::Movdqu_xmmm128_xmm as usize] = Some(movdqu_xmmm128_xmm);
    tab[iced_x86::Code::Movd_xmm_rm32 as usize] = Some(movd_xmm_rm32);
    tab[iced_x86::Code::Movd_rm32_xmm as usize] = Some(movd_rm32_xmm);
    tab[iced_x86::Code::Pinsrw_xmm_r32m16_imm8 as usize] = Some(pinsrw_xmm_r32m16_imm8);
    tab[iced_x86::Code::Movlpd_xmm_m64 as usize] = Some(movlpd_xmm_m64);
    tab[iced_x86::Code::Movlpd_m64_xmm as usize] = Some(movlpd_m64_xmm);
    tab[iced_x86::Code::Movlhps_xmm_xmm as usize] = Some(movlhps_xmm_xmm);
    tab[iced_x86::Code::Movsd_xmm_xmmm64 as usize] = Some(movsd_xmm_xmmm64);
    tab[iced_x86::Code::Movsd_xmmm64_xmm as usize] = Some(movsd_xmmm64_xmm);
    tab[iced_x86::Code::Movss_xmm_xmmm32 as usize] = Some(movss_xmm_xmmm32);
    tab[iced_x86::Code::Movss_xmmm32_xmm as usize] = Some(movss_xmmm32_xmm);
    tab[iced_x86::Code::Movq_xmm_xmmm64 as usize] = Some(movq_xmm_xmmm64);
    tab[iced_x86::Code::Movq_xmmm64_xmm as usize] = Some(movq_xmmm64_xmm);
    tab[iced_x86::Code::Cvtdq2pd_xmm_xmmm64 as usize] = Some(cvtdq2pd_xmm_xmmm64);
    tab[iced_x86::Code::Cvtsi2sd_xmm_rm32 as usize] = Some(cvtsi2sd_xmm_rm32);
    tab[iced_x86::Code::Cvttsd2si_r32_xmmm64 as usize] = Some(cvttsd2si_r32_xmmm64);
    tab[iced_x86::Code::Ucomisd_xmm_xmmm64 as usize] = Some(ucomisd_xmm_xmmm64);
    tab[iced_x86::Code::Comisd_xmm_xmmm64 as usize] = Some(comisd_xmm_xmmm64);
    tab[iced_x86::Code::Addsd_xmm_xmmm64 as usize] = Some(addsd_xmm_xmmm64);
    tab[iced_x86::Code::Subsd_xmm_xmmm64 as usize] = Some(subsd_xmm_xmmm64);
    tab[iced_x86::Code::Mulsd_xmm_xmmm64 as usize] = Some(mulsd_xmm_xmmm64);
    tab[iced_x86::Code::Divsd_xmm_xmmm64 as usize] = Some(divsd_xmm_xmmm64);
    tab[iced_x86::Code::Minsd_xmm_xmmm64 as usize] = Some(minsd_xmm_xmmm64);
    tab[iced_x86::Code::Maxsd_xmm_xmmm64 as usize] = Some(maxsd_xmm_xmmm64);
    tab[iced_x86::Code::Movq_mm_mmm64 as usize] = Some(movq_mmm64_mmm64);
    tab[iced_x86::Code::Movq_mmm64_mm as usize] = Some(movq_mmm64_mmm64);
    tab[iced_x86::Code::Movd_mm_rm32 as usize] = Some(movd_mm_rm32);
    tab[iced_x86::Code::Movd_rm32_mm as usize] = Some(movd_rm32_mm);
    tab[iced_x86::Code::Punpcklwd_mm_mmm32 as usize] = Some(punpcklwd_mm_mmm32);
    tab[iced_x86::Code::Punpcklbw_mm_mmm32 as usize] = Some(punpcklbw_mm_mmm32);
    tab[iced_x86::Code::Pmullw_mm_mmm64 as usize] = Some(pmullw_mm_mmm64);
    tab[iced_x86::Code::Pmulhw_mm_mmm64 as usize] = Some(pmulhw_mm_mmm64);
    tab[iced_x86::Code::Psraw_mm_imm8 as usize] = Some(psraw_mm_imm8);
    tab[iced_x86::Code::Psrad_mm_imm8 as usize] = Some(psrad_mm_imm8);
    tab[iced_x86::Code::Psrlw_mm_imm8 as usize] = Some(psrlw_mm_imm8);
    tab[iced_x86::Code::Psrlq_mm_imm8 as usize] = Some(psrlq_mm_imm8);
    tab[iced_x86::Code::Packuswb_mm_mmm64 as usize] = Some(packuswb_mm_mmm64);
    tab[iced_x86::Code::Emms as usize] = Some(emms);
    tab[iced_x86::Code::Psubusb_mm_mmm64 as usize] = Some(psubusb_mm_mmm64);
    tab[iced_x86::Code::Paddusb_mm_mmm64 as usize] = Some(paddusb_mm_mmm64);
    tab[iced_x86::Code::Psllw_mm_imm8 as usize] = Some(psllw_mm_imm8);
    tab[iced_x86::Code::Psllq_mm_imm8 as usize] = Some(psllq_mm_imm8);
    tab[iced_x86::Code::Paddsb_mm_mmm64 as usize] = Some(paddsb_mm_mmm64);
    tab[iced_x86::Code::Paddw_mm_mmm64 as usize] = Some(paddw_mm_mmm64);
    tab[iced_x86::Code::Paddd_mm_mmm64 as usize] = Some(paddd_mm_mmm64);
    tab[iced_x86::Code::Paddsw_mm_mmm64 as usize] = Some(paddsw_mm_mmm64);
    tab[iced_x86::Code::Pmaddwd_mm_mmm64 as usize] = Some(pmaddwd_mm_mmm64);
    tab[iced_x86::Code::Psubw_mm_mmm64 as usize] = Some(psubw_mm_mmm64);
    tab[iced_x86::Code::Pcmpeqb_mm_mmm64 as usize] = Some(pcmpeqb_mm_mmm64);
    tab[iced_x86::Code::Pcmpeqw_mm_mmm64 as usize] = Some(pcmpeqw_mm_mmm64);

    tab[iced_x86::Code::Nopd as usize] = Some(nop);
    tab[iced_x86::Code::Nopw as usize] = Some(nop);
    tab[iced_x86::Code::Nop_rm16 as usize] = Some(nop);
    tab[iced_x86::Code::Nop_rm32 as usize] = Some(nop);
    // Guest execution is single-threaded and memory accesses are already
    // serialized by the interpreter, so an x86 load fence has no additional
    // observable effect here.
    tab[iced_x86::Code::Lfence as usize] = Some(nop);

    tab[iced_x86::Code::Int3 as usize] = Some(int3);
    tab[iced_x86::Code::Ud2 as usize] = Some(ud2);
    tab[iced_x86::Code::Sysenter as usize] = Some(sysenter);

    tab[iced_x86::Code::Bswap_r32 as usize] = Some(bswap_r32);
    tab[iced_x86::Code::Xlat_m8 as usize] = Some(xlat_m8);
    tab[iced_x86::Code::Bts_rm32_r32 as usize] = Some(bts_rm32_r32);
    tab[iced_x86::Code::Bts_rm16_imm8 as usize] = Some(bts_rm16_imm8);
    tab[iced_x86::Code::Tzcnt_r32_rm32 as usize] = Some(tzcnt_r32_rm32);

    tab[iced_x86::Code::Cpuid as usize] = Some(cpuid);
    tab[iced_x86::Code::Rdtsc as usize] = Some(rdtsc);

    // Code to print the necessary size of the table:
    // let last = OP_TAB.iter().rposition(|op| op.is_some());
    // log::info!("highest op at {}", last.unwrap());

    tab
};

pub struct Op {
    imp: OpImp,
    instr: iced_x86::Instruction,
}

impl Op {
    pub fn execute(&self, cpu: &mut CPU, mem: Mem) {
        (self.imp)(cpu, mem, &self.instr);
    }

    pub fn next_ip(&self) -> u32 {
        self.instr.next_ip() as u32
    }
}

/// Decode a single instruction, returning the function that implements it.
pub fn decode(instr: &Instruction) -> Option<Op> {
    Some(Op {
        imp: OP_TAB[instr.code() as usize]?,
        instr: instr.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registers::Flags;
    use iced_x86::{Decoder, DecoderOptions, Register};

    #[test]
    fn sar_rm8_imm8_decodes_and_preserves_the_sign() {
        let bytes = [0xC0, 0xF8, 0x04]; // sar al,4
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let operation = decode(&instruction).expect("sar al,4 must be implemented");
        let mut cpu = CPU::default();
        cpu.regs.set8(Register::AL, 0x80);

        operation.execute(&mut cpu, Mem::from_slice(&bytes));

        assert_eq!(cpu.regs.get8(Register::AL), 0xF8);
        assert!(cpu.flags.contains(Flags::SF));
        assert!(!cpu.flags.intersects(Flags::CF | Flags::ZF | Flags::OF));
    }

    #[test]
    fn adc_r16_rm16_reads_a_word_and_preserves_the_upper_register() {
        // adc ax,[ebx + esi*2 + 4]
        let bytes = [0x66, 0x13, 0x44, 0x73, 0x04];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let operation = decode(&decoder.decode()).expect("adc r16,r/m16");
        let mut cpu = CPU::default();
        cpu.regs.set32(Register::EBX, 2);
        cpu.regs.set32(Register::ESI, 1);
        let memory = [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 7, 9];
        cpu.regs.set32(Register::EAX, 0xabcd_fffe);
        cpu.flags.insert(Flags::CF);
        operation.execute(&mut cpu, Mem::from_slice(&memory));
        assert_eq!(cpu.regs.get32(Register::EAX), 0xabcd_0000);
        assert!(cpu.flags.contains(Flags::CF | Flags::ZF | Flags::PF));
        assert!(!cpu.flags.intersects(Flags::SF | Flags::OF));

        // adc ax,cx without an incoming carry
        let mut decoder = Decoder::with_ip(32, &[0x66, 0x13, 0xc1], 0, DecoderOptions::NONE);
        let operation = decode(&decoder.decode()).unwrap();
        cpu.regs.set32(Register::EAX, 0xabcd_7fff);
        cpu.regs.set32(Register::ECX, 1);
        cpu.flags.remove(Flags::CF);
        operation.execute(&mut cpu, Mem::from_slice(&memory));
        assert_eq!(cpu.regs.get32(Register::EAX), 0xabcd_8000);
        assert!(cpu.flags.contains(Flags::OF | Flags::SF));
        assert!(!cpu.flags.intersects(Flags::CF | Flags::ZF));
    }

    #[test]
    fn lfence_decodes_and_preserves_cpu_state() {
        let bytes = [0x0F, 0xAE, 0xE8];
        let mut decoder = Decoder::with_ip(32, &bytes, 0, DecoderOptions::NONE);
        let instruction = decoder.decode();
        let operation = decode(&instruction).expect("lfence must be implemented");
        let mut cpu = CPU::default();
        cpu.regs.set32(Register::EAX, 0x1234_5678);
        cpu.flags.insert(Flags::CF | Flags::ZF);

        operation.execute(&mut cpu, Mem::from_slice(&bytes));

        assert_eq!(cpu.regs.get32(Register::EAX), 0x1234_5678);
        assert!(cpu.flags.contains(Flags::CF | Flags::ZF));
    }
}
