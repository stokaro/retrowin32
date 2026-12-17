use bitflags::bitflags;
use memory::{ExtensionsMut, Mem};
use std::cmp::max;
use win32_system::{System, memory::Mapping};
use win32_winapi::{ERROR, calling_convention};

bitflags! {
    #[derive(Copy, Clone, Debug, Default, win32_derive::TryFromBitflags)]
    pub struct HeapAllocFlags: u32 {
        const HEAP_GENERATE_EXCEPTIONS = 0x4;
        const HEAP_NO_SERIALIZE = 0x1;
        const HEAP_ZERO_MEMORY = 0x8;
    }
}

#[win32_derive::dllexport]
pub fn HeapAlloc(
    sys: &dyn System,
    hHeap: u32,
    dwFlags: Result<HeapAllocFlags, u32>,
    dwBytes: u32,
) -> u32 {
    let mut flags = dwFlags.unwrap_or_else(|_| {
        log::warn!("HeapAlloc invalid flags {dwFlags:x?}");
        HeapAllocFlags::empty()
    });
    flags.remove(HeapAllocFlags::HEAP_GENERATE_EXCEPTIONS); // todo: OOM
    flags.remove(HeapAllocFlags::HEAP_NO_SERIALIZE); // todo: threads
    let memory = sys.memory();
    let heap = match memory.heaps.get(&hHeap) {
        None => {
            log::error!("HeapAlloc({hHeap:x}): no such heap");
            return 0;
        }
        Some(heap) => heap,
    };
    let addr = heap.alloc(memory.mem(), dwBytes);
    if addr == 0 {
        log::warn!("HeapAlloc({hHeap:x}) failed");
        return 0;
    }
    if flags.contains(HeapAllocFlags::HEAP_ZERO_MEMORY) {
        memory.mem().sub32_mut(addr, dwBytes).fill(0);
        flags.remove(HeapAllocFlags::HEAP_ZERO_MEMORY);
    }
    if !flags.is_empty() {
        log::error!("HeapAlloc: unhandled flags {flags:?}");
    }
    addr
}

#[win32_derive::dllexport]
pub fn HeapFree(sys: &dyn System, hHeap: u32, dwFlags: u32, lpMem: u32) -> bool {
    if dwFlags != 0 {
        log::warn!("HeapFree flags {dwFlags:x}");
    }
    let memory = sys.memory();
    let Some(heap) = memory.heaps.get(&hHeap) else {
        log::error!("HeapFree({hHeap:x}): no such heap");
        return false;
    };
    heap.free(memory.mem(), lpMem)
}

#[win32_derive::dllexport]
pub fn HeapSize(sys: &dyn System, hHeap: u32, dwFlags: u32, lpMem: u32) -> u32 {
    if dwFlags != 0 {
        log::warn!("HeapSize flags {dwFlags:x}");
    }
    let memory = sys.memory();
    let heap = match memory.heaps.get(&hHeap) {
        None => {
            log::error!("HeapSize({hHeap:x}): no such heap");
            return 0;
        }
        Some(heap) => heap,
    };
    heap.size(memory.mem(), lpMem).unwrap_or(u32::MAX)
}

#[win32_derive::dllexport]
pub fn HeapSetInformation(
    sys: &dyn System,
    HeapHandle: u32,
    HeapInformationClass: u32,
    HeapInformation: u32,
    HeapInformationLength: u32,
) -> bool {
    true
}

#[win32_derive::dllexport]
pub fn HeapReAlloc(sys: &dyn System, hHeap: u32, dwFlags: u32, lpMem: u32, dwBytes: u32) -> u32 {
    if dwFlags != 0 {
        log::warn!("HeapReAlloc flags: {:x}", dwFlags);
    }
    let memory = sys.memory();
    let heap = match memory.heaps.get(&hHeap) {
        None => {
            log::error!("HeapSize({hHeap:x}): no such heap");
            return 0;
        }
        Some(heap) => heap,
    };
    let mem = memory.mem();
    let Some(old_size) = heap.size(mem, lpMem) else {
        log::warn!("HeapReAlloc({hHeap:x}): address {lpMem:x} is not allocated");
        return 0;
    };
    let new_addr = heap.alloc(mem, dwBytes);
    if new_addr == 0 {
        log::warn!("HeapReAlloc({hHeap:x}) failed");
        return 0;
    }
    let copy_size = old_size.min(dwBytes);
    mem.copy(lpMem, new_addr, copy_size);
    let freed = heap.free(mem, lpMem);
    debug_assert!(freed, "validated source allocation must remain live");
    new_addr
}

