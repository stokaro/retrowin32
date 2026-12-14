#![allow(non_snake_case)]
#![allow(non_camel_case_types)]

mod builtin;
mod command_line;
mod console;
mod dll;
mod env;
pub mod file;
mod ini;
mod init;
mod libc;
pub mod loader;
mod memory;
mod misc;
mod nls;
mod pipe;
mod process;
mod resource;
mod state;
mod sync;
pub mod thread;
mod time;

pub use builtin::DLL;

pub use file::HFILE;
pub use init::peb_mut;
pub use misc::SECURITY_ATTRIBUTES;
pub use process::CURRENT_PROCESS_HANDLE;
pub use state::{KernelObject, KernelObjectsMethods, State, get_state};
pub use sync::{event::HEVENT, wait::wait_for_events};
pub use thread::{Thread, create_thread, current_thread, teb_mut};
pub use time::{FILETIME, Sleep};

#[cfg(test)]
mod tests {
    use super::DLL;

    #[test]
    fn exports_precise_system_time() {
        assert!(
            DLL.shims
                .iter()
                .any(|shim| shim.name == "GetSystemTimePreciseAsFileTime")
        );
    }
}
