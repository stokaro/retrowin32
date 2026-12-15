//! Implementation of the `win32::host::FileSystem` trait.

use crate::host::Env;
use std::{
    fs::FileTimes,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use win32::host::ERROR;
use win32::{UnixPath, WindowsPath, WindowsPathBuf};

struct File {
    f: std::fs::File,
}

impl win32::host::File for File {
    fn stat(&self) -> Result<win32::host::Stat, ERROR> {
        let meta = self.f.metadata()?;
        Ok(metadata_to_stat(&meta))
    }

    fn set_len(&self, len: u64) -> Result<(), ERROR> {
        self.f.set_len(len)?;
        Ok(())
    }

    fn set_times(&self, changes: win32::host::FileTimeChanges) -> Result<(), ERROR> {
        if changes.created.is_some() {
            return Err(ERROR::NOT_SUPPORTED);
        }
        let mut times = FileTimes::new();
        if let Some(nanos) = changes.accessed {
            times = times.set_accessed(unix_nanos_to_system_time(nanos)?);
        }
        if let Some(nanos) = changes.modified {
            times = times.set_modified(unix_nanos_to_system_time(nanos)?);
        }
        if changes.accessed.is_none() && changes.modified.is_none() {
            return Ok(());
        }
        self.f.set_times(times).map_err(|error| match error.kind() {
            std::io::ErrorKind::PermissionDenied => ERROR::ACCESS_DENIED,
            std::io::ErrorKind::InvalidInput => ERROR::INVALID_PARAMETER,
            _ => ERROR::NOT_SUPPORTED,
        })
    }
}

fn unix_nanos_to_system_time(nanos: i64) -> Result<SystemTime, ERROR> {
    let span = Duration::from_nanos(nanos.unsigned_abs());
    if nanos < 0 {
        UNIX_EPOCH.checked_sub(span)
    } else {
        UNIX_EPOCH.checked_add(span)
    }
    .ok_or(ERROR::INVALID_PARAMETER)
}

#[cfg(test)]
mod file_time_tests {
    use super::*;
    use win32::host::File as _;

    #[test]
    fn sets_only_the_requested_modified_time() {
        let name = format!(
            "retrowin32-file-time-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("current time")
                .as_nanos()
        );
        let path = std::env::temp_dir().join(name);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .expect("create a temporary file");
        let file = File { f: file };
        let before = file.f.metadata().expect("metadata before change");
        let expected = 1_704_067_200_000_000_000;
        file.set_times(win32::host::FileTimeChanges {
            modified: Some(expected),
            ..Default::default()
        })
        .expect("set the modified time");
        let after = file.f.metadata().expect("metadata after change");
        let actual = after
            .modified()
            .expect("modified time")
            .duration_since(UNIX_EPOCH)
            .expect("after Unix epoch")
            .as_nanos();
        assert_eq!(actual, expected as u128);
        assert_eq!(
            before.accessed().expect("access time"),
            after.accessed().expect("access time")
        );
        assert!(matches!(
            file.set_times(win32::host::FileTimeChanges {
                created: Some(expected),
                ..Default::default()
            }),
            Err(ERROR::NOT_SUPPORTED)
        ));
        std::fs::remove_file(path).expect("remove temporary file");
    }
}

impl std::io::Read for File {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.f.read(buf)
    }
}

impl std::io::Write for File {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.f.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.f.flush()
    }
}

impl std::io::Seek for File {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.f.seek(pos)
    }
}

struct ReadDirIter {
    iter: std::fs::ReadDir,
}

impl win32::host::ReadDir for ReadDirIter {
    fn next(&mut self) -> Result<Option<win32::host::ReadDirEntry>, ERROR> {
        match self.iter.next() {
            Some(entry) => {
                let entry = entry?;
                let name = entry
                    .path()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                let meta = entry.metadata().unwrap();
                Ok(Some(win32::host::ReadDirEntry {
                    name,
                    stat: metadata_to_stat(&meta),
                }))
            }
            None => Ok(None),
        }
    }
}

struct ReadDirFile {
    file: win32::host::ReadDirEntry,
    consumed: bool,
}

impl win32::host::ReadDir for ReadDirFile {
    fn next(&mut self) -> Result<Option<win32::host::ReadDirEntry>, ERROR> {
        if self.consumed {
            Ok(None)
        } else {
            self.consumed = true;
            Ok(Some(self.file.clone()))
        }
    }
}

