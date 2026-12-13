use crate::Mem;

// TODO: Unicorn needs this to be Pin.
// In theory x86-emu could work with it not being pinned, not sure.
// Maybe make a different impl?
pub struct BoxMem(Box<[u8]>);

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
    pub fn try_new(size: usize) -> Result<Self, std::collections::TryReserveError> {
        let mut buf = Vec::<u8>::new();
        buf.try_reserve_exact(size)?;
        buf.resize(size, 0);
        Ok(Self(buf.into_boxed_slice()))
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
}
