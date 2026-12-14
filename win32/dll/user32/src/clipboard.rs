use std::collections::BTreeMap;

use win32_system::System;
use win32_winapi::HWND;

use crate::get_state;

/// Process-local clipboard state.
///
/// retrowin32 does not expose a host clipboard. Keeping transferred handles in
/// guest state lets legacy applications use the Win32 ownership protocol
/// without leaking data out of the emulator sandbox.
#[derive(Default)]
pub struct Clipboard {
    open: bool,
    data: BTreeMap<u32, u32>,
}

impl Clipboard {
    /// Guest-owned handles currently published by the process.
    ///
    /// Embedders may copy the bounded guest allocations after a call returns.
    /// The handles themselves must not escape the emulator process.
    pub fn handles(&self) -> Vec<(u32, u32)> {
        self.data
            .iter()
            .map(|(&format, &handle)| (format, handle))
            .collect()
    }

    fn open(&mut self) -> bool {
        if self.open {
            return false;
        }
        self.open = true;
        true
    }

    fn close(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        true
    }

    fn empty(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.data.clear();
        true
    }

    fn set(&mut self, format: u32, handle: u32) -> u32 {
        if !self.open || handle == 0 {
            return 0;
        }
        self.data.insert(format, handle);
        handle
    }
}

#[win32_derive::dllexport]
pub fn OpenClipboard(sys: &dyn System, _owner: HWND) -> bool {
    get_state(sys).clipboard.open()
}

#[win32_derive::dllexport]
pub fn CloseClipboard(sys: &dyn System) -> bool {
    get_state(sys).clipboard.close()
}

#[win32_derive::dllexport]
pub fn EmptyClipboard(sys: &dyn System) -> bool {
    get_state(sys).clipboard.empty()
}

#[win32_derive::dllexport]
pub fn SetClipboardData(sys: &dyn System, format: u32, handle: u32) -> u32 {
    get_state(sys).clipboard.set(format, handle)
}

#[cfg(test)]
mod tests {
    use super::Clipboard;

    #[test]
    fn clipboard_requires_an_open_owner_and_keeps_guest_handles() {
        let mut clipboard = Clipboard::default();

        assert_eq!(clipboard.set(1, 0x1234), 0);
        assert!(!clipboard.empty());
        assert!(clipboard.open());
        assert!(!clipboard.open());
        assert!(clipboard.empty());
        assert_eq!(clipboard.set(1, 0x1234), 0x1234);
        assert_eq!(clipboard.handles(), vec![(1, 0x1234)]);
        assert!(clipboard.close());
        assert!(!clipboard.close());
        assert_eq!(clipboard.set(1, 0x5678), 0);
    }
}
