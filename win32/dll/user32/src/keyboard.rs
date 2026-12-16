use memory::ExtensionsMut;
use win32_system::System;

#[path = "keyboard_layout_en_us.rs"]
mod en_us;

pub type HKL = u32;

#[win32_derive::dllexport]
pub fn GetKeyState(sys: &dyn System, nVirtKey: u32) -> u32 {
    0
}

#[win32_derive::dllexport]
pub fn GetKeyboardState(sys: &dyn System, lpKeyState: Option<&mut u8>) -> bool {
    todo!()
}

#[win32_derive::dllexport]
pub fn keybd_event(
    sys: &dyn System,
    bVk: u8,
    bScan: u8,
    dwFlags: u32, /* KEYBD_EVENT_FLAGS */
    dwExtraInfo: u32,
) {
    todo!()
}

#[win32_derive::dllexport]
pub fn GetKeyboardType(sys: &dyn System, nTypeFlag: i32) -> i32 {
    0 // fail
}

#[win32_derive::dllexport]
pub fn GetKeyboardLayout(sys: &dyn System, idThread: u32) -> u32 {
    log::warn!("GetKeyboardLayout: stub");
    0 // garbage value, unclear if callers care
}

#[win32_derive::dllexport]
pub fn GetKeyboardLayoutList(sys: &dyn System, nBuff: i32, lpList: Option<&mut HKL>) -> i32 {
    log::warn!("GetKeyboardLayoutList: stub");
    0 // no layouts
}

#[win32_derive::dllexport]
pub fn MapVirtualKeyA(
    _sys: &dyn System,
    uCode: u32,
    uMapType: u32, /* MAP_VIRTUAL_KEY_TYPE */
) -> u32 {
    map_virtual_key(uCode, uMapType)
}

fn map_virtual_key(uCode: u32, uMapType: u32) -> u32 {
    match uMapType {
        0 => en_us::VK_TO_SCAN
            .get(uCode as usize)
            .copied()
            .unwrap_or(0)
            .into(),
        2 => en_us::VK_TO_CHAR
            .get(uCode as usize)
            .copied()
            .unwrap_or(0)
            .into(),
        4 => en_us::VK_TO_SCAN_EX
            .get(uCode as usize)
            .copied()
            .unwrap_or(0)
            .into(),
        1 | 3 => {
            let (scan, regular) = match uCode {
                0..=0x7f => (uCode as usize, 0),
                0xe000..=0xe07f => ((uCode & 0x7f) as usize, 1),
                0xe100..=0xe17f => ((uCode & 0x7f) as usize, 2),
                _ => return 0,
            };
            let values = match (regular, uMapType) {
                (0, 1) => &en_us::SCAN_TO_VK,
                (0, 3) => &en_us::SCAN_TO_VK_EX,
                (1, 1) => &en_us::E0_SCAN_TO_VK,
                (1, 3) => &en_us::E0_SCAN_TO_VK_EX,
                (2, 1) => &en_us::E1_SCAN_TO_VK,
                (2, 3) => &en_us::E1_SCAN_TO_VK_EX,
                _ => unreachable!(),
            };
            values[scan].into()
        }
        _ => 0,
    }
}

#[win32_derive::dllexport]
pub fn GetKeyNameTextA(sys: &dyn System, lParam: i32, lpString: u32, cchSize: i32) -> i32 {
    if lpString == 0 || cchSize <= 0 {
        return 0;
    }
    let capacity = cchSize as u32;
    let mem = sys.mem();
    if lpString
        .checked_add(capacity)
        .is_none_or(|end| end > mem.len())
    {
        return 0;
    }
    let name = key_name(lParam);
    if name.is_empty() {
        return 0;
    }
    let bytes = name.as_bytes();
    let count = bytes.len().min(capacity.saturating_sub(1) as usize);
    let dst = mem.sub32_mut(lpString, capacity);
    dst[..count].copy_from_slice(&bytes[..count]);
    dst[count] = 0;
    count as i32
}

fn key_name(lParam: i32) -> &'static str {
    let scan = (lParam as u32 >> 16) & 0xff;
    let Some(&(regular, extended)) = en_us::SCAN_NAMES.get(scan as usize) else {
        return "";
    };
    if (lParam as u32 & 0x0100_0000) != 0 && (lParam as u32 & 0x0200_0000) == 0 {
        extended
    } else {
        regular
    }
}

#[cfg(test)]
mod tests {
    use super::{key_name, map_virtual_key};

    #[test]
    fn us_keyboard_names_distinguish_regular_and_extended_keys() {
        assert_eq!(key_name(0x000e_0000), "Backspace");
        assert_eq!(key_name(0x001d_0000), "Ctrl");
        assert_eq!(key_name(0x011d_0000), "Right Ctrl");
        assert_eq!(key_name(0x0335_0000), "/");
        assert_eq!(key_name(0x0153_0000), "Delete");
    }

    #[test]
    fn us_keyboard_maps_scan_virtual_and_character_codes() {
        assert_eq!(map_virtual_key(0x0e, 1), 0x08);
        assert_eq!(map_virtual_key(0x1d, 1), 0x11);
        assert_eq!(map_virtual_key(0xe01d, 3), 0xa3);
        assert_eq!(map_virtual_key(0x08, 0), 0x0e);
        assert_eq!(map_virtual_key(0x08, 2), 0x08);
        assert_eq!(map_virtual_key(0x00, 9), 0);
    }
}