bitflags! {
    #[derive(Debug, win32_derive::TryFromBitflags)]
    pub struct HeapCreateFlags: u32 {
        const HEAP_CREATE_ENABLE_EXECUTE = 0x00040000;
        const HEAP_GENERATE_EXCEPTIONS = 0x00000004;
        const HEAP_NO_SERIALIZE = 0x00000001;
    }
}

#[win32_derive::dllexport]
pub fn HeapCreate(
    sys: &mut dyn System,
    flOptions: Result<HeapCreateFlags, u32>,
    dwInitialSize: u32,
    dwMaximumSize: u32,
) -> u32 {
    flOptions.unwrap();
    // Currently none of the flags will affect behavior, but we might need to revisit this
    // with exceptions or threads support...
    let size = max(dwInitialSize as usize, 20 << 20);
    sys.memory_mut().new_heap(size, "HeapCreate".into()).addr
}

#[win32_derive::dllexport]
pub fn HeapDestroy(sys: &dyn System, hHeap: u32) -> u32 {
    log::warn!("HeapDestroy({hHeap:x})");
    1 // success
}

#[win32_derive::dllexport]
pub fn HeapValidate(sys: &dyn System, hHeap: u32, dwFlags: u32, lpMem: u32) -> bool {
    todo!();
}

#[win32_derive::dllexport]
pub fn HeapCompact(sys: &dyn System, hHeap: u32, dwFlags: u32 /* HEAP_FLAGS */) -> u32 {
    todo!()
}

pub type PROCESS_HEAP_ENTRY = u32; // TODO

#[win32_derive::dllexport]
pub fn HeapWalk(sys: &dyn System, hHeap: u32, lpEntry: Option<&mut PROCESS_HEAP_ENTRY>) -> bool {
    todo!()
}

bitflags! {
    #[derive(Debug, win32_derive::TryFromBitflags)]
    pub struct MEM: u32 {
        const COMMIT = 0x00001000;
        const RESERVE = 0x00002000;
        const RESET = 0x00080000;
        const RESET_UNDO = 0x1000000;
        const LARGE_PAGES = 0x20000000;
        const PHYSICAL = 0x00400000;
        const TOP_DOWN = 0x00100000;
        const WRITE_WATCH = 0x00200000;
    }
}

bitflags! {
    #[derive(Debug, win32_derive::TryFromBitflags)]
    pub struct PAGE: u32 {
        const EXECUTE = 0x10;
        const EXECUTE_READ = 0x20;
        const EXECUTE_READWRITE = 0x40;
        const EXECUTE_WRITECOPY = 0x80;
        const NOACCESS = 0x01;
        const READONLY = 0x02;
        const READWRITE = 0x04;
        const WRITECOPY = 0x08;
        const TARGETS_INVALID = 0x40000000;
        const TARGETS_NO_UPDATE = 0x40000000;
        const GUARD = 0x100;
        const NOCACHE = 0x200;
        const WRITECOMBINE = 0x400;
    }
}

#[win32_derive::dllexport]
pub fn VirtualAlloc(
    sys: &mut dyn System,
    lpAddress: u32,
    dwSize: u32,
    flAllocationType: Result<MEM, u32>,
    flProtec: Result<PAGE, u32>,
) -> u32 {
    if dwSize == 0 {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return 0;
    }

    let memory = sys.memory_mut();
    if lpAddress != 0 {
        // Changing flags on an existing address, hopefully.
        match memory
            .mappings
            .vec()
            .iter()
            .find(|&mapping| mapping.contains(lpAddress))
        {
            None => {
                log::error!("failing VirtualAlloc({lpAddress:x}, ...) refers to unknown mapping");
                return 0;
            }
            Some(_) => {
                // adjusting flags on existing mapping, ignore.
                return lpAddress;
            }
        }
    }
    // TODO round dwSize to page boundary

    let mapping = memory
        .mappings
        .alloc(memory.imp.mem(), dwSize, "VirtualAlloc".into());
    mapping.addr
}

