use super::*;

const FORMAT: u32 = 0x2_1000;
const DEST: u32 = 0x2_2000;
const STR: u32 = 0x2_3000;

fn write(machine: &mut Machine, dest: u32, format: u32, args: &[u32]) -> u32 {
    let shim = user32::DLL
        .shims
        .iter()
        .find(|s| s.name == "wsprintfA")
        .unwrap();
    let mut stack = vec![dest, format];
    stack.extend_from_slice(args);
    call_shim(machine, shim, &stack)
}

fn machine() -> Machine {
    let mut m =
        Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
    m.prepare_process("probe.exe".into()).unwrap();
    m
}

#[test]
fn wsprintf_a_preserves_bytes_and_formats_integer_fields() {
    let mut m = machine();
    let fmt = b"%s \x82 %lu %.8lX %04x %d %#x %-4.2s%c%%\0";
    m.mem()
        .sub32_mut(FORMAT, fmt.len() as u32)
        .copy_from_slice(fmt);
    m.mem().sub32_mut(STR, 4).copy_from_slice(b"ab\x81\0");
    m.mem().sub32_mut(DEST, 1024).fill(0xcc);
    let len = write(
        &mut m,
        DEST,
        FORMAT,
        &[STR, u32::MAX, 0x4ab, 10, 0x80000000, 25, STR, 33],
    );
    let expected = b"ab\x81 \x82 4294967295 000004AB 000a -2147483648 0x19 ab  !%\0\xcc";
    assert_eq!(len as usize, expected.len() - 2);
    assert_eq!(m.mem().sub32(DEST, len + 2), expected);
}

#[test]
fn wsprintf_a_bounds_the_result_and_rejects_bad_formats_atomically() {
    let mut m = machine();
    let end = m.mem().len();
    m.mem().sub32_mut(FORMAT, 1024).fill(b'x');
    m.mem().sub32_mut(DEST, 1025).fill(0xcc);
    assert_eq!(write(&mut m, DEST, FORMAT, &[]), 0);
    for fmt in [
        b"abc %".as_slice(),
        b"x%n",
        b"%1024x",
        b"%9999999999999d",
        b"%.999999s",
        b"%s",
    ] {
        m.mem()
            .sub32_mut(FORMAT, fmt.len() as u32)
            .copy_from_slice(fmt);
        m.mem().put_pod::<u8>(FORMAT + fmt.len() as u32, 0);
        assert_eq!(write(&mut m, DEST, FORMAT, &[u32::MAX]), 0);
    }
    assert_eq!(write(&mut m, DEST, 0, &[]), 0);
    assert_eq!(write(&mut m, DEST, end, &[]), 0);
    assert!(m.mem().sub32(DEST, 1025).iter().all(|&b| b == 0xcc));
    m.mem().sub32_mut(FORMAT, 1023).fill(b'y');
    m.mem().put_pod::<u8>(FORMAT + 1023, 0);
    assert_eq!(write(&mut m, end - 1023, FORMAT, &[]), 0);
    assert_eq!(write(&mut m, end - 1024, FORMAT, &[]), 1023);
    assert_eq!(m.mem().sub32(end - 2, 2), b"y\0");
}

#[test]
fn variadic_read_checks_the_entire_stack_slot() {
    use win32_winapi::calling_convention::{FromStack, VarArgs};
    let bytes = [0, 1, 2, 3, 4];
    let mem = Mem::from_slice(&bytes);
    let mut args = VarArgs::from_stack(mem, 1);
    assert_eq!(args.try_pop_u32(mem), Some(0x04030201));
    assert_eq!(args.try_pop_u32(mem), None);
    assert_eq!(VarArgs::from_stack(mem, 2).try_pop_u32(mem), None);
    assert_eq!(VarArgs::from_stack(mem, u32::MAX).try_pop_u32(mem), None);
}
