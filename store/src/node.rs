//! A page of the tree.
//!
//! On disk: its kind, a count of 2 bytes, and then each entry. An entry of a leaf is its key's size and its value's, of
//! 2 bytes each, and the two. An entry of a branch is a key's size, the key, and a child's page of 8 bytes. Numbers are
//! little-endian.

use crate::{Error, Result};

pub const PAGE: usize = 4096;
pub const MAX_KEY: usize = 512;
pub const MAX_VALUE: usize = 1024;

const HEADER: usize = 3;
const LEAF: u8 = 1;
const BRANCH: u8 = 2;

pub enum Node {
    Leaf(Vec<(Vec<u8>, Vec<u8>)>),
    /// A child has the keys from its own up to the next child's. The first child's key is empty.
    Branch(Vec<(Vec<u8>, u64)>),
}

impl Node {
    pub fn size(&self) -> usize {
        let mut size = HEADER;
        match self {
            Node::Leaf(entries) => {
                for (key, value) in entries.iter() {
                    size += 4 + key.len() + value.len();
                }
            }
            Node::Branch(children) => {
                for (key, _) in children.iter() {
                    size += 10 + key.len();
                }
            }
        }
        size
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut page = Vec::with_capacity(PAGE);
        match self {
            Node::Leaf(entries) => {
                page.push(LEAF);
                push_size(&mut page, entries.len());
                for (key, value) in entries.iter() {
                    push_size(&mut page, key.len());
                    push_size(&mut page, value.len());
                    page.extend_from_slice(key);
                    page.extend_from_slice(value);
                }
            }
            Node::Branch(children) => {
                page.push(BRANCH);
                push_size(&mut page, children.len());
                for (key, child) in children.iter() {
                    push_size(&mut page, key.len());
                    page.extend_from_slice(key);
                    page.extend_from_slice(&child.to_le_bytes());
                }
            }
        }
        assert!(page.len() <= PAGE);
        page.resize(PAGE, 0);
        page
    }

    pub fn decode(page: &[u8]) -> Result<Node> {
        let mut rest = page;
        let kind = take(&mut rest, 1)?[0];
        let count = take_size(&mut rest)?;
        if kind == LEAF {
            let mut entries = Vec::new();
            for _ in 0..count {
                let key_size = take_size(&mut rest)?;
                let value_size = take_size(&mut rest)?;
                let key = take(&mut rest, key_size)?.to_vec();
                let value = take(&mut rest, value_size)?.to_vec();
                entries.push((key, value));
            }
            return Ok(Node::Leaf(entries));
        }
        if kind != BRANCH {
            return Err(Error::Corrupt("a page is no node"));
        }
        let mut children = Vec::new();
        for _ in 0..count {
            let key_size = take_size(&mut rest)?;
            let key = take(&mut rest, key_size)?.to_vec();
            children.push((key, number(take(&mut rest, 8)?)));
        }
        if children.is_empty() {
            return Err(Error::Corrupt("a branch has no child"));
        }
        Ok(Node::Branch(children))
    }

    /// Moves the upper half into a new node, and returns that with the first key it may hold. Each entry is at most
    /// 1,540 bytes, and a node outgrows its page by at most one. The cut is within half an entry of the middle, so
    /// neither half is over 3,600 bytes.
    pub fn split(&mut self) -> (Vec<u8>, Node) {
        let half = self.size() / 2;
        let mut size = HEADER;
        let mut at = 0;
        match self {
            Node::Leaf(entries) => {
                loop {
                    let next = 4 + entries[at].0.len() + entries[at].1.len();
                    if size + next / 2 > half {
                        break;
                    }
                    size += next;
                    at += 1;
                }
                let upper = entries.split_off(at);
                (upper[0].0.clone(), Node::Leaf(upper))
            }
            Node::Branch(children) => {
                loop {
                    let next = 10 + children[at].0.len();
                    if size + next / 2 > half {
                        break;
                    }
                    size += next;
                    at += 1;
                }
                let mut upper = children.split_off(at);
                let first = std::mem::take(&mut upper[0].0);
                (first, Node::Branch(upper))
            }
        }
    }

    /// Takes in the node to the right, whose keys start from `first`.
    pub fn join(&mut self, first: Vec<u8>, right: Node) -> Result<()> {
        match (self, right) {
            (Node::Leaf(entries), Node::Leaf(mut more)) => {
                entries.append(&mut more);
                Ok(())
            }
            (Node::Branch(children), Node::Branch(mut more)) => {
                more[0].0 = first;
                children.append(&mut more);
                Ok(())
            }
            _ => Err(Error::Corrupt("two siblings differ in depth")),
        }
    }
}

/// Where the key is, or else where it would go.
pub fn find(entries: &[(Vec<u8>, Vec<u8>)], key: &[u8]) -> (usize, bool) {
    let mut low = 0;
    let mut high = entries.len();
    while low < high {
        let middle = low + (high - low) / 2;
        if entries[middle].0.as_slice() < key {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    (low, low < entries.len() && entries[low].0.as_slice() == key)
}

/// Which child has the key.
pub fn route(children: &[(Vec<u8>, u64)], key: &[u8]) -> usize {
    let mut low = 1;
    let mut high = children.len();
    while low < high {
        let middle = low + (high - low) / 2;
        if children[middle].0.as_slice() <= key {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low - 1
}

fn push_size(page: &mut Vec<u8>, size: usize) {
    page.extend_from_slice(&(size as u16).to_le_bytes());
}

fn take<'a>(rest: &mut &'a [u8], count: usize) -> Result<&'a [u8]> {
    if rest.len() < count {
        return Err(Error::Corrupt("a page ends too early"));
    }
    let (taken, left) = rest.split_at(count);
    *rest = left;
    Ok(taken)
}

fn take_size(rest: &mut &[u8]) -> Result<usize> {
    let bytes = take(rest, 2)?;
    Ok(bytes[0] as usize + bytes[1] as usize * 256)
}

pub fn number(bytes: &[u8]) -> u64 {
    let mut number = 0;
    for &byte in bytes.iter().rev() {
        number = number * 256 + byte as u64;
    }
    number
}