#[repr(C)]
#[derive(Debug)]
pub struct MEMORY_BASIC_INFORMATION {
    pub BaseAddress: u32,
    pub AllocationBase: u32,
    pub AllocationProtect: u32,
    pub RegionSize: u32,
    pub State: u32,
    pub Protect: u32,
    pub Type: u32,
}
unsafe impl memory::Pod for MEMORY_BASIC_INFORMATION {}

const PAGE_SIZE: u32 = 0x1000;
const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_FREE: u32 = 0x10000;
const MEM_PRIVATE: u32 = 0x20000;
const MEM_IMAGE: u32 = 0x1000000;

fn mapping_protection(mapping: &Mapping) -> u32 {
    let flags = &mapping.flags;
    let read = flags.contains(pe::IMAGE_SCN::MEM_READ);
    let write = flags.contains(pe::IMAGE_SCN::MEM_WRITE);
    let execute = flags.contains(pe::IMAGE_SCN::MEM_EXECUTE);
    match (read, write, execute) {
        (false, false, false) if mapping.module.is_some() => PAGE::NOACCESS.bits(),
        (false, false, false) | (true, true, false) | (false, true, false) => {
            PAGE::READWRITE.bits()
        }
        (true, false, false) => PAGE::READONLY.bits(),
        (false, false, true) => PAGE::EXECUTE.bits(),
        (true, false, true) => PAGE::EXECUTE_READ.bits(),
        (_, true, true) => PAGE::EXECUTE_READWRITE.bits(),
    }
}

fn query_region(
    mappings: &[Mapping],
    backing_len: u32,
    address: u32,
) -> Option<MEMORY_BASIC_INFORMATION> {
    let page = address & !(PAGE_SIZE - 1);
    if page >= backing_len {
        return None;
    }
    if page < win32_system::memory::LOWEST_ADDRESS {
        return Some(MEMORY_BASIC_INFORMATION {
            BaseAddress: page,
            AllocationBase: 0,
            AllocationProtect: PAGE::NOACCESS.bits(),
            RegionSize: win32_system::memory::LOWEST_ADDRESS - page,
            State: MEM_RESERVE,
            Protect: 0,
            Type: 0,
        });
    }
    if let Some((index, mapping)) = mappings
        .iter()
        .enumerate()
        .find(|(_, mapping)| mapping.contains(page))
    {
        let mut end = mapping.addr.checked_add(mapping.size)?;
        let allocation_base = mapping.module.as_ref().map_or(mapping.addr, |module| {
            mappings
                .iter()
                .filter(|candidate| candidate.module.as_ref() == Some(module))
                .map(|candidate| candidate.addr)
                .min()
                .unwrap_or(mapping.addr)
        });
        let protect = mapping_protection(mapping);
        if let Some(module) = mapping.module.as_ref() {
            for next in mappings.iter().skip(index + 1) {
                if next.addr != end
                    || next.module.as_ref() != Some(module)
                    || mapping_protection(next) != protect
                {
                    break;
                }
                end = next.addr.checked_add(next.size)?;
            }
        }
        return Some(MEMORY_BASIC_INFORMATION {
            BaseAddress: page,
            AllocationBase: allocation_base,
            AllocationProtect: protect,
            RegionSize: end.checked_sub(page)?,
            State: MEM_COMMIT,
            Protect: protect,
            Type: if mapping.module.is_some() {
                MEM_IMAGE
            } else {
                MEM_PRIVATE
            },
        });
    }
    let next = mappings
        .iter()
        .filter(|mapping| mapping.addr > page)
        .map(|mapping| mapping.addr)
        .min()
        .unwrap_or(backing_len);
    Some(MEMORY_BASIC_INFORMATION {
        BaseAddress: page,
        AllocationBase: 0,
        AllocationProtect: 0,
        RegionSize: next.saturating_sub(page),
        State: MEM_FREE,
        Protect: 0,
        Type: 0,
    })
}

#[win32_derive::dllexport]
pub fn VirtualQuery(
    sys: &dyn System,
    lpAddress: u32,
    lpBuffer: Option<&mut MEMORY_BASIC_INFORMATION>,
    dwLength: u32,
) -> u32 {
    let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>() as u32;
    let Some(buffer) = lpBuffer else {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return 0;
    };
    if dwLength < size {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return 0;
    }
    let memory = sys.memory();
    let Some(region) = query_region(memory.mappings.vec(), memory.len(), lpAddress) else {
        sys.set_last_error(ERROR::INVALID_PARAMETER);
        return 0;
    };
    *buffer = region;
    size
}

