//! The central x86 machine object.

use crate::{
    Register,
    fpu::FPU,
    icache::{BasicBlock, InstrCache},
    ops,
    registers::{Flags, Registers},
};
use memory::Mem;
use std::{
    cell::Cell,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll},
};

#[derive(Debug, Default, PartialEq, Eq)]
pub enum CPUState {
    #[default]
    Running,
    Blocked(Option<u32>),
    DebugBreak,
    SysCall,
    Error(String),
    Free,
}

impl CPUState {
    pub fn is_running(&self) -> bool {
        matches!(self, CPUState::Running)
    }
}

/// When eip==MAGIC_ADDR, the CPU executes futures (async tasks) rather than x86 code.
const MAGIC_ADDR: u32 = 0xFFFF_FFF0;

// Similar to futures::future::BoxFuture, but 'static + !Send.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T>>>;

#[derive(Default)]
pub struct CPU {
    pub regs: Registers,
    // Flags are in principle a register but we moved it outside of regs for lifetime reasons,
    // because there are operations we want to do over mut regs and flags at the same time.
    // TODO: this may no longer be necessary (?)
    pub flags: Flags,
    pub fpu: FPU,

    pub state: CPUState,

    /// If eip==MAGIC_ADDR, then the next step is to poll a future rather than
    /// executing a basic block.  The future result sets the next eip.
    futures: Vec<PendingCall>,

    work: Rc<Cell<WorkBudget>>,
}

/// A host call that is waiting for the guest, and the guest stack pointer
/// when the call began. Everything the call pushes on the guest stack lies
/// below that address.
struct PendingCall {
    esp: u32,
    future: BoxFuture<u32>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct WorkBudget {
    used: usize,
    limit: Option<usize>,
}

impl CPU {
    pub fn err(&mut self, msg: String) {
        self.state = CPUState::Error(msg);
    }

    pub fn charge_bulk_memory(&mut self, bytes: usize) -> bool {
        let budget = self.work.get();
        if budget.limit.is_none() {
            return true;
        }
        let Some(used) = budget.used.checked_add(bytes) else {
            self.err("guest bulk-memory work counter overflow".into());
            return false;
        };
        if let Some(limit) = budget.limit
            && used > limit
        {
            self.err(format!(
                "guest bulk-memory work limit reached: used {}, requested {}, limit {} bytes",
                budget.used, bytes, limit
            ));
            return false;
        }
        self.work.set(WorkBudget { used, ..budget });
        true
    }

    /// Jump to an address, verifying it's within valid bounds.
    pub fn jmp(&mut self, mem: Mem, addr: u32) {
        if addr < 0x1000 {
            self.err(format!(
                "jmp to null page addr={addr:x} after {:x}",
                self.regs.eip
            ));
            return;
        }
        if mem.is_oob::<u8>(addr) && addr != MAGIC_ADDR {
            self.err(format!("jmp to oob addr={addr:x}"));
            return;
        }
        self.regs.eip = addr;
    }

    /// Set up the CPU such that we are making a Rust->x86 call, returning a Future
    /// that completes when the x86 call returns.
    pub fn call_x86(&mut self, mem: Mem, func: u32, args: Vec<u32>) -> X86Future {
        self.call_x86_with_cleanup(mem, func, args, false)
    }

    /// Call a cdecl function, restoring the arguments from the stack after it
    /// returns.  Windows API shims are normally stdcall; legacy plugin entry
    /// points and callbacks use cdecl instead.
    pub fn call_x86_cdecl(&mut self, mem: Mem, func: u32, args: Vec<u32>) -> X86Future {
        self.call_x86_with_cleanup(mem, func, args, true)
    }

    fn call_x86_with_cleanup(
        &mut self,
        mem: Mem,
        func: u32,
        args: Vec<u32>,
        caller_cleans_stack: bool,
    ) -> X86Future {
        // Save original esp, as that's the marker that we use to know when the call is done.
        let esp = self.regs.get32(Register::ESP);
        let argument_bytes = u32::try_from(args.len())
            .expect("x86 call argument count must fit in u32")
            .checked_mul(4)
            .expect("x86 call argument byte count must fit in u32");
        // Push the args in reverse order.
        for &arg in args.iter().rev() {
            ops::push(self, mem, arg);
        }
        ops::push(self, mem, MAGIC_ADDR); // return address
        self.jmp(mem, func);

        // Clear registers to make traces clean.
        // Other registers are callee-saved per ABI.
        self.regs.set32(Register::EAX, 0);
        self.regs.set32(Register::ECX, 0);
        self.regs.set32(Register::EDX, 0);

        X86Future {
            cpu: self,
            esp,
            caller_cleanup: caller_cleans_stack.then_some(argument_bytes),
        }
    }

