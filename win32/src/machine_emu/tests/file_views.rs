use super::*;
use std::cell::RefCell;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};

#[derive(Clone)]
struct File(Rc<RefCell<Cursor<Vec<u8>>>>);

impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().read(buf)
    }
}
impl Write for File {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Seek for File {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.borrow_mut().seek(pos)
    }
}

impl host::File for File {
    fn stat(&self) -> Result<host::Stat, host::ERROR> {
        Ok(host::Stat {
            kind: host::StatKind::File,
            size: self.0.borrow().get_ref().len() as u64,
            atime: 0,
            ctime: 0,
            mtime: 0,
        })
    }

    fn set_len(&self, _: u64) -> Result<(), host::ERROR> {
        Err(host::ERROR::NOT_SUPPORTED)
    }

    fn mapping(&self, _: bool) -> Result<Box<dyn host::FileMapping>, host::ERROR> {
        Ok(Box::new(self.clone()))
    }
}

impl host::FileMapping for File {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), host::ERROR> {
        let start = offset as usize;
        let file = self.0.borrow();
        let data = file
            .get_ref()
            .get(start..start + buf.len())
            .ok_or(host::ERROR::INVALID_DATA)?;
        buf.copy_from_slice(data);
        Ok(())
    }

    fn write_at(&self, offset: u64, buf: &[u8]) -> Result<(), host::ERROR> {
        let start = offset as usize;
        let mut file = self.0.borrow_mut();
        let data = file
            .get_mut()
            .get_mut(start..start + buf.len())
            .ok_or(host::ERROR::INVALID_DATA)?;
        data.copy_from_slice(buf);
        Ok(())
    }
}

fn prepare(budget: usize) -> (Machine, File, u32) {
    let limits = MachineLimits {
        bulk_memory_bytes: Some(budget),
        ..MachineLimits::default()
    };
    let mut machine = Machine::with_limits(Box::new(NoHost::default()), limits).unwrap();
    machine.prepare_process("probe.exe".into()).unwrap();
    let mut file = File(Rc::new(RefCell::new(Cursor::new(vec![0x55; 0x10004]))));
    file.seek(SeekFrom::Start(77)).unwrap();
    let handle = kernel32::file::get_state(&machine)
        .files
        .add(Box::new(file.clone()));
    (machine, file, handle.raw)
}

fn invoke(m: &mut Machine, name: &str, args: &[u32]) -> u32 {
    let shim = kernel32::DLL.shims.iter().find(|s| s.name == name).unwrap();
    call_shim(m, shim, args)
}

#[test]
fn view_survives_both_handles_and_writes_only_the_mapped_range() {
    let (mut m, file, handle) = prepare(1 << 20);
    let count = m.memory.mappings.vec().len();
    let section = invoke(&mut m, "CreateFileMappingA", &[handle, 0, 4, 0, 0, 0]);
    assert_ne!(section, 0);
    assert_ne!(section, handle);
    assert_ne!(invoke(&mut m, "CloseHandle", &[handle]), 0);
    let base = invoke(&mut m, "MapViewOfFile", &[section, 2, 0, 0x10000, 0]);
    assert_ne!(base, 0);
    assert_eq!(base % 65536, 0);
    assert_eq!(m.mem().sub32(base, 5), &[0x55, 0x55, 0x55, 0x55, 0]);
    assert_eq!(invoke(&mut m, "MapViewOfFile", &[section, 4, 0, 0, 1]), 0);
    assert_ne!(invoke(&mut m, "CloseHandle", &[section]), 0);
    assert_eq!(invoke(&mut m, "CloseHandle", &[section]), 0);
    assert_eq!(invoke(&mut m, "MapViewOfFile", &[section, 4, 0, 0, 1]), 0);
    m.mem().sub32_mut(base, 5).copy_from_slice(b"test!");
    assert_eq!(invoke(&mut m, "UnmapViewOfFile", &[base + 1]), 0);
    assert_eq!(file.0.borrow().get_ref()[0x10000], 0x55);
    assert_ne!(invoke(&mut m, "UnmapViewOfFile", &[base]), 0);
    assert_eq!(invoke(&mut m, "UnmapViewOfFile", &[base]), 0);
    assert_eq!(m.mem().sub32(base, 5), &[0; 5]);
    assert_eq!(file.0.borrow().position(), 77);
    assert_eq!(&file.0.borrow().get_ref()[0xffff..], b"\x55test");
    assert_eq!(m.memory.mappings.vec().len(), count);
    assert_eq!(m.bulk_memory_work(), 8192 + 4);
}