#[cfg(test)]
mod virtual_query_tests {
    use super::*;

    fn mapping(addr: u32, size: u32, module: Option<&str>, flags: pe::IMAGE_SCN) -> Mapping {
        Mapping {
            addr,
            size,
            module: module.map(str::to_owned),
            desc: String::new(),
            flags,
        }
    }

    #[test]
    fn basic_information_has_the_32_bit_win32_layout() {
        assert_eq!(std::mem::size_of::<MEMORY_BASIC_INFORMATION>(), 28);
    }

    #[test]
    fn reports_image_sections_with_their_allocation_base_and_protection() {
        let mappings = [
            mapping(0, 0x10000, None, pe::IMAGE_SCN::empty()),
            mapping(0x400000, 0x1000, Some("app.exe"), pe::IMAGE_SCN::MEM_READ),
            mapping(
                0x401000,
                0x2000,
                Some("app.exe"),
                pe::IMAGE_SCN::MEM_READ | pe::IMAGE_SCN::MEM_EXECUTE,
            ),
        ];
        let header = query_region(&mappings, 0x800000, 0x400123).unwrap();
        assert_eq!(header.BaseAddress, 0x400000);
        assert_eq!(header.AllocationBase, 0x400000);
        assert_eq!(header.RegionSize, 0x1000);
        assert_eq!(header.State, MEM_COMMIT);
        assert_eq!(header.Protect, PAGE::READONLY.bits());
        assert_eq!(header.Type, MEM_IMAGE);

        let code = query_region(&mappings, 0x800000, 0x401777).unwrap();
        assert_eq!(code.BaseAddress, 0x401000);
        assert_eq!(code.AllocationBase, 0x400000);
        assert_eq!(code.RegionSize, 0x2000);
        assert_eq!(code.Protect, PAGE::EXECUTE_READ.bits());
    }

    #[test]
    fn adjacent_image_mappings_with_the_same_protection_form_one_region() {
        let mappings = [
            mapping(0x400000, 0x1000, Some("app.exe"), pe::IMAGE_SCN::MEM_READ),
            mapping(0x401000, 0x1000, Some("app.exe"), pe::IMAGE_SCN::MEM_READ),
            mapping(
                0x402000,
                0x1000,
                Some("app.exe"),
                pe::IMAGE_SCN::MEM_EXECUTE,
            ),
        ];
        let region = query_region(&mappings, 0x800000, 0x400456).unwrap();
        assert_eq!(region.BaseAddress, 0x400000);
        assert_eq!(region.RegionSize, 0x2000);
        let tail = query_region(&mappings, 0x800000, 0x401000).unwrap();
        assert_eq!(tail.BaseAddress, 0x401000);
        assert_eq!(tail.RegionSize, 0x1000);
    }

    #[test]
    fn reports_free_reserved_and_private_regions() {
        let mappings = [
            mapping(0, 0x10000, None, pe::IMAGE_SCN::empty()),
            mapping(0x20000, 0x1000, None, pe::IMAGE_SCN::empty()),
        ];
        let reserved = query_region(&mappings, 0x40000, 0x40).unwrap();
        assert_eq!(reserved.State, MEM_RESERVE);
        assert_eq!(reserved.RegionSize, 0x10000);

        let free = query_region(&mappings, 0x40000, 0x10123).unwrap();
        assert_eq!(free.BaseAddress, 0x10000);
        assert_eq!(free.RegionSize, 0x10000);
        assert_eq!(free.State, MEM_FREE);
        assert_eq!(free.Protect, 0);

        let private = query_region(&mappings, 0x40000, 0x20042).unwrap();
        assert_eq!(private.AllocationBase, 0x20000);
        assert_eq!(private.State, MEM_COMMIT);
        assert_eq!(private.Protect, PAGE::READWRITE.bits());
        assert_eq!(private.Type, MEM_PRIVATE);
        assert!(query_region(&mappings, 0x40000, 0x40000).is_none());
    }

