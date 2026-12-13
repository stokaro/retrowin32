//! Heap memory allocator. Used for win32 API HeapCreate() etc. implementation
//! and also for win32-visible allocations created by other calls (like in
//! DirectDraw).

use std::{cell::RefCell, collections::BTreeMap};

use memory::{ExtensionsMut, Mem};

pub struct Heap {
    pub addr: u32,
    pub size: u32,
    freelist: RefCell<FreeList>,
}

impl Heap {
    pub fn new(addr: u32, size: u32) -> Self {
        Heap {
            addr,
            size,
            freelist: RefCell::new(FreeList::new(addr, size)),
        }
    }

    pub fn alloc(&self, mem: Mem, size: u32) -> u32 {
        self.freelist.borrow_mut().alloc(mem, size).unwrap_or(0)
    }

    pub fn size(&self, _mem: Mem, addr: u32) -> Option<u32> {
        self.freelist.borrow().size(addr)
    }

    pub fn free(&self, _mem: Mem, addr: u32) -> bool {
        self.freelist.borrow_mut().free(addr)
    }
}

// TODO: remove this
impl Default for Heap {
    fn default() -> Self {
        Heap::new(0, 0)
    }
}

struct FreeList {
    nodes: Vec<FreeNode>,
    live: BTreeMap<u32, u32>,
}

impl FreeList {
    fn new(addr: u32, size: u32) -> Self {
        FreeList {
            nodes: vec![FreeNode { addr, size }],
            live: BTreeMap::new(),
        }
    }

    fn alloc(&mut self, mem: Mem, size: u32) -> Option<u32> {
        let payload = size.max(1).checked_add(3)? & !3;
        let size = payload.checked_add(4)?;
        let i = self.nodes.iter().position(|free| free.size >= size)?;
        let free = &mut self.nodes[i];
        let addr = free.addr;
        free.size = free.size.checked_sub(size)?;
        free.addr = free.addr.checked_add(size)?;
        if free.size == 0 {
            self.nodes.remove(i);
        }
        mem.put_pod::<u32>(addr, size);
        let payload = addr.checked_add(4)?;
        self.live.insert(payload, size);
        Some(payload)
    }

    fn size(&self, addr: u32) -> Option<u32> {
        self.live.get(&addr).and_then(|size| size.checked_sub(4))
    }

    fn free(&mut self, payload: u32) -> bool {
        let Some(size) = self.live.remove(&payload) else {
            log::warn!("ignoring free of address not allocated by this heap");
            return false;
        };
        let Some(addr) = payload.checked_sub(4) else {
            return false;
        };

        let mut insert_index = self.nodes.len();
        for (i, node) in self.nodes.iter().enumerate() {
            if node.addr > addr {
                insert_index = i;
                break;
            }
        }

        let mut joined = false;
        if insert_index > 0 {
            // Check if merging with earlier block.
            let prev_i = insert_index - 1;
            let prev = &mut self.nodes[prev_i];
            if prev.addr + prev.size == addr {
                prev.size += size;
                joined = true;
            }
        }

        if insert_index < self.nodes.len() {
            // Check if merging with later block.
            let next = &mut self.nodes[insert_index];
            if addr + size == next.addr {
                if joined {
                    let next_size = next.size;
                    let prev = &mut self.nodes[insert_index - 1];
                    prev.size += next_size;
                    self.nodes.remove(insert_index);
                } else {
                    next.addr -= size;
                    next.size += size;
                    joined = true;
                }
            }
        }

        if !joined {
            let free = FreeNode { addr, size };
            self.nodes.insert(insert_index, free);
        }
        true
    }
}

/// Entry in the FreeList.
#[derive(Debug)]
struct FreeNode {
    addr: u32,
    size: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustion_and_invalid_pointers_fail_without_panicking() {
        let bytes = vec![0; 128];
        let mem = Mem::from_slice(&bytes);
        let heap = Heap::new(16, 64);

        let block = heap.alloc(mem, 56);
        assert_eq!(block, 20);
        assert_eq!(heap.size(mem, block), Some(56));
        assert_eq!(heap.alloc(mem, 1), 0);
        assert_eq!(heap.alloc(mem, u32::MAX), 0);
        assert_eq!(heap.size(mem, 0), None);
        assert!(!heap.free(mem, 0));
        assert!(!heap.free(mem, block + 4));

        assert!(heap.free(mem, block));
        assert!(!heap.free(mem, block));
        assert_eq!(heap.alloc(mem, 56), block);
    }

    #[test]
    fn released_neighbors_coalesce_into_one_reusable_span() {
        let bytes = vec![0; 128];
        let mem = Mem::from_slice(&bytes);
        let heap = Heap::new(16, 64);
        let first = heap.alloc(mem, 8);
        let second = heap.alloc(mem, 8);
        let third = heap.alloc(mem, 8);

        assert!(heap.free(mem, second));
        assert!(heap.free(mem, third));
        assert!(heap.free(mem, first));
        assert_eq!(heap.alloc(mem, 56), first);
    }
}
