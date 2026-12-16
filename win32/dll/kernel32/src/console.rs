use crate::file::write_file;

use super::file::HFILE;
use super::file::stdio::{STDERR_HFILE, STDIN_HFILE, STDOUT_HFILE};
use crate::nls::decode_legacy;
use memory::{Extensions, ExtensionsMut};
use win32_system::System;
use win32_winapi::{DWORD, ERROR, HANDLE, WORD, calling_convention::Array};

#[win32_derive::dllexport]
pub fn SetConsoleCtrlHandler(sys: &dyn System, _handlerRoutine: DWORD, _add: u32) -> bool {
    true // succeed
}

#[repr(C)]
#[derive(Debug)]
pub struct COORD {
    X: i16,
    Y: i16,
}
unsafe impl ::memory::Pod for COORD {}

#[repr(C)]
#[derive(Debug)]
pub struct SMALL_RECT {
    Left: i16,
    Top: i16,
    Right: i16,
    Bottom: i16,
}
unsafe impl ::memory::Pod for SMALL_RECT {}

const SCREEN_WIDTH: i32 = 80;
const SCREEN_HEIGHT: i32 = 25;

#[derive(Default)]
struct ConsoleScreen {
    // UTF-16 code unit in the low word, Win32 attributes in the high word.
    cells: Vec<u32>,
}

/// A snapshot of the emulated 80 by 25 console buffer. An embedding host can
/// render this after a guest calls WriteConsoleOutputA/W.
pub fn screen_cells(sys: &dyn System) -> Vec<u32> {
    let screen = win32_system::generic_get_state::<ConsoleScreen>(sys);
    if screen.cells.is_empty() {
        vec![0; (SCREEN_WIDTH * SCREEN_HEIGHT) as usize]
    } else {
        screen.cells.clone()
    }
}

fn write_console_output(
    sys: &dyn System,
    output: HANDLE<()>,
    buffer: u32,
    size: u32,
    coord: u32,
    region_ptr: u32,
    wide: bool,
) -> bool {
    let raw = output.to_raw();
    if raw != STDOUT_HFILE.to_raw() && raw != STDERR_HFILE.to_raw() {
        sys.set_last_error(ERROR::INVALID_HANDLE);
        return false;
    }
    let width = i32::from(size as u16 as i16);
    let height = i32::from((size >> 16) as u16 as i16);
    let source_x = i32::from(coord as u16 as i16);
    let source_y = i32::from((coord >> 16) as u16 as i16);
    let mem = sys.mem();
    if width <= 0
        || height <= 0
        || source_x < 0
        || source_y < 0
        || buffer == 0
        || region_ptr == 0
        || mem.is_oob::<SMALL_RECT>(region_ptr)
    {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    }
    let region = mem.get_pod::<SMALL_RECT>(region_ptr);
    let mut copied = Vec::new();
    let mut bounds = (SCREEN_WIDTH, SCREEN_HEIGHT, -1, -1);
    let left = i32::from(region.Left).max(0);
    let top = i32::from(region.Top).max(0);
    let right = i32::from(region.Right).min(SCREEN_WIDTH - 1);
    let bottom = i32::from(region.Bottom).min(SCREEN_HEIGHT - 1);
    for y in top..=bottom {
        let sy = source_y + y - i32::from(region.Top);
        if sy < 0 || sy >= height {
            continue;
        }
        for x in left..=right {
            let sx = source_x + x - i32::from(region.Left);
            if sx < 0 || sx >= width {
                continue;
            }
            let Some(offset) = sy
                .checked_mul(width)
                .and_then(|row| row.checked_add(sx))
                .and_then(|index| u32::try_from(index).ok())
                .and_then(|index| index.checked_mul(4))
                .and_then(|offset| buffer.checked_add(offset))
            else {
                sys.set_last_error(ERROR::INVALID_PARAMETER);
                return false;
            };
            if mem.is_oob::<u32>(offset) {
                sys.set_last_error(ERROR::INVALID_PARAMETER);
                return false;
            }
            let mut cell = mem.get_pod::<u32>(offset);
            if !wide {
                let unit = decode_legacy(sys.host().code_pages().oem, cell as u8);
                cell = (cell & 0xFFFF_0000) | u32::from(unit);
            }
            copied.push(((y * SCREEN_WIDTH + x) as usize, cell));
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x);
            bounds.3 = bounds.3.max(y);
        }
    }
    if !copied.is_empty() {
        let mut screen = win32_system::generic_get_state::<ConsoleScreen>(sys);
        if screen.cells.is_empty() {
            screen
                .cells
                .resize((SCREEN_WIDTH * SCREEN_HEIGHT) as usize, 0);
        }
        for (index, cell) in copied {
            screen.cells[index] = cell;
        }
    } else {
        bounds = (0, 0, -1, -1);
    }
    mem.put_pod(
        region_ptr,
        SMALL_RECT {
            Left: bounds.0 as i16,
            Top: bounds.1 as i16,
            Right: bounds.2 as i16,
            Bottom: bounds.3 as i16,
        },
    );
    true
}

