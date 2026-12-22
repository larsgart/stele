//! Where the bytes are kept.

use crate::{Error, Result};
use commit::Disk;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};

pub struct FileDisk {
    file: File,
}

impl FileDisk {
    /// Opens the file, or makes one whose bytes `format` writes. A file has its name only once it is whole.
    pub fn open<F: FnOnce(&mut FileDisk) -> Result<()>>(path: &str, format: F) -> Result<FileDisk> {
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        let disk = match options.open(path) {
            Ok(file) => FileDisk { file },
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    return Err(error.into());
                }
                let draft = format!("{path}.new");
                options.create(true).truncate(true);
                let mut disk = FileDisk { file: options.open(draft.as_str())? };
                format(&mut disk)?;
                disk.sync()?;
                fs::rename(draft.as_str(), path)?;
                disk
            }
        };
        // Also if it was there: a run that was killed may have named it, and not have synced that.
        File::open(folder_of(path))?.sync_all()?;
        Ok(disk)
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
    type Error = Error;

    fn read(&mut self, offset: usize, buffer: &mut [u8]) -> Result<()> {
        self.file.seek(SeekFrom::Start(offset as u64))?;
        self.file.read_exact(buffer)?;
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
