//! Structured exception dispatch through guest handler chains.
//!
//! The guest code below was assembled with `llvm-mc -triple=i386-pc-win32`
//! from the listed source. It is position independent: functions receive the
//! service stubs, handlers and a data block as stdcall arguments, and handlers
//! find the data block in an extra word of their registration record.

use super::*;

// # func(raise_stub, unused, outer_handler, inner_handler, data), stdcall
// func:
//   push ebp
//   mov ebp, esp
//   push ebx
//   mov ebx, 0x11223344
//   push dword ptr [ebp+24]
//   push dword ptr [ebp+16]
//   push dword ptr fs:[0]
//   mov dword ptr fs:[0], esp
//   push dword ptr [ebp+24]
//   push dword ptr [ebp+20]
//   push dword ptr fs:[0]
//   mov dword ptr fs:[0], esp
//   mov eax, dword ptr [ebp+24]
//   add eax, 64
//   push eax
//   push 20
//   push 0
//   push 0xE0001234
//   call dword ptr [ebp+8]
// after_raise:
//   mov ecx, dword ptr [ebp+24]
//   mov dword ptr [ecx+28], ebx
//   mov eax, dword ptr [esp+12]
//   mov dword ptr fs:[0], eax
//   add esp, 24
//   mov eax, 77
//   pop ebx
//   pop ebp
//   ret 20
// # inner(record, frame, context, dispatcher): counts and searches on, popping its own arguments
// inner:
//   mov eax, dword ptr [esp+8]
//   mov ecx, dword ptr [eax+8]
//   inc dword ptr [ecx]
//   mov eax, dword ptr [esp+4]
//   mov eax, dword ptr [eax]
//   mov dword ptr [ecx+4], eax
//   mov eax, 1
//   ret 16
// # outer(record, frame, context, dispatcher): records and continues
// outer:
//   mov eax, dword ptr [esp+8]
//   mov ecx, dword ptr [eax+8]
//   mov eax, dword ptr [esp+4]
//   mov edx, dword ptr [eax+16]
//   mov dword ptr [ecx+8], edx
//   mov edx, dword ptr [eax+20]
//   mov dword ptr [ecx+12], edx
//   mov edx, dword ptr [esp+8]
//   mov dword ptr [ecx+16], edx
//   mov edx, dword ptr [esp+12]
//   mov edx, dword ptr [edx+0xB8]
//   mov dword ptr [ecx+20], edx
//   mov edx, dword ptr [esp+12]
//   mov edx, dword ptr [edx+0xA4]
//   mov dword ptr [ecx+24], edx
//   mov ebx, 0x55555555
//   xor eax, eax
//   ret
const SEARCH: &[u8] = &[
    0x55, 0x89, 0xE5, 0x53, 0xBB, 0x44, 0x33, 0x22, 0x11, 0xFF, 0x75, 0x18, 0xFF, 0x75, 0x10, 0x64,
    0xFF, 0x35, 0x00, 0x00, 0x00, 0x00, 0x64, 0x89, 0x25, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x75, 0x18,
    0xFF, 0x75, 0x14, 0x64, 0xFF, 0x35, 0x00, 0x00, 0x00, 0x00, 0x64, 0x89, 0x25, 0x00, 0x00, 0x00,
    0x00, 0x8B, 0x45, 0x18, 0x83, 0xC0, 0x40, 0x50, 0x6A, 0x14, 0x6A, 0x00, 0x68, 0x34, 0x12, 0x00,
    0xE0, 0xFF, 0x55, 0x08, 0x8B, 0x4D, 0x18, 0x89, 0x59, 0x1C, 0x8B, 0x44, 0x24, 0x0C, 0x64, 0xA3,
    0x00, 0x00, 0x00, 0x00, 0x83, 0xC4, 0x18, 0xB8, 0x4D, 0x00, 0x00, 0x00, 0x5B, 0x5D, 0xC2, 0x14,
    0x00, 0x8B, 0x44, 0x24, 0x08, 0x8B, 0x48, 0x08, 0xFF, 0x01, 0x8B, 0x44, 0x24, 0x04, 0x8B, 0x00,
    0x89, 0x41, 0x04, 0xB8, 0x01, 0x00, 0x00, 0x00, 0xC2, 0x10, 0x00, 0x8B, 0x44, 0x24, 0x08, 0x8B,
    0x48, 0x08, 0x8B, 0x44, 0x24, 0x04, 0x8B, 0x50, 0x10, 0x89, 0x51, 0x08, 0x8B, 0x50, 0x14, 0x89,
    0x51, 0x0C, 0x8B, 0x54, 0x24, 0x08, 0x89, 0x51, 0x10, 0x8B, 0x54, 0x24, 0x0C, 0x8B, 0x92, 0xB8,
    0x00, 0x00, 0x00, 0x89, 0x51, 0x14, 0x8B, 0x54, 0x24, 0x0C, 0x8B, 0x92, 0xA4, 0x00, 0x00, 0x00,
    0x89, 0x51, 0x18, 0xBB, 0x55, 0x55, 0x55, 0x55, 0x31, 0xC0, 0xC3,
];
const SEARCH_AFTER_RAISE: u32 = 0x44;
const SEARCH_INNER: u32 = 0x61;
const SEARCH_OUTER: u32 = 0x7B;

