//! How a node is laid out in its page: its kind, a count of 2 bytes, and then each entry. An entry of a leaf is its
//! key's size and its value's, of 2 bytes each, and the two. An entry of a branch is a key's size, the key, and a
//! child's page of 8 bytes. Numbers are little-endian.

use crate::{Error, Result};
use tree::{Child, Node};

pub use tree::PAGE;

pub const MAX_KEY: usize = 512;
pub const MAX_VALUE: usize = 1024;

const LEAF: u8 = 1;
const BRANCH: u8 = 2;

/// All its children have to be stored.
pub fn encode(node: &Node) -> Vec<u8> {
    let mut page = Vec::with_capacity(PAGE);
    match node {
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
                let Child::Stored(child) = child else {
                    panic!("a child has no page");
                };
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
        children.push((key, Child::Stored(number(take(&mut rest, 8)?))));
    }
    if children.is_empty() {
        return Err(Error::Corrupt("a branch has no child"));
    }
    Ok(Node::Branch(children))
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
