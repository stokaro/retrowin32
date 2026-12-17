use crate::builtin_dlls::resolve_dll;
use builtin_kernel32 as kernel32;
use builtin_user32 as user32;
use builtin_winmm as winmm;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use win32_system::dll::{DLLResolution, Shim};
use win32_system::memory::Memory;
use win32_system::{ArcEvent, System, Wait, WaitResult, host};
use win32_winapi::{ERROR, HANDLE, HMODULE};

#[cfg(feature = "x86-emu")]
pub use crate::machine_emu::Machine;
#[cfg(feature = "x86-64")]
pub use crate::machine_raw::Machine;
#[cfg(feature = "x86-unicorn")]
pub use crate::machine_unicorn::Machine;

/// Integrates the X86 CPU emulator with the Windows OS support.
pub struct MachineX<Emu> {
    pub emu: Emu,
    pub memory: Memory,
    pub host: Box<dyn host::Host>,
    pub state: std::cell::UnsafeCell<HashMap<TypeId, Box<dyn Any>>>,
    pub external_dlls: Vec<String>,
}

impl<Emu> MachineX<Emu>
where
    MachineX<Emu>: System,
{
    /// Hackily make a null pointer, for use in tests when we know the pointer isn't needed.
    #[cfg(test)]
    pub fn null() -> &'static mut MachineX<Emu> {
        #[allow(invalid_value)]
        unsafe {
            std::mem::transmute(0usize)
        }
    }

    pub fn set_external_dlls(&mut self, dlls: Vec<String>) {
        self.external_dlls = dlls
            .into_iter()
            .map(|dll| kernel32::loader::normalize_module_name(&dll, self.host.module_extensions()))
            .collect();
    }

    pub fn set_audio(&mut self, enabled: bool) {
        winmm::get_state(self).audio_enabled = enabled;
    }

    pub fn break_on_startup(&mut self) {
        kernel32::get_state(self).break_on_startup = true;
    }

    /// Guest clipboard formats and their process-local allocation handles.
    ///
    /// This does not expose a host clipboard. An embedding application may
    /// inspect and copy the allocations after guest execution finishes.
    pub fn clipboard_handles(&self) -> Vec<(u32, u32)> {
        user32::get_state(self).clipboard.handles()
    }
}

