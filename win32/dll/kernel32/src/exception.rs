//! Structured exception dispatch for 32-bit x86 guests.
//!
//! `RaiseException` walks the handler chain at `fs:[0]` as Windows does and
//! calls each handler with an `EXCEPTION_RECORD` and a `CONTEXT` built on the
//! guest stack. A handler may return a disposition or leave the dispatch
//! without returning, as the MSVC C++ runtime does when it transfers control to
//! a catch block. `RtlUnwind` calls the handlers of the frames it removes.
//!
//! Unsupported cases stop the guest with a message: nested exceptions raised
//! by Windows itself, collided unwinds and continuing with a changed context.

use crate::thread::BASE_FRAME_HANDLER;
use memory::{Extensions, ExtensionsMut, Mem};
use win32_system::{System, X86Registers, memory::LOWEST_ADDRESS};

const EXCEPTION_NONCONTINUABLE: u32 = 0x1;
const EXCEPTION_UNWINDING: u32 = 0x2;
const EXCEPTION_EXIT_UNWIND: u32 = 0x4;
const EXCEPTION_MAXIMUM_PARAMETERS: u32 = 15;
const STATUS_UNWIND: u32 = 0xC000_0027;

const EXCEPTION_CONTINUE_EXECUTION: u32 = 0;
const EXCEPTION_CONTINUE_SEARCH: u32 = 1;

/// Marks the end of the registration chain.
const END_OF_CHAIN: u32 = 0xFFFF_FFFF;

/// `EXCEPTION_RECORD` with its 15 parameters.
const RECORD_SIZE: u32 = 80;
/// `CONTEXT` for i386, including the extended register area.
const CONTEXT_SIZE: u32 = 0x2CC;
/// The dispatcher context that handlers receive; this dispatcher keeps none.
const DISPATCHER_SIZE: u32 = 4;
/// `CONTEXT_i386 | CONTEXT_CONTROL | CONTEXT_INTEGER | CONTEXT_SEGMENTS`.
const CONTEXT_FULL: u32 = 0x0001_0007;

/// Bounds the handlers called by one dispatch or unwind, so a cyclic or
/// corrupt chain cannot keep the host busy.
const MAX_HANDLERS: usize = 4096;

/// Offsets of the `CONTEXT` fields this dispatcher fills.
mod context {
    pub const FLAGS: u32 = 0x00;
    pub const SEG_GS: u32 = 0x8C;
    pub const SEG_FS: u32 = 0x90;
    pub const SEG_ES: u32 = 0x94;
    pub const SEG_DS: u32 = 0x98;
    pub const EDI: u32 = 0x9C;
    pub const ESI: u32 = 0xA0;
    pub const EBX: u32 = 0xA4;
    pub const EDX: u32 = 0xA8;
    pub const ECX: u32 = 0xAC;
    pub const EAX: u32 = 0xB0;
    pub const EBP: u32 = 0xB4;
    pub const EIP: u32 = 0xB8;
    pub const SEG_CS: u32 = 0xBC;
    pub const EFLAGS: u32 = 0xC0;
    pub const ESP: u32 = 0xC4;
    pub const SEG_SS: u32 = 0xC8;
}

/// The stack of a builtin service when it runs: the return address into the
/// service's stub, the caller's return address, then the arguments.
struct ServiceFrame {
    registers: X86Registers,
    stub_return: u32,
    caller_return: u32,
    /// The caller's stack pointer after the stdcall service returns.
    caller_esp: u32,
}

impl ServiceFrame {
    fn capture(sys: &dyn System, argument_bytes: u32) -> Result<Self, String> {
        let registers = sys
            .x86_registers()
            .ok_or("the CPU backend does not expose guest registers")?;
        let mem = sys.mem();
        let esp = registers.esp;
        let stub_return = read_u32(mem, esp).ok_or("invalid service stack")?;
        let caller_return = esp
            .checked_add(4)
            .and_then(|address| read_u32(mem, address))
            .ok_or("invalid service stack")?;
        let caller_esp = esp
            .checked_add(8 + argument_bytes)
            .ok_or("invalid service stack")?;
        Ok(Self {
            registers,
            stub_return,
            caller_return,
            caller_esp,
        })
    }

    /// The caller's registers as Windows records them in the `CONTEXT`.
    fn caller_context(&self, eax: u32) -> X86Registers {
        X86Registers {
            eax,
            eip: self.caller_return,
            esp: self.caller_esp,
            ..self.registers
        }
    }
}

/// Guest stack space for the records that handlers receive. It lies below
/// the service frame, so the handlers' own frames are below it.
struct Scratch {
    record: u32,
    context: u32,
    dispatcher: u32,
}

