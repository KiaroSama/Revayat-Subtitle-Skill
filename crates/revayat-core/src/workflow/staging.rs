use super::contract::io_error;
#[cfg(not(unix))]
use super::contract::linked;
#[cfg(unix)]
use super::contract::value_error;
#[cfg(unix)]
use rustix::{
    fd::OwnedFd,
    fs::{AtFlags, CWD, Dir, Mode, OFlags, fstat, mkdirat, openat, statat, unlinkat},
    io::{Errno, Result as UnixResult},
};
#[cfg(not(unix))]
use same_file::Handle;
#[cfg(not(unix))]
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct StagedDir {
    path: PathBuf,
    #[cfg(unix)]
    original: Option<(OwnedFd, OwnedFd)>,
    #[cfg(not(unix))]
    original: Option<Handle>,
}

impl StagedDir {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn keep(mut self) -> PathBuf {
        self.original = None;
        std::mem::take(&mut self.path)
    }
}

impl AsRef<Path> for StagedDir {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl Drop for StagedDir {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some((parent, original)) = &self.original
            && let Some(name) = self.path.file_name()
        {
            warn_on_cleanup_error(
                remove_staging(parent, name, original).map_err(Into::into),
                crate::runtime::logging::stderr_line,
            );
        }
        #[cfg(not(unix))]
        if let Some(original) = &self.original {
            warn_on_cleanup_error(
                remove_owned_staging(&self.path, original),
                crate::runtime::logging::stderr_line,
            );
        }
    }
}

fn warn_on_cleanup_error(result: std::io::Result<()>, warn: impl FnOnce(&str)) {
    if result.is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound) {
        warn("WARNING: Workspace staging cleanup failed.");
    }
}

#[cfg(test)]
#[test]
fn p110_staging_cleanup_warning() {
    let mut warnings = Vec::new();
    let mut warn = |line: &str| warnings.push(line.to_owned());
    warn_on_cleanup_error(Ok(()), &mut warn);
    warn_on_cleanup_error(Err(std::io::ErrorKind::NotFound.into()), &mut warn);
    warn_on_cleanup_error(
        Err(std::io::Error::other("private subtitle data")),
        &mut warn,
    );
    assert_eq!(warnings, ["WARNING: Workspace staging cleanup failed."]);
}

#[cfg(not(unix))]
fn remove_owned_staging(path: &Path, original: &Handle) -> std::io::Result<()> {
    #[cfg(windows)]
    let guard = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_SHARE_READ_WRITE: u32 = 0x0000_0003;
        // Deny DELETE sharing so this directory cannot move during child cleanup.
        let guard = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let metadata = guard.metadata()?;
        if !metadata.is_dir() || linked(&metadata) {
            return Ok(());
        }
        guard
    };
    let still_owned = || {
        fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !linked(&m))
            && Handle::from_path(path).is_ok_and(|current| &current == original)
    };
    if !still_owned() {
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let child = entry?.path();
        if !still_owned() {
            return Ok(());
        }
        let metadata = fs::symlink_metadata(&child)?;
        if !metadata.is_dir() {
            fs::remove_file(child)?;
        } else if linked(&metadata) {
            fs::remove_dir(child)?;
        } else {
            fs::remove_dir_all(child)?;
        }
    }
    #[cfg(windows)]
    drop(guard);
    if still_owned() {
        fs::remove_dir(path)?;
    }
    Ok(())
}

#[cfg(unix)]
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

#[cfg(unix)]
fn remove_staging(
    parent: &OwnedFd,
    name: impl rustix::path::Arg + Copy,
    dir: &OwnedFd,
) -> UnixResult<()> {
    let owned = fstat(dir)?;
    let unchanged = || {
        statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)
            .is_ok_and(|entry| (entry.st_dev, entry.st_ino) == (owned.st_dev, owned.st_ino))
    };
    if !unchanged() {
        return Ok(());
    }
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        match openat(dir, name, DIR_FLAGS, Mode::empty()) {
            Ok(child) if fstat(&child)?.st_dev == owned.st_dev => {
                remove_staging(dir, name, &child)?;
            }
            Ok(_) => return Err(Errno::XDEV),
            Err(Errno::NOTDIR | Errno::LOOP) => unlinkat(dir, name, AtFlags::empty())?,
            Err(error) => return Err(error),
        }
    }
    if unchanged() {
        unlinkat(parent, name, AtFlags::REMOVEDIR)?;
    }
    Ok(())
}

#[cfg(unix)]
fn create_staging(
    parent: &OwnedFd,
    name: &std::ffi::OsStr,
    open: impl FnOnce() -> UnixResult<OwnedFd>,
) -> UnixResult<OwnedFd> {
    mkdirat(parent, name, Mode::RWXU)?;
    open().inspect_err(|_| {
        let _ = unlinkat(parent, name, AtFlags::REMOVEDIR);
    })
}

#[cfg(unix)]
pub fn stage(parent: &Path, prefix: &str) -> Result<StagedDir, String> {
    let parent = std::path::absolute(parent).map_err(io_error)?;
    let parent_fd =
        openat(CWD, &parent, DIR_FLAGS, Mode::empty()).map_err(|error| io_error(error.into()))?;
    let stat = fstat(&parent_fd).map_err(|error| io_error(error.into()))?;
    let uid = rustix::process::geteuid().as_raw();
    // Trust owner-controlled parents, including root-owned sticky temporary directories.
    if stat.st_uid != uid && stat.st_uid != 0
        || stat.st_mode & 0o002 != 0 && stat.st_mode & 0o1000 == 0
    {
        return Err(value_error("Staging requires a protected parent directory"));
    }
    let temporary = tempfile::Builder::new()
        .prefix(prefix)
        .rand_bytes(6)
        .disable_cleanup(true)
        .make_in(&parent, |path| {
            let name = path
                .file_name()
                .filter(|_| path.parent() == Some(parent.as_path()))
                .ok_or(std::io::ErrorKind::InvalidInput)?;
            Ok(create_staging(&parent_fd, name, || {
                openat(&parent_fd, name, DIR_FLAGS, Mode::empty())
            })?)
        })
        .map_err(io_error)?;
    let (original, path) = temporary.keep().map_err(|error| io_error(error.error))?;
    Ok(StagedDir {
        path,
        original: Some((parent_fd, original)),
    })
}

#[cfg(not(unix))]
pub fn stage(parent: &Path, prefix: &str) -> Result<StagedDir, String> {
    let path = tempfile::Builder::new()
        .prefix(prefix)
        .rand_bytes(6)
        .tempdir_in(parent)
        .map_err(io_error)?
        .keep();
    let original = Handle::from_path(&path).map_err(io_error)?;
    Ok(StagedDir {
        path,
        original: Some(original),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn failed_staging_open_removes_the_empty_directory_and_preserves_the_error()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let parent = openat(CWD, root.path(), DIR_FLAGS, Mode::empty())?;
        let name = std::ffi::OsStr::new("staging");
        let result = create_staging(&parent, name, || {
            assert!(root.path().join(name).is_dir());
            Err(Errno::ACCESS)
        });
        assert!(matches!(result, Err(Errno::ACCESS)));
        assert!(matches!(
            statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW),
            Err(Errno::NOENT)
        ));
        Ok(())
    }
}
