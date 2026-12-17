//! Single-byte USER32 formatting for the 32-bit guest ABI.
use memory::{Extensions, ExtensionsMut, Mem};
use win32_system::memory::LOWEST_ADDRESS;
use win32_winapi::calling_convention::VarArgs;

// Includes the final NUL. Limit format scanning and field sizes as well.
const CAPACITY: usize = 1024;

fn string<'a>(mem: Mem<'a>, address: u32, precision: Option<usize>) -> Option<&'a [u8]> {
    if address < LOWEST_ADDRESS || address >= mem.len() {
        return None;
    }
    let limit = precision.unwrap_or(CAPACITY) as u32;
    let available = mem.len().checked_sub(address)?;
    let bytes = mem.sub32(address, available.min(limit));
    if let Some(end) = bytes.iter().position(|&b| b == 0) {
        return Some(&bytes[..end]);
    }
    (precision == Some(bytes.len())).then_some(bytes)
}

fn flag(input: &mut &[u8], byte: u8) -> bool {
    if let Some(rest) = input.strip_prefix(&[byte]) {
        *input = rest;
        true
    } else {
        false
    }
}

fn number(input: &mut &[u8]) -> Option<usize> {
    let mut value = 0;
    while let Some((&digit, rest)) = input.split_first() {
        if !digit.is_ascii_digit() {
            break;
        }
        value = value * 10 + usize::from(digit - b'0');
        if value >= CAPACITY {
            return None;
        }
        *input = rest;
    }
    Some(value)
}

fn field(out: &mut Vec<u8>, input: &mut &[u8], mem: Mem<'_>, args: &mut VarArgs) -> Option<()> {
    let left = flag(input, b'-');
    let alternate = flag(input, b'#');
    let zero = flag(input, b'0');
    let width = number(input)?;
    let precision = if flag(input, b'.') {
        Some(number(input)?)
    } else {
        None
    };
    let long = flag(input, b'l');
    let (&kind, rest) = input.split_first()?;
    *input = rest;
    let arg = args.try_pop_u32(mem)?;
    let mut prefix: &[u8] = &[];
    let mut zeros = 0;
    let digits;
    let character;
    let text = match kind {
        b's' if !long => string(mem, arg, precision)?,
        b'c' if !long => {
            character = [arg as u8];
            &character
        }
        b'd' | b'i' | b'u' | b'x' | b'X' => {
            digits = match kind {
                b'd' | b'i' => {
                    let signed = arg as i32;
                    if signed < 0 {
                        prefix = b"-";
                    }
                    signed.unsigned_abs().to_string()
                }
                b'x' | b'X' => {
                    if alternate {
                        prefix = if kind == b'x' { b"0x" } else { b"0X" };
                    }
                    if kind == b'x' {
                        format!("{arg:x}")
                    } else {
                        format!("{arg:X}")
                    }
                }
                _ => arg.to_string(),
            };
            let min_digits = if zero && !left {
                width
                    .saturating_sub(prefix.len())
                    .max(precision.unwrap_or(0))
            } else {
                precision.unwrap_or(0)
            };
            zeros = min_digits.saturating_sub(digits.len());
            digits.as_bytes()
        }
        _ => return None,
    };
    let content = prefix.len() + zeros + text.len();
    let spaces = width.saturating_sub(content);
    if out.len() + content + spaces >= CAPACITY {
        return None;
    }
    if !left {
        out.resize(out.len() + spaces, b' ');
    }
    out.extend_from_slice(prefix);
    out.resize(out.len() + zeros, b'0');
    out.extend_from_slice(text);
    if left {
        out.resize(out.len() + spaces, b' ');
    }
    Some(())
}

/// Format into a private buffer so malformed input leaves the destination
/// untouched. Copy only the completed string and its terminator.
pub fn write(mem: Mem<'_>, dest: u32, format: u32, mut args: VarArgs) -> Option<u32> {
    if dest < LOWEST_ADDRESS {
        return None;
    }
    let mut input = string(mem, format, None)?;
    let mut out = Vec::with_capacity(CAPACITY);
    while let Some((&byte, rest)) = input.split_first() {
        input = rest;
        if byte == b'%' && !flag(&mut input, b'%') {
            field(&mut out, &mut input, mem, &mut args)?;
        } else if out.len() < CAPACITY - 1 {
            out.push(byte);
        } else {
            return None;
        }
    }
    let len = out.len() as u32;
    out.push(0);
    if dest.checked_add(len + 1)? > mem.len() {
        return None;
    }
    mem.sub32_mut(dest, len + 1).copy_from_slice(&out);
    Some(len)
}