#[win32_derive::dllexport]
pub fn WriteConsoleOutputA(
    sys: &dyn System,
    hConsoleOutput: HANDLE<()>,
    lpBuffer: u32,
    dwBufferSize: u32,
    dwBufferCoord: u32,
    lpWriteRegion: u32,
) -> bool {
    write_console_output(
        sys,
        hConsoleOutput,
        lpBuffer,
        dwBufferSize,
        dwBufferCoord,
        lpWriteRegion,
        false,
    )
}

#[win32_derive::dllexport]
pub fn WriteConsoleOutputW(
    sys: &dyn System,
    hConsoleOutput: HANDLE<()>,
    lpBuffer: u32,
    dwBufferSize: u32,
    dwBufferCoord: u32,
    lpWriteRegion: u32,
) -> bool {
    write_console_output(
        sys,
        hConsoleOutput,
        lpBuffer,
        dwBufferSize,
        dwBufferCoord,
        lpWriteRegion,
        true,
    )
}

#[repr(C)]
#[derive(Debug)]
pub struct CONSOLE_SCREEN_BUFFER_INFO {
    dwSize: COORD,
    dwCursorPosition: COORD,
    wAttributes: WORD,
    srWindow: SMALL_RECT,
    dwMaximumWindowSize: COORD,
}
unsafe impl ::memory::Pod for CONSOLE_SCREEN_BUFFER_INFO {}

#[win32_derive::dllexport]
pub fn GetConsoleScreenBufferInfo(
    sys: &dyn System,
    _hConsoleOutput: HANDLE<()>,
    lpConsoleScreenBufferInfo: Option<&mut CONSOLE_SCREEN_BUFFER_INFO>,
) -> bool {
    if let Some(info) = lpConsoleScreenBufferInfo {
        info.dwSize = COORD { X: 80, Y: 25 };
        info.dwCursorPosition = COORD { X: 0, Y: 0 };
        info.wAttributes = 0;
        info.srWindow = SMALL_RECT {
            Left: 0,
            Top: 0,
            Right: 79,
            Bottom: 24,
        };
        info.dwMaximumWindowSize = COORD { X: 80, Y: 25 };
    }
    true // success
}

#[win32_derive::dllexport]
pub fn WriteConsoleA(
    sys: &dyn System,
    hConsoleOutput: HANDLE<()>,
    lpBuffer: Array<u8>,
    lpNumberOfCharsWritten: Option<&mut u32>,
    lpReserved: u32,
) -> bool {
    let msg = std::str::from_utf8(&lpBuffer).unwrap();
    log::debug!("WriteConsoleA: {:?}", msg);
    if let Some(w) = lpNumberOfCharsWritten {
        *w = msg.len() as u32;
    }
    true // success
}

#[win32_derive::dllexport]
pub fn WriteConsoleW(
    sys: &dyn System,
    hConsoleOutput: HFILE,
    lpBuffer: Array<u16>,
    lpNumberOfCharsWritten: Option<&mut u32>,
    _lpReserved: u32,
) -> bool {
    match write_file(sys, hConsoleOutput, &lpBuffer) {
        Err(err) => {
            log::debug!("WriteConsoleW({hConsoleOutput:?}) failed: {:?}", err);
            false
        }
        Ok(n) => {
            if let Some(chars_written) = lpNumberOfCharsWritten {
                *chars_written = n as u32 / 2;
            }
            true
        }
    }
}

pub type CONSOLE_READCONSOLE_CONTROL = u32; // TODO

#[win32_derive::dllexport]
pub fn ReadConsoleA(
    sys: &dyn System,
    hConsoleInput: HANDLE<()>,
    lpBuffer: Option<&mut u8>,
    nNumberOfCharsToRead: u32,
    lpNumberOfCharsRead: Option<&mut u32>,
    pInputControl: Option<&mut CONSOLE_READCONSOLE_CONTROL>,
) -> bool {
    todo!()
}

#[win32_derive::dllexport]
pub fn SetConsoleMode(
    sys: &dyn System,
    hConsoleHandle: HANDLE<()>,
    dwMode: u32, /* CONSOLE_MODE */
) -> bool {
    todo!()
}

