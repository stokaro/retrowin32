//! WaitFor* functions that can block on various types of kernel objects.

use crate::{KernelObject, get_state};
use memory::Extensions;
use win32_system::{ArcEvent, System, Wait, WaitResult};
use win32_winapi::{ERROR, HANDLE};

const WAIT_FAILED: u32 = u32::MAX;
const MAXIMUM_WAIT_OBJECTS: u32 = 64;

impl KernelObject {
    pub fn get_event(&self) -> &ArcEvent {
        match self {
            KernelObject::Event(event) => event,
            KernelObject::Thread(thread) => &thread.terminated,
        }
    }
}

/// The primitive beneath WaitForMultipleObjects etc.
pub async fn wait_for_events(
    sys: &mut dyn System,
    events: Box<[ArcEvent]>,
    wait_all: bool,
    wait: Wait,
) -> WaitResult {
    loop {
        if let Some(index) = ready_event(&events, wait_all) {
            return WaitResult::Object(index);
        }

        let until = match wait {
            Wait::None => return WaitResult::Timeout,
            Wait::Millis(until) => {
                if sys.host().ticks() >= until {
                    return WaitResult::Timeout;
                }
                Some(until)
            }
            Wait::Forever => None,
        };

        // log::info!(
        //     "{:?}: waiting for {:?}",
        //     crate::winapi::kernel32::current_thread(sys),
        //     handles
        // );

        sys.block(until).await;
    }
}

fn ready_event(events: &[ArcEvent], wait_all: bool) -> Option<u32> {
    if wait_all {
        // Hold every lock until all objects are signaled, then consume any
        // auto-reset events together. A partial wait must not consume one.
        let mut states = events
            .iter()
            .map(|event| event.signaled.lock().unwrap())
            .collect::<Vec<_>>();
        if states.iter().any(|signaled| !**signaled) {
            return None;
        }
        for (event, signaled) in events.iter().zip(states.iter_mut()) {
            if !event.manual_reset {
                **signaled = false;
            }
        }
        return Some(0);
    }

    for (index, event) in events.iter().enumerate() {
        let mut signaled = event.signaled.lock().unwrap();
        if *signaled {
            if !event.manual_reset {
                // TODO: this should wake up exactly one waiting thread
                *signaled = false;
            }
            return Some(index as u32);
        }
    }
    None
}

#[win32_derive::dllexport]
pub async fn WaitForSingleObject(
    sys: &mut dyn System,
    handle: HANDLE<()>,
    dwMilliseconds: u32,
) -> u32 {
    let event = {
        let state = get_state(sys);
        state
            .objects
            .get(handle)
            .map(KernelObject::get_event)
            .cloned()
    };
    let Some(event) = event else {
        sys.set_last_error(ERROR::INVALID_HANDLE);
        return WAIT_FAILED;
    };
    let wait = Wait::from_millis(sys.host(), dwMilliseconds);
    wait_for_events(sys, [event].into(), false, wait)
        .await
        .to_code()
}

#[win32_derive::dllexport]
pub async fn WaitForMultipleObjects(
    sys: &mut dyn System,
    nCount: u32,
    lpHandles: u32,
    bWaitAll: bool,
    dwMilliseconds: u32,
) -> u32 /* WAIT_EVENT */ {
    if nCount == 0 || nCount > MAXIMUM_WAIT_OBJECTS {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return WAIT_FAILED;
    }
    let Some(length) = nCount.checked_mul(std::mem::size_of::<HANDLE<()>>() as u32) else {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return WAIT_FAILED;
    };
    if lpHandles
        .checked_add(length)
        .is_none_or(|end| end > sys.mem().len())
    {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return WAIT_FAILED;
    }
    let handles = sys
        .mem()
        .iter_pod::<HANDLE<()>>(lpHandles, nCount)
        .collect::<Vec<_>>();
    if handles
        .iter()
        .enumerate()
        .any(|(index, handle)| handles[..index].iter().any(|previous| previous == handle))
    {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return WAIT_FAILED;
    }
    let events = {
        let state = get_state(sys);
        handles
            .into_iter()
            .map(|handle| {
                state
                    .objects
                    .get(handle)
                    .map(KernelObject::get_event)
                    .cloned()
            })
            .collect::<Option<Vec<_>>>()
    };
    let Some(events) = events else {
        sys.set_last_error(ERROR::INVALID_HANDLE);
        return WAIT_FAILED;
    };
    let wait = Wait::from_millis(sys.host(), dwMilliseconds);
    wait_for_events(sys, events.into(), bWaitAll, wait)
        .await
        .to_code()
}

#[cfg(test)]
mod tests {
    use super::*;
    use win32_system::Event;

    #[test]
    fn wait_all_consumes_auto_reset_only_after_every_event_is_signaled() {
        let first = Event::new(None, false, true);
        let second = Event::new(None, false, false);
        let events = [first.clone(), second.clone()];

        assert_eq!(ready_event(&events, true), None);
        assert!(*first.signaled.lock().unwrap());
        second.signal();
        assert_eq!(ready_event(&events, true), Some(0));
        assert!(!*first.signaled.lock().unwrap());
        assert!(!*second.signaled.lock().unwrap());
    }

    #[test]
    fn wait_any_returns_first_signaled_index_and_thread_signal_persists() {
        let first = Event::new(None, true, false);
        let thread = Event::new(None, true, true);
        let events = [first, thread.clone()];

        assert_eq!(ready_event(&events, false), Some(1));
        assert_eq!(ready_event(&events, false), Some(1));
        assert!(*thread.signaled.lock().unwrap());
    }
}
