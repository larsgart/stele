//! The tree, its transactions and its pages.
//!
//! Byte 0 of the file is the selector. It says which of pages 1 and 2 describes the current tree. The rest are nodes, or
//! free. No list of the free pages is kept on disk: opening the store walks the tree, and what it doesn't meet is free.

use crate::disk::FileDisk;
use crate::{Error, Result};
use commit::Disk;
use tree::{nodes, removing, scanning};
use tree::{Child, Node, PAGE, Pages};

const MAX_KEY: usize = 512;
const MAX_VALUE: usize = 1024;

const MAGIC: &[u8] = b"stele\0\0\x01";
const FIRST_NODE: u64 = 3;

#[derive(Clone, Copy)]
struct Tree {
    /// 0 if the tree is empty.
    root: u64,
    /// How many pages the file has, free ones too.
    pages: u64,
    entries: u64,
}

pub struct Store<D: Disk<Error = Error>> {
    file: PagedFile<D>,
    selector: bool,
    committed: Tree,
    /// How many entries the tree has now.
    entries: u64,
    /// The tree now, unless it is empty.
    root: Option<Child>,
    /// Pages that the committed tree doesn't use.
    free: Vec<u64>,
    changed: bool,
    broken: bool,
}

struct PagedFile<D: Disk<Error = Error>> {
    disk: D,
    pages: u64,
    /// Pages of the committed tree that the new one doesn't use. A crash may still need them.
    replaced: Vec<u64>,
}

impl<D: Disk<Error = Error>> Pages for PagedFile<D> {
    type Error = Error;

    fn load(&mut self, page: u64) -> Result<Node> {
        if page < FIRST_NODE || page >= self.pages {
            return Err(Error::Corrupt("a page lies outside the file"));
        }
        let mut bytes = vec![0; PAGE];
        self.disk.read(page as usize * PAGE, &mut bytes)?;
        codec::decode(&bytes).ok_or(Error::Corrupt("a page is no node"))
    }

    fn take(&mut self, page: u64) -> Result<Node> {
        let node = self.load(page)?;
        self.replaced.push(page);
        Ok(node)
    }
}

impl Tree {
    fn child(&self) -> Option<Child> {
        if self.root == 0 { None } else { Some(Child::Stored(self.root)) }
    }
}

/// Writes an empty store.
pub fn format<D: Disk<Error = Error>>(disk: &mut D) -> Result<()> {
    let tree = Tree { root: 0, pages: FIRST_NODE, entries: 0 };
    disk.write(0, &[0; PAGE])?;
    disk.write(PAGE, &describe(&tree))?;
    disk.write(2 * PAGE, &describe(&tree))
}

fn describe(tree: &Tree) -> Vec<u8> {
    let mut page = MAGIC.to_vec();
    page.extend_from_slice(&tree.root.to_le_bytes());
    page.extend_from_slice(&tree.pages.to_le_bytes());
    page.extend_from_slice(&tree.entries.to_le_bytes());
    page.resize(PAGE, 0);
    page
}

impl Store<FileDisk> {
    /// Opens the store in this file, or makes an empty one.
    pub fn open_file(path: &str) -> Result<Store<FileDisk>> {
        Store::open(FileDisk::open(path, |disk| format(disk))?)
    }
}

impl<D: Disk<Error = Error>> Store<D> {
    pub fn open(mut disk: D) -> Result<Store<D>> {
        // A run that was killed may have switched the selector, and not have synced it.
        disk.sync()?;
        let mut selector = [0; 1];
        disk.read(0, &mut selector)?;
        let selector = selector[0] != 0;
        let mut page = vec![0; PAGE];
        disk.read(description(selector) * PAGE, &mut page)?;
        if &page[..8] != MAGIC {
            return Err(Error::Corrupt("the file is no store"));
        }
        let tree =
            Tree { root: number(&page[8..16]), pages: number(&page[16..24]), entries: number(&page[24..32]) };
        let mut store = Store {
            file: PagedFile { disk, pages: tree.pages, replaced: Vec::new() },
            selector,
            committed: tree,
            entries: tree.entries,
            root: tree.child(),
            free: Vec::new(),
            changed: false,
            broken: false,
        };
        store.free = store.unused()?;
        Ok(store)
    }

