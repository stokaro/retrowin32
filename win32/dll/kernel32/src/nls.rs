//! "National Language Support", e.g. code page conversions.

use bitflags::bitflags;
use memory::{Extensions, ExtensionsMut};
use win32_system::System;
use win32_winapi::{Str16, calling_convention::ArrayOut};

/// Code pages
#[derive(Debug, win32_derive::TryFromEnum)]
pub enum CP {
    /// The system default Windows ANSI code page.
    ACP = 0,
    OEMCP = 1,
    WINDOWS_1252 = 1252,
    UTF8 = 65001,
}

#[win32_derive::dllexport]
pub fn GetACP(sys: &dyn System) -> u32 {
    1252 // windows-1252
}

#[win32_derive::dllexport]
pub fn GetOEMCP(sys: &dyn System) -> u32 {
    // The portable host currently exposes one deterministic single-byte code
    // page for both ANSI and OEM conversions.
    CP::WINDOWS_1252 as u32
}

#[win32_derive::dllexport]
pub fn GetConsoleOutputCP(sys: &dyn System) -> u32 {
    CP::ACP as u32
}

#[win32_derive::dllexport]
pub fn IsValidCodePage(sys: &dyn System, CodePage: u32) -> bool {
    CodePage == 1252
}

#[win32_derive::dllexport]
pub fn GetCPInfo(sys: &dyn System, _CodePage: u32, _lpCPInfo: u32) -> u32 {
    0 // fail
}

bitflags! {
    #[derive(Debug, win32_derive::TryFromBitflags)]
    pub struct MB: u32 {
        const PRECOMPOSED = 0x00000001;
        const COMPOSITE = 0x00000002;
        const USEGLYPHCHARS = 0x00000004;
        const ERR_INVALID_CHARS = 0x00000008;
    }
}

#[win32_derive::dllexport]
pub fn MultiByteToWideChar(
    sys: &dyn System,
    CodePage: Result<CP, u32>,
    dwFlags: Result<MB, u32>,
    lpMultiByteStr: u32,
    cbMultiByte: i32,
    mut lpWideCharStr: Option<ArrayOut<u16>>,
) -> u32 {
    let Ok(code_page) = CodePage else {
        return 0;
    };
    let Ok(flags) = dwFlags else {
        return 0;
    };

    let src_addr = lpMultiByteStr;
    let src_len = match cbMultiByte {
        0 => return 0,                                     // TODO: invalid param
        -1 => sys.mem().slicez(src_addr).len() as u32 + 1, // include nul
        len => len as u32,
    };

    let dst = &mut lpWideCharStr;
    if let Some(buf) = dst {
        if buf.len() == 0 {
            *dst = None;
        }
    }

    let source = sys.mem().sub32(src_addr, src_len);
    let converted = match code_page {
        CP::UTF8 => match std::str::from_utf8(source) {
            Ok(text) => text.encode_utf16().collect::<Vec<_>>(),
            Err(_) if flags.contains(MB::ERR_INVALID_CHARS) => return 0,
            Err(_) => String::from_utf8_lossy(source)
                .encode_utf16()
                .collect::<Vec<_>>(),
        },
        CP::ACP | CP::OEMCP | CP::WINDOWS_1252 => source
            .iter()
            .copied()
            .map(decode_windows_1252)
            .collect::<Vec<_>>(),
    };
    let Ok(required) = u32::try_from(converted.len()) else {
        return 0;
    };
    match dst {
        None => required,
        Some(dst) if dst.len() < converted.len() => 0,
        Some(dst) => {
            for (index, value) in converted.into_iter().enumerate() {
                dst.put_pod(index as u32, value);
            }
            required
        }
    }
}

bitflags! {
    #[derive(Debug, win32_derive::TryFromBitflags)]
    pub struct WC: u32 {
        const COMPOSITECHECK = 0x00000200;
        const DISCARDNS = 0x00000010;
        const SEPCHARS = 0x00000020;
        const DEFAULTCHAR = 0x00000040;
        const ERR_INVALID_CHARS = 0x00000080;
        const NO_BEST_FIT_CHARS = 0x00000400;
    }
}

fn strlen16(buf: &[u8]) -> usize {
    buf.into_iter_pod::<u16>().position(|c| c == 0).unwrap()
}

