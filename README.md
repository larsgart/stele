# Stele

An embedded key-value store in one file: ordered, transactional, and proved correct down to the calls that read, write
and sync the file. It is written in [Rattle](https://github.com/anthropics/rattle), which checks proofs as it compiles.

**This is research, not for production.** Rattle is a preview with known holes, and Stele has never held real data.

## Set up

You need x86-64 Linux and Rattle at commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`, built as its README says. That
takes some hours. Then name its folder, and check everything:

```sh
export RATTLE_HOME=/path/to/rattle   # or put this in ./env.sh, which git ignores
./check.sh                           # a minute; the first time some more, for Rattle's own library
```

## Use it from the command line

```sh
alias stele=$PWD/bazel-bin/cli/stele

stele fruit.db put pear green
stele fruit.db get pear                  # green
printf 'fig\tpurple\nplum\tblue\n' | stele fruit.db load   # all lines, or none
stele fruit.db scan                      # every entry, in order
stele fruit.db scan g 10                 # at most 10, from "g" on
stele fruit.db delete pear
```

The first use makes the file. `get` and `delete` exit with 1 if the key isn't there, and any error exits with 2.

## Use it from a program

Add a folder like `cli/` to this repository, with `//store` in its `deps`:

```rust
use store::Result;

fn main() -> Result<()> {
    let mut store = store::open("fruit.db")?;
    store.put(b"pear", b"green")?;
    store.put(b"plum", b"blue")?;
    store.commit()?; // Both are durable now. `rollback` would have undone them.

    assert!(store.get(b"pear")?.is_some());
    for (key, value) in store.scan(b"p", 10)?.iter() {
        println!("{} bytes, {} bytes", key.len(), value.len());
    }
    store.delete(b"pear")?;
    store.commit()
}
```

- Keys have at most 512 bytes, and values 1,024.
- One program at a time can have the file open. Others get `FileError::Locked`.
- If `commit` fails, open the store again: it has the whole transaction or none of it. If a sync failed (a disk error),
  restart the machine first.
- Opening reads the whole tree, to find the free pages. Pages have no checksums.

## What is proved

| | | |
|---|---|---|
| `tree/` | **proved** | The B+tree in memory is a sorted map: get, put, remove and scan do to the entries what they should. |
| `codec/` | **proved** | A page gives back the node that was written to it, and can't be taken for another. |
| `engine/` | **proved** | The store. `get`, `scan`, `put`, `delete`, `rollback` and `commit` do what they should to a sorted map with transactions. After a crash at any moment, opening the file gives the entries from before the commit or from after it. |
| `commit/` | **proved** | Whenever a crash comes, also halfway through, the file is the old one or the new one, byte for byte. In the old one, only the pages being written may differ. |
| `file/` | **proved** | The real file. Each read, write and sync makes the system call that it should, and does what `commit/` needs of a disk, if the kernel is as assumed below. One that fails, or is cut short, is never taken for done. |
| `records/` | **proved**, so far | The records to come. Typed values become bytes that keep their order and can be read in one way only. `get`, `insert`, `replace` and `delete` by primary key do to a row's entry what they should. No scans, indexes or schema in the file yet, so it isn't ready to use. |
| `examples/rename/` | **proved** | A whole transaction: it moves an entry to another key and commits. A crash leaves all of that or nothing. |
| `store/` | tested | Opening the file: its lock, and how it is made. |
| `cli/` | tested | The command line. |

To prove something about your own code, start from `examples/rename/`. Each call of the store needs `Works` and leaves it,
so calls can follow each other in any order, and Rattle found that example's proof by itself.

To trust the proofs, read the contracts in `engine/src/store.rt` and `engine/src/open.rt`, and the definitions that they
use in the `specs/` of each folder. The checker reads `proofs/`.

- **Assumed of the disk** (`commit/specs/Disk.antt`): what was synced stays, a byte never tears within itself, and a
  write damages no other byte. No sync has failed since the machine started.
- **Assumed of the kernel** (`file/specs/Calls.antt`): `pwrite64` and `fsync` do that to the file, `pread64` gives what
  was last written, and nobody else writes to it. This is a precondition of `FileDisk::new`, and nothing checks it.
  Strictly, only a program that claims its system calls can meet it, and Rattle has no such claim for a file lock yet.
  `store::open` takes a lock, so it runs the proved code outside the theorem.
- **Not proved:** that anything ends or succeeds: a proof says what an answer means, not that there is one. `store/`,
  which opens the file and starts the proved code, isn't proved to meet its preconditions.
- **Tested** by `check.sh`: 30,000 random histories against a plain map, on a simulated disk that cuts commits off, fails
  syncs, and keeps any mix of the unsynced bytes. Also the command line on real files, with the lock and killed loads.
  Crashes while the file is being made are not simulated.

`spikes/d0` is the first experiment: a tiny program proved down to its system calls. `spikes/d0/check.sh` checks it.

## Next

1. Typed records, with secondary and unique indexes.
2. Readers that see a snapshot, and benchmarks against LMDB and SQLite.

## License

Copyright 2026 Lars Gartenberg. Under the [Apache License 2.0](LICENSE).