impl System for Machine {
    fn mem(&self) -> memory::Mem<'_> {
        self.mem()
    }
    fn memory(&self) -> &Memory {
        &self.memory
    }
    fn memory_mut(&mut self) -> &mut Memory {
        &mut self.memory
    }

    fn charge_bulk_memory(&mut self, bytes: usize) -> bool {
        #[cfg(feature = "x86-emu")]
        {
            self.emu.x86.cpu_mut().charge_bulk_memory(bytes)
        }
        #[cfg(not(feature = "x86-emu"))]
        {
            let _ = bytes;
            true
        }
    }

    fn file_mapping_limits(&self) -> win32_system::memory::FileMappingLimits {
        #[cfg(feature = "x86-emu")]
        {
            self.limits().file_mappings
        }
        #[cfg(not(feature = "x86-emu"))]
        {
            win32_system::memory::FileMappingLimits::DEFAULT
        }
    }

    fn host(&self) -> &dyn host::Host {
        self.host.as_ref()
    }

    fn call_x86(
        &mut self,
        func: u32,
        args: Vec<u32>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = u32> + '_>> {
        Box::pin(self.call_x86(func, args))
    }

    #[cfg(feature = "x86-emu")]
    fn call_x86_cdecl(
        &mut self,
        func: u32,
        args: Vec<u32>,
    ) -> Option<std::pin::Pin<Box<dyn std::future::Future<Output = u32> + '_>>> {
        Some(Box::pin(Machine::call_x86_cdecl(self, func, args)))
    }

    #[cfg(feature = "x86-emu")]
    fn x86_registers(&self) -> Option<win32_system::X86Registers> {
        self.context_registers()
    }

    #[cfg(feature = "x86-emu")]
    fn set_x86_registers(&mut self, registers: &win32_system::X86Registers) -> bool {
        self.set_context_registers(registers)
    }

    fn stop_unsupported(&mut self, message: String) {
        #[cfg(feature = "x86-emu")]
        {
            self.stop_with_error(message);
        }
        #[cfg(not(feature = "x86-emu"))]
        {
            log::error!("{message}");
            // STATUS_NOT_IMPLEMENTED
            Machine::exit(self, 0xC000_0002);
        }
    }

    fn new_thread(&mut self, new_cpu: bool, stack_size: u32, start_addr: u32, args: &[u32]) -> u32 {
        Machine::new_thread_impl(self, new_cpu, stack_size, start_addr, args)
    }

    fn block(
        &mut self,
        wait: Option<u32>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + '_>> {
        Box::pin(Machine::block(self, wait))
    }

    fn unblock(&mut self) {
        #[cfg(feature = "x86-emu")]
        {
            self.unblock_all();
        }

        #[cfg(not(feature = "x86-emu"))]
        {
            todo!();
        }
    }

    fn sleep(&mut self, ms: u32) -> std::pin::Pin<Box<dyn Future<Output = ()> + '_>> {
        Box::pin(kernel32::Sleep(self, ms))
    }

    fn wait_for_events(
        &mut self,
        events: &[ArcEvent],
        wait_all: bool,
        wait: Wait,
    ) -> std::pin::Pin<Box<dyn Future<Output = WaitResult> + '_>> {
        Box::pin(kernel32::wait_for_events(
            self,
            events.into(),
            wait_all,
            wait,
        ))
    }

    fn wait_for_objects(
        &mut self,
        events: &[HANDLE<()>],
        wait_all: bool,
        wait: Wait,
    ) -> std::pin::Pin<Box<dyn Future<Output = WaitResult> + '_>> {
        let objects = {
            let state = kernel32::get_state(self);
            events
                .into_iter()
                .map(|handle| state.objects.get(*handle).unwrap().get_event().clone())
                .collect()
        };
        Box::pin(kernel32::wait_for_events(self, objects, wait_all, wait))
    }

    fn set_last_error(&self, err: ERROR) {
        kernel32::teb_mut(self).LastErrorValue = err.into();
    }

    fn get_symbol(&self, dll: &str, name: &str) -> u32 {
        kernel32::loader::get_symbol(self, dll, name)
    }

    fn get_resources(&self, module: HMODULE) -> Option<&[u8]> {
        let state = kernel32::get_state(self);
        let module = state.modules.get(&module)?;
        module.resources(self.mem())
    }

    fn get_thread_id(&self) -> u32 {
        kernel32::current_thread(self).to_raw()
    }

    fn exit(&mut self, status: u32) {
        Machine::exit(self, status);
    }
    fn exit_thread(&mut self, status: u32) {
        Machine::exit_thread(self, status);
    }

    fn state(&self, id: &TypeId, init: fn() -> Box<dyn std::any::Any>) -> &dyn Any {
        // Safety: we only ever insert into this hashmap, so existing references
        // to values remain valid even though here we mutate it.
        let state = unsafe { &mut *self.state.get() };
        if let Some(state) = state.get(id) {
            return state.as_ref();
        }
        let state = unsafe { &mut *self.state.get() };
        state.insert(id.clone(), init());
        state.get(id).unwrap().as_ref()
    }

    fn teb_addr(&self) -> u32 {
        self.teb_addr()
    }

    fn debug_break(&mut self) {
        Machine::debug_break(self);
    }

    fn resolve_dll(&self, filename: &str) -> DLLResolution {
        resolve_dll(&self.external_dlls, filename, self.host.module_extensions())
    }

    fn register_shims(&mut self, export_to_shim: &[(u32, &'static Shim)]) {
        for &(addr, shim) in export_to_shim {
            self.emu.shims.register(addr, Ok(shim));
        }
    }
}

/// Status of the machine/process.  Separate from CPU state because multiple threads
/// can be in different states.
#[derive(PartialEq, Eq, Default, Debug)]
pub enum Status {
    /// Running normally.
    #[default]
    Running,
    /// All threads are blocked awaiting results.
    Blocked,
    /// CPU error.
    Error {
        message: String,
        // TODO:
        // signal: u8
    },
    /// Hit a breakpoint.
    DebugBreak,
    /// Process exited.
    Exit(u32),
}

impl Status {
    pub fn is_running(&self) -> bool {
        matches!(self, Status::Running)
    }
}
