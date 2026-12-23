# Records and indexes

A new crate, `records/`, on top of `engine/`. It keeps tables of typed rows, with secondary and unique indexes, in the
store's one sorted map. Steps 1 and 2 below are built, and part of 3. What the crate adds is one promise, to be proved:
**an index never disagrees with its table.**

## Use

```rust
const ORDERS: usize = 0;
const BY_NUMBER: usize = 0;
const BY_CUSTOMER: usize = 1;

let schema = Schema { tables: vec![Table {
    columns: vec![Type::U64, Type::Text, Type::U64, Type::I64],  // id, number, customer, total
    key: 1,                                                      // the first column is the primary key
    indexes: vec![
        Index { columns: vec![1], unique: true },
        Index { columns: vec![2, 3], unique: false },
    ],
}] };

let mut db = records::open("shop.db", &schema)?;
db.insert(ORDERS, &[U64(1), Text("SO-1"), U64(42), I64(9900)])?;
db.commit()?;

db.get(ORDERS, &[U64(1)])?;                            // by primary key
db.find(ORDERS, BY_NUMBER, &[Text("SO-1")])?;          // by unique index
db.scan(ORDERS, BY_CUSTOMER, &[U64(42)], None, 50)?;   // customer 42's orders by total, at most 50
```

There are also `replace`, `delete` and `rollback`. The None is where a scan goes on: give it the last row of the page
before.

## Decisions

1. **A schema is data, not a Rust type.** A row is a list of values. So everything is proved once, for all schemas. With
   a trait per record type, each user would have to prove their own encoding. A macro that turns a struct into a row can
   come later, on top.
2. **Column types:** `U64`, `I64`, `Bool`, `Text`, `Bytes`. No optional columns yet. They can be added without changing
   the files that exist.
3. **The schema is kept in the file.** Opening it with another one is an error. Changing a schema is a later piece.
4. **An error is one of two kinds.** A duplicate, a row of the wrong shape or one that is too large is refused before
   anything changes, and the transaction goes on. If the disk fails or the file is damaged, the whole transaction is
   undone, as in the store now.

## Layout

Each entry's key starts with the table's number (2 bytes) and the index's (1 byte, 0 for the rows).

| | Key, after that | Value |
|---|---|---|
| Row | the primary key's columns | the other columns |
| Index | the index's columns, then the primary key's | nothing |
| Unique index | the index's columns | the primary key's columns |

In a key, columns are written so that the order of the bytes is the order of the values: numbers with the high byte
first (`I64` with its sign bit flipped), and text ends in `00 00`, with each `00` inside it written as `00 FF`. No
column's bytes are the start of another's, so a scan for customer 42 can't meet customer 420.

The store's limits stay: 512 bytes for a key, and 1,024 for the columns of a row outside its primary key. That is
tight for long text. Larger values need overflow pages in `engine/`, which is a piece of its own.

## What will be proved

A database is, for each table, a sorted list of rows with distinct primary keys.

- **Encoding:** it gives back what was written, and keeps the order.
- **Agreement:** the store's entries are exactly those of the rows and their index entries: none missing, none left.
- **Calls:** `insert`, `replace` and `delete` do to the rows what they should, or change nothing, or undo the
  transaction. `get`, `find` and `scan` give exactly the rows that match, in the index's order.
- **Unique:** no two rows have the same values in a unique index, and `insert` says "duplicate" only if one has.
- **Crashes:** as in `engine/`, a crash leaves the rows from before the commit or from after it, with their indexes.

## Steps

`docs/next-prompt.md` has the remaining work in detail.

1. **Chain calls.** Done. An insert is several `put`s in a row. Each used to need the tree's height, which only the
   proof of the call before knew. Now the store keeps the height, so a contract reads the entries off the store itself.
   `examples/rename/` is the first proof of a whole transaction.
2. **Encode.** Done. Values to ordered bytes and back (`records/src/values.rt`), proved in `records/specs/Order.antt`: rows
   compare as their bytes do, and the same bytes never read as two different rows.
3. **Tables without indexes.** `insert`, `replace`, `get` and `delete` by primary key are done (`records/src/tables.rt`).
   Left: `scan`, the schema in the file, and that a change to one row leaves all others as they were.
4. **Indexes**, then unique ones, with random histories against a plain model in `check.sh`.
5. Records in the command line and the README.

## Left out

Joins, queries, changing a schema, optional columns, values over 1,024 bytes, and a macro for structs.
