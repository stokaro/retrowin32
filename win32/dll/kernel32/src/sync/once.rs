use memory::{Extensions, ExtensionsMut, Pod};
use std::collections::HashMap;
use win32_system::{ArcEvent, Event, System, Wait, generic_get_state};
use win32_winapi::ERROR;

#[derive(Default)]
struct OnceState {
    entries: HashMap<u32, OnceEntry>,
}

enum OnceEntry {
    Running(ArcEvent),
}

#[repr(C)]
#[derive(Debug)]
pub struct INIT_ONCE {
    ptr: u32,
}
unsafe impl Pod for INIT_ONCE {}

/// Execute a synchronous initialization callback at most once per INIT_ONCE.
/// A failed callback leaves the block available for another caller to retry.
#[win32_derive::dllexport]
pub async fn InitOnceExecuteOnce(
    sys: &mut dyn System,
    lpInitOnce: u32,
    InitFn: u32,
    Parameter: u32,
    Context: u32,
) -> bool {
    if lpInitOnce == 0
        || sys.mem().is_oob::<INIT_ONCE>(lpInitOnce)
        || InitFn == 0
        || sys.mem().is_oob::<u8>(InitFn)
        || (Context != 0 && sys.mem().is_oob::<u32>(Context))
    {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    }

    loop {
        let raw = sys.mem().get_pod::<u32>(lpInitOnce);
        if raw & 3 == 2 {
            if Context != 0 {
                sys.mem().put_pod::<u32>(Context, raw & !3);
            }
            return true;
        }
        if raw != 0 {
            sys.set_last_error(ERROR::INVALID_PARAMETER);
            return false;
        }
        let current = {
            let mut state = generic_get_state::<OnceState>(sys);
            match state.entries.get(&lpInitOnce) {
                Some(OnceEntry::Running(event)) => Some(event.clone()),
                None => {
                    state.entries.insert(
                        lpInitOnce,
                        OnceEntry::Running(Event::new(None, true, false)),
                    );
                    None
                }
            }
        };
        match current {
            Some(event) => {
                sys.wait_for_events(&[event], false, Wait::Forever).await;
            }
            None => break,
        }
    }

    let succeeded = sys
        .call_x86(InitFn, vec![lpInitOnce, Parameter, Context])
        .await
        != 0;
    let context_value = if Context == 0 {
        0
    } else {
        sys.mem().get_pod::<u32>(Context)
    };
    let valid_context = context_value & 3 == 0;
    let event = {
        let mut state = generic_get_state::<OnceState>(sys);
        let event = match state.entries.remove(&lpInitOnce) {
            Some(OnceEntry::Running(event)) => event,
            None => {
                sys.set_last_error(ERROR::INVALID_PARAMETER);
                return false;
            }
        };
        if succeeded && valid_context {
            sys.mem().put_pod::<u32>(lpInitOnce, context_value | 2);
        }
        event
    };
    event.signal();
    sys.unblock();
    if succeeded && !valid_context {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
    }
    succeeded && valid_context
}

#[win32_derive::dllexport]
pub fn InitOnceBeginInitialize(
    sys: &dyn System,
    lpInitOnce: Option<&mut INIT_ONCE>,
    dwFlags: u32,
    fPending: Option<&mut u32>,
    lpContext: u32,
) -> bool {
    if dwFlags != 0 {
        todo!();
    }
    *fPending.unwrap() = 1;
    true
}

#[win32_derive::dllexport]
pub fn InitOnceComplete(
    sys: &dyn System,
    lpInitOnce: Option<&mut INIT_ONCE>,
    dwFlags: u32,
    lpContext: u32,
) -> bool {
    if dwFlags != 0 {
        todo!();
    }
    lpInitOnce.unwrap().ptr = lpContext;
    true
}
