//! Where the bytes are kept.

use commit::Disk;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};

#[derive(Debug)]
pub enum FileError {
    Io(io::Error),
    /// Another program has the file open, or this one has it open twice.
    Locked,
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> FileError {
        FileError::Io(error)
    }
}

type Result<T> = std::result::Result<T, FileError>;

pub struct FileDisk {
    file: File,
}

impl FileDisk {
    /// Opens the file, or makes one whose bytes `format` writes. Nobody else can open it until this is dropped.
    pub fn open<F: Fn(&mut FileDisk) -> Result<()>>(path: &str, format: F) -> Result<FileDisk> {
        let disk = loop {
            if let Some(file) = open_if_there(path)? {
                lock(&file)?;
                break FileDisk { file };
            }
            if let Some(disk) = FileDisk::create(path, &format)? {
                break disk;
            }
        };
        // Also if it was there: a run that was killed may have named it, and not have synced that.
        File::open(folder_of(path))?.sync_all()?;
        Ok(disk)
    }

    /// Writes the file under another name first, so that it has its own only once it is whole. Returns None if somebody
    /// else made it meanwhile.
    fn create<F: Fn(&mut FileDisk) -> Result<()>>(path: &str, format: &F) -> Result<Option<FileDisk>> {
        let draft = format!("{path}.new");
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        let mut disk = FileDisk { file: options.open(draft.as_str())? };
        lock(&disk.file)?;
        // Only who holds the draft's lock gives the file its name, so from here on it stays missing.
        if open_if_there(path)?.is_some() {
            return Ok(None);
        }
        disk.file.set_len(0)?;
        format(&mut disk)?;
        disk.sync()?;
        fs::rename(draft.as_str(), path)?;
        Ok(Some(disk))
    }
}

fn open_if_there(path: &str) -> Result<Option<File>> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    match options.open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn lock(file: &File) -> Result<()> {
    match file.try_lock() {
        Ok(()) => Ok(()),
        Err(TryLockError::WouldBlock) => Err(FileError::Locked),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn folder_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(end) => &path[..end],
        None => ".",
    }
}

impl Disk for FileDisk {
    type Error = FileError;

    fn read(&self, offset: usize, buffer: &mut [u8]) -> Result<()> {
        (&self.file).seek(SeekFrom::Start(offset as u64))?;
        (&self.file).read_exact(buffer)?;
        Ok(())
    }

    fn write(&mut self, offset: usize, bytes: &[u8]) -> Result<()> {
        self.file.seek(SeekFrom::Start(offset as u64))?;
        self.file.write_all(bytes)?;
        Ok(())
    }

    fn sync(&mut self) -> Result<()> {
        self.file.sync_all()?;
        Ok(())
    }
}