// # func(raise_stub, unwind_stub, catch_handler, inner_handler, data), stdcall
// func:
//   push ebp
//   mov ebp, esp
//   push ebx
//   push esi
//   push edi
//   call here
// here:
//   pop eax
//   add eax, offset CAUGHT_DELTA
//   push eax
//   push 0
//   push ebp
//   push dword ptr [ebp+12]
//   push dword ptr [ebp+24]
//   push dword ptr [ebp+16]
//   push dword ptr fs:[0]
//   mov dword ptr fs:[0], esp
//   mov dword ptr [esp+20], esp
//   mov esi, esp
//   mov eax, dword ptr [ebp+24]
//   mov dword ptr [eax+36], esi
//   push dword ptr [ebp+24]
//   push dword ptr [ebp+20]
//   push dword ptr fs:[0]
//   mov dword ptr fs:[0], esp
//   push 0
//   push 0
//   push 0
//   push 0xE06D7363
//   call dword ptr [ebp+8]
//   mov eax, 0xBAD
//   jmp done
// caught:
//   mov eax, dword ptr fs:[0]
//   mov ecx, dword ptr [ebp+24]
//   mov dword ptr [ecx+32], eax
//   mov eax, 77
// done:
//   lea esp, [ebp-12]
//   pop edi
//   pop esi
//   pop ebx
//   pop ebp
//   ret 20
// # catch(record, frame, context, dispatcher): unwinds to its frame and resumes in func
// catch:
//   push ebp
//   mov ebp, esp
//   mov eax, dword ptr [ebp+8]
//   test dword ptr [eax+4], 6
//   jnz search
//   mov edx, dword ptr [ebp+12]
//   push 99
//   push eax
//   push 0
//   push edx
//   call dword ptr [edx+12]
//   mov edx, dword ptr [ebp+12]
//   mov ecx, dword ptr [edx+8]
//   mov dword ptr [ecx+40], eax
//   mov eax, dword ptr fs:[0]
//   mov dword ptr [ecx+24], eax
//   mov eax, dword ptr [edx]
//   mov dword ptr fs:[0], eax
//   mov ebp, dword ptr [edx+16]
//   mov esp, dword ptr [edx+20]
//   jmp dword ptr [edx+24]
// search:
//   mov eax, 1
//   pop ebp
//   ret
// # inner(record, frame, context, dispatcher): records unwinding calls
// inner:
//   mov eax, dword ptr [esp+4]
//   mov eax, dword ptr [eax+4]
//   test eax, 2
//   jz inner_search
//   mov ecx, dword ptr [esp+8]
//   mov ecx, dword ptr [ecx+8]
//   mov dword ptr [ecx+28], eax
//   inc dword ptr [ecx+44]
// inner_search:
//   mov eax, 1
//   ret
const UNWIND: &[u8] = &[
    0x55, 0x89, 0xE5, 0x53, 0x56, 0x57, 0xE8, 0x00, 0x00, 0x00, 0x00, 0x58, 0x83, 0xC0, 0x54, 0x50,
    0x6A, 0x00, 0x55, 0xFF, 0x75, 0x0C, 0xFF, 0x75, 0x18, 0xFF, 0x75, 0x10, 0x64, 0xFF, 0x35, 0x00,
    0x00, 0x00, 0x00, 0x64, 0x89, 0x25, 0x00, 0x00, 0x00, 0x00, 0x89, 0x64, 0x24, 0x14, 0x89, 0xE6,
    0x8B, 0x45, 0x18, 0x89, 0x70, 0x24, 0xFF, 0x75, 0x18, 0xFF, 0x75, 0x14, 0x64, 0xFF, 0x35, 0x00,
    0x00, 0x00, 0x00, 0x64, 0x89, 0x25, 0x00, 0x00, 0x00, 0x00, 0x6A, 0x00, 0x6A, 0x00, 0x6A, 0x00,
    0x68, 0x63, 0x73, 0x6D, 0xE0, 0xFF, 0x55, 0x08, 0xB8, 0xAD, 0x0B, 0x00, 0x00, 0xEB, 0x11, 0x64,
    0xA1, 0x00, 0x00, 0x00, 0x00, 0x8B, 0x4D, 0x18, 0x89, 0x41, 0x20, 0xB8, 0x4D, 0x00, 0x00, 0x00,
    0x8D, 0x65, 0xF4, 0x5F, 0x5E, 0x5B, 0x5D, 0xC2, 0x14, 0x00, 0x55, 0x89, 0xE5, 0x8B, 0x45, 0x08,
    0xF7, 0x40, 0x04, 0x06, 0x00, 0x00, 0x00, 0x75, 0x2F, 0x8B, 0x55, 0x0C, 0x6A, 0x63, 0x50, 0x6A,
    0x00, 0x52, 0xFF, 0x52, 0x0C, 0x8B, 0x55, 0x0C, 0x8B, 0x4A, 0x08, 0x89, 0x41, 0x28, 0x64, 0xA1,
    0x00, 0x00, 0x00, 0x00, 0x89, 0x41, 0x18, 0x8B, 0x02, 0x64, 0xA3, 0x00, 0x00, 0x00, 0x00, 0x8B,
    0x6A, 0x10, 0x8B, 0x62, 0x14, 0xFF, 0x62, 0x18, 0xB8, 0x01, 0x00, 0x00, 0x00, 0x5D, 0xC3, 0x8B,
    0x44, 0x24, 0x04, 0x8B, 0x40, 0x04, 0xA9, 0x02, 0x00, 0x00, 0x00, 0x74, 0x0D, 0x8B, 0x4C, 0x24,
    0x08, 0x8B, 0x49, 0x08, 0x89, 0x41, 0x1C, 0xFF, 0x41, 0x2C, 0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3,
];
const UNWIND_CATCH: u32 = 0x7A;
const UNWIND_INNER: u32 = 0xBF;

