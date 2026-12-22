//! An ordered key-value store in one file, with transactions that a crash leaves whole.
//!
//! `engine::Store` is the store, and is proved. `file::FileDisk` is a real file under it, and is proved too.
//! This crate opens the file.

mod disk;

pub use crate::disk::FileDisk;
pub use engine::Store;
pub use file::FileError;

pub type Error = engine::Error<FileError>;
pub type Result<T> = std::result::Result<T, Error>;

/// Opens the store in this file, or makes an empty one.
pub fn open(path: &str) -> Result<Store<FileDisk>> {
    Store::open(disk::open_file(path, |disk| engine::format(disk)).map_err(Error::Disk)?)
}
