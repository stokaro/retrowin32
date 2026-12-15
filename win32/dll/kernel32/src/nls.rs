//! "National Language Support", e.g. code page conversions.

use bitflags::bitflags;
use memory::{Extensions, ExtensionsMut};
use win32_system::{
    System,
    host::{CodePages, LegacyCodePage},
};
use win32_winapi::{Str16, calling_convention::ArrayOut};

/// Code pages
#[derive(Debug, win32_derive::TryFromEnum)]
pub enum CP {
    /// The system default Windows ANSI code page.
    ACP = 0,
    OEMCP = 1,
    IBM437 = 437,
    WINDOWS_1252 = 1252,
    UTF8 = 65001,
}

impl CP {
    /// UTF-8 has no single-byte implementation.
    fn legacy(self, pages: CodePages) -> Option<LegacyCodePage> {
        match self {
            Self::ACP => Some(pages.ansi),
            Self::OEMCP => Some(pages.oem),
            Self::IBM437 => Some(LegacyCodePage::Ibm437),
            Self::WINDOWS_1252 => Some(LegacyCodePage::Windows1252),
            Self::UTF8 => None,
        }
    }
}

#[win32_derive::dllexport]
pub fn GetACP(sys: &dyn System) -> u32 {
    sys.host().code_pages().ansi as u32
}

#[win32_derive::dllexport]
pub fn GetOEMCP(sys: &dyn System) -> u32 {
    sys.host().code_pages().oem as u32
}

#[win32_derive::dllexport]
pub fn GetConsoleOutputCP(sys: &dyn System) -> u32 {
    GetOEMCP(sys)
}

