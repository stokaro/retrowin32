use crate::Mem;
use std::alloc::{Layout, alloc_zeroed};

// TODO: Unicorn needs this to be Pin.
// In theory x86-emu could work with it not being pinned, not sure.
// Maybe make a different impl?
pub struct BoxMem(Box<[u8]>);

/// Guest memory of the requested size could not be allocated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AllocError {
    pub bytes: usize,
}

impl std::fmt::Display for AllocError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "allocating {} bytes failed", self.bytes)
    }
}

impl std::error::Error for AllocError {}

impl BoxMem {
    pub fn new(size: usize) -> Self {
        Self::try_new(size).unwrap_or_else(|error| {
            panic!("failed to allocate {size} bytes of guest memory: {error}")
        })
    }

    /// Allocate zero-filled guest memory without aborting on allocation failure.
    ///
    /// Guest code may read every mapped byte, so exposing uninitialized host
    /// memory here would be undefined behavior as well as an information leak.
    ///
    /// The storage comes zeroed from the allocator in one call. For large
    /// sizes, allocators on the supported hosts take fresh pages from the
    /// operating system, which supplies them zeroed on first touch, so guest
    /// memory that the guest never touches costs no resident memory. Do not
    /// probe with a reservation first: freeing it lets the allocator return a
    /// cached block that it must clear, which touches every page.
    pub fn try_new(size: usize) -> Result<Self, AllocError> {
        let error = AllocError { bytes: size };
        if size == 0 {
            return Ok(Self(Box::default()));
        }
        let layout = Layout::array::<u8>(size).map_err(|_| error)?;
        // SAFETY: the layout has a nonzero size, checked above.
        let pointer = unsafe { alloc_zeroed(layout) };
        if pointer.is_null() {
            return Err(error);
        }
        // SAFETY: the global allocator returned `size` initialized (zero)
        // bytes with the alignment of `u8`. `Box<[u8]>` frees them with the
        // same global allocator and the same layout.
        Ok(Self(unsafe {
            Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, size))
        }))
    }

    // TODO: we can support growing under wasm by using a custom allocator that
    // ensures this is the last thing in the heap.
    // pub fn grow();

    pub fn len(&self) -> u32 {
        self.0.len() as u32
    }

    pub fn mem(&self) -> Mem<'_> {
        Mem::from_slice(&self.0)
    }

    pub fn as_ptr(&self) -> *const u8 {
        self.0.as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_memory_starts_zeroed() {
        let memory = BoxMem::try_new(4096).unwrap();

        assert!(memory.mem().slice(..).iter().all(|byte| *byte == 0));
    }

    /// Large guest memory reads as zero everywhere and is writable at both
    /// ends, so demand-zero pages behave as zero-filled ones.
    #[test]
    fn large_guest_memory_reads_zero_and_is_writable() {
        let size = 256 << 20;
        let mut memory = BoxMem::try_new(size).unwrap();
        assert_eq!(memory.len(), size as u32);
        for offset in [0, 4096, size / 2, size - 1] {
            assert_eq!(memory.0[offset], 0, "offset {offset:#x}");
        }
        memory.0[0] = 1;
        memory.0[size - 1] = 2;
        assert_eq!((memory.0[0], memory.0[size - 1]), (1, 2));
        assert_eq!(memory.0[size / 2], 0);
    }

    /// Resident set size of this process, from Linux procfs.
    #[cfg(target_os = "linux")]
    fn resident_bytes() -> usize {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let kib: usize = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|value| value.trim().strip_suffix("kB"))
            .and_then(|value| value.trim().parse().ok())
            .expect("VmRSS in /proc/self/status");
        kib << 10
    }

    /// Untouched guest memory is not resident: a 512 MiB guest adds far less
    /// than its size to the resident set until the guest writes to it.
    #[cfg(target_os = "linux")]
    #[test]
    fn untouched_guest_memory_is_not_resident() {
        let size = 512 << 20;
        let before = resident_bytes();
        let memory = BoxMem::try_new(size).unwrap();
        assert_eq!(memory.0[size / 2], 0);
        let grown = resident_bytes().saturating_sub(before);
        assert!(grown < 64 << 20, "resident set grew by {grown} bytes");
    }

    #[test]
    fn empty_guest_memory_is_allowed() {
        assert_eq!(BoxMem::try_new(0).unwrap().len(), 0);
    }

    #[test]
    fn an_impossible_size_fails_without_aborting() {
        for size in [usize::MAX, isize::MAX as usize] {
            assert_eq!(
                BoxMem::try_new(size).err(),
                Some(AllocError { bytes: size }),
                "{size:#x}"
            );
        }
    }
}