    pub fn into_disk(self) -> D {
        self.file.disk
    }

    pub fn disk(&mut self) -> &mut D {
        &mut self.file.disk
    }

    /// How many nodes a commit would write now.
    pub fn fresh_pages(&self) -> usize {
        match &self.root {
            Some(child) => count_loaded(child),
            None => 0,
        }
    }

    pub fn len(&self) -> u64 {
        self.entries
    }

    /// How many pages the file has, and how many of them are free.
    pub fn pages(&self) -> (u64, usize) {
        (self.file.pages, self.free.len())
    }

    // ---- Reading, which sees the transaction's own changes

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.check()?;
        nodes::get(&self.root, key, &mut self.file)
    }

    /// The first entries from this key on, in order, and at most `limit` of them.
    pub fn scan(&mut self, from: &[u8], limit: usize) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        self.check()?;
        let mut found = Vec::new();
        scanning::scan(&self.root, from, limit, &mut found, &mut self.file)?;
        Ok(found)
    }

    // ---- Changing. If one of these fails, the whole transaction is undone.

    pub fn put(&mut self, key: &[u8], value: &[u8]) -> Result<()> {
        self.check()?;
        if key.len() > MAX_KEY || value.len() > MAX_VALUE {
            return Err(Error::TooLarge);
        }
        self.changed = true;
        match nodes::put_root(self.root.take(), key, value, &mut self.file) {
            Ok((root, is_new)) => {
                self.root = Some(root);
                self.entries += is_new as u64;
                Ok(())
            }
            Err(error) => {
                self.rollback();
                Err(error)
            }
        }
    }

    /// Returns whether the key was there.
    pub fn delete(&mut self, key: &[u8]) -> Result<bool> {
        // Without this, it would write the pages on its way again for nothing.
        if self.get(key)?.is_none() {
            return Ok(false);
        }
        self.changed = true;
        match removing::remove_root(self.root.take(), key, &mut self.file) {
            Ok((root, was_there)) => {
                self.root = root;
                self.entries -= was_there as u64;
                Ok(was_there)
            }
            Err(error) => {
                self.rollback();
                Err(error)
            }
        }
    }

    pub fn rollback(&mut self) {
        self.file.replaced.clear();
        self.root = self.committed.child();
        self.entries = self.committed.entries;
        self.changed = false;
    }

    /// Makes the changes durable. After an error, a later start finds all of them or none.
    pub fn commit(&mut self) -> Result<()> {
        self.check()?;
        if !self.changed {
            return Ok(());
        }
        self.broken = true;
        let mut written = Vec::new();
        let root = match self.root.take() {
            Some(child) => self.lay_out(child, &mut written),
            None => 0,
        };
        let tree = Tree { root, pages: self.file.pages, entries: self.entries };
        // Its contract also asks that the committed tree uses none of these pages. `free` sees to that, unproved.
        self.selector = commit::commit(&mut self.file.disk, self.selector, &written, &describe(&tree))?;

        self.committed = tree;
        self.root = tree.child();
        self.free.append(&mut self.file.replaced);
        self.changed = false;
        self.broken = false;
        Ok(())
    }

    /// Gives each node that has changed a page that the committed tree doesn't use, and adds what to write there.
    fn lay_out(&mut self, child: Child, written: &mut Vec<(usize, Vec<u8>)>) -> u64 {
        let mut node = match child {
            Child::Stored(page) => return page,
            Child::Loaded(node) => *node,
        };
        if let Node::Branch(children) = &mut node {
            for (_, child) in children.iter_mut() {
                let own = std::mem::replace(child, Child::Stored(0));
                *child = Child::Stored(self.lay_out(own, written));
            }
        }
        let page = match self.free.pop() {
            Some(page) => page,
            None => {
                self.file.pages += 1;
                self.file.pages - 1
            }
        };
        written.push((page as usize, codec::encode(&node)));
        page
    }

    fn check(&self) -> Result<()> {
        if self.broken { Err(Error::Broken) } else { Ok(()) }
    }

    // ---- Checking the whole tree

    /// Walks the committed tree, checks it, and returns the pages that it doesn't use.
    fn unused(&mut self) -> Result<Vec<u64>> {
        let mut is_used = vec![false; self.committed.pages as usize];
        let mut entries = 0;
        if self.committed.root != 0 {
            let mut leaf_depth = None;
            self.walk(self.committed.root, None, None, 0, &mut is_used, &mut entries, &mut leaf_depth)?;
        }
        if entries != self.committed.entries {
            return Err(Error::Corrupt("the count of entries is wrong"));
        }
        let mut unused = Vec::new();
        for page in (FIRST_NODE..self.committed.pages).rev() {
            if !is_used[page as usize] {
                unused.push(page);
            }
        }
        Ok(unused)
    }

    /// Checks what a program that uses the store can't see. Its transaction has to be over.
    pub fn verify(&mut self) -> Result<()> {
        self.check()?;
        if self.changed {
            return Err(Error::Corrupt("a transaction is open"));
        }
        let mut unused = self.unused()?;
        let mut free = self.free.clone();
        unused.sort();
        free.sort();
        if unused != free { Err(Error::Corrupt("the free pages are wrong")) } else { Ok(()) }
    }

    fn walk(
        &mut self,
        page: u64,
        low: Option<&[u8]>,
        high: Option<&[u8]>,
        depth: usize,
        is_used: &mut Vec<bool>,
        entries: &mut u64,
        leaf_depth: &mut Option<usize>,
    ) -> Result<()> {
        let node = self.file.load(page)?;
        if is_used[page as usize] {
            return Err(Error::Corrupt("a page has two parents"));
        }
        is_used[page as usize] = true;
        match &node {
            Node::Leaf(own) => {
                if own.is_empty() {
                    return Err(Error::Corrupt("a leaf is empty"));
                }
                if *leaf_depth.get_or_insert(depth) != depth {
                    return Err(Error::Corrupt("two leaves differ in depth"));
                }
                for at in 0..own.len() {
                    let key = own[at].0.as_slice();
                    let is_after = if at == 0 {
                        match low {
                            Some(low) => low <= key,
                            None => true,
                        }
                    } else {
                        own[at - 1].0.as_slice() < key
                    };
                    if !is_after || !is_below(key, high) {
                        return Err(Error::Corrupt("the keys are out of order"));
                    }
                }
                *entries += own.len() as u64;
            }
            Node::Branch(children) => {
                if !children[0].0.is_empty() {
                    return Err(Error::Corrupt("a branch's first key isn't empty"));
                }
                for at in 0..children.len() {
                    let from = if at == 0 { low } else { Some(children[at].0.as_slice()) };
                    let to = if at + 1 < children.len() { Some(children[at + 1].0.as_slice()) } else { high };
                    if let (Some(from), Some(to)) = (from, to) {
                        if from >= to {
                            return Err(Error::Corrupt("the keys are out of order"));
                        }
                    }
                    let Child::Stored(child) = &children[at].1 else {
                        return Err(Error::Corrupt("a page has no number"));
                    };
                    self.walk(*child, from, to, depth + 1, is_used, entries, leaf_depth)?;
                }
            }
        }
        Ok(())
    }
}

fn count_loaded(child: &Child) -> usize {
    let Child::Loaded(node) = child else {
        return 0;
    };
    let mut count = 1;
    if let Node::Branch(children) = &**node {
        for (_, child) in children.iter() {
            count += count_loaded(child);
        }
    }
    count
}

fn is_below(key: &[u8], high: Option<&[u8]>) -> bool {
    match high {
        Some(high) => key < high,
        None => true,
    }
}

fn description(selector: bool) -> usize {
    if selector { 2 } else { 1 }
}

fn number(bytes: &[u8]) -> u64 {
    let mut number = 0;
    for &byte in bytes.iter().rev() {
        number = number * 256 + byte as u64;
    }
    number
}
