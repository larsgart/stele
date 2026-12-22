# Stele

An embedded, transactional key-value store with indexes, written and verified in
[Rattle](https://github.com/anthropics/rattle). Research: the store works and is tested, but only D0's small
program, and finding, putting and scanning in the store's tree, are proved.

- **Scope:** ordered map, ACID transactions with one writer, secondary indexes. No SQL, no planner, no replication.
- **Design:** a copy-on-write B+tree whose root is switched by one small write, as in LMDB.
- **Later:** a verified engine for business rules on top.

| | Build | Exit test |
|---|---|---|
| **D0** | Disk model, and a file that atomically replaces one value | Crash theorem proved for the running program; go or no-go |
| D1 | Unproved B+tree store | Matches a plain map on random operations; survives simulated crashes |
| D2 | Proof of the in-memory tree | It behaves as a sorted map |
| D3 | Proof of commit, recovery and page reuse | Atomicity and durability |
| D4 | Typed records, secondary and unique indexes | An index lookup equals a filtered scan |
| D5 | Snapshot readers, batched commits | Benchmarks against LMDB and SQLite |

Rattle is pinned at `3237c1496bb7566637d2bacf51c67d8c984d4e56`, a research preview with known holes: not for production.

## D0

`spikes/d0/program` replaces a 64-byte value in a file. `spikes/d0/check.sh` verifies it and runs it. To trust the
result, read `src/main.rt`, `specs/{Disk,Layout,World}.antt` (what we assume of disks, and what system calls do to
them) and `proofs/Theorem.antt` (what is promised). The checker reads the rest.

- **Proved, of the program:** at any crash, before, during or after any of its system calls, recovery finds the old
  value or the new one. If a run was killed earlier, what it hadn't synced may be lost too, as if the crash had come
  before this run. Once the program exits with 0, recovery finds the new value.
- **Refuted, in `proofs/Refutations.antt`:** pointing at a value before it is synced, going on after a failed sync,
  exiting with 0 before the last sync, and not syncing first, in case an earlier run was killed.
- **Assumed:** a synced write stays, one byte never tears within itself, a write damages no other byte, and a read gives
  what was last written. No sync has failed since the machine started, and nobody else writes to the file meanwhile.
- **Not covered:** creating the file, and a program that recovers the value. `recover` is only a definition so far.

## D1

`store/` is the B+tree store: get, put, delete, ordered scans, commit and rollback. **It isn't proved,** apart from part of its
tree (D2). `./check.sh` builds it and runs 30,000 random histories against a plain map. That takes about a minute, and the
first run some minutes more, to verify Rattle's standard library.

- **Tested:** the simulated disk follows D0's assumptions. It cuts commits off at any write or sync, fails syncs, and
  after a crash keeps any mix of the unsynced bytes. Each time, the store must hold all of the last commit or none of
  it, and its tree and free pages must be sound.
- **Creating the file:** it is written under another name, synced, renamed, and then its folder is synced. Crashes during
  that aren't simulated.
- **Limits:** a key has at most 512 bytes and a value 1,024. Opening reads the whole tree to find the free pages. Pages
  have no checksums, and nothing stops two programs from opening the same file, which would damage it.

## D2, in progress

`tree/` is the store's tree in memory. Finding, putting and scanning are verified. To trust that, read `specs/Map.antt`,
`specs/Pages.antt`, `specs/Tree.antt`, and the contracts in `src/lib.rt`, `src/nodes.rt` and
`src/scanning.rt`.

- **Proved, of one page:** finding, putting and removing an entry do to a leaf what they do to a sorted map, and keep it
  sorted. A branch routes a key to the child that has it. A page that is too full splits into two that fit, neither
  empty.
- **Proved, of the whole tree:** `get` finds what the sorted map of all its entries has. `put_root` gives a tree with
  exactly the entries that putting into that map gives, and says rightly whether the key is new. The tree stays sound:
  its leaves are equally deep, its keys are in order, and every node fits in a page. `scan` lists the entries from a key
  on, in order, up to its limit.
- **Proved, of the definitions:** they describe a map (`proofs/Laws.antt`). What was put is found, what was removed
  isn't, and no other key changes.
- **Not proved yet:** removing from the whole tree, and joining nodes. That is `src/removing.rt`, which the build marks as
  unproved.
- **Not covered:** that these end, or that they succeed. If they fail, the error came from reading a page.
  The store isn't proved to call the tree as its contracts ask, nor to read pages as they ask.

## License

Copyright 2026 Lars Gartenberg. Under the [Apache License 2.0](LICENSE).