#[win32_derive::dllexport]
pub fn ReadConsoleInputA(
    sys: &dyn System,
    hConsoleInput: HANDLE<()>,
    lpBuffer: u32, // [INPUT_RECORD]
    nLength: u32,
    lpNumberOfEventsRead: u32,
) -> bool {
    if hConsoleInput.to_raw() != STDIN_HFILE.to_raw() {
        sys.set_last_error(ERROR::INVALID_HANDLE);
        return false;
    }
    let mem = sys.mem();
    let Some(byte_len) = nLength.checked_mul(INPUT_RECORD_SIZE) else {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    };
    let Some(end) = lpBuffer.checked_add(byte_len) else {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    };
    if nLength == 0
        || nLength > MAX_INPUT_RECORDS_PER_CALL
        || lpBuffer == 0
        || lpNumberOfEventsRead == 0
        || end > mem.len()
        || mem.is_oob::<u32>(lpNumberOfEventsRead)
    {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    }
    mem.put_pod(lpNumberOfEventsRead, 0u32);
    match sys.host().read_console_input_a(nLength) {
        Ok(records) if !records.is_empty() && records.len() <= nLength as usize => {
            for (index, record) in records.iter().enumerate() {
                let offset = lpBuffer + index as u32 * INPUT_RECORD_SIZE;
                mem.sub32_mut(offset, INPUT_RECORD_SIZE)
                    .copy_from_slice(record);
            }
            mem.put_pod(lpNumberOfEventsRead, records.len() as u32);
            true
        }
        Ok(_) => {
            sys.set_last_error(ERROR::INVALID_PARAMETER);
            false
        }
        Err(error) => {
            sys.set_last_error(error);
            false
        }
    }
}

#[win32_derive::dllexport]
pub fn ReadConsoleInputW(
    sys: &dyn System,
    _hConsoleInput: HANDLE<()>,
    _lpBuffer: u32, // [INPUT_RECORD]
    _nLength: u32,
    lpNumberOfEventsRead: Option<&mut u32>,
) -> bool {
    if let Some(read) = lpNumberOfEventsRead {
        *read = 0;
    }
    sys.set_last_error(ERROR::NOT_SUPPORTED);
    false
}

/// A Win32 INPUT_RECORD is a two-byte event type, two bytes of padding, and
/// a 16-byte event union on x86. Bound the guest copy before calling the host.
const INPUT_RECORD_SIZE: u32 = 20;
const MAX_INPUT_RECORDS_PER_CALL: u32 = 1024;

#[win32_derive::dllexport]
pub fn WriteConsoleInputA(
    sys: &dyn System,
    hConsoleInput: HANDLE<()>,
    lpBuffer: u32,
    nLength: u32,
    lpNumberOfEventsWritten: u32,
) -> bool {
    if hConsoleInput.to_raw() != STDIN_HFILE.to_raw() {
        sys.set_last_error(ERROR::INVALID_HANDLE);
        return false;
    }
    let mem = sys.mem();
    let Some(byte_len) = nLength.checked_mul(INPUT_RECORD_SIZE) else {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    };
    let Some(end) = lpBuffer.checked_add(byte_len) else {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    };
    if nLength > MAX_INPUT_RECORDS_PER_CALL
        || lpBuffer == 0
        || lpNumberOfEventsWritten == 0
        || end > mem.len()
        || mem.is_oob::<u32>(lpNumberOfEventsWritten)
    {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return false;
    }
    let records: Vec<[u8; INPUT_RECORD_SIZE as usize]> = mem
        .slice(lpBuffer..end)
        .chunks_exact(INPUT_RECORD_SIZE as usize)
        .map(|record| {
            let mut value = [0; INPUT_RECORD_SIZE as usize];
            value.copy_from_slice(record);
            value
        })
        .collect();
    match sys.host().write_console_input(&records) {
        Ok(written) if written <= nLength => {
            mem.put_pod(lpNumberOfEventsWritten, written);
            true
        }
        Ok(_) => {
            sys.set_last_error(ERROR::INVALID_PARAMETER);
            false
        }
        Err(error) => {
            sys.set_last_error(error);
            false
        }
    }
}

#[win32_derive::dllexport]
pub fn PeekConsoleInputA(
    sys: &dyn System,
    hConsoleInput: HANDLE<()>,
    lpBuffer: u32, // [INPUT_RECORD]
    nLength: u32,
    lpNumberOfEventsRead: Option<&mut u32>,
) -> bool {
    todo!()
}

#[win32_derive::dllexport]
pub fn GetNumberOfConsoleInputEvents(
    sys: &dyn System,
    hConsoleInput: HANDLE<()>,
    lpNumberOfEvents: Option<&mut u32>,
) -> bool {
    todo!()
}

#[win32_derive::dllexport]
pub fn GetConsoleMode(sys: &dyn System, hConsoleHandle: HFILE, lpMode: Option<&mut u32>) -> bool {
    *lpMode.unwrap() = 0;
    true
}
