# Stele

An embedded, transactional key-value store with indexes, written and verified in
[Rattle](https://github.com/anthropics/rattle). Research, at its first spike: there is no database here yet.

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

`spikes/d0/check.sh` checks the model. To trust the result, read `Disk.antt` (what we assume of disks),
`Protocol.antt` (what is done) and `Claim.antt` (what is promised). The checker reads the rest.

- **Proved, of the protocol:** at any crash, also after a failed sync, recovery finds the old value or the new one.
  Once a commit ends, it finds the new one. This holds again after each commit and restart.
- **Refuted, in `Refutations.antt`:** pointing at a value before it is synced, going on after a failed sync, and
  acknowledging before the last sync.
- **Assumed:** a synced write stays, one place never tears within itself, and a write damages no other place.
- **Not done:** the Rattle program, and the proof that its system calls are this protocol. Until then this is a theorem
  about a design, not about software.

## License

Copyright 2026 Lars Gartenberg. Under the [Apache License 2.0](LICENSE).