fn decode_windows_1252(byte: u8) -> u16 {
    match byte {
        0x80 => 0x20AC,
        0x82 => 0x201A,
        0x83 => 0x0192,
        0x84 => 0x201E,
        0x85 => 0x2026,
        0x86 => 0x2020,
        0x87 => 0x2021,
        0x88 => 0x02C6,
        0x89 => 0x2030,
        0x8A => 0x0160,
        0x8B => 0x2039,
        0x8C => 0x0152,
        0x8E => 0x017D,
        0x91 => 0x2018,
        0x92 => 0x2019,
        0x93 => 0x201C,
        0x94 => 0x201D,
        0x95 => 0x2022,
        0x96 => 0x2013,
        0x97 => 0x2014,
        0x98 => 0x02DC,
        0x99 => 0x2122,
        0x9A => 0x0161,
        0x9B => 0x203A,
        0x9C => 0x0153,
        0x9E => 0x017E,
        0x9F => 0x0178,
        _ => u16::from(byte),
    }
}

fn encode_windows_1252(code_unit: u16) -> Option<u8> {
    Some(match code_unit {
        0x0000..=0x007F | 0x0081 | 0x008D | 0x008F | 0x0090 | 0x009D | 0x00A0..=0x00FF => {
            code_unit as u8
        }
        0x20AC => 0x80,
        0x201A => 0x82,
        0x0192 => 0x83,
        0x201E => 0x84,
        0x2026 => 0x85,
        0x2020 => 0x86,
        0x2021 => 0x87,
        0x02C6 => 0x88,
        0x2030 => 0x89,
        0x0160 => 0x8A,
        0x2039 => 0x8B,
        0x0152 => 0x8C,
        0x017D => 0x8E,
        0x2018 => 0x91,
        0x2019 => 0x92,
        0x201C => 0x93,
        0x201D => 0x94,
        0x2022 => 0x95,
        0x2013 => 0x96,
        0x2014 => 0x97,
        0x02DC => 0x98,
        0x2122 => 0x99,
        0x0161 => 0x9A,
        0x203A => 0x9B,
        0x0153 => 0x9C,
        0x017E => 0x9E,
        0x0178 => 0x9F,
        _ => return None,
    })
}

fn encode_utf16_as_utf8(source: &[u16], strict: bool) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    for decoded in char::decode_utf16(source.iter().copied()) {
        let character = match decoded {
            Ok(character) => character,
            Err(_) if strict => return None,
            Err(_) => char::REPLACEMENT_CHARACTER,
        };
        let mut encoded = [0; 4];
        output.extend_from_slice(character.encode_utf8(&mut encoded).as_bytes());
    }
    Some(output)
}

#[win32_derive::dllexport]
pub fn WideCharToMultiByte(
    sys: &dyn System,
    CodePage: Result<CP, u32>,
    dwFlags: Result<WC, u32>,
    lpWideCharStr: u32,
    cchWideChar: i32,
    lpMultiByteStr: u32,
    cbMultiByte: i32,
    lpDefaultChar: Option<&mut u32>,
    lpUsedDefaultChar: Option<&mut u32>,
) -> u32 {
    let Ok(code_page) = CodePage else {
        return 0;
    };
    let Ok(flags) = dwFlags else {
        return 0;
    };

    let src = {
        let len = match cchWideChar {
            0 => return 0,
            -1 => strlen16(sys.mem().slice(lpWideCharStr..)) + 1, // include nul
            len => len as usize,
        };
        sys.mem().sub32(lpWideCharStr, len as u32 * 2)
    };

    let source = src.into_iter_pod::<u16>().collect::<Vec<_>>();
    let default = lpDefaultChar.map(|value| *value as u8).unwrap_or(b'?');
    let mut used_default = false;
    let converted = match code_page {
        CP::UTF8 => match encode_utf16_as_utf8(&source, flags.contains(WC::ERR_INVALID_CHARS)) {
            Some(output) => output,
            None => return 0,
        },
        CP::ACP | CP::OEMCP | CP::WINDOWS_1252 => source
            .iter()
            .map(|&code_unit| match encode_windows_1252(code_unit) {
                Some(byte) => byte,
                None => {
                    used_default = true;
                    default
                }
            })
            .collect(),
    };
    let Ok(required) = u32::try_from(converted.len()) else {
        return 0;
    };
    if cbMultiByte > 0 {
        let Ok(capacity) = usize::try_from(cbMultiByte) else {
            return 0;
        };
        if capacity < converted.len() {
            return 0;
        }
        sys.mem()
            .sub32_mut(lpMultiByteStr, required)
            .copy_from_slice(&converted);
    }

    if let Some(used) = lpUsedDefaultChar {
        *used = u32::from(used_default);
    }

    required
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_1252_round_trips_every_byte() {
        for byte in u8::MIN..=u8::MAX {
            let code_unit = decode_windows_1252(byte);
            assert_eq!(encode_windows_1252(code_unit), Some(byte));
        }
    }

    #[test]
    fn utf16_to_utf8_supports_surrogate_pairs_and_strict_errors() {
        assert_eq!(
            encode_utf16_as_utf8(&[0x0041, 0xD83D, 0xDE42], true),
            Some("A🙂".as_bytes().to_vec())
        );
        assert_eq!(encode_utf16_as_utf8(&[0xD800], true), None);
        assert_eq!(
            encode_utf16_as_utf8(&[0xD800], false),
            Some("�".as_bytes().to_vec())
        );
    }
}

