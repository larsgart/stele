# Stele

An embedded key-value store in one file: ordered, transactional, and partly proved correct. It is written in
[Rattle](https://github.com/anthropics/rattle), which checks proofs as it compiles.

**This is research, not for production.** Rattle is a preview with known holes, and only parts of Stele are proved.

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
use store::{Result, Store};

fn main() -> Result<()> {
    let mut store = Store::open_file("fruit.db")?;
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
- One program at a time can have the file open. Others get `Error::Locked`.
- If `commit` fails, open the store again: it has the whole transaction or none of it. If a sync failed (a disk error),
  restart the machine first.
- Opening reads the whole tree, to find the free pages. Pages have no checksums.

## What is proved

| | | |
|---|---|---|
| `tree/` | **proved** | The B+tree in memory is a sorted map: get, put, remove and scan do to the entries what they should. |
| `codec/` | **proved** | A page gives back the node that was written to it, and can't be taken for another. |
| `engine/` | **proved** | A commit gives each changed node a free page of its own, and the tree has the same entries there. |
| `commit/` | **proved** | Whenever a crash comes, also halfway through, the file is the old one or the new one, byte for byte. In the old one, only the pages being written may differ. |
| `store/` | tested | It joins the four, and keeps the list of free pages. |
| `cli/` | tested | The command line. |

To trust the proofs, read the contracts in `tree/src`, `codec/src`, `engine/src` and `commit/src`, and the definitions in their `specs/`. The
checker reads `proofs/`.

- **Assumed of a disk** (`commit/specs/Disk.antt`): what was synced stays, a byte never tears within itself, a write
  damages no other byte, and a read gives what was last written. No sync has failed since the machine started. That
  `FileDisk` behaves like this isn't proved.
- **Not proved:** that `store/` calls the four as their contracts ask. Above all, that no page on its list of free pages is
  used by the current tree. Nor that anything ends or succeeds.
- **Tested** by `check.sh`: 30,000 random histories against a plain map, on a simulated disk that cuts commits off, fails
  syncs, and keeps any mix of the unsynced bytes. Also the command line on real files, with the lock and killed loads.
  Crashes while the file is being made are not simulated.

`spikes/d0` is the first experiment: a tiny program proved down to its system calls. `spikes/d0/check.sh` checks it.

## Next

1. Prove the store's own part: its list of free pages, and opening a file.
2. Typed records, with secondary and unique indexes.
3. Readers that see a snapshot, and benchmarks against LMDB and SQLite.

## License

Copyright 2026 Lars Gartenberg. Under the [Apache License 2.0](LICENSE).