impl win32::host::FileSystem for Env {
    fn current_dir(&self) -> Result<WindowsPathBuf, ERROR> {
        let path = std::env::current_dir()?;
        Ok(host_to_windows_path(&path))
    }

    fn open(
        &self,
        path: &WindowsPath,
        options: win32::host::FileOptions,
    ) -> Result<Box<dyn win32::host::File>, ERROR> {
        let path = windows_to_host_path(path);
        log::debug!("open({path:?}, {options:?})");
        let f = std::fs::File::options()
            .read(options.read)
            .write(options.write)
            .truncate(options.truncate)
            .create(options.create)
            .create_new(options.create_new)
            .open(path)?;
        Ok(Box::new(File { f }))
    }

    fn stat(&self, path: &WindowsPath) -> Result<win32::host::Stat, ERROR> {
        let path = windows_to_host_path(path);
        let meta = std::fs::metadata(path)?;
        Ok(metadata_to_stat(&meta))
    }

    fn read_dir(&self, path: &WindowsPath) -> Result<Box<dyn win32::host::ReadDir>, ERROR> {
        let path = windows_to_host_path(path);
        let full_path = std::fs::canonicalize(path)?;
        let meta = std::fs::metadata(&full_path)?;
        if meta.is_dir() {
            let iter = std::fs::read_dir(&full_path)?;
            Ok(Box::new(ReadDirIter { iter }))
        } else {
            let filename = full_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let file = win32::host::ReadDirEntry {
                name: filename,
                stat: metadata_to_stat(&meta),
            };
            Ok(Box::new(ReadDirFile {
                file,
                consumed: false,
            }))
        }
    }

    fn create_dir(&self, path: &WindowsPath) -> Result<(), ERROR> {
        let path = windows_to_host_path(path);
        std::fs::create_dir(path)?;
        Ok(())
    }

    fn remove_file(&self, path: &WindowsPath) -> Result<(), ERROR> {
        let path = windows_to_host_path(path);
        std::fs::remove_file(path)?;
        Ok(())
    }

    fn remove_dir(&self, path: &WindowsPath) -> Result<(), ERROR> {
        let path = windows_to_host_path(path);
        std::fs::remove_dir(path)?;
        Ok(())
    }
}

/// Convert a `SystemTime` to nanoseconds relative to the Unix epoch.
fn system_time_to_nanos(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i64,
        Err(e) => -(e.duration().as_nanos() as i64),
    }
}

fn metadata_to_stat(meta: &std::fs::Metadata) -> win32::host::Stat {
    let kind = if meta.is_dir() {
        win32::host::StatKind::Directory
    } else if meta.is_file() {
        win32::host::StatKind::File
    } else {
        win32::host::StatKind::Symlink
    };
    win32::host::Stat {
        kind,
        size: meta.len(),
        atime: meta.accessed().map_or(0, system_time_to_nanos),
        ctime: meta.created().map_or(0, system_time_to_nanos),
        mtime: meta.modified().map_or(0, system_time_to_nanos),
    }
}

#[cfg(unix)]
fn windows_to_host_path(mut path: &WindowsPath) -> PathBuf {
    path = path
        .strip_prefix("\\\\?\\")
        .or_else(|_| path.strip_prefix("\\\\.\\"))
        .unwrap_or(path);
    path = path
        .strip_prefix("Z:")
        .or_else(|_| path.strip_prefix("z:"))
        .unwrap_or(path);
    let unix = path.with_unix_encoding();
    PathBuf::from(unix.as_path())
}

#[cfg(unix)]
fn host_to_windows_path(path: &Path) -> WindowsPathBuf {
    let unix_path = UnixPath::new(path.as_os_str().as_encoded_bytes());
    let windows_path = unix_path.with_windows_encoding();
    if unix_path.is_absolute() {
        WindowsPath::new("Z:").join(windows_path)
    } else {
        windows_path
    }
}

#[cfg(windows)]
#[inline]
fn windows_to_host_path(path: &WindowsPath) -> PathBuf {
    PathBuf::from(path)
}

#[cfg(windows)]
#[inline]
fn host_to_windows_path(path: &Path) -> WindowsPathBuf {
    WindowsPathBuf::from(path.as_os_str().as_encoded_bytes())
}
