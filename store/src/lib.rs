//! An ordered key-value store in one file, with transactions that a crash leaves whole.
//!
//! It is a copy-on-write B+tree. A commit writes new pages and a spare description of the tree, syncs, switches one
//! byte to point at that description, and syncs again. So a crash finds the old tree or the new one.

pub mod disk;
pub mod store;

pub use crate::disk::FileDisk;
pub use crate::store::Store;
pub use commit::Disk;

use std::io;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The file isn't a store, or something else wrote to it.
    Corrupt(&'static str),
    /// A key may have 512 bytes, and a value 1,024.
    TooLarge,
    /// The file has 2^50 pages. Open the store again: the transaction is undone.
    Full,
    /// Another program has the file open, or this one has it open twice.
    Locked,
    /// A commit failed, so nobody knows what is on the disk. Open the store again, and if a sync failed, restart the
    /// machine first.
    Broken,
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Io(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