// # raise_only(raise_stub, flags, handler, unused, unused): one frame whose handler continues
// raise_only:
//   push ebp
//   mov ebp, esp
//   mov eax, dword ptr [ebp+16]
//   test eax, eax
//   jz no_frame
//   push 0
//   push eax
//   push dword ptr fs:[0]
//   mov dword ptr fs:[0], esp
// no_frame:
//   push 0
//   push 0
//   push dword ptr [ebp+12]
//   push 0xE0000001
//   call dword ptr [ebp+8]
//   mov eax, 0xBAD
//   mov esp, ebp
//   pop ebp
//   ret 20
// continue_handler:
//   xor eax, eax
//   ret
const RAISE_ONLY: &[u8] = &[
    0x55, 0x89, 0xE5, 0x8B, 0x45, 0x10, 0x85, 0xC0, 0x74, 0x11, 0x6A, 0x00, 0x50, 0x64, 0xFF, 0x35,
    0x00, 0x00, 0x00, 0x00, 0x64, 0x89, 0x25, 0x00, 0x00, 0x00, 0x00, 0x6A, 0x00, 0x6A, 0x00, 0xFF,
    0x75, 0x0C, 0x68, 0x01, 0x00, 0x00, 0xE0, 0xFF, 0x55, 0x08, 0xB8, 0xAD, 0x0B, 0x00, 0x00, 0x89,
    0xEC, 0x5D, 0xC2, 0x14, 0x00, 0x31, 0xC0, 0xC3,
];
const RAISE_ONLY_CONTINUE: u32 = 0x35;

const EXCEPTION_NONCONTINUABLE: u32 = 1;
const EXCEPTION_UNWINDING: u32 = 2;

struct Guest {
    machine: Machine,
    raise: u32,
    unwind: u32,
    data: u32,
    initial_esp: u32,
}

impl Guest {
    fn new() -> Self {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                instructions: Some(10_000),
                ..Default::default()
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let raise = service_stub(&mut machine, "RaiseException");
        let unwind = service_stub(&mut machine, "RtlUnwind");
        let data = machine.allocate_guest_bytes(&[0; 128]).unwrap();
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);
        let initial_esp = machine.emu.x86.cpu().regs.get32(Register::ESP);
        Self {
            machine,
            raise,
            unwind,
            data,
            initial_esp,
        }
    }

    fn code(&self, bytes: &[u8]) -> u32 {
        self.machine.allocate_guest_bytes(bytes).unwrap()
    }

    fn run(&mut self, function: u32, arguments: Vec<u32>) {
        self.machine
            .start_guest_stdcall(function, arguments)
            .unwrap();
        run_bounded(&mut self.machine);
    }

    fn data(&self, offset: u32) -> u32 {
        self.machine.mem().get_pod::<u32>(self.data + offset)
    }

    fn chain_head(&self) -> u32 {
        let teb = self.machine.emu.x86.cpu().regs.fs_addr;
        self.machine.mem().get_pod::<u32>(teb)
    }
}

