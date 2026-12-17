use crate::{
    dll::{DLLResolution, Shim},
    event::ArcEvent,
    host,
    wait::{Wait, WaitResult},
};
use memory::Mem;
use std::pin::Pin;
use win32_winapi::{ERROR, HANDLE, HMODULE};

/// Integer registers, flags and selectors of a guest thread, as a Win32
/// `CONTEXT` records them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct X86Registers {
    pub eax: u32,
    pub ecx: u32,
    pub edx: u32,
    pub ebx: u32,
    pub esp: u32,
    pub ebp: u32,
    pub esi: u32,
    pub edi: u32,
    pub eip: u32,
    pub eflags: u32,
    pub cs: u16,
    pub ss: u16,
    pub ds: u16,
    pub es: u16,
    pub fs: u16,
    pub gs: u16,
}

/// The interface for the system beneath all the Windows DLLs, providing the lowest-level
/// functionality that the DLLs cannot implement themselves.  See discussion in win32/README.md.
// TODO: this interface is a grab bag of goop, mostly whatever was needed to get the
// existing DLLs migrated to it, without much attention paid to the right API.
// TODO: I'd like to make the various Future-returning APIs to just return a future, but because we
// make System a trait object we use the workaround from https://github.com/dtolnay/async-trait.
pub trait System {
    fn mem(&self) -> Mem<'_>;
    fn memory(&self) -> &crate::memory::Memory;
    // TODO: this is ugly, and only needed in a few places, revisit.
    fn memory_mut(&mut self) -> &mut crate::memory::Memory;

    /// Account for memory copied on behalf of a guest by an OS service.
    fn charge_bulk_memory(&mut self, bytes: usize) -> bool;

    /// Bounds on unnamed file views. Embedders that do not configure them
    /// get the documented defaults.
    fn file_mapping_limits(&self) -> crate::memory::FileMappingLimits {
        crate::memory::FileMappingLimits::DEFAULT
    }

    fn host(&self) -> &dyn host::Host;

    fn call_x86(&mut self, func: u32, args: Vec<u32>) -> Pin<Box<dyn Future<Output = u32> + '_>>;

    /// Call a guest function whose caller removes the arguments, such as an
    /// exception handler. The call also completes when the function removes
    /// them itself. `None` when the CPU backend cannot make this call.
    fn call_x86_cdecl(
        &mut self,
        _func: u32,
        _args: Vec<u32>,
    ) -> Option<Pin<Box<dyn Future<Output = u32> + '_>>> {
        None
    }

    /// Registers of the current guest thread, for services that capture a
    /// thread context. `None` when the CPU backend does not expose them.
    fn x86_registers(&self) -> Option<X86Registers> {
        None
    }

    /// Set the general registers, stack pointer and flags of the current
    /// guest thread. The instruction pointer and selectors are unchanged.
    /// Returns `false` when the CPU backend cannot do this.
    fn set_x86_registers(&mut self, _registers: &X86Registers) -> bool {
        false
    }

    /// Stop the guest because it needs behavior this emulator does not
    /// provide. The message names the operation for the embedding host.
    fn stop_unsupported(&mut self, message: String);

    // Thread control functions.
    fn new_thread(&mut self, new_cpu: bool, stack_size: u32, start_addr: u32, args: &[u32]) -> u32;
    fn exit_thread(&mut self, status: u32);
    fn teb_addr(&self) -> u32;

    // Process control functions.
    fn debug_break(&mut self);
    fn exit(&mut self, status: u32);

    // TODO: remove block/unblock API in favor of event objects.
    fn block(&mut self, wait: Option<u32>) -> Pin<Box<dyn Future<Output = ()> + '_>>;
    fn unblock(&mut self);

    // TODO: remove in favor of an Event?
    fn sleep(&mut self, ms: u32) -> Pin<Box<dyn Future<Output = ()> + '_>>;

    fn wait_for_events(
        &mut self,
        events: &[ArcEvent],
        wait_all: bool,
        wait: Wait,
    ) -> Pin<Box<dyn Future<Output = WaitResult> + '_>>;
    // TODO: remove me
    fn wait_for_objects(
        &mut self,
        objects: &[HANDLE<()>],
        wait_all: bool,
        wait: Wait,
    ) -> Pin<Box<dyn Future<Output = WaitResult> + '_>>;

    // This is kernel32 API, but it's used so often we put it here so that
    // every other library doesn't need to depend on kernel32.
    fn set_last_error(&self, err: ERROR);

    fn register_shims(&mut self, export_to_shim: &[(u32, &'static Shim)]);

    /// Given an imported DLL name, find the DLL file we'll load for it.
    /// Handles normalizing the name, aliases, and builtins.
    fn resolve_dll(&self, filename: &str) -> DLLResolution;

    /// Look up a symbol from a DLL; DLL must have already been loaded.
    /// (This is a convenience around kernel32 API because it's needed by most DLLs.)
    fn get_symbol(&self, dll: &str, name: &str) -> u32;

    // These two functions are kernel32 API used by user32;
    // maybe we should just have the dependency?
    /// Get the resources section of a given module handle.
    fn get_resources(&self, module: HMODULE) -> Option<&[u8]>;
    fn get_thread_id(&self) -> u32;

    /// Get an arbitrary state object.  The idea is each library (e.g. gdi32)
    /// can store its own state in the system, without this API needing to depend
    /// on the gdi32 library.
    fn state(
        &self,
        id: &std::any::TypeId,
        init: fn() -> Box<dyn std::any::Any>,
    ) -> &dyn std::any::Any;
}

pub fn generic_get_state<T>(sys: &dyn System) -> std::cell::RefMut<'_, T>
where
    T: 'static + Default,
{
    sys.state(&std::any::TypeId::of::<T>(), || {
        Box::new(std::cell::RefCell::new(T::default()))
    })
    .downcast_ref::<std::cell::RefCell<T>>()
    .unwrap()
    .borrow_mut()
}