#[win32_derive::dllexport]
pub fn IsDBCSLeadByteEx(sys: &dyn System, _TestChar: u8, _CodePage: u32) -> bool {
    // TODO
    false
}

#[win32_derive::dllexport]
pub fn IsDBCSLeadByte(sys: &dyn System, _TestChar: u8) -> bool {
    false
}

pub type LCID = u32;

/// en-US locale identifier.
pub const LCID_EN_US: u32 = 0x409;

#[win32_derive::dllexport]
pub fn GetThreadLocale(sys: &dyn System) -> LCID {
    LCID_EN_US
}

#[win32_derive::dllexport]
pub fn GetLocaleInfoW(
    sys: &dyn System,
    Locale: u32,
    LCType: u32,
    lpLCData: Option<&Str16>,
    cchData: i32,
) -> i32 {
    todo!()
}

#[win32_derive::dllexport]
pub fn GetLocaleInfoA(
    sys: &dyn System,
    Locale: u32,
    LCType: u32,
    lpLCData: Option<&str>,
    cchData: i32,
) -> i32 {
    0 // fail
}

#[win32_derive::dllexport]
pub fn LCMapStringA(
    sys: &dyn System,
    locale: LCID,
    dwMapFlags: u32,
    lpSrcStr: u32,
    cchSrc: i32,
    lpDestStr: ArrayOut<u8>,
) -> i32 {
    todo!();
}

#[win32_derive::dllexport]
pub fn LCMapStringW(
    sys: &dyn System,
    locale: LCID,
    dwMapFlags: u32,
    lpSrcStr: u32,
    cchSrc: i32,
    lpDestStr: ArrayOut<u16>,
) -> i32 {
    todo!();
}

#[win32_derive::dllexport]
pub fn GetStringTypeA(
    sys: &dyn System,
    Locale: LCID,
    dwInfoType: u32,
    lpSrcStr: u32,
    cchSrc: i32,
    lpCharType: Option<&mut u32>,
) -> bool {
    todo!();
}

#[win32_derive::dllexport]
pub fn GetStringTypeW(
    sys: &dyn System,
    dwInfoType: u32,
    lpSrcStr: u32,
    cchSrc: i32,
    lpCharType: Option<&mut u32>,
) -> bool {
    todo!();
}

#[win32_derive::dllexport]
pub fn EnumSystemLocalesA(
    sys: &dyn System,
    lpLocaleEnumProc: u32, /* LOCALE_ENUMPROCA */
    dwFlags: u32,
) -> bool {
    todo!()
}

#[win32_derive::dllexport]
pub fn IsValidLocale(
    sys: &dyn System,
    Locale: u32,
    dwFlags: u32, /* IS_VALID_LOCALE_FLAGS */
) -> bool {
    todo!()
}

#[win32_derive::dllexport]
pub fn GetUserDefaultLCID(sys: &dyn System) -> u32 {
    todo!()
}
