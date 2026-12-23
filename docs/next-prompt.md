# Prompt for the next session

Continue Stele, a verified embedded store in Rattle. Read `README.md` and `docs/records.md` first: the design and its
limits are agreed. Work through the list below in order. Update this file whenever a piece is finished.

## Where it stands

- Proved: the store, the real file under it, and a whole transaction (`examples/rename/`).
- `records/`: values as ordered bytes (step 2), and `get`, `insert`, `replace` and `delete` by primary key (half of
  step 3). Not ready to use: each call is handed the table's definition, and nothing checks that it is the same one
  every time.

## What to do

**Rest of step 3, tables without indexes**

1. **Other rows stay as they were.** The contracts in `records/src/tables.rt` say which entry of the store changes.
   Prove what that means for rows: after an `insert` the table `HasRow` the new one, and a row with another primary key,
   or of another table, is there exactly if it was before. It needs lookup-after-put and lookup-after-remove for another
   key (sorted entries), and that different primary keys have different bytes: `same-columns` in
   `records/specs/Order.antt`. The indexes depend on this.
2. **`scan` by primary key**, in order, with a limit, from a prefix of the key's columns. Build it on `Store::scan` and
   prove that it gives exactly the matching rows. Stop at the table's end: `Store::scan` runs on into the next table.
   The design has a scan go on from the last row of the page before.
3. **The schema in the file.** Write it when the file is made, compare it on opening, and refuse another one. It needs a
   key that no row can have. Then a `Db` holds the store and the schema, and calls take only a table's number.

**Step 4, indexes**

4. **Agreement** is the promise to prove: the store's entries are exactly those of the rows and their index entries,
   none missing and none left. State it as an invariant that every call needs and leaves, as `Works` is for the store.
5. **Secondary indexes**, kept by `insert`, `replace` and `delete`, and scans by index. An error halfway through a change
   must not leave a row without its index entries. A duplicate, a wrong shape or a row too large is refused before
   anything changes. Any other error undoes the whole transaction. So check the sizes of all entries first.
6. **Unique indexes:** `find`, and "duplicate" only if there is one.
7. **Random histories** of records against a plain model in `check.sh`, with crashes, like `store/torture`.

**Step 5:** records in the command line, and in the README's instructions.

**After that:** readers that see a snapshot, then benchmarks against LMDB and SQLite.

## How to work

- `./check.sh` has to pass before each commit. Commit and push each finished piece to `main`. Messages say what changed,
  and have no co-author lines or credits to tools. The repository is public: no private paths or names.
- `bazel run //records:records.dev` rechecks one crate in seconds. Only `bazel build` gives a verdict.
- After proving something, plant bugs in a copy of the crate and see that each one is refused: this has found a contract
  that said too little. Look at why, too. A proof that no longer fits the changed code is weaker evidence than a contract
  that is broken.
- Keep the README honest about what is proved, what is tested, and what is assumed.

## What Rattle taught us

- Try the default tactic first. It proved `rename`, `insert`, `replace` and `delete` without help.
- Give a method no ghost argument that is read from a generic `&mut` disk: that leaves a `…-ghosts-settled` goal that
  can't be proved. Say things of the store itself (`now_of`, `committed_of`), or for any `file` that equals what the
  pages read.
- Every method has to leave `Works` whatever its result, so that the next call can follow.
- A crash clause belongs in a precondition of `Disk::write`. An `ensures` says nothing if the process is killed.
- A definition is seen through only if it is an `abbrev`, or named on an `unfolding` line.
- A derived `Clone` doesn't promise an equal value. `copy_all` in `records/src/values.rt` does.
- `n + 1` and `suc n` are different to the checker: state the equality with `omega`.
- Two enums may share variant names: import the name once, and the type decides.
- Loop invariants go in `proofs/Invariants.antt`. For a loop over a slice, relate what is done to the iterator's rest.
