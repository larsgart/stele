//! The tree, its transactions and its pages.
//!
//! Byte 0 of the file is the selector. It says which of pages 1 and 2 describes the current tree. The rest are nodes, or
//! free. No list of the free pages is kept on disk: opening the store walks the tree, and what it doesn't meet is free.

use crate::disk::{Disk, FileDisk};
use crate::node::{MAX_KEY, MAX_VALUE, Node, PAGE, find, number, route};
use crate::{Error, Result};
use std::collections::BTreeMap;

const MAGIC: &[u8] = b"stele\0\0\x01";
const FIRST_NODE: u64 = 3;
/// Deeper than any tree that fits in 2^64 pages, so a page that is its own descendant is noticed.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy)]
struct Tree {
    /// 0 if the tree is empty.
    root: u64,
    /// How many pages the file has, free ones too.
    pages: u64,
    entries: u64,
}

pub struct Store<D: Disk> {
    disk: D,
    selector: bool,
    committed: Tree,
    tree: Tree,
    /// Pages that neither tree uses.
    free: Vec<u64>,
    /// Free pages that this transaction took.
    taken: Vec<u64>,
    /// Pages that this transaction took or added, and needs no more.
    idle: Vec<u64>,
    /// Pages of the committed tree that the new one doesn't use. A crash may still need them.
    replaced: Vec<u64>,
    /// The new tree's own pages.
    fresh: BTreeMap<u64, Node>,
    changed: bool,
    broken: bool,
}

