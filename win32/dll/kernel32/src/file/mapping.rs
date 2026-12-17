use super::{HFILE, get_state};
use crate::memory::PAGE;
use memory::{Extensions, ExtensionsMut};
use std::{collections::HashMap, rc::Rc};
use win32_system::{
    System, host,
    memory::{LOWEST_ADDRESS, Mapping},
};
use win32_winapi::{ERROR, HANDLE};

const GRANULARITY: u32 = 0x10000;
const PAGE: u32 = 0x1000;
const FILE_MAP_WRITE: u32 = 2;
const FILE_MAP_READ: u32 = 4;
const FILE_MAP_ALL_ACCESS: u32 = 0xf001f;

struct Section {
    backing: Box<dyn host::FileMapping>,
    size: u64,
    writable: bool,
}

struct View {
    section: Rc<Section>,
    offset: u64,
    len: u32,
    /// `len` rounded up to whole pages: the guest region the view occupies.
    size: u32,
    writable: bool,
}

#[derive(Default)]
pub(crate) struct FileMappings {
    sections: HashMap<u32, Rc<Section>>,
    views: HashMap<u32, View>,
}

impl FileMappings {
    pub fn close(&mut self, handle: HFILE) -> bool {
        // Views keep their backing alive independently of both handles.
        self.sections.remove(&handle.raw).is_some()
    }
}

fn result<T: Default>(sys: &dyn System, value: Result<T, ERROR>) -> T {
    match value {
        Ok(value) => value,
        Err(error) => {
            sys.set_last_error(error);
            T::default()
        }
    }
}

#[win32_derive::dllexport]
pub fn CreateFileMappingA(
    sys: &dyn System,
    hFile: HFILE,
    lpFileMappingAttributes: u32,
    flProtect: u32,
    dwMaximumSizeHigh: u32,
    dwMaximumSizeLow: u32,
    lpName: u32,
) -> HANDLE<()> {
    // Only unnamed, fixed-length views of a file explicitly granted by the host.
    if lpFileMappingAttributes != 0 || lpName != 0 || hFile == HFILE::invalid() {
        return result(sys, Err(ERROR::NOT_SUPPORTED));
    }
    let size = (u64::from(dwMaximumSizeHigh) << 32) | u64::from(dwMaximumSizeLow);
    result(sys, create_section(sys, hFile, flProtect, size))
}

fn create_section(
    sys: &dyn System,
    file: HFILE,
    protection: u32,
    size: u64,
) -> Result<HANDLE<()>, ERROR> {
    let writable = protection == PAGE::READWRITE.bits();
    if !writable && protection != PAGE::READONLY.bits() {
        return Err(ERROR::NOT_SUPPORTED);
    }
    let limits = sys.file_mapping_limits();
    let mut state = get_state(sys);
    if limits
        .sections
        .is_some_and(|max| state.mappings.sections.len() >= max)
    {
        return Err(ERROR::NOT_ENOUGH_MEMORY);
    }
    let file = state.files.get(file).ok_or(ERROR::INVALID_HANDLE)?;
    let stat = file.stat()?;
    if stat.kind != host::StatKind::File || size > stat.size {
        return Err(ERROR::NOT_SUPPORTED);
    }
    if stat.size == 0 {
        return Err(ERROR::FILE_INVALID);
    }
    let section = Section {
        backing: file.mapping(writable)?,
        size: if size == 0 { stat.size } else { size },
        writable,
    };
    let handle = state.files.reserve();
    state.mappings.sections.insert(handle.raw, Rc::new(section));
    Ok(handle.untyped())
}

// Check all arithmetic and the backing store before calling Mappings::add.
fn view_base(regions: &[Mapping], limit: u32, size: u32) -> Option<u32> {
    let mut base = LOWEST_ADDRESS;
    for region in regions {
        if base.checked_add(size)? <= region.addr {
            break;
        }
        let end = region.addr.checked_add(region.size)?;
        base = end.checked_add(GRANULARITY - 1)? & !(GRANULARITY - 1);
    }
    (base.checked_add(size)? <= limit).then_some(base)
}

#[win32_derive::dllexport]
pub fn MapViewOfFile(
    sys: &mut dyn System,
    hFileMappingObject: HANDLE<()>,
    dwDesiredAccess: u32,
    dwFileOffsetHigh: u32,
    dwFileOffsetLow: u32,
    dwNumberOfBytesToMap: u32,
) -> u32 {
    let offset = (u64::from(dwFileOffsetHigh) << 32) | u64::from(dwFileOffsetLow);
    let value = map_view(
        sys,
        hFileMappingObject.raw,
        dwDesiredAccess,
        offset,
        dwNumberOfBytesToMap,
    );
    result(sys, value)
}