    /// Set up the CPU such that we are making an x86->async call, enqueuing a Future
    /// that is polled the next time the CPU executes.
    pub fn call_async(&mut self, future: BoxFuture<u32>) {
        let esp = self.regs.get32(Register::ESP);
        self.drop_abandoned_calls(esp);
        self.regs.eip = MAGIC_ADDR;
        self.futures.push(PendingCall { esp, future });
    }

    /// Guest code can leave a host call without returning to it. For example,
    /// an exception handler called during `RaiseException` may jump to a catch
    /// block in an outer frame. Each pending call waits for a guest call made
    /// below the stack pointer it started with, so a guest running above that
    /// address has abandoned it. Drop such calls so that the call that the
    /// guest does return to can finish.
    fn drop_abandoned_calls(&mut self, esp: u32) {
        while self.futures.last().is_some_and(|call| call.esp < esp) {
            self.futures.pop();
        }
    }

    fn async_executor(&mut self) {
        self.drop_abandoned_calls(self.regs.get32(Register::ESP));
        let Some(call) = self.futures.last_mut() else {
            self.err("guest returned to the host with no pending host call".into());
            return;
        };
        // TODO: we don't use the waker at all.  Rust doesn't like us passing a random null pointer
        // here but it seems like nothing accesses it(?).
        let mut context = Context::from_waker(futures::task::noop_waker_ref());
        let poll = call.future.as_mut().poll(&mut context);
        match poll {
            Poll::Ready(eip) => {
                self.futures.pop();
                self.regs.eip = eip;
            }
            Poll::Pending => {}
        }
    }

    pub fn block(&mut self, wait: Option<u32>) -> BlockFuture {
        self.state = CPUState::Blocked(wait);
        BlockFuture { cpu: self }
    }

    // Useful to disassemble this function (see misc/dump-fn.sh):
    // #[inline(never)]
    pub fn execute_block(&mut self, mem: Mem, block: &BasicBlock) -> usize {
        // Performance note: this function is the central hottest loop in the emulator.
        // Some things I've tried:
        // - changing eip to be a usize: worth a few percent when usize!=u32
        // - unrolling the loop: worth a few percent
        //   To try it:
        //   1) make loop iterative: loop { let Some(op) = iter.next() else { break }; ... }
        //   2) macro paste the block: macro_rules! unroll { ($code:tt) => { $code $code $code $code } }

        let mut count = 0;
        for op in block.ops.iter() {
            let prev_ip = self.regs.eip;
            self.regs.eip = op.next_ip();
            count += 1;
            op.execute(self, mem);
            match self.state {
                CPUState::Running => continue,
                CPUState::Error(_) => {
                    // Point the debugger at the failed instruction.
                    self.regs.eip = prev_ip;
                    break;
                }
                _ => break,
            }
        }
        count
    }
}

pub struct X86Future {
    // We assume the CPU is around for the duration of the future execution.
    // https://github.com/rust-lang/futures-rs/issues/316
    cpu: *mut CPU,
    esp: u32,
    caller_cleanup: Option<u32>,
}
impl Future for X86Future {
    type Output = u32;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        let cpu = self.cpu;
        let cpu = unsafe { &mut *cpu };
        let current_esp = cpu.regs.get32(Register::ESP);
        // A caller-cleanup call also accepts a callee that removed its own
        // arguments, as Windows does when it calls an exception handler.
        let completed = match self.caller_cleanup {
            Some(argument_bytes) => {
                current_esp == self.esp || current_esp.checked_add(argument_bytes) == Some(self.esp)
            }
            None => current_esp == self.esp,
        };
        if completed {
            if self.caller_cleanup.is_some() {
                cpu.regs.set32(Register::ESP, self.esp);
            }
            Poll::Ready(cpu.regs.get32(Register::EAX))
        } else {
            Poll::Pending
        }
    }
}

/// A future which polls until the given CPU is marked as no longer blocked.
pub struct BlockFuture {
    // We assume the CPU is around for the duration of the future execution.
    // https://github.com/rust-lang/futures-rs/issues/316
    cpu: *mut CPU,
}

impl Future for BlockFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        let cpu = self.cpu;
        let cpu = unsafe { &mut *cpu };
        if matches!(cpu.state, CPUState::Blocked(_)) {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    }
}

pub struct X86 {
    /// CPUs are boxed because their futures take pointers to self.
    pub cpus: Vec<Pin<Box<CPU>>>,
    pub cur_cpu: usize,