/// Writes an empty store.
pub fn format<D: Disk>(disk: &mut D) -> Result<()> {
    let tree = Tree { root: 0, pages: FIRST_NODE, entries: 0 };
    disk.write(0, &[0; PAGE])?;
    disk.write(PAGE as u64, &describe(&tree))?;
    disk.write(2 * PAGE as u64, &describe(&tree))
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

impl<D: Disk> Store<D> {
    pub fn open(mut disk: D) -> Result<Store<D>> {
        // A run that was killed may have switched the selector, and not have synced it.
        disk.sync()?;
        let mut selector = [0; 1];
        disk.read(0, &mut selector)?;
        let selector = selector[0] != 0;
        let mut page = vec![0; PAGE];
        disk.read(description(selector) * PAGE as u64, &mut page)?;
        if &page[..8] != MAGIC {
            return Err(Error::Corrupt("the file is no store"));
        }
        let tree =
            Tree { root: number(&page[8..16]), pages: number(&page[16..24]), entries: number(&page[24..32]) };
        let mut store = Store {
            disk,
            selector,
            committed: tree,
            tree,
            free: Vec::new(),
            taken: Vec::new(),
            idle: Vec::new(),
            replaced: Vec::new(),
            fresh: BTreeMap::new(),
            changed: false,
            broken: false,
        };
        store.free = store.unused()?;
        Ok(store)
    }

    pub fn into_disk(self) -> D {
        self.disk
    }

    pub fn disk(&mut self) -> &mut D {
        &mut self.disk
    }

    /// How many nodes a commit would write now.
    pub fn fresh_pages(&self) -> usize {
        self.fresh.len()
    }

    pub fn len(&self) -> u64 {
        self.tree.entries
    }

    /// How many pages the file has, and how many of them are free.
    pub fn pages(&self) -> (u64, usize) {
        (self.tree.pages, self.free.len())
    }

    // ---- Reading, which sees the transaction's own changes

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.check()?;
        let mut page = self.tree.root;
        if page == 0 {
            return Ok(None);
        }
        for _ in 0..MAX_DEPTH {
            let loaded;
            let node = match self.fresh.get(&page) {
                Some(node) => node,
                None => {
                    loaded = self.load(page)?;
                    &loaded
                }
            };
            match node {
                Node::Leaf(entries) => {
                    let (at, is_there) = find(entries, key);
                    return Ok(if is_there { Some(entries[at].1.clone()) } else { None });
                }
                Node::Branch(children) => page = children[route(children, key)].1,
            }
        }
        Err(Error::Corrupt("the tree is too deep"))
    }

    /// The first entries from this key on, in order, and at most `limit` of them.
    pub fn scan(&mut self, from: &[u8], limit: usize) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        self.check()?;
        let mut found = Vec::new();
        if self.tree.root != 0 {
            self.scan_page(self.tree.root, from, limit, 0, &mut found)?;
        }
        Ok(found)
    }

    fn scan_page(
        &mut self,
        page: u64,
        from: &[u8],
        limit: usize,
        depth: usize,
        found: &mut Vec<(Vec<u8>, Vec<u8>)>,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(Error::Corrupt("the tree is too deep"));
        }
        let children = {
            let loaded;
            let node = match self.fresh.get(&page) {
                Some(node) => node,
                None => {
                    loaded = self.load(page)?;
                    &loaded
                }
            };
            match node {
                Node::Leaf(entries) => {
                    let (mut at, _) = find(entries, from);
                    while at < entries.len() && found.len() < limit {
                        found.push((entries[at].0.clone(), entries[at].1.clone()));
                        at += 1;
                    }
                    return Ok(());
                }
                Node::Branch(children) => {
                    let mut pages = Vec::new();
                    for (_, child) in children[route(children, from)..].iter() {
                        pages.push(*child);
                    }
                    pages
                }
            }
        };
        for &child in children.iter() {
            if found.len() >= limit {
                break;
            }
            self.scan_page(child, from, limit, depth + 1, found)?;
        }
        Ok(())
    }

    // ---- Changing. If one of these fails, the whole transaction is undone.

    pub fn put(&mut self, key: &[u8], value: &[u8]) -> Result<()> {
        self.check()?;
        if key.len() > MAX_KEY || value.len() > MAX_VALUE {
            return Err(Error::TooLarge);
        }
        let done = self.put_anywhere(key, value);
        self.undo_unless(done)
    }

    /// Returns whether the key was there.
    pub fn delete(&mut self, key: &[u8]) -> Result<bool> {
        if self.get(key)?.is_none() {
            return Ok(false);
        }
        let done = self.delete_present(key);
        self.undo_unless(done)?;
        Ok(true)
    }

    pub fn rollback(&mut self) {
        // The pages that were added lie beyond the committed tree's.
        self.free.append(&mut self.taken);
        self.idle.clear();
        self.replaced.clear();
        self.fresh.clear();
        self.tree = self.committed;
        self.changed = false;
    }

    /// Makes the changes durable. After an error, a later start finds all of them or none.
    pub fn commit(&mut self) -> Result<()> {
        self.check()?;
        if !self.changed {
            return Ok(());
        }
        self.broken = true;
        for (page, node) in self.fresh.iter() {
            self.disk.write(*page * PAGE as u64, &node.encode())?;
        }
        let spare = !self.selector;
        self.disk.write(description(spare) * PAGE as u64, &describe(&self.tree))?;
        self.disk.sync()?;
        self.disk.write(0, &[spare as u8])?;
        self.disk.sync()?;

        self.selector = spare;
        self.committed = self.tree;
        self.fresh.clear();
        self.taken.clear();
        self.free.append(&mut self.idle);
        self.free.append(&mut self.replaced);
        self.changed = false;
        self.broken = false;
        Ok(())
    }

    fn check(&self) -> Result<()> {
        if self.broken { Err(Error::Broken) } else { Ok(()) }
    }

    fn undo_unless(&mut self, done: Result<()>) -> Result<()> {
        if done.is_err() {
            self.rollback();
        }
        done
    }

    // ---- The tree

    fn put_anywhere(&mut self, key: &[u8], value: &[u8]) -> Result<()> {
        self.changed = true;
        if self.tree.root == 0 {
            self.tree.root = self.add(Node::Leaf(vec![(key.to_vec(), value.to_vec())]));
            self.tree.entries = 1;
            return Ok(());
        }
        let (page, more) = self.put_under(self.tree.root, key, value, 0)?;
        self.tree.root = match more {
            None => page,
            Some((first, right)) => self.add(Node::Branch(vec![(Vec::new(), page), (first, right)])),
        };
        Ok(())
    }

    /// Returns the page's new number, and the page to its right if it had to split.
    fn put_under(
        &mut self,
        page: u64,
        key: &[u8],
        value: &[u8],
        depth: usize,
    ) -> Result<(u64, Option<(Vec<u8>, u64)>)> {
        if depth > MAX_DEPTH {
            return Err(Error::Corrupt("the tree is too deep"));
        }
        let mut node = self.take(page)?;
        match &mut node {
            Node::Leaf(entries) => {
                let (at, is_there) = find(entries, key);
                if is_there {
                    entries[at].1 = value.to_vec();
                } else {
                    entries.insert(at, (key.to_vec(), value.to_vec()));
                    self.tree.entries += 1;
                }
            }
            Node::Branch(children) => {
                let at = route(children, key);
                let (child, more) = self.put_under(children[at].1, key, value, depth + 1)?;
                children[at].1 = child;
                if let Some(right) = more {
                    children.insert(at + 1, right);
                }
            }
        }
        if node.size() <= PAGE {
            return Ok((self.add(node), None));
        }
        let (first, upper) = node.split();
        let left = self.add(node);
        let right = self.add(upper);
        Ok((left, Some((first, right))))
    }

    fn delete_present(&mut self, key: &[u8]) -> Result<()> {
        self.changed = true;
        self.tree.root = match self.delete_under(self.tree.root, key, 0)? {
            None => 0,
            Some(page) => self.shorten(page)?,
        };
        self.tree.entries -= 1;
        Ok(())
    }

    /// Returns the page's new number, or nothing if it is empty now.
    fn delete_under(&mut self, page: u64, key: &[u8], depth: usize) -> Result<Option<u64>> {
        if depth > MAX_DEPTH {
            return Err(Error::Corrupt("the tree is too deep"));
        }
        let mut node = self.take(page)?;
        let is_empty = match &mut node {
            Node::Leaf(entries) => {
                let (at, is_there) = find(entries, key);
                if !is_there {
                    return Err(Error::Corrupt("a key has moved"));
                }
                entries.remove(at);
                entries.is_empty()
            }
            Node::Branch(children) => {
                let at = route(children, key);
                match self.delete_under(children[at].1, key, depth + 1)? {
                    Some(child) => {
                        children[at].1 = child;
                        self.join_small(children, at)?;
                    }
                    None => {
                        children.remove(at);
                        if at == 0 && !children.is_empty() {
                            children[0].0.clear();
                        }
                    }
                }
                children.is_empty()
            }
        };
        Ok(if is_empty { None } else { Some(self.add(node)) })
    }

    /// If this child has little left, it joins a neighbour that has room.
    fn join_small(&mut self, children: &mut Vec<(Vec<u8>, u64)>, at: usize) -> Result<()> {
        let small = match self.fresh.get(&children[at].1) {
            Some(node) => node.size(),
            None => return Ok(()),
        };
        if small > PAGE / 4 {
            return Ok(());
        }
        for left in [at, at.wrapping_sub(1)] {
            if left >= children.len() || left + 1 >= children.len() {
                continue;
            }
            let other = if left == at { at + 1 } else { left };
            // A branch's first key comes back when it joins, so this leaves room for that.
            if small + self.size_of(children[other].1)? > PAGE - MAX_KEY - 10 {
                continue;
            }
            let (first, right) = children.remove(left + 1);
            let mut node = self.take(children[left].1)?;
            node.join(first, self.take(right)?)?;
            children[left].1 = self.add(node);
            return Ok(());
        }
        Ok(())
    }

    fn size_of(&mut self, page: u64) -> Result<usize> {
        match self.fresh.get(&page) {
            Some(node) => Ok(node.size()),
            None => Ok(self.load(page)?.size()),
        }
    }

    /// A root with one child gives way to it.
    fn shorten(&mut self, mut root: u64) -> Result<u64> {
        loop {
            let only = match self.fresh.get(&root) {
                Some(Node::Branch(children)) if children.len() == 1 => children[0].1,
                Some(_) => return Ok(root),
                None => match self.load(root)? {
                    Node::Branch(children) if children.len() == 1 => children[0].1,
                    _ => return Ok(root),
                },
            };
            self.take(root)?;
            root = only;
        }
    }

    // ---- Pages

    fn load(&mut self, page: u64) -> Result<Node> {
        if page < FIRST_NODE || page >= self.tree.pages {
            return Err(Error::Corrupt("a page lies outside the file"));
        }
        let mut bytes = vec![0; PAGE];
        self.disk.read(page * PAGE as u64, &mut bytes)?;
        Node::decode(&bytes)
    }

    /// Removes a page from the new tree. The committed one keeps its own.
    fn take(&mut self, page: u64) -> Result<Node> {
        if let Some(node) = self.fresh.remove(&page) {
            self.idle.push(page);
            return Ok(node);
        }
        let node = self.load(page)?;
        self.replaced.push(page);
        Ok(node)
    }

    /// Gives a node a page that the committed tree doesn't use.
    fn add(&mut self, node: Node) -> u64 {
        let page = if let Some(page) = self.idle.pop() {
            page
        } else if let Some(page) = self.free.pop() {
            self.taken.push(page);
            page
        } else {
            self.tree.pages += 1;
            self.tree.pages - 1
        };
        self.fresh.insert(page, node);
        page
    }

    // ---- Checking the whole tree

    /// Walks the committed tree, checks it, and returns the pages that it doesn't use.
    fn unused(&mut self) -> Result<Vec<u64>> {
        let mut is_used = vec![false; self.tree.pages as usize];
        let mut entries = 0;
        if self.tree.root != 0 {
            let mut leaf_depth = None;
            self.walk(self.tree.root, None, None, 0, &mut is_used, &mut entries, &mut leaf_depth)?;
        }
        if entries != self.tree.entries {
            return Err(Error::Corrupt("the count of entries is wrong"));
        }
        let mut unused = Vec::new();
        for page in (FIRST_NODE..self.tree.pages).rev() {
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
        let node = self.load(page)?;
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
                for at in 0..children.len() {
                    let from = if at == 0 { low } else { Some(children[at].0.as_slice()) };
                    let to = if at + 1 < children.len() { Some(children[at + 1].0.as_slice()) } else { high };
                    if let (Some(from), Some(to)) = (from, to) {
                        if from >= to {
                            return Err(Error::Corrupt("the keys are out of order"));
                        }
                    }
                    self.walk(children[at].1, from, to, depth + 1, is_used, entries, leaf_depth)?;
                }
            }
        }
        Ok(())
    }
}

fn is_below(key: &[u8], high: Option<&[u8]>) -> bool {
    match high {
        Some(high) => key < high,
        None => true,
    }
}

fn description(selector: bool) -> u64 {
    if selector { 2 } else { 1 }
}