fn map_view(
    sys: &mut dyn System,
    handle: u32,
    access: u32,
    offset: u64,
    len: u32,
) -> Result<u32, ERROR> {
    let limits = sys.file_mapping_limits();
    let section = {
        let state = get_state(sys);
        let section = state
            .mappings
            .sections
            .get(&handle)
            .ok_or(ERROR::INVALID_HANDLE)?;
        if limits
            .views
            .is_some_and(|max| state.mappings.views.len() >= max)
        {
            return Err(ERROR::NOT_ENOUGH_MEMORY);
        }
        if state
            .mappings
            .views
            .values()
            .any(|view| Rc::ptr_eq(&view.section, section))
        {
            // Multiple concurrent views require coherence the copy model lacks.
            return Err(ERROR::NOT_SUPPORTED);
        }
        Rc::clone(section)
    };
    let writable = match access {
        FILE_MAP_READ => false,
        FILE_MAP_WRITE | FILE_MAP_ALL_ACCESS => true,
        flags if flags == FILE_MAP_READ | FILE_MAP_WRITE => true,
        _ => return Err(ERROR::NOT_SUPPORTED),
    };
    if writable && !section.writable {
        return Err(ERROR::ACCESS_DENIED);
    }
    if offset % u64::from(GRANULARITY) != 0 {
        return Err(ERROR::MAPPED_ALIGNMENT);
    }
    let remaining = section
        .size
        .checked_sub(offset)
        .ok_or(ERROR::INVALID_PARAMETER)?;
    let requested = if len == 0 { remaining } else { u64::from(len) };
    if requested == 0 || requested > remaining {
        return Err(ERROR::INVALID_PARAMETER);
    }
    if limits
        .view_bytes
        .is_some_and(|max| requested > u64::from(max))
    {
        return Err(ERROR::NOT_ENOUGH_MEMORY);
    }
    // Without a configured bound, free guest address space and the bulk
    // memory budget still limit the view.
    let len = u32::try_from(requested).map_err(|_| ERROR::NOT_ENOUGH_MEMORY)?;
    let size = len
        .checked_next_multiple_of(PAGE)
        .ok_or(ERROR::NOT_ENOUGH_MEMORY)?;
    let memory = sys.memory();
    let base =
        view_base(memory.mappings.vec(), memory.len(), size).ok_or(ERROR::NOT_ENOUGH_MEMORY)?;
    // Reserve the cost of clearing the view even if the host read fails.
    let charge = usize::try_from(size)
        .ok()
        .and_then(|size| size.checked_mul(2))
        .ok_or(ERROR::NOT_ENOUGH_MEMORY)?;
    if !sys.charge_bulk_memory(charge) {
        return Err(ERROR::NOT_ENOUGH_MEMORY);
    }
    let bytes = sys.mem().sub32_mut(base, size);
    if let Err(error) = section.backing.read_at(offset, &mut bytes[..len as usize]) {
        bytes.fill(0);
        return Err(error);
    }
    bytes[len as usize..].fill(0);
    let mut flags = pe::IMAGE_SCN::MEM_READ;
    if writable {
        flags |= pe::IMAGE_SCN::MEM_WRITE;
    }
    sys.memory_mut().mappings.add(Mapping {
        addr: base,
        size,
        module: None,
        desc: "file view".into(),
        flags,
    });
    let view = View {
        section,
        offset,
        len,
        size,
        writable,
    };
    get_state(sys).mappings.views.insert(base, view);
    Ok(base)
}

#[win32_derive::dllexport]
pub fn UnmapViewOfFile(sys: &mut dyn System, lpBaseAddress: u32) -> bool {
    let value = unmap_view(sys, lpBaseAddress);
    result(sys, value)
}

fn unmap_view(sys: &mut dyn System, base: u32) -> Result<bool, ERROR> {
    let (size, write_len) = {
        let state = get_state(sys);
        let view = state
            .mappings
            .views
            .get(&base)
            .ok_or(ERROR::INVALID_ADDRESS)?;
        (view.size, if view.writable { view.len } else { 0 })
    };
    if write_len != 0 {
        if !sys.charge_bulk_memory(write_len as usize) {
            return Err(ERROR::NOT_ENOUGH_MEMORY);
        }
        let state = get_state(sys);
        let view = state
            .mappings
            .views
            .get(&base)
            .ok_or(ERROR::INVALID_ADDRESS)?;
        // A failed write keeps the view and its contents available for retry.
        view.section
            .backing
            .write_at(view.offset, sys.mem().sub32(base, write_len))?;
    }
    if !sys.memory_mut().mappings.release(base, size) {
        return Err(ERROR::INVALID_ADDRESS);
    }
    sys.mem().sub32_mut(base, size).fill(0);
    get_state(sys).mappings.views.remove(&base);
    Ok(true)
}