    #[test]
    fn code_pointer_probe_requires_readable_memory_not_executable_memory() {
        let mappings = [
            mapping(
                0x10000,
                0x1000,
                Some("probe.exe"),
                pe::IMAGE_SCN::MEM_EXECUTE,
            ),
            mapping(0x11000, 0x1000, Some("probe.exe"), pe::IMAGE_SCN::MEM_READ),
            mapping(0x12000, 0x1000, Some("probe.exe"), pe::IMAGE_SCN::empty()),
            mapping(0x14000, 0x1000, None, pe::IMAGE_SCN::empty()),
        ];
        let readable = |addr| readable_range(&mappings, 0x14800, addr, 1);
        assert!(!readable(0x10000));
        assert!(readable(0x11000));
        assert!(readable(0x11fff));
        assert!(!readable(0x12000));
        assert!(!readable(0x13000));
        assert!(readable(0x147ff));
        assert!(!readable(0x14800));
    }

    #[test]
    fn reads_require_contiguous_readable_sections_within_the_backing_store() {
        let mappings = [
            mapping(0x10000, 0x1000, None, pe::IMAGE_SCN::empty()),
            mapping(0x11000, 0x1000, Some("probe.exe"), pe::IMAGE_SCN::MEM_READ),
            mapping(0x12000, 0x1000, Some("probe.exe"), pe::IMAGE_SCN::empty()),
            mapping(0x14000, 0x1000, None, pe::IMAGE_SCN::empty()),
            mapping(0x16000, 0x1000, None, pe::IMAGE_SCN::empty()),
        ];
        let readable = |addr, len| readable_range(&mappings, 0x16800, addr, len);
        assert!(readable(u32::MAX, 0));
        assert!(readable(0x10fff, 0x1001));
        assert!(!readable(0x10fff, 0x1002));
        assert!(!readable(0x14fff, 0x1002));
        assert!(readable(0x16000, 0x800));
        assert!(!readable(0x16000, 0x801));
        assert!(!readable(0x16000, u32::MAX));
    }
}

#[win32_derive::dllexport]
pub fn VirtualFree(sys: &dyn System, lpAddress: u32, dwSize: u32, dwFreeType: u32) -> u32 {
    1 // success
}

#[win32_derive::dllexport]
pub fn IsBadReadPtr(sys: &dyn System, lp: u32, ucb: u32) -> bool {
    let memory = sys.memory();
    !readable_range(memory.mappings.vec(), memory.len(), lp, ucb)
}

#[win32_derive::dllexport]
pub fn IsBadWritePtr(sys: &dyn System, lp: u32, ucb: u32) -> bool {
    false // all pointers are valid
}

fn readable_range(mappings: &[Mapping], backing_len: u32, mut addr: u32, len: u32) -> bool {
    if len == 0 {
        return true;
    }
    let Some(end) = addr.checked_add(len) else {
        return false;
    };
    if addr < win32_system::memory::LOWEST_ADDRESS || end > backing_len {
        return false;
    }
    // Mappings are sorted and disjoint. Check each region once, including
    // sections between the first and last byte of a spanning request.
    let start = mappings
        .partition_point(|m| m.addr <= addr)
        .saturating_sub(1);
    for mapping in &mappings[start..] {
        let Some(next) = mapping.addr.checked_add(mapping.size) else {
            return false;
        };
        let protection = mapping_protection(mapping);
        if addr < mapping.addr
            || addr >= next
            || protection == PAGE::NOACCESS.bits()
            || protection == PAGE::EXECUTE.bits()
        {
            return false;
        }
        if next >= end {
            return true;
        }
        addr = next;
    }
    false
}

// IsBadCodePtr checks read access to a single byte. It does not validate
// instructions or require that the page have execute permission.
#[win32_derive::dllexport]
pub fn IsBadCodePtr(sys: &dyn System, lpfn: u32) -> bool {
    let invalid = IsBadReadPtr(sys, lpfn, 1);
    if invalid {
        sys.set_last_error(ERROR::INVALID_ACCESS);
    }
    invalid
}

bitflags! {
    #[derive(Debug)]
    pub struct GMEM: u32 {
        const MOVEABLE = 0x2;
        const ZEROINIT = 0x40;
        const MODIFY = 0x80;
    }
}
impl<'a> calling_convention::FromArg<'a> for GMEM {
    fn from_arg(_mem: Mem<'a>, arg: u32) -> Self {
        // GlobalAlloc accepted many flags, but most are obsolete, so ignore
        // anything other than the flags we have named.
        GMEM::from_bits_truncate(arg)
    }
}

