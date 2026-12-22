//! A disk in memory, as D0 models one. A crash keeps, of each byte written since the last sync, any value it has had
//! since. After a sync that failed, that also goes for what it should have kept, whatever later syncs say.

use crate::random::Random;
use std::io;
use store::{Disk, Error, Result};

struct Write {
    offset: usize,
    bytes: Vec<u8>,
}

pub struct SimDisk {
    view: Vec<u8>,
    durable: Vec<u8>,
    unsynced: Vec<Write>,
    /// What no sync settles any more: the writes, and before them what they replaced.
    stuck: Vec<Write>,
    calls_left: usize,
    fails_sync: bool,
    sync_failed: bool,
}

impl SimDisk {
    pub fn new() -> SimDisk {
        SimDisk {
            view: Vec::new(),
            durable: Vec::new(),
            unsynced: Vec::new(),
            stuck: Vec::new(),
            calls_left: usize::MAX,
            fails_sync: false,
            sync_failed: false,
        }
    }

    /// Lets that many writes and syncs through, and then stops everything. Or just fails the first sync after that.
    pub fn cut_after(&mut self, calls: usize, fails_sync: bool) {
        self.calls_left = calls;
        self.fails_sync = fails_sync;
    }

    pub fn sync_has_failed(&self) -> bool {
        self.sync_failed
    }

    pub fn revive(&mut self) {
        self.calls_left = usize::MAX;
        self.fails_sync = false;
    }

    pub fn crash(&mut self, random: &mut Random) {
        let mut kept = self.durable.clone();
        let mut writes = Vec::new();
        writes.append(&mut self.stuck);
        writes.append(&mut self.unsynced);
        // The disk may have done them in any order.
        for at in (1..writes.len()).rev() {
            writes.swap(at, random.below(at + 1));
        }
        let habit = random.below(4);
        for write in writes.iter() {
            keep(&mut kept, write, habit, random);
        }
        self.view = kept.clone();
        self.durable = kept;
        self.sync_failed = false;
        self.revive();
    }

    /// Whether it may go on.
    fn count_call(&mut self) -> bool {
        if self.calls_left == 0 {
            return false;
        }
        self.calls_left -= 1;
        true
    }
}

/// Keeps some of a write: all or nothing, sectors, or single bytes.
fn keep(kept: &mut Vec<u8>, write: &Write, habit: usize, random: &mut Random) {
    let unit = match habit {
        0 => return,
        1 => write.bytes.len().max(1),
        2 => 512,
        _ => 1,
    };
    let mut at = 0;
    while at < write.bytes.len() {
        let end = (at + unit).min(write.bytes.len());
        if random.chance(2) {
            put(kept, write.offset + at, &write.bytes[at..end]);
        }
        at = end;
    }
}

fn put(disk: &mut Vec<u8>, offset: usize, bytes: &[u8]) {
    if disk.len() < offset + bytes.len() {
        disk.resize(offset + bytes.len(), 0);
    }
    disk[offset..offset + bytes.len()].copy_from_slice(bytes);
}

fn stopped() -> Error {
    Error::Io(io::Error::from(io::ErrorKind::Other))
}

impl Disk for SimDisk {
    fn read(&mut self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        let offset = offset as usize;
        if self.view.len() < offset + buffer.len() {
            return Err(Error::Io(io::Error::from(io::ErrorKind::UnexpectedEof)));
        }
        let end = offset + buffer.len();
        buffer.copy_from_slice(&self.view[offset..end]);
        Ok(())
    }

    fn write(&mut self, offset: u64, bytes: &[u8]) -> Result<()> {
        // One that is cut off is done all the same, and a crash may keep any part of it.
        put(&mut self.view, offset as usize, bytes);
        self.unsynced.push(Write { offset: offset as usize, bytes: bytes.to_vec() });
        if self.count_call() || self.fails_sync { Ok(()) } else { Err(stopped()) }
    }

    fn sync(&mut self) -> Result<()> {
        if self.count_call() {
            self.durable = self.view.clone();
            self.unsynced.clear();
            return Ok(());
        }
        if self.fails_sync {
            self.sync_failed = true;
            for write in self.unsynced.iter() {
                let mut old = vec![0; write.bytes.len()];
                for at in 0..old.len() {
                    if write.offset + at < self.durable.len() {
                        old[at] = self.durable[write.offset + at];
                    }
                }
                self.stuck.push(Write { offset: write.offset, bytes: old });
            }
            self.stuck.append(&mut self.unsynced);
            // The next sync succeeds, though it settles nothing.
            self.revive();
        }
        Err(stopped())
    }
}