#[test]
fn views_require_an_opted_in_file_and_check_access_and_extent() {
    let (mut m, file, handle) = prepare(1 << 20);
    let denied = kernel32::file::get_state(&m)
        .files
        .add(Box::new(TestFile(Cursor::new(vec![0; 4]))));
    for args in [
        [denied.raw, 0, 2, 0, 0, 0],
        [u32::MAX, 0, 2, 0, 0, 0],
        [handle, 1, 2, 0, 0, 0],
        [handle, 0, 2, 0, 0, u32::MAX],
        [handle, 0, 0x40, 0, 0, 0],
        [handle, 0, 2, 1, 0, 0],
    ] {
        assert_eq!(invoke(&mut m, "CreateFileMappingA", &args), 0);
    }
    let section = invoke(&mut m, "CreateFileMappingA", &[handle, 0, 2, 0, 8, 0]);
    assert_ne!(section, 0);
    for args in [
        [handle, 4, 0, 0, 0],
        [section, 2, 0, 0, 0],
        [section, 0xf001f, 0, 0, 0],
        [section, 4, 0, 1, 0],
        [section, 4, u32::MAX, 0, 0],
        [section, 4, 0, 0, 9],
        [section, 0x20, 0, 0, 0],
    ] {
        assert_eq!(invoke(&mut m, "MapViewOfFile", &args), 0);
    }
    assert_eq!(m.bulk_memory_work(), 0);
    let base = invoke(&mut m, "MapViewOfFile", &[section, 4, 0, 0, 3]);
    assert_ne!(base, 0);
    assert_eq!(m.mem().sub32(base, 4), &[0x55, 0x55, 0x55, 0]);
    m.mem().sub32_mut(base, 3).fill(7);
    assert_ne!(invoke(&mut m, "UnmapViewOfFile", &[base]), 0);
    assert_eq!(file.0.borrow().get_ref()[0], 0x55);
    assert_eq!(
        invoke(&mut m, "MapViewOfFile", &[section, 4, 0, 0, 0]),
        base
    );
    assert_eq!(m.mem().sub32(base, 1), &[0x55]);
}

#[test]
fn exhausted_copy_budget_and_failed_io_keep_state_consistent() {
    let (mut m, file, handle) = prepare(8192);
    let count = m.memory.mappings.vec().len();
    let section = invoke(&mut m, "CreateFileMappingA", &[handle, 0, 4, 0, 0, 0]);
    file.0.borrow_mut().get_mut().clear();
    assert_eq!(invoke(&mut m, "MapViewOfFile", &[section, 4, 0, 0, 8]), 0);
    assert_eq!(m.memory.mappings.vec().len(), count);
    assert_eq!(invoke(&mut m, "MapViewOfFile", &[section, 4, 0, 0, 8]), 0);
    assert!(matches!(m.emu.x86.cpu().state, x86::CPUState::Error(_)));
    assert_eq!(m.memory.mappings.vec().len(), count);
}

#[test]
fn failed_writeback_preserves_the_view_for_retry() {
    let (mut m, file, handle) = prepare(1 << 20);
    let section = invoke(&mut m, "CreateFileMappingA", &[handle, 0, 4, 0, 0, 0]);
    let base = invoke(&mut m, "MapViewOfFile", &[section, 0xf001f, 0, 0, 4]);
    assert_ne!(base, 0);
    m.mem().sub32_mut(base, 4).fill(8);
    file.0.borrow_mut().get_mut().clear();
    assert_eq!(invoke(&mut m, "UnmapViewOfFile", &[base]), 0);
    assert_eq!(m.mem().sub32(base, 4), &[8; 4]);
    file.0.borrow_mut().get_mut().resize(4, 3);
    assert_ne!(invoke(&mut m, "UnmapViewOfFile", &[base]), 0);
    assert_eq!(&file.0.borrow().get_ref()[..], &[8; 4]);
}
