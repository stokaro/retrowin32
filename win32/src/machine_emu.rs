//! Implements Machine using retrowin32's x86 emulator as found in the x86/ directory.

use crate::{
    machine::{MachineX, Status},
    shims::Shims,
};
use builtin_kernel32 as kernel32;
use memory::{Extensions, ExtensionsMut, Mem, MemImpl};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
};
use win32_system::{
    dll::Handler,
    host,
    memory::{FileMappingLimits, Memory},
};
use win32_winapi::calling_convention::ABIReturn;

const PAGE_SIZE: usize = 4096;
pub const MIN_GUEST_MEMORY_BYTES: usize = 2 << 20;
pub const MAX_GUEST_MEMORY_BYTES: usize = 1 << 30;

/// Resource limits enforced by the x86 machine itself.
///
/// Frontends may impose smaller operation-specific limits. Keeping these
/// limits in the machine prevents a caller from accidentally running an
/// unbounded guest after it has selected the headless interpreter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MachineLimits {
    pub memory_bytes: usize,
    pub instructions: Option<usize>,
    pub host_calls: Option<usize>,
    /// Bytes touched by x86 string instructions, including every REP iteration.
    /// OS services such as `MapViewOfFile` charge their copies here as well.
    pub bulk_memory_bytes: Option<usize>,
    /// Bounds on unnamed file views. See [`FileMappingLimits`].
    pub file_mappings: FileMappingLimits,
}

/// A checked view of one call made by the guest.
///
/// The callback never receives the emulator's raw pointers.  This keeps host
/// adapters safe even when the guest supplies an invalid packet address.
pub struct GuestCall<'a> {
    machine: &'a mut Machine,
    stack_args: u32,
}

impl GuestCall<'_> {
    pub fn argument_u32(&self, index: usize) -> Result<u32, GuestMemoryError> {
        let byte_offset = index
            .checked_mul(std::mem::size_of::<u32>())
            .and_then(|offset| u32::try_from(offset).ok())
            .ok_or(GuestMemoryError::AddressOverflow)?;
        let address = self
            .stack_args
            .checked_add(byte_offset)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        self.read_u32(address)
    }

    pub fn read_u32(&self, address: u32) -> Result<u32, GuestMemoryError> {
        let bytes = self.read(address, std::mem::size_of::<u32>())?;
        Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
    }

    pub fn read(&self, address: u32, length: usize) -> Result<&[u8], GuestMemoryError> {
        let memory = self.machine.memory.mem();
        let end = checked_guest_range(memory.len(), address, length)?;
        Ok(memory.slice(address..end))
    }

    pub fn write(&mut self, address: u32, bytes: &[u8]) -> Result<(), GuestMemoryError> {
        let memory = self.machine.memory.mem();
        let end = checked_guest_range(memory.len(), address, bytes.len())?;
        memory
            .sub32_mut(address, end - address)
            .copy_from_slice(bytes);
        Ok(())
    }

    /// Call one cdecl guest callback before returning from the current host
    /// callback.
    ///
    /// The nested call uses the current guest thread and therefore preserves
    /// the suspended caller's stack and registers. Machine instruction,
    /// host-call, and bulk-memory limits continue to apply.
    pub fn call_cdecl(&mut self, function: u32, arguments: Vec<u32>) -> Result<u32, String> {
        self.machine
            .call_cdecl_from_host_callback(function, arguments)
    }
}

fn checked_guest_range(
    memory_length: u32,
    address: u32,
    length: usize,
) -> Result<u32, GuestMemoryError> {
    let length = u32::try_from(length).map_err(|_| GuestMemoryError::AddressOverflow)?;
    let end = address
        .checked_add(length)
        .ok_or(GuestMemoryError::AddressOverflow)?;
    if end > memory_length {
        return Err(GuestMemoryError::OutOfBounds {
            address,
            length,
            memory_length,
        });
    }
    Ok(end)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuestMemoryError {
    AddressOverflow,
    AllocationFailed {
        length: u32,
    },
    OutOfBounds {
        address: u32,
        length: u32,
        memory_length: u32,
    },
    /// A range to reserve is not page aligned, starts below the lowest
    /// usable address, or overlaps an existing mapping.
    RangeUnavailable {
        address: u32,
        length: u32,
    },
}

impl std::fmt::Display for GuestMemoryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AddressOverflow => formatter.write_str("guest address overflow"),
            Self::AllocationFailed { length } => {
                write!(formatter, "cannot allocate {length} bytes of guest memory")
            }
            Self::OutOfBounds {
                address,
                length,
                memory_length,
            } => write!(
                formatter,
                "guest range {address:#x}+{length:#x} exceeds memory size {memory_length:#x}"
            ),
            Self::RangeUnavailable { address, length } => write!(
                formatter,
                "guest range {address:#x}+{length:#x} cannot be reserved"
            ),
        }
    }
}

impl std::error::Error for GuestMemoryError {}

/// A safe host callback reached through a guest function pointer.
///
/// A guest callback may call the same host function again before its outer call
/// returns. Implementations therefore use shared state with explicit interior
/// mutability instead of relying on exclusive access to the callback itself.
pub trait GuestCallback {
    fn call(&self, call: GuestCall<'_>) -> Result<u32, String>;
}

impl<F> GuestCallback for F
where
    F: Fn(GuestCall<'_>) -> Result<u32, String>,
{
    fn call(&self, call: GuestCall<'_>) -> Result<u32, String> {
        self(call)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessInitError {
    NotInitialized,
    AlreadyInitialized,
    InvalidImageBase,
}

impl std::fmt::Display for ProcessInitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInitialized => formatter.write_str("guest process is not initialized"),
            Self::AlreadyInitialized => formatter.write_str("guest process already initialized"),
            Self::InvalidImageBase => formatter.write_str("program image base is not mapped"),
        }
    }
}

impl std::error::Error for ProcessInitError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskStartError {
    ProcessNotInitialized,
    TaskAlreadyRunning,
    NoGuestThread,
}

impl std::fmt::Display for TaskStartError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ProcessNotInitialized => formatter.write_str("guest process is not initialized"),
            Self::TaskAlreadyRunning => formatter.write_str("a guest task is already running"),
            Self::NoGuestThread => formatter.write_str("the guest has no initialized thread"),
        }
    }
}

impl std::error::Error for TaskStartError {}

impl Default for MachineLimits {
    fn default() -> Self {
        Self {
            memory_bytes: 256 << 20,
            instructions: None,
            host_calls: None,
            bulk_memory_bytes: None,
            file_mappings: FileMappingLimits::DEFAULT,
        }
    }
}

#[derive(Debug)]
pub enum MachineCreateError {
    MemorySize { bytes: usize, reason: &'static str },
    Allocation(std::collections::TryReserveError),
}

impl std::fmt::Display for MachineCreateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MemorySize { bytes, reason } => {
                write!(formatter, "invalid guest memory size {bytes}: {reason}")
            }
            Self::Allocation(error) => write!(formatter, "cannot allocate guest memory: {error}"),
        }
    }
}

impl std::error::Error for MachineCreateError {}

impl From<std::collections::TryReserveError> for MachineCreateError {
    fn from(error: std::collections::TryReserveError) -> Self {
        Self::Allocation(error)
    }
}

impl MachineLimits {
    fn validate(self) -> Result<Self, MachineCreateError> {
        let reason = if self.memory_bytes < MIN_GUEST_MEMORY_BYTES {
            Some("smaller than the minimum process address space")
        } else if self.memory_bytes > MAX_GUEST_MEMORY_BYTES {
            Some("larger than the maximum supported process address space")
        } else if self.memory_bytes % PAGE_SIZE != 0 {
            Some("not page aligned")
        } else {
            None
        };
        if let Some(reason) = reason {
            return Err(MachineCreateError::MemorySize {
                bytes: self.memory_bytes,
                reason,
            });
        }
        Ok(self)
    }
}

pub struct Emulator {
    pub status: Status,
    pub x86: x86::X86,
    pub shims: Shims,

    /// Places where we've patched out the instruction with an int3.
    /// The map values are the bytes from before the breakpoint.
    breakpoints: HashMap<u32, u8>,

    limits: MachineLimits,
    host_calls: usize,
    process_initialized: bool,
    callbacks: HashMap<u32, Rc<dyn GuestCallback>>,
    allowed_shims: Option<HashSet<String>>,
    task_running: bool,
    task_result: Option<Result<u32, String>>,
    completed_task_cpu: Option<usize>,
}

pub type Machine = MachineX<Emulator>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuestRegisters {
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
    pub esi: u32,
    pub edi: u32,
    pub esp: u32,
    pub ebp: u32,
    pub eip: u32,
}

/// Why a bounded pass over threads created by the guest stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackgroundRunState {
    /// No guest thread other than the completed foreground call can run.
    Idle,
    /// A guest thread is waiting for its host or a later guest event.
    Waiting,
    /// The caller's step budget was used while work remained.
    BudgetExhausted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackgroundRun {
    pub steps: usize,
    pub state: BackgroundRunState,
}

impl MachineX<Emulator> {
    pub fn new(host: Box<dyn host::Host>) -> Self {
        Self::with_limits(host, MachineLimits::default())
            .expect("the default machine limits must be valid")
    }

    pub fn with_limits(
        host: Box<dyn host::Host>,
        limits: MachineLimits,
    ) -> Result<Self, MachineCreateError> {
        let limits = limits.validate()?;
        let memory = Memory::new(MemImpl::try_new(limits.memory_bytes)?);
        let mut x86 = x86::X86::new();
        x86.set_bulk_memory_limit(limits.bulk_memory_bytes);

        Ok(Machine {
            emu: Emulator {
                status: Default::default(),
                x86,
                shims: Default::default(),
                breakpoints: Default::default(),
                limits,
                host_calls: 0,
                process_initialized: false,
                callbacks: HashMap::new(),
                allowed_shims: None,
                task_running: false,
                task_result: None,
                completed_task_cpu: None,
            },
            memory,
            host,
            state: Default::default(),
            external_dlls: Default::default(),
        })
    }