impl Scratch {
    fn reserve(sys: &mut dyn System, frame: &ServiceFrame) -> Result<Self, String> {
        let size = RECORD_SIZE + CONTEXT_SIZE + DISPATCHER_SIZE;
        let base = frame
            .registers
            .esp
            .checked_sub(size)
            .map(|address| address & !0xF)
            .filter(|&address| address >= LOWEST_ADDRESS)
            .ok_or("the guest stack has no room for exception records")?;
        let stack = sys
            .memory()
            .mappings
            .vec()
            .iter()
            .find(|mapping| {
                mapping.addr < frame.registers.esp
                    && frame.registers.esp - mapping.addr <= mapping.size
            })
            .map(|mapping| mapping.addr)
            .ok_or("the guest stack pointer is outside guest memory")?;
        if base < stack {
            return Err("the guest stack has no room for exception records".into());
        }
        let mem = sys.mem();
        if mem.is_oob::<u8>(base + size - 1) {
            return Err("the guest stack pointer is outside guest memory".into());
        }
        mem.sub32_mut(base, size).fill(0);
        let registers = X86Registers {
            esp: base,
            ..frame.registers
        };
        if !sys.set_x86_registers(&registers) {
            return Err("the CPU backend cannot move the guest stack pointer".into());
        }
        Ok(Self {
            record: base,
            context: base + RECORD_SIZE,
            dispatcher: base + RECORD_SIZE + CONTEXT_SIZE,
        })
    }
}

fn read_u32(mem: Mem, address: u32) -> Option<u32> {
    (address >= LOWEST_ADDRESS && !mem.is_oob::<u32>(address)).then(|| mem.get_pod::<u32>(address))
}

fn write_context(mem: Mem, address: u32, registers: &X86Registers) {
    for (offset, value) in [
        (context::FLAGS, CONTEXT_FULL),
        (context::SEG_GS, registers.gs.into()),
        (context::SEG_FS, registers.fs.into()),
        (context::SEG_ES, registers.es.into()),
        (context::SEG_DS, registers.ds.into()),
        (context::EDI, registers.edi),
        (context::ESI, registers.esi),
        (context::EBX, registers.ebx),
        (context::EDX, registers.edx),
        (context::ECX, registers.ecx),
        (context::EAX, registers.eax),
        (context::EBP, registers.ebp),
        (context::EIP, registers.eip),
        (context::SEG_CS, registers.cs.into()),
        (context::EFLAGS, registers.eflags),
        (context::ESP, registers.esp),
        (context::SEG_SS, registers.ss.into()),
    ] {
        mem.put_pod::<u32>(address + offset, value);
    }
}

/// One registration record of the handler chain.
struct Registration {
    next: u32,
    handler: u32,
}

fn registration(mem: Mem, frame: u32) -> Result<Registration, String> {
    if frame % 4 != 0 {
        return Err(format!("misaligned exception registration at {frame:#x}"));
    }
    let next = read_u32(mem, frame);
    let handler = frame
        .checked_add(4)
        .and_then(|address| read_u32(mem, address));
    match (next, handler) {
        (Some(next), Some(handler)) => Ok(Registration { next, handler }),
        _ => Err(format!("unreadable exception registration at {frame:#x}")),
    }
}

/// Call one handler as `handler(record, frame, context, dispatcher)`.
async fn call_handler(
    sys: &mut dyn System,
    handler: u32,
    frame: u32,
    scratch: &Scratch,
    record: u32,
) -> Result<u32, String> {
    let call = sys
        .call_x86_cdecl(
            handler,
            vec![record, frame, scratch.context, scratch.dispatcher],
        )
        .ok_or("the CPU backend cannot call an exception handler")?;
    Ok(call.await)
}

enum Dispatch {
    /// A handler asked to continue at the point of the exception.
    Continue,
    /// No handler handled the exception.
    Unhandled,
}

async fn dispatch(sys: &mut dyn System, scratch: &Scratch) -> Result<Dispatch, String> {
    let mut frame = read_u32(sys.mem(), sys.teb_addr()).ok_or("unreadable thread block")?;
    for _ in 0..MAX_HANDLERS {
        if frame == END_OF_CHAIN {
            return Ok(Dispatch::Unhandled);
        }
        let Registration { handler, .. } = registration(sys.mem(), frame)?;
        if handler == BASE_FRAME_HANDLER {
            return Ok(Dispatch::Unhandled);
        }
        let disposition = call_handler(sys, handler, frame, scratch, scratch.record).await?;
        match disposition {
            EXCEPTION_CONTINUE_EXECUTION => {
                let flags = sys.mem().get_pod::<u32>(scratch.record + 4);
                if flags & EXCEPTION_NONCONTINUABLE != 0 {
                    return Err(format!(
                        "exception handler {handler:#x} continued a noncontinuable exception"
                    ));
                }
                return Ok(Dispatch::Continue);
            }
            EXCEPTION_CONTINUE_SEARCH => {
                // A handler may change the chain, so follow the record as it is now.
                frame = registration(sys.mem(), frame)?.next;
            }
            other => {
                return Err(format!(
                    "exception handler {handler:#x} returned unsupported disposition {other}"
                ));
            }
        }
    }
    Err(format!("more than {MAX_HANDLERS} exception handlers"))
}

/// What the stopped guest reports for an operation that cannot proceed.
fn stop(sys: &mut dyn System, service: &str, message: String) {
    sys.stop_unsupported(format!("{service}: {message}"));
}