/// A builtin service stub as the DLL generator emits it:
/// `call [__imp__retrowin32_syscall]; ret 16`.
fn service_stub(machine: &mut Machine, name: &str) -> u32 {
    let shim = builtin_kernel32::DLL
        .shims
        .iter()
        .find(|shim| shim.name == name)
        .unwrap();
    let syscall = machine.allocate_guest_bytes(&[0x0F, 0x34, 0xC3]).unwrap();
    let import = machine
        .allocate_guest_bytes(&syscall.to_le_bytes())
        .unwrap();
    let mut stub = vec![0xFF, 0x15];
    stub.extend_from_slice(&import.to_le_bytes());
    stub.extend_from_slice(&[0xC2, 0x10, 0x00]);
    let address = machine.allocate_guest_bytes(&stub).unwrap();
    machine.emu.shims.register(address, Ok(shim));
    address
}

#[test]
fn raise_exception_searches_handlers_and_continues_after_the_call() {
    let mut guest = Guest::new();
    let function = guest.code(SEARCH);
    let head = guest.chain_head();
    for index in 0..16u32 {
        guest
            .machine
            .mem()
            .put_pod::<u32>(guest.data + 64 + index * 4, 100 + index);
    }

    guest.run(
        function,
        vec![
            guest.raise,
            0,
            function + SEARCH_OUTER,
            function + SEARCH_INNER,
            guest.data,
        ],
    );

    assert_eq!(guest.machine.take_task_result().unwrap().unwrap(), 77);
    // The inner handler ran once, saw the code and removed its own arguments.
    assert_eq!(guest.data(0), 1);
    assert_eq!(guest.data(4), 0xE000_1234);
    // At most 15 parameters reach the record.
    assert_eq!(guest.data(8), 15);
    assert_eq!(guest.data(12), 100);
    // The outer handler received its own registration and the caller's context.
    assert_ne!(guest.data(16), 0);
    assert_eq!(guest.data(20), function + SEARCH_AFTER_RAISE);
    assert_eq!(guest.data(24), 0x1122_3344);
    // Continuing restores the registers the handler changed.
    assert_eq!(guest.data(28), 0x1122_3344);
    assert_eq!(guest.chain_head(), head);
    assert_eq!(
        guest.machine.emu.x86.cpu().regs.get32(Register::ESP),
        guest.initial_esp
    );
}

#[test]
fn a_handler_can_unwind_inner_frames_and_resume_in_an_outer_frame() {
    let mut guest = Guest::new();
    let function = guest.code(UNWIND);
    let head = guest.chain_head();

    guest.run(
        function,
        vec![
            guest.raise,
            guest.unwind,
            function + UNWIND_CATCH,
            function + UNWIND_INNER,
            guest.data,
        ],
    );

    // The guest returned from its outer frame; the abandoned dispatch did
    // not keep the host call that started it from finishing.
    assert_eq!(guest.machine.take_task_result().unwrap().unwrap(), 77);
    // RtlUnwind called the inner handler once with the unwinding flag,
    // stopped at the target frame and returned its value.
    assert_eq!(guest.data(44), 1);
    assert_ne!(guest.data(28) & EXCEPTION_UNWINDING, 0);
    assert_eq!(guest.data(24), guest.data(36));
    assert_eq!(guest.data(40), 99);
    assert_eq!(guest.data(32), head);
    assert_eq!(guest.chain_head(), head);
    assert_eq!(
        guest.machine.emu.x86.cpu().regs.get32(Register::ESP),
        guest.initial_esp
    );
}

#[test]
fn an_unhandled_exception_ends_the_process_with_its_code() {
    let mut guest = Guest::new();
    let function = guest.code(RAISE_ONLY);

    guest.run(function, vec![guest.raise, 0, 0, 0, 0]);

    assert!(matches!(
        guest.machine.emu.status,
        Status::Exit(0xE000_0001)
    ));
}

#[test]
fn continuing_a_noncontinuable_exception_stops_the_guest() {
    let mut guest = Guest::new();
    let function = guest.code(RAISE_ONLY);

    guest.run(
        function,
        vec![
            guest.raise,
            EXCEPTION_NONCONTINUABLE,
            function + RAISE_ONLY_CONTINUE,
            0,
            0,
        ],
    );

    let Status::Error { message } = &guest.machine.emu.status else {
        panic!("unexpected status {:?}", guest.machine.emu.status);
    };
    assert!(message.starts_with("RaiseException: "), "{message}");
    assert!(message.contains("noncontinuable"), "{message}");
}
