//! Opening a file, making it and locking it.

use commit::Disk;
use file::FileError;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::marker::Brand;

type Result<T> = std::result::Result<T, FileError>;

/// A file on disk, whose reads, writes and syncs are proved.
pub type FileDisk = file::FileDisk<File, Brand>;

/// Opens the file, or makes one whose bytes `format` writes. Nobody else can open it until this is dropped.
pub fn open_file<F: Fn(&mut FileDisk) -> Result<()>>(path: &str, format: F) -> Result<FileDisk> {
    let disk = loop {
        if let Some(file) = open_if_there(path)? {
            lock(&file)?;
            break FileDisk::new(file);
        }
        if let Some(disk) = create(path, &format)? {
            break disk;
        }
    };
    // Also if it was there: a run that was killed may have named it, and not have synced that.
    let folder = File::open(folder_of(path)).map_err(FileError::Io)?;
    folder.sync_all().map_err(FileError::Io)?;
    Ok(disk)
}

/// Writes the file under another name first, so that it has its own only once it is whole. Returns None if somebody
/// else made it meanwhile.
fn create<F: Fn(&mut FileDisk) -> Result<()>>(path: &str, format: &F) -> Result<Option<FileDisk>> {
    let draft = format!("{path}.new");
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    let file = options.open(draft.as_str()).map_err(FileError::Io)?;
    lock(&file)?;
    // Only who holds the draft's lock gives the file its name, so from here on it stays missing.
    if open_if_there(path)?.is_some() {
        return Ok(None);
    }
    file.set_len(0).map_err(FileError::Io)?;
    let mut disk = FileDisk::new(file);
    format(&mut disk)?;
    disk.sync()?;
    fs::rename(draft.as_str(), path).map_err(FileError::Io)?;
    Ok(Some(disk))
}

fn open_if_there(path: &str) -> Result<Option<File>> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    match options.open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(FileError::Io(error)),
    }
}

fn lock(file: &File) -> Result<()> {
    match file.try_lock() {
        Ok(()) => Ok(()),
        Err(TryLockError::WouldBlock) => Err(FileError::Locked),
        Err(TryLockError::Error(error)) => Err(FileError::Io(error)),
    }
}

fn folder_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(end) => &path[..end],
        None => ".",
    }
}