pub async fn raise_exception(
    sys: &mut dyn System,
    code: u32,
    flags: u32,
    argument_count: u32,
    arguments: u32,
) {
    if let Err(message) = try_raise_exception(sys, code, flags, argument_count, arguments).await {
        stop(sys, "RaiseException", message);
    }
}

async fn try_raise_exception(
    sys: &mut dyn System,
    code: u32,
    flags: u32,
    argument_count: u32,
    arguments: u32,
) -> Result<(), String> {
    let frame = ServiceFrame::capture(sys, 16)?;
    let count = argument_count.min(EXCEPTION_MAXIMUM_PARAMETERS);
    let mut parameters = Vec::with_capacity(count as usize);
    for index in 0..count {
        let value = arguments
            .checked_add(index * 4)
            .and_then(|address| read_u32(sys.mem(), address))
            .ok_or_else(|| format!("unreadable exception arguments at {arguments:#x}"))?;
        parameters.push(value);
    }

    let scratch = Scratch::reserve(sys, &frame)?;
    let mem = sys.mem();
    let record = scratch.record;
    mem.put_pod::<u32>(record, code);
    mem.put_pod::<u32>(record + 4, flags & EXCEPTION_NONCONTINUABLE);
    // Windows reports an address inside RaiseException itself.
    mem.put_pod::<u32>(record + 12, frame.stub_return);
    mem.put_pod::<u32>(record + 16, count);
    for (index, value) in parameters.into_iter().enumerate() {
        mem.put_pod::<u32>(record + 20 + index as u32 * 4, value);
    }
    let caller = frame.caller_context(frame.registers.eax);
    write_context(mem, scratch.context, &caller);
    let before = mem.sub32(scratch.context, CONTEXT_SIZE).to_vec();

    match dispatch(sys, &scratch).await? {
        Dispatch::Continue => {
            if sys.mem().sub32(scratch.context, CONTEXT_SIZE) != before {
                return Err("continuing with a changed CONTEXT is not supported".into());
            }
            sys.set_x86_registers(&frame.registers);
        }
        Dispatch::Unhandled => {
            // Without a debugger Windows ends the process with the exception code.
            log::warn!("unhandled guest exception {code:#010x}");
            sys.set_x86_registers(&frame.registers);
            sys.exit(code);
        }
    }
    Ok(())
}

pub async fn rtl_unwind(
    sys: &mut dyn System,
    target_frame: u32,
    exception_record: u32,
    return_value: u32,
) -> u32 {
    match try_rtl_unwind(sys, target_frame, exception_record, return_value).await {
        Ok(()) => return_value,
        Err(message) => {
            stop(sys, "RtlUnwind", message);
            0
        }
    }
}

async fn try_rtl_unwind(
    sys: &mut dyn System,
    target_frame: u32,
    exception_record: u32,
    return_value: u32,
) -> Result<(), String> {
    let frame = ServiceFrame::capture(sys, 16)?;
    let scratch = Scratch::reserve(sys, &frame)?;
    let mem = sys.mem();
    let record = if exception_record == 0 {
        mem.put_pod::<u32>(scratch.record, STATUS_UNWIND);
        mem.put_pod::<u32>(scratch.record + 12, frame.caller_return);
        scratch.record
    } else {
        exception_record
    };
    let flags_address = record.checked_add(4).unwrap_or(0);
    let flags = read_u32(mem, flags_address)
        .ok_or_else(|| format!("unreadable exception record at {record:#x}"))?;
    let mut unwinding = flags | EXCEPTION_UNWINDING;
    if target_frame == 0 {
        unwinding |= EXCEPTION_EXIT_UNWIND;
    }
    mem.put_pod::<u32>(flags_address, unwinding);
    write_context(mem, scratch.context, &frame.caller_context(return_value));

    let teb = sys.teb_addr();
    for _ in 0..MAX_HANDLERS {
        let current = read_u32(sys.mem(), teb).ok_or("unreadable thread block")?;
        if current == target_frame {
            sys.set_x86_registers(&frame.registers);
            return Ok(());
        }
        let end = current == END_OF_CHAIN
            || registration(sys.mem(), current)?.handler == BASE_FRAME_HANDLER;
        if end {
            if target_frame == 0 {
                sys.set_x86_registers(&frame.registers);
                return Ok(());
            }
            return Err(format!(
                "target frame {target_frame:#x} is not on the exception chain"
            ));
        }
        if target_frame != 0 && target_frame < current {
            return Err(format!(
                "target frame {target_frame:#x} is below the chain at {current:#x}"
            ));
        }
        let handler = registration(sys.mem(), current)?.handler;
        let disposition = call_handler(sys, handler, current, &scratch, record).await?;
        if disposition != EXCEPTION_CONTINUE_SEARCH {
            return Err(format!(
                "unwind handler {handler:#x} returned unsupported disposition {disposition}"
            ));
        }
        let next = registration(sys.mem(), current)?.next;
        sys.mem().put_pod::<u32>(teb, next);
    }
    Err(format!("more than {MAX_HANDLERS} exception handlers"))
}
