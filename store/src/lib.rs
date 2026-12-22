//! An ordered key-value store in one file, with transactions that a crash leaves whole.
//!
//! `engine::Store` is the store, and is proved. This crate gives it a real file.

mod disk;

pub use crate::disk::{FileDisk, FileError};
pub use engine::Store;

pub type Error = engine::Error<FileError>;
pub type Result<T> = std::result::Result<T, Error>;

/// Opens the store in this file, or makes an empty one.
pub fn open(path: &str) -> Result<Store<FileDisk>> {
    Store::open(FileDisk::open(path, |disk| engine::format(disk)).map_err(Error::Disk)?)
}