fn alloc(sys: &mut dyn System, uFlags: GMEM, dwBytes: u32) -> u32 {
    // We ignore GMEM::MOVEABLE; see comments on HGLOBAL.
    let memory = sys.memory_mut();
    let addr = memory.process_heap.alloc(memory.imp.mem(), dwBytes);
    if addr == 0 {
        return 0;
    }
    if uFlags.contains(GMEM::ZEROINIT) {
        memory.mem().sub32_mut(addr, dwBytes).fill(0);
    }
    addr
}

#[win32_derive::dllexport]
pub fn GlobalAlloc(sys: &mut dyn System, uFlags: GMEM, dwBytes: u32) -> u32 {
    alloc(sys, uFlags, dwBytes)
}

// In principle, callers can GlobalAlloc a handle that they then GlobalLock
// to get a pointer from, which allows things like reallocing that handle
// without changing its value.
// We don't support this, and instead just use addresses as the handle.
pub type HGLOBAL = u32;

#[win32_derive::dllexport]
pub fn GlobalHandle(sys: &dyn System, pMem: u32) -> HGLOBAL {
    // See comments on HGLOBAL.
    pMem
}

#[win32_derive::dllexport]
pub fn GlobalLock(sys: &dyn System, hMem: HGLOBAL) -> u32 {
    // See comments on HGLOBAL.
    hMem
}

#[win32_derive::dllexport]
pub fn GlobalReAlloc(sys: &mut dyn System, hMem: u32, dwBytes: u32, uFlags: GMEM) -> u32 {
    if uFlags.contains(GMEM::MODIFY) {
        todo!("GMEM_MODIFY");
    }

    // Otherwise, we are just reallocating the memory from scratch.
    // TODO: It's not clear what it means if you pass GMEM::MOVEABLE on a fixed block;
    // does that mean free the old block and allocate a new block with a moveable handle?
    GlobalFree(sys, hMem);
    return GlobalAlloc(sys, uFlags, dwBytes);

    // let heap = &sys.memory.process_heap;
    // let mem = sys.memory.mem();
    // let old_size = heap.size(mem, hMem);
    // if dwBytes <= old_size {
    //     return hMem;
    // }
    // let addr = heap.alloc(mem, dwBytes);
    // mem.copy(hMem, addr, old_size);
    // heap.free(mem, hMem);
    // if uFlags.contains(GMEM::ZEROINIT) {
    //     mem.sub32_mut(addr + old_size, dwBytes - old_size).fill(0);
    // }
    // addr
}

#[win32_derive::dllexport]
pub fn GlobalUnlock(sys: &dyn System, hMem: HGLOBAL) -> bool {
    // See comments on HGLOBAL.
    true // success
}

fn free(sys: &dyn System, hMem: u32) -> u32 {
    let memory = sys.memory();
    if memory.process_heap.free(memory.mem(), hMem) {
        0
    } else {
        hMem
    }
}

#[win32_derive::dllexport]
pub fn GlobalFree(sys: &dyn System, hMem: u32) -> u32 {
    free(sys, hMem)
}

#[win32_derive::dllexport]
pub fn GlobalSize(sys: &dyn System, hMem: u32) -> u32 {
    let memory = sys.memory();
    memory.process_heap.size(memory.mem(), hMem).unwrap_or(0)
}

#[win32_derive::dllexport]
pub fn GlobalFlags(sys: &dyn System, hMem: u32) -> u32 {
    0 // stub
}

#[win32_derive::dllexport]
pub fn LocalAlloc(sys: &mut dyn System, uFlags: GMEM, dwBytes: u32) -> u32 {
    // In theory this takes LMEM_* flags, but they are the same as GMEM_*.
    alloc(sys, uFlags, dwBytes)
}

#[win32_derive::dllexport]
pub fn LocalFree(sys: &dyn System, hMem: u32) -> u32 {
    free(sys, hMem)
}

#[win32_derive::dllexport]
pub fn VirtualProtect(
    sys: &dyn System,
    lpAddress: u32,
    dwSize: u32,
    flNewProtect: u32,
    lpflOldProtect: Option<&mut u32>,
) -> bool {
    true // success
}

#[win32_derive::dllexport]
pub fn VirtualLock(sys: &dyn System, lpAddress: u32, dwSize: u32) -> bool {
    true // success
}

#[win32_derive::dllexport]
pub fn VirtualUnlock(sys: &dyn System, lpAddress: u32, dwSize: u32) -> bool {
    true // success
}

#[win32_derive::dllexport]
pub fn GetProcessHeap(sys: &dyn System) -> u32 {
    sys.memory().process_heap.addr
}