    /// Total number of instructions executed.
    pub instr_count: usize,

    work: Rc<Cell<WorkBudget>>,

    pub icache: InstrCache,
}

impl X86 {
    pub fn new() -> Self {
        X86 {
            cpus: Default::default(),
            cur_cpu: 0,
            instr_count: 0,
            work: Default::default(),
            icache: InstrCache::default(),
        }
    }

    pub fn set_bulk_memory_limit(&mut self, limit: Option<usize>) {
        debug_assert!(self.cpus.is_empty());
        self.work.set(WorkBudget { used: 0, limit });
    }

    pub fn bulk_memory_work(&self) -> usize {
        self.work.get().used
    }

    pub fn cpu(&self) -> &CPU {
        &*self.cpus[self.cur_cpu]
    }

    pub fn cpu_mut(&mut self) -> &mut CPU {
        &mut *self.cpus[self.cur_cpu]
    }

    pub fn new_cpu(&mut self) -> &mut CPU {
        let cpu = CPU {
            work: Rc::clone(&self.work),
            ..CPU::default()
        };
        self.cpus.push(Box::pin(cpu));
        self.cpus.last_mut().unwrap()
    }

    pub fn single_step_next_block(&mut self, mem: Mem) {
        let ip = self.cpu().regs.eip;
        if ip == MAGIC_ADDR {
            return;
        }
        self.icache.make_single_step(mem, ip);
    }

    /// Schedule the next runnable thread to run.
    pub fn schedule(&mut self) -> bool {
        // log::info!(
        //     "cpustate {:?}",
        //     self.cpus
        //         .iter()
        //         .map(|cpu| format!("{:?}", cpu.state))
        //         .collect::<Vec<_>>()
        // );
        // let prev = self.cur_cpu;

        // Common perf-sensitive case: find next runnable CPU.
        for i in 0..self.cpus.len() {
            let i = (self.cur_cpu + i + 1) % self.cpus.len();
            match self.cpus[i].state {
                CPUState::Running | CPUState::SysCall | CPUState::Error(_) => {
                    self.cur_cpu = i;
                    return true;
                }
                _ => {}
            }
        }

        // Otherwise, find the CPU that will unblock soonest.
        let mut soonest = None;
        for (i, cpu) in self.cpus.iter().enumerate() {
            match cpu.state {
                CPUState::Running | CPUState::Free => {}
                CPUState::DebugBreak | CPUState::Error(_) | CPUState::SysCall => {
                    self.cur_cpu = i;
                    return true;
                }
                CPUState::Blocked(wait) => match soonest {
                    None => soonest = Some((i, wait)),
                    Some((_, soonest_wait)) => {
                        if wait < soonest_wait {
                            soonest = Some((i, wait));
                        }
                    }
                },
            }
        }
        let Some((cpu, _)) = soonest else {
            return false;
        };
        self.cur_cpu = cpu;

        // if self.cur_cpu != prev || !self.cpu().state.is_running() {
        //     log::info!("cpu {prev}=>{} {:?}", self.cur_cpu, self.cpu().state);
        // }
        true
    }

    /// Execute one basic block starting at current ip.
    pub fn execute_block(&mut self, mem: Mem) {
        let cpu = &mut *self.cpus[self.cur_cpu];
        debug_assert!(cpu.state.is_running());
        if cpu.regs.eip == MAGIC_ADDR {
            cpu.async_executor();
            return;
        }
        let block = self.icache.get_block(mem, cpu.regs.eip);
        let count = cpu.execute_block(mem, block);
        self.instr_count = self.instr_count.wrapping_add(count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_memory_budget_is_shared_by_every_guest_thread() {
        let mut x86 = X86::new();
        x86.set_bulk_memory_limit(Some(3));
        assert!(x86.new_cpu().charge_bulk_memory(2));
        assert!(!x86.new_cpu().charge_bulk_memory(2));

        assert_eq!(x86.bulk_memory_work(), 2);
        assert_eq!(
            x86.cpus[1].state,
            CPUState::Error(
                "guest bulk-memory work limit reached: used 2, requested 2, limit 3 bytes".into()
            )
        );
    }

    #[test]
    fn null_page_jump_reports_the_instruction_boundary() {
        let bytes = [0_u8; 1];
        let mut cpu = CPU::default();
        cpu.regs.eip = 0x1234;

        cpu.jmp(Mem::from_slice(&bytes), 0);

        assert_eq!(
            cpu.state,
            CPUState::Error("jmp to null page addr=0 after 1234".into())
        );
    }
}
