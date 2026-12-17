#![allow(non_snake_case)]
#![allow(non_camel_case_types)]

mod builtin;
mod command_line;
mod console;
mod dll;
mod env;
mod exception;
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

pub use console::screen_cells as console_screen_cells;
pub use file::HFILE;
pub use file::stdio::{STDERR_HFILE, STDOUT_HFILE};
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

    fn image_bytes() -> Vec<u8> {
        let file = pe::File::parse(DLL.raw).expect("parse the generated kernel32 image");
        let mut image = vec![0; file.opt_header.SizeOfImage as usize];
        let headers = usize::try_from(file.opt_header.SizeOfHeaders)
            .expect("header size fits usize")
            .min(DLL.raw.len());
        image[..headers].copy_from_slice(&DLL.raw[..headers]);
        for section in &file.sections {
            let source = section.PointerToRawData as usize;
            let length = section.SizeOfRawData as usize;
            let destination = section.VirtualAddress as usize;
            image[destination..destination + length]
                .copy_from_slice(&DLL.raw[source..source + length]);
        }
        image
    }

    #[test]
    fn exports_precise_system_time() {
        assert!(
            DLL.shims
                .iter()
                .any(|shim| shim.name == "GetSystemTimePreciseAsFileTime")
        );
    }

    #[test]
    fn generated_image_exports_match_shim_order() {
        let file = pe::File::parse(DLL.raw).expect("parse the generated kernel32 image");
        let image = image_bytes();
        let directory = file
            .get_data_directory(pe::IMAGE_DIRECTORY_ENTRY::EXPORT)
            .and_then(|directory| directory.as_slice(&image))
            .map(pe::read_exports)
            .expect("kernel32 has an export directory");
        let names = directory
            .names(&image)
            .map(|(name, index)| {
                (
                    usize::from(index),
                    std::str::from_utf8(name).expect("export name is ASCII"),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>();

        let exported_functions: Vec<_> = directory
            .fns(&image)
            .enumerate()
            .filter(|(_, address)| *address != 0)
            .take(DLL.shims.len())
            .collect();
        assert_eq!(exported_functions.len(), DLL.shims.len());
        for ((index, _), shim) in exported_functions.into_iter().zip(DLL.shims) {
            assert_eq!(names.get(&index).copied(), Some(shim.name));
        }
    }
}