    pub fn mem(&self) -> Mem<'_> {
        self.memory.mem()
    }

    pub fn limits(&self) -> MachineLimits {
        self.emu.limits
    }

    pub fn host_call_count(&self) -> usize {
        self.emu.host_calls
    }

    pub fn instruction_count(&self) -> usize {
        self.emu.x86.instr_count
    }

    pub fn instruction_pointer(&self) -> Option<u32> {
        self.emu
            .x86
            .cpus
            .get(self.emu.x86.cur_cpu)
            .map(|cpu| cpu.regs.eip)
    }

    pub fn guest_registers(&self) -> Option<GuestRegisters> {
        let cpu = self.emu.x86.cpus.get(self.emu.x86.cur_cpu)?;
        Some(GuestRegisters {
            eax: cpu.regs.get32(x86::Register::EAX),
            ebx: cpu.regs.get32(x86::Register::EBX),
            ecx: cpu.regs.get32(x86::Register::ECX),
            edx: cpu.regs.get32(x86::Register::EDX),
            esi: cpu.regs.get32(x86::Register::ESI),
            edi: cpu.regs.get32(x86::Register::EDI),
            esp: cpu.regs.get32(x86::Register::ESP),
            ebp: cpu.regs.get32(x86::Register::EBP),
            eip: cpu.regs.eip,
        })
    }

    pub fn module_location(&self, address: u32) -> Option<(String, u32)> {
        kernel32::loader::module_location(self, address)
    }

    pub fn bulk_memory_work(&self) -> usize {
        self.emu.x86.bulk_memory_work()
    }

    /// Restrict guest Win32 calls to an explicit profile.
    ///
    /// The check happens before dispatch, so an imported but unsupported shim
    /// cannot reach an incomplete handler. Passing an empty iterator denies
    /// every Win32 service. Guest callbacks installed by the embedding host are
    /// independent of this profile.
    pub fn restrict_shims(&mut self, names: impl IntoIterator<Item = impl Into<String>>) {
        self.emu.allowed_shims = Some(names.into_iter().map(Into::into).collect());
    }

    pub fn start_exe(&mut self, cmdline: String, relocate: Option<Option<u32>>) {
        self.prepare_process(cmdline)
            .expect("start_exe requires an uninitialized machine");
        let exe_name = kernel32::get_state(self).cmdline.exe_name();

        let machine = self as *mut Machine;
        let cpu = self.emu.x86.new_cpu();
        cpu.call_async(Box::pin(async move {
            let machine: &mut MachineX<Emulator> = unsafe { &mut *machine };
            kernel32::loader::start_exe(machine, exe_name, relocate)
                .await
                .unwrap();
            0
        }));
    }

    /// Initialize the Windows process state without loading an executable.
    ///
    /// Portable DLL hosts use this before installing a guest callback and
    /// loading the module.  Initialization is deliberately one-shot.
    pub fn prepare_process(&mut self, cmdline: String) -> Result<(), ProcessInitError> {
        if self.emu.process_initialized {
            return Err(ProcessInitError::AlreadyInitialized);
        }

        // The process heap is also used for the PEB, TEBs, host-owned packets,
        // and callback stubs, so it must exist before a DLL can be loaded.
        self.memory.create_process_heap();
        let retrowin32_syscall = b"\x0f\x34\xc3"; // sysenter; ret
        kernel32::get_state(self).init_process(&self.memory, retrowin32_syscall, cmdline);
        self.emu.process_initialized = true;
        Ok(())
    }

    /// Name an embedding host's mapped guest program image as the process
    /// executable. `GetModuleHandleA(NULL)` and the guest PEB then expose the
    /// same base. The host owns the image bytes and must install them before
    /// loading DLLs; this method does not parse or grant access to a host file.
    pub fn set_program_image_base(&mut self, base: u32) -> Result<(), ProcessInitError> {
        if !self.emu.process_initialized {
            return Err(ProcessInitError::NotInitialized);
        }
        if kernel32::get_state(self).image_base != 0 {
            return Err(ProcessInitError::AlreadyInitialized);
        }
        if base < win32_system::memory::LOWEST_ADDRESS
            || !self
                .memory
                .mappings
                .vec()
                .iter()
                .any(|mapping| mapping.addr == base && mapping.size > 0)
        {
            return Err(ProcessInitError::InvalidImageBase);
        }
        kernel32::get_state(self).image_base = base;
        kernel32::peb_mut(self).ImageBaseAddress = base;
        Ok(())
    }

    /// Install a cdecl guest function that dispatches to a safe host callback.
    ///
    /// The returned 32-bit address can be stored as a function pointer in a
    /// guest ABI structure. The guest retains its arguments, as required by
    /// cdecl.
    pub fn install_cdecl_callback(
        &mut self,
        callback: impl GuestCallback + 'static,
    ) -> Result<u32, ProcessInitError> {
        self.install_callback(callback, None)
    }

    /// Install a stdcall guest function that dispatches to a safe host callback.
    ///
    /// The stub removes `argument_count` 32-bit arguments from the guest stack
    /// before returning. Use this for Win32 function pointers called by guest
    /// code; the callback receives the same checked [`GuestCall`] view as a
    /// cdecl callback.
    pub fn install_stdcall_callback(
        &mut self,
        argument_count: u8,
        callback: impl GuestCallback + 'static,
    ) -> Result<u32, ProcessInitError> {
        self.install_callback(callback, Some(u16::from(argument_count) * 4))
    }

    fn install_callback(
        &mut self,
        callback: impl GuestCallback + 'static,
        stack_cleanup: Option<u16>,
    ) -> Result<u32, ProcessInitError> {
        if !self.emu.process_initialized {
            return Err(ProcessInitError::NotInitialized);
        }

        let syscall = kernel32::loader::get_symbol(self, "retrowin32.dll", "retrowin32_syscall");
        let stub = self.memory.alloc(16);
        let mut bytes = [0u8; 16];
        bytes[..2].copy_from_slice(&[0xFF, 0x15]); // call dword ptr [absolute]
        bytes[2..6].copy_from_slice(&(stub + 12).to_le_bytes());
        match stack_cleanup {
            Some(byte_count) => {
                bytes[6] = 0xC2; // ret imm16, removing stdcall arguments
                bytes[7..9].copy_from_slice(&byte_count.to_le_bytes());
            }
            None => bytes[6] = 0xC3, // ret, leaving cdecl arguments to the caller
        }
        bytes[12..16].copy_from_slice(&syscall.to_le_bytes());
        self.memory
            .mem()
            .sub32_mut(stub, bytes.len() as u32)
            .copy_from_slice(&bytes);
        self.memory
            .labels
            .insert(stub, "host guest callback".into());
        self.emu.callbacks.insert(stub, Rc::new(callback));
        Ok(stub)
    }

    /// Begin loading a DLL and running its process-attach entry point.
    ///
    /// Drive the machine with [`Machine::run`] until it stops, then retrieve
    /// the module handle with [`Machine::take_task_result`].
    pub fn start_load_dll(&mut self, module_name: String) -> Result<(), TaskStartError> {
        self.start_task()?;
        if self.emu.x86.cpus.is_empty() {
            self.emu.x86.new_cpu();
            self.new_thread_impl(false, 1 << 20, 0, &[]);
        }

        let machine = self as *mut Machine;
        self.emu.x86.cpu_mut().call_async(Box::pin(async move {
            let machine = unsafe { &mut *machine };
            let result = kernel32::loader::load_dll(machine, &module_name)
                .await
                .map(|module| module.to_raw())
                .map_err(|error| error.to_string());
            machine.finish_task(result);
            0xFFFF_FFF0
        }));
        Ok(())
    }

    /// Begin running a DLL's process-detach entry point and unregister it.
    ///
    /// Drive the machine with [`Machine::run`] until it stops, then retrieve
    /// the detached module handle with [`Machine::take_task_result`]. The
    /// image remains mapped until the machine is discarded.
    pub fn start_unload_dll(&mut self, module_name: String) -> Result<(), TaskStartError> {
        self.start_task()?;
        if self.emu.x86.cpus.is_empty() {
            self.emu.task_running = false;
            return Err(TaskStartError::NoGuestThread);
        }

        let machine = self as *mut Machine;
        self.emu.x86.cpu_mut().call_async(Box::pin(async move {
            let machine = unsafe { &mut *machine };
            let result = kernel32::loader::unload_dll(machine, &module_name)
                .await
                .map(|module| module.to_raw())
                .map_err(|error| error.to_string());
            machine.finish_task(result);
            0xFFFF_FFF0
        }));
        Ok(())
    }

    /// Begin one call to a guest cdecl function.
    pub fn start_guest_call(
        &mut self,
        function: u32,
        arguments: Vec<u32>,
    ) -> Result<(), TaskStartError> {
        self.start_guest_call_with_convention(function, arguments, true)
    }

    /// Begin one call to a guest stdcall function.
    ///
    /// The guest callee removes its arguments from the stack. Drive the
    /// machine with [`Machine::run`] and read the result with
    /// [`Machine::take_task_result`], as for [`Machine::start_guest_call`].
    pub fn start_guest_stdcall(
        &mut self,
        function: u32,
        arguments: Vec<u32>,
    ) -> Result<(), TaskStartError> {
        self.start_guest_call_with_convention(function, arguments, false)
    }

    fn start_guest_call_with_convention(
        &mut self,
        function: u32,
        arguments: Vec<u32>,
        caller_cleans_stack: bool,
    ) -> Result<(), TaskStartError> {
        self.start_task()?;
        if self.emu.x86.cpus.is_empty() {
            self.emu.task_running = false;
            return Err(TaskStartError::NoGuestThread);
        }

        let machine = self as *mut Machine;
        self.emu.x86.cpu_mut().call_async(Box::pin(async move {
            let machine = unsafe { &mut *machine };
            let value = if caller_cleans_stack {
                machine.call_x86_cdecl(function, arguments).await
            } else {
                machine.call_x86(function, arguments).await
            };
            machine.finish_task(Ok(value));
            0xFFFF_FFF0
        }));
        Ok(())
    }

    fn call_cdecl_from_host_callback(
        &mut self,
        function: u32,
        arguments: Vec<u32>,
    ) -> Result<u32, String> {
        if function == 0 {
            return Err("nested guest callback address is null".into());
        }
        let resume = self.emu.x86.cpu().regs.eip;
        let result = Rc::new(Cell::new(None));
        let completed = Rc::clone(&result);
        let machine = self as *mut Machine;
        self.emu.x86.cpu_mut().call_async(Box::pin(async move {
            // SAFETY: this future is polled only by the same machine before
            // `call_cdecl_from_host_callback` returns.
            let machine = unsafe { &mut *machine };
            let value = machine.call_x86_cdecl(function, arguments).await;
            completed.set(Some(value));
            resume
        }));

        while result.get().is_none() {
            if !self.run() {
                return Err(format!(
                    "nested guest callback stopped: status={:?}",
                    self.emu.status
                ));
            }
        }
        result
            .get()
            .ok_or_else(|| "nested guest callback did not return".into())
    }

    pub fn export_address(&self, module: &str, name: &str) -> Option<u32> {
        kernel32::loader::find_symbol(self, module, name)
    }

    pub fn module_image_range(&self, module: &str) -> Option<std::ops::Range<u32>> {
        kernel32::loader::find_module_range(self, module)
    }

    pub fn take_task_result(&mut self) -> Option<Result<u32, String>> {
        let result = self.emu.task_result.take()?;
        self.emu.status = Status::Running;
        Some(result)
    }

    /// Run guest-created threads after a foreground task has returned.
    ///
    /// The completed call's CPU has no pending async continuation. Temporarily
    /// park it so the scheduler cannot execute its return sentinel as code.
    /// The CPU is restored before the next foreground task. Callers must bound
    /// each pass and may inspect host events between passes.
    pub fn run_background(&mut self, max_steps: usize) -> Result<BackgroundRun, String> {
        if self.emu.task_running || self.emu.task_result.is_some() {
            return Err("finish and take the foreground task result first".into());
        }
        if !self.emu.status.is_running() {
            return Err(format!("machine is not running: {:?}", self.emu.status));
        }
        let foreground = self
            .emu
            .completed_task_cpu
            .ok_or_else(|| "no completed foreground task".to_string())?;
        let Some(cpu) = self.emu.x86.cpus.get_mut(foreground) else {
            return Err("completed foreground CPU is missing".into());
        };
        let old_state = std::mem::replace(&mut cpu.state, x86::CPUState::Free);
        let mut steps = 0;
        let mut state = BackgroundRunState::BudgetExhausted;
        while steps < max_steps {
            if !self
                .emu
                .x86
                .cpus
                .iter()
                .enumerate()
                .any(|(index, cpu)| index != foreground && cpu.state != x86::CPUState::Free)
            {
                state = BackgroundRunState::Idle;
                break;
            }
            let running = self.run();
            steps += 1;
            if !running {
                if matches!(self.emu.status, Status::Blocked) {
                    state = BackgroundRunState::Waiting;
                }
                break;
            }
        }
        self.emu.x86.cpus[foreground].state = old_state;
        self.emu.x86.cur_cpu = foreground;
        if matches!(self.emu.status, Status::Blocked) {
            self.emu.status = Status::Running;
        }
        if !self.emu.status.is_running() {
            return Err(format!(
                "background guest execution stopped: {:?}",
                self.emu.status
            ));
        }
        Ok(BackgroundRun { steps, state })
    }

    pub fn allocate_guest_bytes(&self, bytes: &[u8]) -> Result<u32, GuestMemoryError> {
        let size = u32::try_from(bytes.len()).map_err(|_| GuestMemoryError::AddressOverflow)?;
        let address = self.memory.alloc(size.max(1));
        if address == 0 {
            return Err(GuestMemoryError::AllocationFailed { length: size });
        }
        if !bytes.is_empty() {
            self.memory
                .mem()
                .sub32_mut(address, size)
                .copy_from_slice(bytes);
        }
        Ok(address)
    }

    /// Keep the guest's allocators out of `length` bytes at `address`.
    ///
    /// The range becomes a mapping that no guest service allocates from or
    /// frees, so heaps, stacks, file views and relocated DLLs go elsewhere. A
    /// DLL whose preferred base lies outside every reservation can still load
    /// there, which lets a host keep a small allocation budget at the bottom
    /// of a larger address space. A reservation does not stop guest code from
    /// reading or writing the range, since guest memory is one flat buffer,
    /// and guest queries report it like any other allocation.
    pub fn reserve_guest_range(
        &mut self,
        address: u32,
        length: u32,
    ) -> Result<(), GuestMemoryError> {
        let page = PAGE_SIZE as u32;
        let end = address
            .checked_add(length)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if end > self.memory.len() {
            return Err(GuestMemoryError::OutOfBounds {
                address,
                length,
                memory_length: self.memory.len(),
            });
        }
        if length == 0
            || address % page != 0
            || length % page != 0
            || address < win32_system::memory::LOWEST_ADDRESS
            || !self.memory.mappings.is_free(address, length)
        {
            return Err(GuestMemoryError::RangeUnavailable { address, length });
        }
        self.memory
            .mappings
            .add_plain(address, length, "reserved by the host".into());
        Ok(())
    }

    /// Reserve zeroed guest memory outside the process heap for a large host
    /// buffer. The mapping remains owned by this machine until it is dropped.
    pub fn allocate_guest_mapping(&mut self, length: usize) -> Result<u32, GuestMemoryError> {
        let size = u32::try_from(length).map_err(|_| GuestMemoryError::AddressOverflow)?;
        if size == 0 || size > 32 << 20 {
            return Err(GuestMemoryError::AllocationFailed { length: size });
        }
        let rounded = size
            .checked_add(PAGE_SIZE as u32 - 1)
            .ok_or(GuestMemoryError::AddressOverflow)?
            & !(PAGE_SIZE as u32 - 1);
        let address = self.memory.mappings.find_space(rounded);
        let end = address
            .checked_add(rounded)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if end > self.memory.len() {
            return Err(GuestMemoryError::OutOfBounds {
                address,
                length: rounded,
                memory_length: self.memory.len(),
            });
        }
        self.memory.mappings.alloc(
            self.memory.imp.mem(),
            rounded,
            "embedding guest buffer".into(),
        );
        self.memory.imp.mem().sub32_mut(address, rounded).fill(0);
        Ok(address)
    }

    pub fn read_guest_bytes(
        &self,
        address: u32,
        length: usize,
    ) -> Result<Vec<u8>, GuestMemoryError> {
        let memory = self.memory.mem();
        let end = checked_guest_range(memory.len(), address, length)?;
        Ok(memory.slice(address..end).to_vec())
    }

    /// Size of a live allocation in the guest process heap.
    pub fn guest_allocation_size(&self, address: u32) -> Option<usize> {
        self.memory
            .process_heap
            .size(self.memory.mem(), address)
            .map(|size| size as usize)
    }

    /// Replace bytes in an already allocated guest range.
    ///
    /// Portable DLL hosts use this to reuse bounded ABI packets between guest
    /// calls instead of leaking one guest allocation per invocation.
    pub fn write_guest_bytes(&self, address: u32, bytes: &[u8]) -> Result<(), GuestMemoryError> {
        let memory = self.memory.mem();
        let end = checked_guest_range(memory.len(), address, bytes.len())?;
        memory
            .sub32_mut(address, end - address)
            .copy_from_slice(bytes);
        Ok(())
    }

    fn start_task(&mut self) -> Result<(), TaskStartError> {
        if !self.emu.process_initialized {
            return Err(TaskStartError::ProcessNotInitialized);
        }
        if self.emu.task_running || self.emu.task_result.is_some() {
            return Err(TaskStartError::TaskAlreadyRunning);
        }
        self.emu.status = Status::Running;
        self.emu.task_running = true;
        Ok(())
    }

    fn finish_task(&mut self, result: Result<u32, String>) {
        self.emu.task_running = false;
        self.emu.task_result = Some(result);
        self.emu.completed_task_cpu = Some(self.emu.x86.cur_cpu);
        self.emu.status = Status::Blocked;
    }

    pub fn single_step(&mut self) {
        self.emu.x86.single_step_next_block(self.memory.mem());
        self.run();
    }

    pub fn block(&mut self, wait: Option<u32>) -> impl std::future::Future<Output = ()> {
        self.emu.x86.cpu_mut().block(wait)
    }

    pub fn unblock_all(&mut self) {
        for cpu in self.emu.x86.cpus.iter_mut() {
            if matches!(
                cpu.state,
                x86::CPUState::Blocked(_) | x86::CPUState::DebugBreak
            ) {
                cpu.state = x86::CPUState::Running;
                self.emu.status = Status::Running;
            }
        }
    }

    pub fn unblock(&mut self) {
        let cpu = self.emu.x86.cpu_mut();
        if matches!(
            cpu.state,
            x86::CPUState::Blocked(_) | x86::CPUState::DebugBreak
        ) {
            cpu.state = x86::CPUState::Running;
            self.emu.status = Status::Running;
        }
    }

    pub fn run(&mut self) -> bool {
        if !self.emu.status.is_running() {
            return false;
        }
        if self.limit_reached() {
            return false;
        }
        if !self.emu.x86.schedule() {
            self.emu.status = Status::Error {
                message: "guest has no runnable CPU".into(),
            };
            return false;
        }
        match &self.emu.x86.cpu().state {
            x86::CPUState::Running => self.execute_block(),
            x86::CPUState::SysCall => self.syscall(),
            x86::CPUState::Blocked(wait) => {
                let wait = *wait;
                if self.host.block(wait) {
                    self.unblock();
                } else {
                    self.emu.status = Status::Blocked;
                }
            }
            x86::CPUState::Error(message) => {
                self.emu.status = Status::Error {
                    message: message.clone(),
                };
            }
            x86::CPUState::DebugBreak => {
                self.emu.status = Status::DebugBreak;
            }
            state => {
                self.emu.status = Status::Error {
                    message: format!("unsupported CPU state: {state:?}"),
                };
            }
        }
        if self.emu.status.is_running() {
            self.limit_reached();
        }
        self.emu.status.is_running()
    }

    fn limit_reached(&mut self) -> bool {
        let exceeded = if self
            .emu
            .limits
            .instructions
            .is_some_and(|limit| self.emu.x86.instr_count >= limit)
        {
            Some(format!(
                "guest instruction limit reached at {}",
                self.emu.x86.instr_count
            ))
        } else {
            None
        };
        if let Some(message) = exceeded {
            self.emu.status = Status::Error { message };
            true
        } else {
            false
        }
    }

    fn execute_block(&mut self) {
        self.emu.x86.execute_block(self.memory.mem())
    }

    /// Update registers after a syscall; shared by sync and async codepaths.
    fn post_syscall(&mut self, ret: ABIReturn) {
        // In addition to passing return values, we attempt to clear other registers
        // to make execution traces easier to match.

        let regs = &mut self.emu.x86.cpu_mut().regs;
        match ret {
            ABIReturn::U32(ret) => {
                regs.set32(x86::Register::EAX, ret);
                regs.set32(x86::Register::ECX, 0);
                regs.set32(x86::Register::EDX, 0);
                // EBX: callee-saved
            }
            ABIReturn::U64(ret) => {
                regs.set32(x86::Register::EAX, ret as u32);
                regs.set32(x86::Register::ECX, 0);
                regs.set32(x86::Register::EDX, (ret >> 32) as u32);
                // EBX: callee-saved
            }
            ABIReturn::F64(ret) => {
                regs.set32(x86::Register::EAX, 0);
                regs.set32(x86::Register::ECX, 0);
                regs.set32(x86::Register::EDX, 0);
                // EBX: callee-saved
                self.emu.x86.cpu_mut().fpu.push(ret);
            }
        }
    }

    fn syscall(&mut self) {
        if self
            .emu
            .limits
            .host_calls
            .is_some_and(|limit| self.emu.host_calls >= limit)
        {
            self.emu.status = Status::Error {
                message: format!("guest host-call limit reached at {}", self.emu.host_calls),
            };
            return;
        }
        self.emu.host_calls = self.emu.host_calls.saturating_add(1);
        self.emu.x86.cpu_mut().state = x86::CPUState::Running;

        // See doc/shims.md for the state of the stack when we get here.

        // stack[0] is the return address within the shim DLL, after the call instruction.
        // The 'call retrowin32_syscall' instruction is ff15+addr, for 6 bytes.
        // Subtract to find the address of the shim function.
        let esp = self.emu.x86.cpu().regs.get32(x86::Register::ESP);
        let return_address = match self.read_guest_bytes(esp, std::mem::size_of::<u32>()) {
            Ok(bytes) => u32::from_le_bytes(bytes.try_into().expect("four bytes")),
            Err(error) => {
                self.emu.status = Status::Error {
                    message: format!("invalid Win32 stack: {error}"),
                };
                return;
            }
        };
        let call_len = 6;
        let Some(shim_addr) = return_address.checked_sub(call_len) else {
            self.emu.status = Status::Error {
                message: format!("invalid Win32 shim return address: {return_address:#010x}"),
            };
            return;
        };
        let Some(stack_args) = esp.checked_add(8) else {
            self.emu.status = Status::Error {
                message: format!("invalid Win32 stack argument address at {esp:#010x}"),
            };
            return;
        };

        if let Some(callback) = self.emu.callbacks.get(&shim_addr).cloned() {
            let result = callback.call(GuestCall {
                machine: self,
                stack_args,
            });
            match result {
                Ok(value) => self.post_syscall(ABIReturn::U32(value)),
                Err(message) => {
                    self.emu.status = Status::Error {
                        message: format!("guest callback failed: {message}"),
                    };
                }
            }
            return;
        }

        let shim = match self.emu.shims.get(shim_addr) {
            Some(Ok(shim)) => shim,
            Some(Err(name)) => {
                self.emu.status = Status::Error {
                    message: format!("unsupported Win32 service: {name}"),
                };
                return;
            }
            None => {
                self.emu.status = Status::Error {
                    message: format!("unsupported Win32 import reference at {shim_addr:#010x}"),
                };
                return;
            }
        };
        if self
            .emu
            .allowed_shims
            .as_ref()
            .is_some_and(|allowed| !allowed.contains(shim.name))
        {
            self.emu.status = Status::Error {
                message: format!("unsupported Win32 service: {}", shim.name),
            };
            return;
        }

        match shim.func {
            Handler::Sync(func) => {
                let ret = unsafe { func(self, stack_args) };
                self.post_syscall(ret);
            }

            Handler::Async(func) => {
                let return_address = self.emu.x86.cpu().regs.eip;
                let machine: *mut Machine = self as *mut _;
                let future = Box::pin(async move {
                    let machine = unsafe { &mut *machine };
                    let ret = unsafe { func(machine, stack_args) }.await;
                    machine.post_syscall(ret);
                    return_address
                });
                self.emu.x86.cpu_mut().call_async(future);
            }
        }
    }

    pub async fn call_x86(&mut self, func: u32, args: Vec<u32>) -> u32 {
        self.emu
            .x86
            .cpu_mut()
            .call_x86(self.memory.mem(), func, args)
            .await
    }

    pub async fn call_x86_cdecl(&mut self, func: u32, args: Vec<u32>) -> u32 {
        self.emu
            .x86
            .cpu_mut()
            .call_x86_cdecl(self.memory.mem(), func, args)
            .await
    }

    pub fn dump_state(&self, eip_offset: usize) {
        let cpu = self.emu.x86.cpu();
        x86::debug::dump_state(cpu, self.mem(), &self.memory.labels, eip_offset);
        println!("stack:");
        x86::debug::dump_stack(cpu, self.mem());
        x86::debug::dump_fpu_state(cpu);
    }

    /// Print a one-line trace of the current CPU state, intended for matching across emulator backends.
    pub fn print_trace(&self) {
        let regs = &self.emu.x86.cpu().regs;
        print!(
            "@{eip:x}\n  eax:{eax:x} ebx:{ebx:x} ecx:{ecx:x} edx:{edx:x} esi:{esi:x} edi:{edi:x} esp:{esp:x} ebp:{ebp:x}",
            eip = regs.eip,
            eax = regs.get32(x86::Register::EAX),
            ebx = regs.get32(x86::Register::EBX),
            ecx = regs.get32(x86::Register::ECX),
            edx = regs.get32(x86::Register::EDX),
            esi = regs.get32(x86::Register::ESI),
            edi = regs.get32(x86::Register::EDI),
            esp = regs.get32(x86::Register::ESP),
            ebp = regs.get32(x86::Register::EBP),
        );
        let st_top = self.emu.x86.cpu().fpu.st_top;
        if st_top != 8 {
            print!(" st_top:{st_top:x}");
        }
        println!();
    }

    /// Patch in an int3 over the instruction at that addr, backing up the current one.
    pub fn add_breakpoint(&mut self, addr: u32) -> bool {
        assert!(addr != 0);
        match self.emu.breakpoints.entry(addr) {
            std::collections::hash_map::Entry::Occupied(_) => false,
            std::collections::hash_map::Entry::Vacant(entry) => {
                let mem = self.memory.mem();
                entry.insert(mem.get_pod::<u8>(addr));
                mem.put_pod::<u8>(addr, 0xcc); // int3
                self.emu.x86.icache.clear_cache(addr);
                true
            }
        }
    }

    /// Undo an add_breakpoint().
    pub fn clear_breakpoint(&mut self, addr: u32) -> bool {
        match self.emu.breakpoints.remove(&addr) {
            Some(prev) => {
                self.emu.x86.icache.clear_cache(addr);
                self.mem().put_pod::<u8>(addr, prev);
                true
            }
            None => {
                log::warn!("clear_breakpoint({addr:x}) not set");
                false
            }
        }
    }

    pub fn teb_addr(&self) -> u32 {
        self.emu.x86.cpu().regs.fs_addr
    }

    /// Registers of the current guest thread, in `CONTEXT` terms.
    pub fn context_registers(&self) -> Option<win32_system::X86Registers> {
        use x86::Register::*;
        let cpu = self.emu.x86.cpus.get(self.emu.x86.cur_cpu)?;
        let regs = &cpu.regs;
        Some(win32_system::X86Registers {
            eax: regs.get32(EAX),
            ecx: regs.get32(ECX),
            edx: regs.get32(EDX),
            ebx: regs.get32(EBX),
            esp: regs.get32(ESP),
            ebp: regs.get32(EBP),
            esi: regs.get32(ESI),
            edi: regs.get32(EDI),
            eip: regs.eip,
            eflags: cpu.flags.bits(),
            cs: regs.get16(CS),
            ss: regs.get16(SS),
            ds: regs.get16(DS),
            es: regs.get16(ES),
            fs: regs.get16(FS),
            gs: regs.get16(GS),
        })
    }

    /// Set the general registers, stack pointer and flags of the current
    /// guest thread. The instruction pointer and selectors are unchanged.
    pub fn set_context_registers(&mut self, registers: &win32_system::X86Registers) -> bool {
        use x86::Register::*;
        let Some(cpu) = self.emu.x86.cpus.get_mut(self.emu.x86.cur_cpu) else {
            return false;
        };
        for (register, value) in [
            (EAX, registers.eax),
            (ECX, registers.ecx),
            (EDX, registers.edx),
            (EBX, registers.ebx),
            (ESP, registers.esp),
            (EBP, registers.ebp),
            (ESI, registers.esi),
            (EDI, registers.edi),
        ] {
            cpu.regs.set32(register, value);
        }
        cpu.flags = x86::Flags::from_bits_truncate(registers.eflags);
        true
    }

    /// Stop the guest with a stable error, as for any other unsupported
    /// guest operation.
    pub fn stop_with_error(&mut self, message: String) {
        self.emu.status = Status::Error { message };
    }

    pub fn new_thread_impl(
        &mut self,
        new_cpu: bool,
        stack_size: u32,
        start_addr: u32,
        args: &[u32],
    ) -> u32 {
        let thread = kernel32::create_thread(self, stack_size);
        let cpu = if new_cpu {
            self.emu.x86.new_cpu()
        } else {
            self.emu.x86.cpu_mut()
        };
        cpu.regs.set32(x86::Register::ESP, thread.stack_pointer);
        cpu.regs.set32(x86::Register::EBP, thread.stack_pointer);
        cpu.regs.fs_addr = thread.thread.teb;

        // Push the args in reverse order.
        // TODO: deduplicate this with call_x86 logic.
        for &arg in args.iter().rev() {
            x86::ops::push(cpu, self.memory.mem(), arg);
        }
        // Put a return address here so we crash more obviously if the thread
        // returns; in practice, it should be retrowin32_thread_main which
        // stops the thread first.
        x86::ops::push(cpu, self.memory.mem(), 0);
        cpu.regs.eip = start_addr;

        thread.thread.handle.to_raw()
    }

    pub fn exit_thread(&mut self, status: u32) {
        if self.emu.x86.cur_cpu == 0 {
            panic!("ExitThread called on main thread");
        }

        let handle = kernel32::current_thread(self).to_raw();
        let terminated = {
            let state = kernel32::get_state(self);
            match state.objects.get_raw(handle) {
                Some(kernel32::KernelObject::Thread(thread)) => Some(thread.terminated.clone()),
                _ => None,
            }
        };
        if let Some(terminated) = terminated {
            terminated.signal();
            // A guest waiting on this handle must run again to observe the
            // signal. No host wakeup is involved for emulator-owned threads.
            self.unblock_all();
        }

        log::warn!(
            "thread on cpu {id} exiting with code {code}",
            code = status,
            id = self.emu.x86.cur_cpu
        );

        self.emu.x86.cpu_mut().state = x86::CPUState::Free;
    }

    pub fn exit(&mut self, exit_code: u32) {
        self.emu.status = Status::Exit(exit_code);
    }

    pub fn debug_break(&mut self) {
        self.emu.x86.cpu_mut().state = x86::CPUState::DebugBreak;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use builtin_user32 as user32;
    use memory::ExtensionsMut;
    use win32_system::{System, dll::Shim};
    use win32_winapi::HMODULE;
    use x86::Register;

    mod exceptions;
    mod file_views;
    mod formatted_output;

    fn call_shim(machine: &mut Machine, shim: &'static Shim, args: &[u32]) -> u32 {
        let address = 0x20_000;
        machine.emu.shims.register(address, Ok(shim));
        for (index, value) in args.iter().enumerate() {
            machine
                .mem()
                .put_pod::<u32>(0x1_0008 + index as u32 * 4, *value);
        }
        prime_syscall(machine, address);
        assert!(machine.run());
        let cpu = machine.emu.x86.cpu_mut();
        let value = cpu.regs.get32(Register::EAX);
        if matches!(cpu.state, x86::CPUState::Running) {
            cpu.state = x86::CPUState::Free;
        }
        value
    }

    unsafe fn test_shim(_sys: &mut dyn System, _stack_args: u32) -> ABIReturn {
        42u32.into()
    }

    static TEST_SHIM: Shim = Shim {
        name: "TestShim",
        func: Handler::Sync(test_shim),
    };

    fn prime_syscall(machine: &mut Machine, shim_addr: u32) {
        let stack = 0x1_0000;
        machine.memory.mem().put_pod::<u32>(stack, shim_addr + 6);
        let cpu = machine.emu.x86.new_cpu();
        cpu.regs.set32(Register::ESP, stack);
        cpu.state = x86::CPUState::SysCall;
    }

    #[derive(Default)]
    struct NoHost {
        module_extensions: Vec<String>,
        module_fixture: bool,
        /// External DLLs that `open` serves by file name.
        modules: Vec<(&'static str, Vec<u8>)>,
        console_input: Option<Rc<std::cell::RefCell<Vec<[u8; 20]>>>>,
        console_read: Option<Rc<std::cell::RefCell<std::collections::VecDeque<[u8; 20]>>>>,
        block_result: Option<bool>,
    }

    struct TestFile(std::io::Cursor<Vec<u8>>);

    impl std::io::Read for TestFile {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl std::io::Write for TestFile {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }

    impl std::io::Seek for TestFile {
        fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(pos)
        }
    }

    impl host::File for TestFile {
        fn stat(&self) -> Result<host::Stat, host::ERROR> {
            Ok(host::Stat {
                kind: host::StatKind::File,
                size: self.0.get_ref().len() as u64,
                atime: 0,
                ctime: 0,
                mtime: 0,
            })
        }

        fn set_len(&self, _len: u64) -> Result<(), host::ERROR> {
            unreachable!()
        }
    }

    impl host::FileSystem for NoHost {
        fn current_dir(&self) -> Result<host::WindowsPathBuf, host::ERROR> {
            unreachable!()
        }

        fn open(
            &self,
            path: &host::WindowsPath,
            _options: host::FileOptions,
        ) -> Result<Box<dyn host::File>, host::ERROR> {
            if let Some((_, bytes)) = self
                .modules
                .iter()
                .find(|(name, _)| path.file_name() == Some(name.as_bytes()))
            {
                return Ok(Box::new(TestFile(std::io::Cursor::new(bytes.clone()))));
            }
            let bytes = if self.module_fixture {
                if path.file_name() != Some(b"probe.widget") {
                    return Err(host::ERROR::FILE_NOT_FOUND);
                }
                builtin_retrowin32_test::DLL.raw.to_vec()
            } else {
                vec![0; 16]
            };
            Ok(Box::new(TestFile(std::io::Cursor::new(bytes))))
        }

        fn stat(&self, _path: &host::WindowsPath) -> Result<host::Stat, host::ERROR> {
            unreachable!()
        }

        fn read_dir(
            &self,
            _path: &host::WindowsPath,
        ) -> Result<Box<dyn host::ReadDir>, host::ERROR> {
            unreachable!()
        }

        fn create_dir(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
            unreachable!()
        }

        fn remove_file(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
            unreachable!()
        }

        fn remove_dir(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
            unreachable!()
        }
    }

    impl host::Host for NoHost {
        fn read_console_input_a(&self, max_records: u32) -> Result<Vec<[u8; 20]>, host::ERROR> {
            let Some(queue) = &self.console_read else {
                return Err(host::ERROR::NOT_SUPPORTED);
            };
            let mut queue = queue.borrow_mut();
            if queue.is_empty() {
                return Err(host::ERROR::NOT_SUPPORTED);
            }
            let count = queue.len().min(max_records as usize);
            Ok(queue.drain(..count).collect())
        }

        fn write_console_input(&self, records: &[[u8; 20]]) -> Result<u32, host::ERROR> {
            let Some(queue) = &self.console_input else {
                return Err(host::ERROR::NOT_SUPPORTED);
            };
            queue.borrow_mut().extend_from_slice(records);
            Ok(records.len() as u32)
        }

        fn module_extensions(&self) -> &[String] {
            &self.module_extensions
        }

        fn exit(&self, _status: u32) {
            unreachable!()
        }

        fn ticks(&self) -> u32 {
            unreachable!()
        }

        fn system_time(&self) -> chrono::DateTime<chrono::FixedOffset> {
            unreachable!()
        }

        fn get_message(&self) -> Option<host::Message> {
            unreachable!()
        }

        fn block(&self, _wait: Option<u32>) -> bool {
            self.block_result.expect("unexpected host block in test")
        }

        fn stdout(&self, _buf: &[u8]) {
            unreachable!()
        }

        fn create_window(&self, _hwnd: u32) -> Box<dyn host::Window> {
            unreachable!()
        }

        fn create_surface(
            &self,
            _hwnd: u32,
            _opts: &host::SurfaceOptions,
        ) -> Box<dyn host::Surface> {
            unreachable!()
        }

        fn init_audio(
            &self,
            _sample_rate: u32,
            _callback: host::AudioCallback,
        ) -> Box<dyn host::Audio> {
            unreachable!()
        }
    }

    #[test]
    fn embedding_program_image_base_updates_get_module_handle_and_peb() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        assert_eq!(
            machine.set_program_image_base(0x20_0000),
            Err(ProcessInitError::NotInitialized)
        );
        machine.prepare_process("probe.exe".into()).unwrap();
        assert_eq!(
            machine.set_program_image_base(0),
            Err(ProcessInitError::InvalidImageBase)
        );
        assert_eq!(
            machine.set_program_image_base(0x20_0000),
            Err(ProcessInitError::InvalidImageBase)
        );
        let base = machine.allocate_guest_mapping(4096).unwrap();
        machine.set_program_image_base(base).unwrap();
        assert_eq!(kernel32::get_state(&machine).image_base, base);
        assert_eq!(kernel32::peb_mut(&machine).ImageBaseAddress, base);
        assert_eq!(
            machine.set_program_image_base(base),
            Err(ProcessInitError::AlreadyInitialized)
        );
        let shim = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "GetModuleHandleA")
            .unwrap();
        machine.emu.shims.register(0x20_000, Ok(shim));
        machine.memory.mem().put_pod::<u32>(0x1_0008, 0);
        prime_syscall(&mut machine, 0x20_000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), base);
    }

    #[test]
    fn is_bad_code_ptr_checks_guest_read_access() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let base = machine.allocate_guest_mapping(4096).unwrap();
        let shim = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "IsBadCodePtr")
            .unwrap();
        machine.emu.shims.register(0x20_000, Ok(shim));
        for (addr, bad) in [
            (0, true),
            (0xffff, true),
            (base, false),
            (base + 4095, false),
            (base + 4096, true),
            (machine.memory.len(), true),
            (u32::MAX, true),
        ] {
            machine.memory.mem().put_pod::<u32>(0x1_0008, addr);
            prime_syscall(&mut machine, 0x20_000);
            assert!(machine.run());
            assert_eq!(
                machine.emu.x86.cpu().regs.get32(Register::EAX) != 0,
                bad,
                "{addr:#x}"
            );
        }
    }

    #[test]
    fn is_bad_read_ptr_checks_every_byte_in_the_range() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let base = machine.allocate_guest_mapping(4096).unwrap();
        let shim = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "IsBadReadPtr")
            .unwrap();
        machine.emu.shims.register(0x20_000, Ok(shim));
        for (addr, size, bad) in [
            (0, 0, false),
            (0, 1, true),
            (base, 4096, false),
            (base + 4095, 2, true),
            (base + 4096, 0, false),
            (base, u32::MAX, true),
        ] {
            machine.memory.mem().put_pod::<u32>(0x1_0008, addr);
            machine.memory.mem().put_pod::<u32>(0x1_000c, size);
            prime_syscall(&mut machine, 0x20_000);
            assert!(machine.run());
            assert_eq!(
                machine.emu.x86.cpu().regs.get32(Register::EAX) != 0,
                bad,
                "{addr:#x} + {size:#x}"
            );
        }
    }

    #[test]
    fn machine_limits_reject_unbounded_memory_shapes() {
        for memory_bytes in [
            MIN_GUEST_MEMORY_BYTES - 1,
            MIN_GUEST_MEMORY_BYTES + 1,
            MAX_GUEST_MEMORY_BYTES + 1,
        ] {
            let limits = MachineLimits {
                memory_bytes,
                ..MachineLimits::default()
            };
            assert!(limits.validate().is_err(), "accepted {memory_bytes}");
        }
    }

    #[test]
    fn machine_limits_accept_the_portable_profile() {
        let limits = MachineLimits {
            memory_bytes: 64 << 20,
            instructions: Some(5_000_000),
            host_calls: Some(4096),
            bulk_memory_bytes: Some(64 << 20),
            file_mappings: FileMappingLimits::DEFAULT,
        };

        assert_eq!(limits.validate().unwrap(), limits);
    }

    #[test]
    fn exiting_guest_thread_signals_its_waitable_handle() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                ..MachineLimits::default()
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);
        let worker = machine.new_thread_impl(true, 1 << 20, 0, &[]);
        machine.emu.x86.cur_cpu = 1;

        let event = {
            let state = kernel32::get_state(&machine);
            let Some(kernel32::KernelObject::Thread(thread)) = state.objects.get_raw(worker) else {
                panic!("worker handle must reference a thread");
            };
            thread.terminated.clone()
        };
        assert!(event.manual_reset);
        assert!(!*event.signaled.lock().unwrap());

        machine.emu.x86.cpus[0].state = x86::CPUState::Blocked(None);

        machine.exit_thread(37);
        assert!(*event.signaled.lock().unwrap());
        assert!(matches!(machine.emu.x86.cpu().state, x86::CPUState::Free));
        assert!(matches!(
            machine.emu.x86.cpus[0].state,
            x86::CPUState::Running
        ));
    }

    #[test]
    fn instruction_limit_stops_a_running_guest() {
        let limits = MachineLimits {
            memory_bytes: MIN_GUEST_MEMORY_BYTES,
            instructions: Some(3),
            host_calls: None,
            bulk_memory_bytes: None,
            file_mappings: FileMappingLimits::DEFAULT,
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        machine
            .memory
            .mem()
            .sub32_mut(0x1_0000, 2)
            .copy_from_slice(&[0xEB, 0xFE]);
        machine.emu.x86.new_cpu().regs.eip = 0x1_0000;

        while machine.run() {}

        assert!(machine.instruction_count() >= 3);
        assert_eq!(machine.instruction_pointer(), Some(0x1_0000));
        assert_eq!(machine.guest_registers().unwrap().eip, 0x1_0000);
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: format!(
                    "guest instruction limit reached at {}",
                    machine.instruction_count()
                )
            }
        );
    }

    #[test]
    fn instruction_limit_stops_long_zero_filled_code_between_blocks() {
        let limits = MachineLimits {
            memory_bytes: MIN_GUEST_MEMORY_BYTES,
            instructions: Some(300),
            host_calls: None,
            bulk_memory_bytes: None,
            file_mappings: FileMappingLimits::DEFAULT,
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        let cpu = machine.emu.x86.new_cpu();
        cpu.regs.eip = 0x1_0000;
        cpu.regs.set32(Register::EAX, 0x1_0000);

        assert!(machine.run());
        assert_eq!(machine.instruction_count(), 256);
        assert!(!machine.run());
        assert_eq!(machine.instruction_count(), 512);
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: "guest instruction limit reached at 512".into()
            }
        );
    }

    #[test]
    fn bulk_memory_limit_stops_rep_before_the_next_byte() {
        let limits = MachineLimits {
            memory_bytes: MIN_GUEST_MEMORY_BYTES,
            instructions: Some(100),
            host_calls: None,
            bulk_memory_bytes: Some(16),
            file_mappings: FileMappingLimits::DEFAULT,
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        machine
            .memory
            .mem()
            .sub32_mut(0x1_0000, 2)
            .copy_from_slice(&[0xF3, 0xAA]);
        let cpu = machine.emu.x86.new_cpu();
        cpu.regs.eip = 0x1_0000;
        cpu.regs.set32(Register::EAX, 0xA5);
        cpu.regs.set32(Register::ECX, 32);
        cpu.regs.set32(Register::EDI, 0x2_0000);

        while machine.run() {}

        assert_eq!(machine.bulk_memory_work(), 16);
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::ECX), 16);
        assert_eq!(machine.memory.mem().slice(0x2_0000..0x2_0010), &[0xA5; 16]);
        assert_eq!(machine.memory.mem().get_pod::<u8>(0x2_0010), 0);
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message:
                    "guest bulk-memory work limit reached: used 16, requested 1, limit 16 bytes"
                        .into()
            }
        );
    }

    #[test]
    fn host_call_limit_stops_before_dispatch() {
        let limits = MachineLimits {
            memory_bytes: MIN_GUEST_MEMORY_BYTES,
            instructions: None,
            host_calls: Some(0),
            bulk_memory_bytes: None,
            file_mappings: FileMappingLimits::DEFAULT,
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        machine.emu.x86.new_cpu().state = x86::CPUState::SysCall;

        assert!(!machine.run());
        assert_eq!(machine.host_call_count(), 0);
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: "guest host-call limit reached at 0".into()
            }
        );
    }

    #[test]
    fn no_runnable_cpu_becomes_a_stable_error() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.emu.x86.new_cpu().state = x86::CPUState::Free;

        assert!(!machine.run());
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: "guest has no runnable CPU".into()
            }
        );
    }

    #[test]
    fn unknown_shim_reference_becomes_a_stable_error() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        prime_syscall(&mut machine, 0x2_0000);

        assert!(!machine.run());
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: "unsupported Win32 import reference at 0x00020000".into()
            }
        );
    }

    #[test]
    fn invalid_shim_stack_becomes_a_stable_error() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        let cpu = machine.emu.x86.new_cpu();
        cpu.regs.set32(Register::ESP, u32::MAX - 1);
        cpu.state = x86::CPUState::SysCall;

        assert!(!machine.run());
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: "invalid Win32 stack: guest address overflow".into()
            }
        );
    }

    #[test]
    fn restricted_shim_is_rejected_before_dispatch() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.emu.shims.register(0x2_0000, Ok(&TEST_SHIM));
        machine.restrict_shims(std::iter::empty::<&str>());
        prime_syscall(&mut machine, 0x2_0000);

        assert!(!machine.run());
        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: "unsupported Win32 service: TestShim".into()
            }
        );
    }

    #[test]
    fn restricted_shim_profile_dispatches_an_allowed_service() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.emu.shims.register(0x2_0000, Ok(&TEST_SHIM));
        machine.restrict_shims(["TestShim"]);
        prime_syscall(&mut machine, 0x2_0000);

        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 42);
    }

    #[test]
    fn get_proc_address_rejects_unloaded_module_handles() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let get_proc_address = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "GetProcAddress")
            .unwrap();
        machine.emu.shims.register(0x2_0000, Ok(get_proc_address));
        machine
            .memory
            .mem()
            .sub32_mut(0x2_2000, 7)
            .copy_from_slice(b"GetACP\0");

        for handle in [0, 0xdead_beef] {
            machine.memory.mem().put_pod::<u32>(0x1_0008, handle);
            machine.memory.mem().put_pod::<u32>(0x1_000c, 0x2_2000);
            prime_syscall(&mut machine, 0x2_0000);
            assert!(machine.run());
            assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 0);
            assert_eq!(
                kernel32::teb_mut(&machine).LastErrorValue,
                win32_winapi::ERROR::INVALID_HANDLE as u32
            );
        }
    }

    #[test]
    fn bcrypt_hashes_guest_bytes_and_rejects_stale_handles() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        machine
            .memory
            .mem()
            .sub32_mut(0x2_3000, 3)
            .copy_from_slice(b"abc");

        let call = |machine: &mut Machine, name: &str, args: &[u32]| {
            let shim = builtin_bcrypt::DLL
                .shims
                .iter()
                .find(|shim| shim.name == name)
                .unwrap();
            machine.emu.shims.register(0x2_0000, Ok(shim));
            for (index, arg) in args.iter().enumerate() {
                machine
                    .memory
                    .mem()
                    .put_pod::<u32>(0x1_0008 + index as u32 * 4, *arg);
            }
            prime_syscall(machine, 0x2_0000);
            assert!(machine.run(), "{name} failed to dispatch");
            machine.emu.x86.cpu().regs.get32(Register::EAX)
        };

        let cases: [(&str, &[u8]); 3] = [
            (
                "MD5",
                &[
                    0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28,
                    0xe1, 0x7f, 0x72,
                ],
            ),
            (
                "SHA1",
                &[
                    0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78,
                    0x50, 0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d,
                ],
            ),
            (
                "SHA256",
                &[
                    0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d,
                    0xae, 0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10,
                    0xff, 0x61, 0xf2, 0x00, 0x15, 0xad,
                ],
            ),
        ];
        for (algorithm, expected) in cases {
            let algorithm_bytes: Vec<u8> = algorithm
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect();
            machine
                .memory
                .mem()
                .sub32_mut(0x2_1000, algorithm_bytes.len() as u32)
                .copy_from_slice(&algorithm_bytes);
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptOpenAlgorithmProvider",
                    &[0x2_2000, 0x2_1000, 0, 0]
                ),
                0
            );
            let algorithm_handle = machine.memory.mem().get_pod::<u32>(0x2_2000);
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptCreateHash",
                    &[algorithm_handle, 0x2_2004, 0, 0, 0, 0, 0],
                ),
                0
            );
            let hash_handle = machine.memory.mem().get_pod::<u32>(0x2_2004);
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptHashData",
                    &[hash_handle, 0x2_3000, 1, 0]
                ),
                0
            );
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptHashData",
                    &[hash_handle, 0xffff_fff0, 64, 0]
                ),
                0xc000_000d
            );
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptHashData",
                    &[hash_handle, 0x2_3001, 2, 0]
                ),
                0
            );
            machine.memory.mem().sub32_mut(0x2_4000, 32).fill(0xa5);
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptFinishHash",
                    &[hash_handle, 0x2_4000, expected.len() as u32 - 1, 0],
                ),
                0xc000_000d
            );
            assert!(
                machine
                    .memory
                    .mem()
                    .sub32(0x2_4000, 32)
                    .iter()
                    .all(|&b| b == 0xa5)
            );
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptFinishHash",
                    &[hash_handle, 0x2_4000, expected.len() as u32, 0],
                ),
                0
            );
            assert_eq!(
                machine.memory.mem().sub32(0x2_4000, expected.len() as u32),
                expected
            );
            assert_eq!(call(&mut machine, "BCryptDestroyHash", &[hash_handle]), 0);
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptHashData",
                    &[hash_handle, 0x2_3000, 3, 0]
                ),
                0xc000_0008
            );
            assert_eq!(
                call(
                    &mut machine,
                    "BCryptCloseAlgorithmProvider",
                    &[algorithm_handle, 0]
                ),
                0
            );
        }
    }

    #[test]
    fn rtl_compute_crc32_continues_a_guest_crc() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        machine
            .memory
            .mem()
            .sub32_mut(0x2_3000, 9)
            .copy_from_slice(b"123456789");
        let shim = builtin_ntdll::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "RtlComputeCrc32")
            .unwrap();
        machine.emu.shims.register(0x2_0000, Ok(shim));
        let call = |machine: &mut Machine, seed: u32, address: u32, length: u32| {
            for (index, arg) in [seed, address, length].into_iter().enumerate() {
                machine
                    .memory
                    .mem()
                    .put_pod::<u32>(0x1_0008 + index as u32 * 4, arg);
            }
            prime_syscall(machine, 0x2_0000);
            assert!(machine.run());
            machine.emu.x86.cpu().regs.get32(Register::EAX)
        };
        assert_eq!(call(&mut machine, 0, 0x2_3000, 9), 0xcbf4_3926);
        let first = call(&mut machine, 0, 0x2_3000, 4);
        assert_eq!(call(&mut machine, first, 0x2_3004, 5), 0xcbf4_3926);
        assert_eq!(call(&mut machine, first, 0, 0), first);
    }

    #[test]
    fn set_file_pointer_accepts_an_unaligned_high_distance_pointer() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let create = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "CreateFileA")
            .unwrap();
        let seek = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "SetFilePointer")
            .unwrap();
        machine.emu.shims.register(0x2_0000, Ok(create));
        machine.emu.shims.register(0x2_1000, Ok(seek));

        {
            let mem = machine.memory.mem();
            mem.sub32_mut(0x2_2000, 10).copy_from_slice(b"probe.bin\0");
            for (index, value) in [0x2_2000, 0x8000_0000, 0, 0, 3, 0x80, 0]
                .into_iter()
                .enumerate()
            {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_0000);
        assert!(machine.run());
        let handle = machine.emu.x86.cpu().regs.get32(Register::EAX);
        assert_ne!(handle, u32::MAX);

        let unaligned = 0x2_3001;
        {
            let mem = machine.memory.mem();
            mem.put_pod::<i32>(unaligned, 0);
            for (index, value) in [handle, 7, unaligned, 0].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_1000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 7);
        assert_eq!(machine.memory.mem().get_pod::<i32>(unaligned), 0);

        {
            let mem = machine.memory.mem();
            mem.put_pod::<i32>(unaligned, 1);
        }
        prime_syscall(&mut machine, 0x2_1000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 7);
        assert_eq!(machine.memory.mem().get_pod::<i32>(unaligned), 1);
    }

    #[test]
    fn file_io_accepts_unaligned_out_pointers() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let create = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "CreateFileA")
            .unwrap();
        let size = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "GetFileSize")
            .unwrap();
        let read = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "ReadFile")
            .unwrap();
        let write = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "WriteFile")
            .unwrap();
        machine.emu.shims.register(0x2_0000, Ok(create));
        machine.emu.shims.register(0x2_1000, Ok(size));
        machine.emu.shims.register(0x2_4000, Ok(read));
        machine.emu.shims.register(0x2_5000, Ok(write));

        {
            let mem = machine.memory.mem();
            mem.sub32_mut(0x2_2000, 10).copy_from_slice(b"probe.bin\0");
            for (index, value) in [0x2_2000, 0x8000_0000, 0, 0, 3, 0x80, 0]
                .into_iter()
                .enumerate()
            {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_0000);
        assert!(machine.run());
        let handle = machine.emu.x86.cpu().regs.get32(Register::EAX);
        assert_ne!(handle, u32::MAX);

        let unaligned = 0x2_3001;
        {
            let mem = machine.memory.mem();
            mem.sub32_mut(unaligned - 1, 6).fill(0xA5);
            mem.put_pod::<u32>(0x1_0008, handle);
            mem.put_pod::<u32>(0x1_000C, unaligned);
        }
        prime_syscall(&mut machine, 0x2_1000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 16);
        assert_eq!(
            machine.memory.mem().slice(unaligned - 1..unaligned + 5),
            &[0xA5, 0, 0, 0, 0, 0xA5]
        );

        {
            let mem = machine.memory.mem();
            mem.sub32_mut(unaligned - 1, 6).fill(0xA5);
            for (index, value) in [handle, 0x2_6000, 16, unaligned, 0].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_4000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 1);
        assert_eq!(
            machine.memory.mem().slice(unaligned - 1..unaligned + 5),
            &[0xA5, 16, 0, 0, 0, 0xA5]
        );

        {
            let mem = machine.memory.mem();
            mem.sub32_mut(unaligned - 1, 6).fill(0xA5);
            mem.sub32_mut(0x2_6000, 4).copy_from_slice(b"test");
            for (index, value) in [handle, 0x2_6000, 4, unaligned, 0].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_5000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 1);
        assert_eq!(
            machine.memory.mem().slice(unaligned - 1..unaligned + 5),
            &[0xA5, 4, 0, 0, 0, 0xA5]
        );
    }

    #[test]
    fn console_output_copies_bounded_wide_and_oem_cells() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        for (address, name) in [
            (0x2_0000, "WriteConsoleOutputW"),
            (0x2_1000, "WriteConsoleOutputA"),
        ] {
            let shim = kernel32::DLL
                .shims
                .iter()
                .find(|shim| shim.name == name)
                .unwrap();
            machine.emu.shims.register(address, Ok(shim));
        }
        let buffer = 0x2_2000;
        let region = 0x2_3001;
        {
            let mem = machine.memory.mem();
            for (index, cell) in [0x001E_0041, 0x002F_0042, 0x0030_0043, 0x0041_0044]
                .into_iter()
                .enumerate()
            {
                mem.put_pod::<u32>(buffer + index as u32 * 4, cell);
            }
            mem.sub32_mut(region, 8)
                .copy_from_slice(&[1, 0, 2, 0, 2, 0, 3, 0]);
            for (index, value) in [0xF11E_0101, buffer, 0x0002_0002, 0, region]
                .into_iter()
                .enumerate()
            {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_0000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 1);
        let cells = kernel32::console_screen_cells(&machine);
        assert_eq!(cells[2 * 80 + 1], 0x001E_0041);
        assert_eq!(cells[3 * 80 + 2], 0x0041_0044);
        assert_eq!(
            machine.memory.mem().slice(region..region + 8),
            &[1, 0, 2, 0, 2, 0, 3, 0]
        );

        {
            let mem = machine.memory.mem();
            mem.put_pod::<u32>(buffer, 0x001E_00A0); // IBM437 0xA0 is U+00E1.
            mem.sub32_mut(region, 8)
                .copy_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
            for (index, value) in [0xF11E_0101, buffer, 0x0001_0001, 0, region]
                .into_iter()
                .enumerate()
            {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_1000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 1);
        assert_eq!(kernel32::console_screen_cells(&machine)[0], 0x001E_00E1);

        {
            let mem = machine.memory.mem();
            mem.put_pod::<u32>(0x1_0008, 0xDEAD_BEEF);
        }
        prime_syscall(&mut machine, 0x2_1000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 0);
        assert_eq!(kernel32::console_screen_cells(&machine)[0], 0x001E_00E1);

        {
            let mem = machine.memory.mem();
            mem.put_pod::<u32>(0x1_0008, 0xF11E_0101);
            mem.put_pod::<u32>(0x1_000C, mem.len() - 2);
        }
        prime_syscall(&mut machine, 0x2_1000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 0);
        assert_eq!(kernel32::console_screen_cells(&machine)[0], 0x001E_00E1);
    }

    #[test]
    fn console_input_exports_fail_without_an_input_provider() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        for (address, name) in [
            (0x2_0000, "ReadConsoleInputA"),
            (0x2_1000, "ReadConsoleInputW"),
        ] {
            let shim = kernel32::DLL
                .shims
                .iter()
                .find(|shim| shim.name == name)
                .unwrap();
            machine.emu.shims.register(address, Ok(shim));
            let mem = machine.memory.mem();
            mem.put_pod::<u32>(0x2_3000, 0xA5A5_A5A5);
            for (index, value) in [0xF11E_0100, 0x2_2000, 1, 0x2_3000].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
            prime_syscall(&mut machine, address);
            assert!(machine.run());
            assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 0);
            assert_eq!(machine.memory.mem().get_pod::<u32>(0x2_3000), 0);
        }
        let shim = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "WriteConsoleInputA")
            .unwrap();
        machine.emu.shims.register(0x2_4000, Ok(shim));
        {
            let mem = machine.memory.mem();
            mem.sub32_mut(0x2_2000, 20).fill(0);
            mem.put_pod::<u32>(0x2_3000, 0xA5A5_A5A5);
            for (index, value) in [0xF11E_0100, 0x2_2000, 1, 0x2_3000].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
        }
        prime_syscall(&mut machine, 0x2_4000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 0);
        assert_eq!(machine.memory.mem().get_pod::<u32>(0x2_3000), 0xA5A5_A5A5);
    }

    #[test]
    fn keyboard_name_and_virtual_key_exports_use_bounded_guest_buffers() {
        let mut machine =
            Machine::with_limits(Box::new(NoHost::default()), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        for (address, name) in [(0x2_0000, "GetKeyNameTextA"), (0x2_1000, "MapVirtualKeyA")] {
            let shim = user32::DLL
                .shims
                .iter()
                .find(|shim| shim.name == name)
                .unwrap();
            machine.emu.shims.register(address, Ok(shim));
        }
        let name = 0x2_2000;
        let call_name = |machine: &mut Machine, buffer, length| {
            let mem = machine.memory.mem();
            for (index, value) in [0x000e_0000, buffer, length].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
            prime_syscall(machine, 0x2_0000);
            assert!(machine.run());
            machine.emu.x86.cpu().regs.get32(Register::EAX)
        };
        machine.memory.mem().sub32_mut(name, 12).fill(0xAA);
        assert_eq!(call_name(&mut machine, name, 10), 9);
        assert_eq!(machine.memory.mem().sub32(name, 10), b"Backspace\0");
        machine.memory.mem().sub32_mut(name, 12).fill(0xAA);
        assert_eq!(call_name(&mut machine, name, 5), 4);
        assert_eq!(machine.memory.mem().sub32(name, 5), b"Back\0");
        assert_eq!(machine.memory.mem().get_pod::<u8>(name + 5), 0xAA);
        let invalid = machine.memory.mem().len() - 2;
        assert_eq!(call_name(&mut machine, invalid, 10), 0);

        {
            let mem = machine.memory.mem();
            mem.put_pod::<u32>(0x1_0008, 0x0e);
            mem.put_pod::<u32>(0x1_000c, 1);
        }
        prime_syscall(&mut machine, 0x2_1000);
        assert!(machine.run());
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 0x08);
    }

    #[test]
    fn read_console_input_a_checks_guest_buffers_before_consuming_host_records() {
        let first = [
            1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0x46, 0, 0x21, 0, b'f', 0, 0, 0, 0, 0,
        ];
        let second = [
            1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0x46, 0, 0x21, 0, b'f', 0, 0, 0, 0, 0,
        ];
        let queue = Rc::new(std::cell::RefCell::new(std::collections::VecDeque::from([
            first, second,
        ])));
        let host = NoHost {
            console_read: Some(queue.clone()),
            ..NoHost::default()
        };
        let mut machine = Machine::with_limits(Box::new(host), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let shim = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "ReadConsoleInputA")
            .unwrap();
        machine.emu.shims.register(0x2_0000, Ok(shim));
        let buffer = 0x2_2000;
        let read = 0x2_3000;
        let call = |machine: &mut Machine, handle, buffer, length, read| {
            let mem = machine.memory.mem();
            for (index, value) in [handle, buffer, length, read].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
            prime_syscall(machine, 0x2_0000);
            assert!(machine.run());
            machine.emu.x86.cpu().regs.get32(Register::EAX)
        };
        for (handle, buffer, length, read) in [
            (0xDEAD_BEEF, buffer, 1, read),
            (0xF11E_0100, 0, 1, read),
            (0xF11E_0100, buffer, 0, read),
            (0xF11E_0100, buffer, 1025, read),
            (0xF11E_0100, u32::MAX - 4, 1, read),
            (0xF11E_0100, machine.memory.mem().len() - 10, 1, read),
            (0xF11E_0100, buffer, 1, 0),
            (0xF11E_0100, buffer, 1, machine.memory.mem().len() - 2),
        ] {
            assert_eq!(call(&mut machine, handle, buffer, length, read), 0);
            assert_eq!(queue.borrow().len(), 2);
        }
        machine.memory.mem().sub32_mut(buffer, 41).fill(0xA5);
        assert_eq!(call(&mut machine, 0xF11E_0100, buffer, 1, read), 1);
        assert_eq!(machine.memory.mem().get_pod::<u32>(read), 1);
        assert_eq!(machine.memory.mem().sub32(buffer, 20), &first);
        assert_eq!(machine.memory.mem().get_pod::<u8>(buffer + 20), 0xA5);
        assert_eq!(queue.borrow().len(), 1);
        assert_eq!(call(&mut machine, 0xF11E_0100, buffer, 2, read), 1);
        assert_eq!(machine.memory.mem().get_pod::<u32>(read), 1);
        assert_eq!(machine.memory.mem().sub32(buffer, 20), &second);
        assert!(queue.borrow().is_empty());
        assert_eq!(call(&mut machine, 0xF11E_0100, buffer, 1, read), 0);
    }

    #[test]
    fn write_console_input_a_checks_guest_records_before_host_delivery() {
        let queue = Rc::new(std::cell::RefCell::new(Vec::new()));
        let host = NoHost {
            console_input: Some(queue.clone()),
            ..NoHost::default()
        };
        let mut machine = Machine::with_limits(Box::new(host), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let shim = kernel32::DLL
            .shims
            .iter()
            .find(|shim| shim.name == "WriteConsoleInputA")
            .unwrap();
        machine.emu.shims.register(0x2_0000, Ok(shim));
        let buffer = 0x2_2000;
        let written = 0x2_3000;
        let first = [
            1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0x08, 0, 0x0e, 0, 0x08, 0, 0, 0, 0, 0,
        ];
        let second = [
            1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0x08, 0, 0x0e, 0, 0x08, 0, 0, 0, 0, 0,
        ];
        let call = |machine: &mut Machine, handle, buffer, length, written| {
            let mem = machine.memory.mem();
            for (index, value) in [handle, buffer, length, written].into_iter().enumerate() {
                mem.put_pod::<u32>(0x1_0008 + index as u32 * 4, value);
            }
            prime_syscall(machine, 0x2_0000);
            assert!(machine.run());
            machine.emu.x86.cpu().regs.get32(Register::EAX)
        };
        {
            let mem = machine.memory.mem();
            mem.sub32_mut(buffer, 20).copy_from_slice(&first);
            mem.sub32_mut(buffer + 20, 20).copy_from_slice(&second);
            mem.put_pod::<u32>(written, 0xA5A5_A5A5);
        }
        assert_eq!(call(&mut machine, 0xF11E_0100, buffer, 2, written), 1);
        assert_eq!(machine.memory.mem().get_pod::<u32>(written), 2);
        assert_eq!(&*queue.borrow(), &[first, second]);

        for (handle, buffer, length, written) in [
            (0xDEAD_BEEF, buffer, 1, written),
            (0xF11E_0100, 0, 1, written),
            (0xF11E_0100, buffer, 1025, written),
            (0xF11E_0100, u32::MAX - 4, 1, written),
            (0xF11E_0100, machine.memory.mem().len() - 10, 1, written),
            (0xF11E_0100, buffer, 1, 0),
            (0xF11E_0100, buffer, 1, machine.memory.mem().len() - 2),
        ] {
            assert_eq!(call(&mut machine, handle, buffer, length, written), 0);
            assert_eq!(&*queue.borrow(), &[first, second]);
        }
    }

    #[test]
    fn safe_cdecl_callback_reads_and_writes_guest_packets() {
        let limits = MachineLimits {
            memory_bytes: 64 << 20,
            instructions: Some(100),
            host_calls: Some(1),
            bulk_memory_bytes: None,
            file_mappings: FileMappingLimits::DEFAULT,
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let callback = machine
            .install_cdecl_callback(|mut call: GuestCall<'_>| {
                let packet = call.argument_u32(0).map_err(|error| error.to_string())?;
                let value = call.read_u32(packet).map_err(|error| error.to_string())?;
                call.write(packet, &(value + 1).to_le_bytes())
                    .map_err(|error| error.to_string())?;
                Ok(37)
            })
            .unwrap();
        let packet = machine.memory.alloc(4);
        let stack = machine.memory.alloc(12);
        machine.memory.mem().put_pod(packet, 0x158u32);
        machine.memory.mem().put_pod(stack, callback + 6);
        machine.memory.mem().put_pod(stack + 4, 0u32);
        machine.memory.mem().put_pod(stack + 8, packet);
        let cpu = machine.emu.x86.new_cpu();
        cpu.regs.set32(Register::ESP, stack);
        cpu.state = x86::CPUState::SysCall;

        assert!(machine.run());

        assert_eq!(machine.memory.mem().get_pod::<u32>(packet), 0x159);
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::EAX), 37);
        assert_eq!(machine.host_call_count(), 1);
    }

    #[test]
    fn guest_stdcall_cleans_its_arguments() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                instructions: Some(100),
                ..Default::default()
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        // mov eax,[esp+4]; add eax,[esp+8]; ret 8
        let function = machine
            .allocate_guest_bytes(&[
                0x8B, 0x44, 0x24, 0x04, 0x03, 0x44, 0x24, 0x08, 0xC2, 0x08, 0x00,
            ])
            .unwrap();
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);
        let initial_esp = machine.emu.x86.cpu().regs.get32(Register::ESP);

        machine.start_guest_stdcall(function, vec![2, 40]).unwrap();
        run_bounded(&mut machine);

        assert_eq!(machine.take_task_result().unwrap().unwrap(), 42);
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::ESP), initial_esp);
    }

    #[test]
    fn safe_stdcall_callback_cleans_its_arguments() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                instructions: Some(100),
                host_calls: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let callback = machine
            .install_stdcall_callback(2, |mut call: GuestCall<'_>| {
                let address = call.argument_u32(0).map_err(|error| error.to_string())?;
                let value = call.read_u32(address).map_err(|error| error.to_string())?;
                let increment = call.argument_u32(1).map_err(|error| error.to_string())?;
                call.write(address, &(value + increment).to_le_bytes())
                    .map_err(|error| error.to_string())?;
                Ok(37)
            })
            .unwrap();
        let packet = machine.allocate_guest_bytes(&1u32.to_le_bytes()).unwrap();
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);
        let initial_esp = machine.emu.x86.cpu().regs.get32(Register::ESP);

        machine
            .start_guest_stdcall(callback, vec![packet, 41])
            .unwrap();
        run_bounded(&mut machine);

        assert_eq!(machine.take_task_result().unwrap().unwrap(), 37);
        assert_eq!(
            machine.read_guest_bytes(packet, 4).unwrap(),
            42u32.to_le_bytes()
        );
        assert_eq!(machine.emu.x86.cpu().regs.get32(Register::ESP), initial_esp);
        assert_eq!(machine.host_call_count(), 1);
    }

    #[test]
    fn background_pass_parks_completed_call_and_restores_it_for_next_call() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost {
                block_result: Some(false),
                ..NoHost::default()
            }),
            MachineLimits {
                memory_bytes: 64 << 20,
                instructions: Some(100),
                ..Default::default()
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let foreground = machine
            .allocate_guest_bytes(&[0xB8, 42, 0, 0, 0, 0xC3])
            .unwrap();
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);
        machine.start_guest_call(foreground, vec![]).unwrap();
        run_bounded(&mut machine);
        assert!(machine.run_background(1).is_err());
        assert_eq!(machine.take_task_result().unwrap().unwrap(), 42);

        let marker = machine.allocate_guest_bytes(&[0; 4]).unwrap();
        let mut worker = vec![0xC7, 0x05];
        worker.extend_from_slice(&marker.to_le_bytes());
        worker.extend_from_slice(&0xA1B2_C3D4u32.to_le_bytes());
        worker.extend_from_slice(&[0xEB, 0xFE]);
        let worker = machine.allocate_guest_bytes(&worker).unwrap();
        machine.emu.x86.new_cpu().regs.eip = worker;

        assert_eq!(
            machine.run_background(1).unwrap(),
            BackgroundRun {
                steps: 1,
                state: BackgroundRunState::BudgetExhausted,
            }
        );
        assert_eq!(machine.memory.mem().get_pod::<u32>(marker), 0xA1B2_C3D4);
        assert_eq!(machine.emu.x86.cur_cpu, 0);
        assert_eq!(machine.emu.x86.cpus[0].regs.eip, 0xFFFF_FFF0);

        machine.emu.x86.cpus[1].state = x86::CPUState::Blocked(Some(64));
        assert_eq!(
            machine.run_background(10).unwrap(),
            BackgroundRun {
                steps: 1,
                state: BackgroundRunState::Waiting,
            }
        );
        assert!(machine.emu.status.is_running());
        machine.emu.x86.cpus[1].state = x86::CPUState::Free;
        assert_eq!(
            machine.run_background(10).unwrap(),
            BackgroundRun {
                steps: 0,
                state: BackgroundRunState::Idle,
            }
        );
        machine.start_guest_call(foreground, vec![]).unwrap();
        run_bounded(&mut machine);
        assert_eq!(machine.take_task_result().unwrap().unwrap(), 42);
    }

    #[test]
    fn init_once_execute_once_retries_failure_then_reuses_context() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                ..MachineLimits::default()
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        machine.start_load_dll("kernel32.dll".into()).unwrap();
        run_bounded(&mut machine);
        assert_ne!(machine.take_task_result().unwrap().unwrap(), 0);
        let export = machine
            .export_address("kernel32.dll", "InitOnceExecuteOnce")
            .unwrap();
        let once = machine.allocate_guest_bytes(&[0; 4]).unwrap();
        let context = machine.allocate_guest_bytes(&[0; 4]).unwrap();
        let counter = machine.allocate_guest_bytes(&[0; 4]).unwrap();

        let callback = |machine: &Machine, success: bool| {
            let code = vec![
                0x8B,
                0x4C,
                0x24,
                0x08, // mov ecx, [esp+8] (parameter)
                0xFF,
                0x01, // inc dword ptr [ecx]
                0x8B,
                0x54,
                0x24,
                0x0C, // mov edx, [esp+12] (context)
                0xC7,
                0x02,
                0x00,
                0x00,
                0x02,
                0x00, // mov [edx], 0x20000
                0xB8,
                u8::from(success),
                0,
                0,
                0, // mov eax, success
                0xC2,
                0x0C,
                0x00, // ret 12
            ];
            machine.allocate_guest_bytes(&code).unwrap()
        };
        let failure = callback(&machine, false);
        let success = callback(&machine, true);
        let call = |machine: &mut Machine, callback: u32| {
            let mut code = Vec::new();
            for value in [context, counter, callback, once] {
                code.push(0x68); // push imm32
                code.extend_from_slice(&value.to_le_bytes());
            }
            code.push(0xB8); // mov eax, InitOnceExecuteOnce
            code.extend_from_slice(&export.to_le_bytes());
            code.extend_from_slice(&[0xFF, 0xD0, 0xC3]); // call eax; ret
            let entry = machine.allocate_guest_bytes(&code).unwrap();
            machine.start_guest_call(entry, vec![]).unwrap();
            run_bounded(machine);
            machine.take_task_result().unwrap().unwrap()
        };

        assert_eq!(call(&mut machine, failure), 0);
        assert_eq!(machine.memory.mem().get_pod::<u32>(once), 0);
        assert_eq!(machine.memory.mem().get_pod::<u32>(counter), 1);
        machine.memory.mem().put_pod::<u32>(context, 0);
        assert_eq!(call(&mut machine, success), 1);
        assert_eq!(machine.memory.mem().get_pod::<u32>(once), 0x20002);
        assert_eq!(machine.memory.mem().get_pod::<u32>(counter), 2);
        machine.memory.mem().put_pod::<u32>(context, 0);
        assert_eq!(call(&mut machine, success), 1);
        assert_eq!(machine.memory.mem().get_pod::<u32>(context), 0x20000);
        assert_eq!(machine.memory.mem().get_pod::<u32>(counter), 2);
        machine.memory.mem().put_pod::<u32>(once, 0);
        assert_eq!(call(&mut machine, success), 1);
        assert_eq!(machine.memory.mem().get_pod::<u32>(counter), 3);
    }

    #[test]
    fn fiber_local_slots_are_bounded_and_reuse_starts_empty() {
        use builtin_kernel32::thread::{
            FlsAlloc, FlsFree, FlsGetValue, FlsSetValue, TlsAlloc, TlsGetValue, TlsSetValue,
        };
        use std::{
            future::Future,
            pin::pin,
            task::{Context, Poll, Waker},
        };

        let limits = MachineLimits {
            memory_bytes: 64 << 20,
            ..Default::default()
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);

        let tls = TlsAlloc(&machine);
        assert!(TlsSetValue(&mut machine, tls, 77));
        let fls = FlsAlloc(&mut machine, 0);
        assert_eq!(FlsGetValue(&mut machine, fls), 0);
        assert!(FlsSetValue(&mut machine, fls, 42));
        assert_eq!(FlsGetValue(&mut machine, fls), 42);
        assert!(!FlsSetValue(&mut machine, u32::MAX, 1));
        for expected in 1..64 {
            assert_eq!(FlsAlloc(&mut machine, 0), expected);
        }
        assert_eq!(FlsAlloc(&mut machine, 0), u32::MAX);

        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(
            pin!(FlsFree(&mut machine, fls)).poll(&mut context),
            Poll::Ready(true)
        );
        assert_eq!(
            pin!(FlsFree(&mut machine, fls)).poll(&mut context),
            Poll::Ready(false)
        );
        assert_eq!(FlsAlloc(&mut machine, 0), fls);
        assert_eq!(FlsGetValue(&mut machine, fls), 0);
        assert_eq!(TlsGetValue(&mut machine, tls), 77);
    }

    #[test]
    fn safe_host_callback_calls_a_nested_guest_cdecl_function() {
        let limits = MachineLimits {
            memory_bytes: 64 << 20,
            instructions: Some(1_000),
            host_calls: Some(2),
            bulk_memory_bytes: None,
            file_mappings: FileMappingLimits::DEFAULT,
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let callback = machine
            .install_cdecl_callback(|mut call: GuestCall<'_>| {
                let line = call.argument_u32(0).map_err(|error| error.to_string())?;
                let data = call.argument_u32(1).map_err(|error| error.to_string())?;
                call.call_cdecl(line, vec![2, data])
            })
            .unwrap();
        // mov eax,[esp+4]; add eax,[esp+8]; ret
        let line = machine
            .allocate_guest_bytes(&[0x8B, 0x44, 0x24, 0x04, 0x03, 0x44, 0x24, 0x08, 0xC3])
            .unwrap();
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);

        machine.start_guest_call(callback, vec![line, 40]).unwrap();
        run_bounded(&mut machine);

        assert_eq!(machine.take_task_result().unwrap().unwrap(), 42);
        assert_eq!(machine.host_call_count(), 1);
    }

    #[test]
    fn safe_host_callback_may_reenter_the_same_callback_from_guest_code() {
        let limits = MachineLimits {
            memory_bytes: 64 << 20,
            instructions: Some(1_000),
            host_calls: Some(2),
            bulk_memory_bytes: None,
            file_mappings: FileMappingLimits::DEFAULT,
        };
        let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        // mov eax,[esp+4]; push 41; call eax; add esp,4; ret
        let line = machine
            .allocate_guest_bytes(&[
                0x8B, 0x44, 0x24, 0x04, 0x6A, 0x29, 0xFF, 0xD0, 0x83, 0xC4, 0x04, 0xC3,
            ])
            .unwrap();
        let callback_address = Rc::new(Cell::new(0));
        let nested_address = Rc::clone(&callback_address);
        let callback = machine
            .install_cdecl_callback(move |mut call: GuestCall<'_>| {
                let argument = call.argument_u32(0).map_err(|error| error.to_string())?;
                if argument == 41 {
                    Ok(42)
                } else {
                    call.call_cdecl(argument, vec![nested_address.get()])
                }
            })
            .unwrap();
        callback_address.set(callback);
        machine.emu.x86.new_cpu();
        machine.new_thread_impl(false, 1 << 20, 0, &[]);

        machine.start_guest_call(callback, vec![line]).unwrap();
        run_bounded(&mut machine);

        assert_eq!(machine.take_task_result().unwrap().unwrap(), 42);
        assert_eq!(machine.host_call_count(), 2);
    }

    #[test]
    fn safe_cdecl_callback_rejects_an_invalid_guest_packet() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                instructions: Some(100),
                host_calls: Some(1),
                bulk_memory_bytes: None,
                file_mappings: FileMappingLimits::DEFAULT,
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        let callback = machine
            .install_cdecl_callback(|call: GuestCall<'_>| {
                let packet = call.argument_u32(0).map_err(|error| error.to_string())?;
                call.read_u32(packet).map_err(|error| error.to_string())
            })
            .unwrap();
        let stack = machine.memory.alloc(12);
        machine.memory.mem().put_pod(stack, callback + 6);
        machine.memory.mem().put_pod(stack + 4, 0u32);
        machine.memory.mem().put_pod(stack + 8, u32::MAX - 1);
        let cpu = machine.emu.x86.new_cpu();
        cpu.regs.set32(Register::ESP, stack);
        cpu.state = x86::CPUState::SysCall;

        assert!(!machine.run());

        assert_eq!(
            machine.emu.status,
            Status::Error {
                message: "guest callback failed: guest address overflow".into()
            }
        );
    }

    #[test]
    fn portable_dll_lifecycle_loads_then_calls_a_host_callback() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                instructions: Some(50_000),
                host_calls: Some(16),
                bulk_memory_bytes: None,
                file_mappings: FileMappingLimits::DEFAULT,
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        assert_eq!(
            machine.allocate_guest_bytes(&vec![0xA5; 1 << 20]),
            Err(GuestMemoryError::AllocationFailed { length: 1 << 20 })
        );
        let large = machine.allocate_guest_mapping(1 << 20).unwrap();
        assert_ne!(large, 0);
        assert_eq!(machine.read_guest_bytes(large, 4).unwrap(), [0; 4]);
        machine.write_guest_bytes(large, &[1, 2, 3, 4]).unwrap();
        assert_eq!(machine.read_guest_bytes(large, 4).unwrap(), [1, 2, 3, 4]);
        let callback = machine
            .install_cdecl_callback(|call: GuestCall<'_>| {
                Ok(call.argument_u32(0).map_err(|error| error.to_string())? + 1)
            })
            .unwrap();

        let packet = machine.allocate_guest_bytes(&[1, 2, 3, 4]).unwrap();
        assert_eq!(machine.read_guest_bytes(packet, 4).unwrap(), [1, 2, 3, 4]);
        machine.write_guest_bytes(packet, &[5, 6, 7, 8]).unwrap();
        assert_eq!(machine.read_guest_bytes(packet, 4).unwrap(), [5, 6, 7, 8]);
        assert!(machine.write_guest_bytes(u32::MAX - 1, &[1, 2, 3]).is_err());

        machine
            .start_load_dll("retrowin32_test.dll".into())
            .unwrap();
        run_bounded(&mut machine);
        let module = machine.take_task_result().unwrap().unwrap();
        assert_ne!(module, 0);
        assert!(
            machine
                .export_address("retrowin32_test.dll", "retrowin32_test_callback1")
                .is_some()
        );
        let export = machine
            .export_address("retrowin32_test.dll", "retrowin32_test_callback1")
            .unwrap();
        assert!(
            machine
                .module_image_range("retrowin32_test.dll")
                .unwrap()
                .contains(&export)
        );
        let (module_name, relative_address) = machine.module_location(export).unwrap();
        assert_eq!(module_name, "retrowin32_test.dll");
        assert_eq!(relative_address, export - module);

        machine.start_guest_call(callback, vec![0x158]).unwrap();
        run_bounded(&mut machine);

        assert_eq!(machine.take_task_result().unwrap().unwrap(), 0x159);

        machine
            .start_unload_dll("retrowin32_test.dll".into())
            .unwrap();
        run_bounded(&mut machine);
        assert_eq!(machine.take_task_result().unwrap().unwrap(), module);
        assert!(
            machine
                .export_address("retrowin32_test.dll", "retrowin32_test_callback1")
                .is_none()
        );
        assert!(machine.module_image_range("retrowin32_test.dll").is_none());
    }

    /// RVA of the test DLL's absolute pointer, which points 4 bytes past
    /// itself and has a base relocation.
    const POINTER_RVA: u32 = 0x1000;

    /// A minimal PE32 DLL with no entry point and no imports. Its data section
    /// holds one absolute pointer to `ImageBase + POINTER_RVA + 4`, covered by
    /// a `HIGHLOW` base relocation when `relocations` is set; otherwise the
    /// file header says the relocations were stripped.
    fn test_dll(image_base: u32, image_size: u32, relocations: bool) -> Vec<u8> {
        fn put(file: &mut [u8], offset: usize, bytes: &[u8]) {
            file[offset..offset + bytes.len()].copy_from_slice(bytes);
        }
        let mut file = vec![0u8; 0x600];
        put(&mut file, 0, b"MZ");
        put(&mut file, 0x3C, &0x40u32.to_le_bytes());
        put(&mut file, 0x40, b"PE\0\0");
        // IMAGE_FILE_HEADER: i386, two sections, a 0xE0-byte optional header.
        let stripped = if relocations { 0 } else { 0x0001 };
        let characteristics: u16 = 0x0002 | 0x0100 | 0x2000 | stripped;
        put(&mut file, 0x44, &0x014Cu16.to_le_bytes());
        put(&mut file, 0x46, &2u16.to_le_bytes());
        put(&mut file, 0x54, &0xE0u16.to_le_bytes());
        put(&mut file, 0x56, &characteristics.to_le_bytes());
        // IMAGE_OPTIONAL_HEADER32.
        let optional = 0x58;
        put(&mut file, optional, &0x010Bu16.to_le_bytes());
        put(&mut file, optional + 28, &image_base.to_le_bytes());
        put(&mut file, optional + 32, &0x1000u32.to_le_bytes()); // SectionAlignment
        put(&mut file, optional + 36, &0x200u32.to_le_bytes()); // FileAlignment
        put(&mut file, optional + 40, &4u16.to_le_bytes()); // OS version
        put(&mut file, optional + 48, &4u16.to_le_bytes()); // subsystem version
        put(&mut file, optional + 56, &image_size.to_le_bytes());
        put(&mut file, optional + 60, &0x200u32.to_le_bytes()); // SizeOfHeaders
        put(&mut file, optional + 68, &2u16.to_le_bytes()); // GUI subsystem
        put(&mut file, optional + 92, &16u32.to_le_bytes()); // NumberOfRvaAndSizes
        if relocations {
            // Data directory 5: base relocations, one 12-byte block.
            put(&mut file, optional + 96 + 5 * 8, &0x2000u32.to_le_bytes());
            put(&mut file, optional + 96 + 5 * 8 + 4, &12u32.to_le_bytes());
        }
        let sections = optional + 0xE0;
        for (index, (name, address, raw, flags)) in [
            (*b".data\0\0\0", 0x1000u32, 0x200u32, 0xC000_0040u32),
            (*b".reloc\0\0", 0x2000, 0x400, 0x4200_0040),
        ]
        .into_iter()
        .enumerate()
        {
            let header = sections + index * 40;
            put(&mut file, header, &name);
            put(&mut file, header + 8, &0x10u32.to_le_bytes()); // VirtualSize
            put(&mut file, header + 12, &address.to_le_bytes());
            put(&mut file, header + 16, &0x200u32.to_le_bytes()); // SizeOfRawData
            put(&mut file, header + 20, &raw.to_le_bytes());
            put(&mut file, header + 36, &flags.to_le_bytes());
        }
        put(
            &mut file,
            0x200,
            &(image_base + POINTER_RVA + 4).to_le_bytes(),
        );
        if relocations {
            put(&mut file, 0x400, &POINTER_RVA.to_le_bytes());
            put(&mut file, 0x404, &12u32.to_le_bytes());
            put(&mut file, 0x408, &(3u16 << 12).to_le_bytes()); // HIGHLOW at offset 0
        }
        file
    }

    fn machine_with_dlls(memory_bytes: usize, modules: Vec<(&'static str, Vec<u8>)>) -> Machine {
        let host = NoHost {
            modules,
            ..NoHost::default()
        };
        let mut machine = Machine::with_limits(
            Box::new(host),
            MachineLimits {
                memory_bytes,
                instructions: Some(50_000),
                host_calls: Some(16),
                bulk_memory_bytes: None,
                file_mappings: FileMappingLimits::DEFAULT,
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        machine
    }

    /// Loads one DLL and returns its base, or the load error.
    fn load(machine: &mut Machine, name: &str) -> Result<u32, String> {
        machine.start_load_dll(name.into()).unwrap();
        run_bounded(machine);
        machine.take_task_result().unwrap()
    }

    /// The loaded image's pointer, which must point 4 bytes past itself at
    /// whatever base the image got.
    fn assert_relocated_pointer(machine: &Machine, base: u32) {
        let pointer = machine.read_guest_bytes(base + POINTER_RVA, 4).unwrap();
        assert_eq!(
            u32::from_le_bytes(pointer.try_into().unwrap()),
            base + POINTER_RVA + 4,
            "image at {base:#x}"
        );
    }

    #[test]
    fn an_external_dll_loads_at_its_free_preferred_base() {
        let mut machine = machine_with_dlls(
            64 << 20,
            vec![("a.dll", test_dll(0x0100_0000, 0x3000, true))],
        );
        assert_eq!(load(&mut machine, "a.dll"), Ok(0x0100_0000));
        assert_relocated_pointer(&machine, 0x0100_0000);
        assert_eq!(
            machine.module_image_range("a.dll"),
            Some(0x0100_0000..0x0100_3000)
        );
    }

    #[test]
    fn external_dlls_at_different_bases_each_load_at_their_own() {
        let mut machine = machine_with_dlls(
            64 << 20,
            vec![
                ("a.dll", test_dll(0x0100_0000, 0x3000, true)),
                ("b.dll", test_dll(0x0200_0000, 0x3000, true)),
            ],
        );
        assert_eq!(load(&mut machine, "a.dll"), Ok(0x0100_0000));
        assert_eq!(load(&mut machine, "b.dll"), Ok(0x0200_0000));
        assert_relocated_pointer(&machine, 0x0100_0000);
        assert_relocated_pointer(&machine, 0x0200_0000);
    }

    /// The second DLL with the same base, and a DLL whose image overlaps a
    /// loaded one, move to free memory and get their pointers fixed up.
    #[test]
    fn an_external_dll_whose_base_is_taken_is_relocated() {
        let mut machine = machine_with_dlls(
            64 << 20,
            vec![
                ("a.dll", test_dll(0x0100_0000, 0x3000, true)),
                ("b.dll", test_dll(0x0100_0000, 0x3000, true)),
                ("c.dll", test_dll(0x00FF_0000, 0x0001_3000, true)),
            ],
        );
        assert_eq!(load(&mut machine, "a.dll"), Ok(0x0100_0000));
        let b = load(&mut machine, "b.dll").unwrap();
        let c = load(&mut machine, "c.dll").unwrap();
        for (base, size) in [(b, 0x3000), (c, 0x0001_3000)] {
            assert!(
                base + size <= 0x0100_0000 || base >= 0x0100_3000,
                "{base:#x} overlaps a.dll"
            );
        }
        assert!(b + 0x3000 <= c || c + 0x0001_3000 <= b, "{b:#x} and {c:#x}");
        for base in [0x0100_0000, b, c] {
            assert_relocated_pointer(&machine, base);
        }
    }

    /// A base past the end of guest memory, an image that would run past
    /// it, an unaligned base and a base below the lowest usable address are
    /// not used; an image that ends exactly at the end of guest memory is.
    #[test]
    fn an_external_dll_gets_its_base_only_inside_guest_memory() {
        let memory_bytes = 64 << 20;
        let mut machine = machine_with_dlls(
            memory_bytes,
            vec![
                ("end.dll", test_dll(0x03FF_0000, 0x0001_0000, true)),
                ("past.dll", test_dll(0x2600_0000, 0x3000, true)),
                ("over.dll", test_dll(0x03FF_0000, 0x0002_0000, true)),
                ("odd.dll", test_dll(0x0100_1000, 0x3000, true)),
                ("low.dll", test_dll(0, 0x3000, true)),
            ],
        );
        assert_eq!(load(&mut machine, "end.dll"), Ok(0x03FF_0000));
        assert_relocated_pointer(&machine, 0x03FF_0000);
        for (name, base) in [
            ("past.dll", 0x2600_0000),
            ("over.dll", 0x03FF_0000),
            ("odd.dll", 0x0100_1000),
            ("low.dll", 0),
        ] {
            let loaded = load(&mut machine, name).unwrap();
            assert_ne!(loaded, base, "{name}");
            assert!(loaded < memory_bytes as u32, "{name} at {loaded:#x}");
            assert_relocated_pointer(&machine, loaded);
        }
    }

    /// An image without relocations loads only at its base: a second one
    /// with the same base fails before it maps anything.
    #[test]
    fn an_external_dll_without_relocations_cannot_move() {
        let mut machine = machine_with_dlls(
            64 << 20,
            vec![
                ("fixed.dll", test_dll(0x0100_0000, 0x3000, false)),
                ("same.dll", test_dll(0x0100_0000, 0x3000, false)),
                ("far.dll", test_dll(0x2600_0000, 0x3000, false)),
            ],
        );
        assert_eq!(load(&mut machine, "fixed.dll"), Ok(0x0100_0000));
        assert_relocated_pointer(&machine, 0x0100_0000);
        for (name, base) in [("same.dll", "0x01000000"), ("far.dll", "0x26000000")] {
            assert_eq!(
                load(&mut machine, name),
                Err(format!(
                    "cannot load \"{name}\": it has no relocations, and its image base {base} \
                     is not free in guest memory"
                ))
            );
            assert_nothing_mapped_for(&machine, name);
        }
    }

    /// An image that needs relocation but is larger than the free guest
    /// memory fails with an error instead of a panic.
    #[test]
    fn an_external_dll_larger_than_free_guest_memory_fails() {
        let memory_bytes = 8 << 20;
        let mut machine = machine_with_dlls(
            memory_bytes,
            vec![("big.dll", test_dll(0x0100_0000, 0x0100_0000, true))],
        );
        assert_eq!(
            load(&mut machine, "big.dll"),
            Err(format!(
                "cannot load \"big.dll\": its image of 0x1000000 bytes does not fit in free \
                 guest memory of {memory_bytes:#x} bytes"
            ))
        );
        assert_nothing_mapped_for(&machine, "big.dll");
    }

    fn assert_nothing_mapped_for(machine: &Machine, name: &str) {
        assert!(machine.module_image_range(name).is_none(), "{name}");
        assert!(
            machine
                .memory
                .mappings
                .vec()
                .iter()
                .all(|mapping| mapping.module.as_deref() != Some(name)),
            "{name}"
        );
    }

    /// A host can keep the top of guest memory for DLL images: allocations
    /// and relocated DLLs stay below the reservations, and a DLL whose base is
    /// in a gap between two reservations still loads there.
    #[test]
    fn reserved_guest_ranges_keep_allocations_and_relocated_dlls_out() {
        let budget = 16 << 20;
        let mut machine = machine_with_dlls(
            64 << 20,
            vec![
                ("hole.dll", test_dll(0x0200_0000, 0x3000, true)),
                ("inside.dll", test_dll(0x0300_0000, 0x3000, true)),
            ],
        );
        let hole = 0x0200_0000..0x0200_3000;
        machine
            .reserve_guest_range(budget, hole.start - budget)
            .unwrap();
        machine
            .reserve_guest_range(hole.end, (64 << 20) - hole.end)
            .unwrap();
        let buffer = machine.allocate_guest_mapping(1 << 20).unwrap();
        assert!(buffer + (1 << 20) <= budget, "{buffer:#x}");
        assert_eq!(load(&mut machine, "hole.dll"), Ok(hole.start));
        assert_relocated_pointer(&machine, hole.start);
        let inside = load(&mut machine, "inside.dll").unwrap();
        assert!(inside + 0x3000 <= budget, "{inside:#x}");
        assert_relocated_pointer(&machine, inside);
    }

    #[test]
    fn a_guest_range_is_reserved_only_when_free_aligned_and_inside_memory() {
        let mut machine = machine_with_dlls(64 << 20, Vec::new());
        let memory = 64u32 << 20;
        machine.reserve_guest_range(0x0200_0000, 0x1_0000).unwrap();
        for (address, length) in [
            (0x0200_0000, 0x1000), // overlaps the reservation
            (0x01FF_F000, 0x2000), // overlaps its start
            (0x0300_0800, 0x1000), // unaligned address
            (0x0300_0000, 0x0800), // unaligned length
            (0x0300_0000, 0),      // empty
            (0, 0x1000),           // below the lowest usable address
        ] {
            assert_eq!(
                machine.reserve_guest_range(address, length),
                Err(GuestMemoryError::RangeUnavailable { address, length }),
                "{address:#x}+{length:#x}"
            );
        }
        assert_eq!(
            machine.reserve_guest_range(memory - 0x1000, 0x2000),
            Err(GuestMemoryError::OutOfBounds {
                address: memory - 0x1000,
                length: 0x2000,
                memory_length: memory,
            })
        );
        assert_eq!(
            machine.reserve_guest_range(u32::MAX - 0xFFF, 0x2000),
            Err(GuestMemoryError::AddressOverflow)
        );
        machine
            .reserve_guest_range(memory - 0x1000, 0x1000)
            .unwrap();
    }

    #[test]
    fn host_module_extension_is_used_for_load_lookup_and_detach() {
        let host = NoHost {
            module_extensions: vec!["widget".into()],
            module_fixture: true,
            ..NoHost::default()
        };
        let mut machine = Machine::with_limits(Box::new(host), MachineLimits::default()).unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        assert_eq!(machine.resolve_dll("PROBE.CPL").name(), "probe.cpl.dll");
        assert_eq!(machine.resolve_dll("PROBE.WIDGET").name(), "probe.widget");

        machine.start_load_dll("PROBE.WIDGET".into()).unwrap();
        run_bounded(&mut machine);
        let module = machine.take_task_result().unwrap().unwrap();
        assert_ne!(module, 0);
        assert!(machine.module_image_range("probe.widget").is_some());
        machine.start_unload_dll("probe.WIDGET".into()).unwrap();
        run_bounded(&mut machine);
        assert_eq!(machine.take_task_result().unwrap().unwrap(), module);
        assert!(machine.module_image_range("probe.widget").is_none());
    }

    #[test]
    fn portable_dll_lifecycle_calls_process_detach_once() {
        let mut machine = Machine::with_limits(
            Box::new(NoHost::default()),
            MachineLimits {
                memory_bytes: 64 << 20,
                instructions: Some(50_000),
                host_calls: Some(16),
                bulk_memory_bytes: None,
                file_mappings: FileMappingLimits::DEFAULT,
            },
        )
        .unwrap();
        machine.prepare_process("probe.exe".into()).unwrap();
        machine
            .start_load_dll("retrowin32_test.dll".into())
            .unwrap();
        run_bounded(&mut machine);
        machine.take_task_result().unwrap().unwrap();

        let recorded = machine.allocate_guest_bytes(&[0; 12]).unwrap();
        let mut entry = Vec::new();
        for (stack_offset, destination) in [(4u8, recorded), (8, recorded + 4), (12, recorded + 8)]
        {
            entry.extend_from_slice(&[0x8B, 0x44, 0x24, stack_offset]); // mov eax,[esp+n]
            entry.push(0xA3); // mov [absolute],eax
            entry.extend_from_slice(&destination.to_le_bytes());
        }
        entry.extend_from_slice(&[0xB8, 1, 0, 0, 0]); // mov eax,1
        entry.extend_from_slice(&[0xC2, 12, 0]); // ret 12 (stdcall)
        let entry_point = machine.allocate_guest_bytes(&entry).unwrap();
        let image_base = 0x50_0000;
        kernel32::get_state(&machine).modules.insert(
            HMODULE::from_raw(image_base),
            kernel32::loader::Module {
                name: "lifecycle.dll".into(),
                image_base,
                image_size: 0x1000,
                entry_point: Some(entry_point),
                ..Default::default()
            },
        );

        machine.start_unload_dll("lifecycle.dll".into()).unwrap();
        run_bounded(&mut machine);
        assert_eq!(machine.take_task_result().unwrap().unwrap(), image_base);
        assert_eq!(
            machine.read_guest_bytes(recorded, 12).unwrap(),
            [
                image_base.to_le_bytes(),
                0u32.to_le_bytes(),
                0u32.to_le_bytes(),
            ]
            .concat()
        );
        assert!(machine.module_image_range("lifecycle.dll").is_none());

        machine.write_guest_bytes(recorded, &[0xFF; 12]).unwrap();
        machine.start_unload_dll("lifecycle.dll".into()).unwrap();
        run_bounded(&mut machine);
        assert_eq!(
            machine.take_task_result().unwrap().unwrap_err(),
            "\"lifecycle.dll\" is not loaded"
        );
        assert_eq!(machine.read_guest_bytes(recorded, 12).unwrap(), [0xFF; 12]);
    }

    fn run_bounded(machine: &mut Machine) {
        for _ in 0..100_000 {
            if !machine.run() {
                return;
            }
        }
        panic!(
            "guest task did not stop: status={:?} cpu={:?} eip={:#x} instructions={} host_calls={}",
            machine.emu.status,
            machine.emu.x86.cpu().state,
            machine.emu.x86.cpu().regs.eip,
            machine.emu.x86.instr_count,
            machine.emu.host_calls,
        );
    }
}