#[win32_derive::dllexport]
pub fn IsValidCodePage(sys: &dyn System, CodePage: u32) -> bool {
    matches!(CodePage, 437 | 1252 | 65001)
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
    let converted = match code_page.legacy(sys.host().code_pages()) {
        None => match std::str::from_utf8(source) {
            Ok(text) => text.encode_utf16().collect::<Vec<_>>(),
            Err(_) if flags.contains(MB::ERR_INVALID_CHARS) => return 0,
            Err(_) => String::from_utf8_lossy(source)
                .encode_utf16()
                .collect::<Vec<_>>(),
        },
        Some(page) => source
            .iter()
            .copied()
            .map(|byte| decode_legacy(page, byte))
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

// High bytes of the IBM 437 OEM code page. Low bytes match ASCII.
const IBM437_HIGH: [u16; 128] = [
    0x00C7, 0x00FC, 0x00E9, 0x00E2, 0x00E4, 0x00E0, 0x00E5, 0x00E7, 0x00EA, 0x00EB, 0x00E8, 0x00EF,
    0x00EE, 0x00EC, 0x00C4, 0x00C5, 0x00C9, 0x00E6, 0x00C6, 0x00F4, 0x00F6, 0x00F2, 0x00FB, 0x00F9,
    0x00FF, 0x00D6, 0x00DC, 0x00A2, 0x00A3, 0x00A5, 0x20A7, 0x0192, 0x00E1, 0x00ED, 0x00F3, 0x00FA,
    0x00F1, 0x00D1, 0x00AA, 0x00BA, 0x00BF, 0x2310, 0x00AC, 0x00BD, 0x00BC, 0x00A1, 0x00AB, 0x00BB,
    0x2591, 0x2592, 0x2593, 0x2502, 0x2524, 0x2561, 0x2562, 0x2556, 0x2555, 0x2563, 0x2551, 0x2557,
    0x255D, 0x255C, 0x255B, 0x2510, 0x2514, 0x2534, 0x252C, 0x251C, 0x2500, 0x253C, 0x255E, 0x255F,
    0x255A, 0x2554, 0x2569, 0x2566, 0x2560, 0x2550, 0x256C, 0x2567, 0x2568, 0x2564, 0x2565, 0x2559,
    0x2558, 0x2552, 0x2553, 0x256B, 0x256A, 0x2518, 0x250C, 0x2588, 0x2584, 0x258C, 0x2590, 0x2580,
    0x03B1, 0x00DF, 0x0393, 0x03C0, 0x03A3, 0x03C3, 0x00B5, 0x03C4, 0x03A6, 0x0398, 0x03A9, 0x03B4,
    0x221E, 0x03C6, 0x03B5, 0x2229, 0x2261, 0x00B1, 0x2265, 0x2264, 0x2320, 0x2321, 0x00F7, 0x2248,
    0x00B0, 0x2219, 0x00B7, 0x221A, 0x207F, 0x00B2, 0x25A0, 0x00A0,
];

pub(crate) fn decode_legacy(page: LegacyCodePage, byte: u8) -> u16 {
    match page {
        LegacyCodePage::Windows1252 => decode_windows_1252(byte),
        LegacyCodePage::Ibm437 if byte < 128 => u16::from(byte),
        LegacyCodePage::Ibm437 => IBM437_HIGH[usize::from(byte - 128)],
    }
}

fn encode_legacy(page: LegacyCodePage, unit: u16) -> Option<u8> {
    match page {
        LegacyCodePage::Windows1252 => encode_windows_1252(unit),
        LegacyCodePage::Ibm437 if unit < 128 => Some(unit as u8),
        LegacyCodePage::Ibm437 => IBM437_HIGH
            .iter()
            .position(|&entry| entry == unit)
            .map(|index| 128 + index as u8),
    }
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
    let converted = match code_page.legacy(sys.host().code_pages()) {
        None => match encode_utf16_as_utf8(&source, flags.contains(WC::ERR_INVALID_CHARS)) {
            Some(output) => output,
            None => return 0,
        },
        Some(page) => source
            .iter()
            .map(|&code_unit| match encode_legacy(page, code_unit) {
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
    fn ctype1_classifies_ascii_runtime_characters() {
        assert_eq!(
            ctype1('A' as u16),
            C1_DEFINED | C1_UPPER | C1_ALPHA | C1_XDIGIT
        );
        assert_eq!(ctype1('z' as u16), C1_DEFINED | C1_LOWER | C1_ALPHA);
        assert_eq!(ctype1('9' as u16), C1_DEFINED | C1_DIGIT | C1_XDIGIT);
        assert_eq!(ctype1(' ' as u16), C1_DEFINED | C1_SPACE | C1_BLANK);
        assert_eq!(
            ctype1('\t' as u16),
            C1_DEFINED | C1_SPACE | C1_CNTRL | C1_BLANK
        );
        assert_eq!(ctype1('!' as u16), C1_DEFINED | C1_PUNCT);
        assert_eq!(ctype1(0), C1_DEFINED | C1_CNTRL);
    }

    #[test]
    fn windows_1252_round_trips_every_byte() {
        for byte in u8::MIN..=u8::MAX {
            let code_unit = decode_windows_1252(byte);
            assert_eq!(encode_windows_1252(code_unit), Some(byte));
        }
    }

    #[test]
    fn legacy_defaults_are_configurable_independently() {
        let defaults = CodePages::default();
        assert_eq!(CP::ACP.legacy(defaults), Some(LegacyCodePage::Windows1252));
        assert_eq!(CP::OEMCP.legacy(defaults), Some(LegacyCodePage::Ibm437));
        let swapped = CodePages {
            ansi: defaults.oem,
            oem: defaults.ansi,
        };
        assert_eq!(CP::ACP.legacy(swapped), Some(LegacyCodePage::Ibm437));
        assert_eq!(CP::OEMCP.legacy(swapped), Some(LegacyCodePage::Windows1252));
        assert_eq!(CP::IBM437.legacy(swapped), Some(LegacyCodePage::Ibm437));
        assert_eq!(CP::UTF8.legacy(defaults), None);
    }

    #[test]
    fn ibm437_round_trips_every_byte() {
        let page = LegacyCodePage::Ibm437;
        assert_eq!(decode_legacy(page, 0x80), 'Ç' as u16);
        assert_eq!(decode_legacy(page, 0xdb), '█' as u16);
        assert_eq!(encode_legacy(page, '€' as u16), None);
        for byte in 0..=u8::MAX {
            assert_eq!(encode_legacy(page, decode_legacy(page, byte)), Some(byte));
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

const CT_CTYPE1: u32 = 1;
const C1_UPPER: u16 = 0x0001;
const C1_LOWER: u16 = 0x0002;
const C1_DIGIT: u16 = 0x0004;
const C1_SPACE: u16 = 0x0008;
const C1_PUNCT: u16 = 0x0010;
const C1_CNTRL: u16 = 0x0020;
const C1_BLANK: u16 = 0x0040;
const C1_XDIGIT: u16 = 0x0080;
const C1_ALPHA: u16 = 0x0100;
const C1_DEFINED: u16 = 0x0200;

fn ctype1(code_unit: u16) -> u16 {
    let Some(character) = char::from_u32(u32::from(code_unit)) else {
        return 0;
    };
    let mut flags = C1_DEFINED;
    if character.is_uppercase() {
        flags |= C1_UPPER;
    }
    if character.is_lowercase() {
        flags |= C1_LOWER;
    }
    if character.is_ascii_digit() {
        flags |= C1_DIGIT;
    }
    if character.is_whitespace() {
        flags |= C1_SPACE;
    }
    if character.is_control() {
        flags |= C1_CNTRL;
    }
    if matches!(character, ' ' | '\t') {
        flags |= C1_BLANK;
    }
    if character.is_ascii_hexdigit() {
        flags |= C1_XDIGIT;
    }
    if character.is_alphabetic() {
        flags |= C1_ALPHA;
    }
    if !character.is_alphanumeric() && !character.is_whitespace() && !character.is_control() {
        flags |= C1_PUNCT;
    }
    flags
}

fn checked_character_count(
    mem: memory::Mem<'_>,
    source: u32,
    count: i32,
    unit_size: u32,
) -> Option<u32> {
    if source == 0 || count == 0 {
        return None;
    }
    if count > 0 {
        let count = u32::try_from(count).ok()?;
        let bytes = count.checked_mul(unit_size)?;
        source.checked_add(bytes).filter(|&end| end <= mem.len())?;
        return Some(count);
    }

    let mut current = source;
    let mut result = 0u32;
    loop {
        let end = current.checked_add(unit_size)?;
        if end > mem.len() {
            return None;
        }
        result = result.checked_add(1)?;
        let is_nul = match unit_size {
            1 => mem.get_pod::<u8>(current) == 0,
            2 => mem.get_pod::<u16>(current) == 0,
            _ => return None,
        };
        if is_nul {
            return Some(result);
        }
        current = end;
    }
}

fn checked_output(mem: memory::Mem<'_>, output: u32, count: u32) -> Option<()> {
    if output == 0 {
        return None;
    }
    let bytes = count.checked_mul(2)?;
    output.checked_add(bytes).filter(|&end| end <= mem.len())?;
    Some(())
}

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
    _Locale: LCID,
    dwInfoType: u32,
    lpSrcStr: u32,
    cchSrc: i32,
    lpCharType: u32,
) -> bool {
    if dwInfoType != CT_CTYPE1 || lpSrcStr == lpCharType {
        return false;
    }
    let mem = sys.mem();
    let Some(count) = checked_character_count(mem, lpSrcStr, cchSrc, 1) else {
        return false;
    };
    if checked_output(mem, lpCharType, count).is_none() {
        return false;
    }
    let page = sys.host().code_pages().ansi;
    for index in 0..count {
        let byte = mem.get_pod::<u8>(lpSrcStr + index);
        mem.put_pod::<u16>(lpCharType + index * 2, ctype1(decode_legacy(page, byte)));
    }
    true
}

#[win32_derive::dllexport]
pub fn GetStringTypeW(
    sys: &dyn System,
    dwInfoType: u32,
    lpSrcStr: u32,
    cchSrc: i32,
    lpCharType: u32,
) -> bool {
    if dwInfoType != CT_CTYPE1 || lpSrcStr == lpCharType {
        return false;
    }
    let mem = sys.mem();
    let Some(count) = checked_character_count(mem, lpSrcStr, cchSrc, 2) else {
        return false;
    };
    if checked_output(mem, lpCharType, count).is_none() {
        return false;
    }
    for index in 0..count {
        let code_unit = mem.get_pod::<u16>(lpSrcStr + index * 2);
        mem.put_pod::<u16>(lpCharType + index * 2, ctype1(code_unit));
    }
    true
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
