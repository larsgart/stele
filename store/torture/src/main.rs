//! Tests the store against a plain map, on a disk that crashes, fails and lies as much as `commit/specs/Disk.antt` lets it.
//!
//! `torture SEEDS [FIRST]` runs that many histories, one per seed. `torture file PATH ENTRIES` times a real file.

mod files;
mod random;
mod sim;

use random::Random;
use sim::SimDisk;
use std::collections::BTreeMap;
use std::env;
use store::{Disk, Store};

type Map = BTreeMap<Vec<u8>, Vec<u8>>;

#[derive(Default)]
struct Tally {
    commits: u64,
    crashes: u64,
    kills: u64,
    kept_new: u64,
    kept_old: u64,
    failed_syncs: u64,
    most_pages: u64,
}

fn main() {
    let arguments: Vec<String> = env::args().collect();
    if arguments.len() == 4 && arguments[1] == "file" {
        files::run(&arguments[2], arguments[3].parse().unwrap());
        return;
    }
    let seeds: u64 = if arguments.len() > 1 { arguments[1].parse().unwrap() } else { 200 };
    let first: u64 = if arguments.len() > 2 { arguments[2].parse().unwrap() } else { 1 };
    let mut tally = Tally::default();
    for seed in first..first + seeds {
        if let Err(problem) = history(seed, &mut tally) {
            println!("seed {seed}: {problem}");
            std::process::exit(1);
        }
    }
    println!(
        "{seeds} histories passed: {} commits, {} crashes, {} kills, {} failed syncs. A commit that was cut off was \
         found whole {} times and undone {} times. The largest file had {} pages.",
        tally.commits,
        tally.crashes,
        tally.kills,
        tally.failed_syncs,
        tally.kept_new,
        tally.kept_old,
        tally.most_pages
    );
}

fn history(seed: u64, tally: &mut Tally) -> Result<(), String> {
    let mut random = Random::new(seed);
    // Few keys give many overwrites and deletes. Long ones give deep trees.
    let keys = [20, 300, 3000][random.below(3)];
    let long = random.chance(3);
    let mut disk = SimDisk::new();
    store::store::format(&mut disk).map_err(|_| "format failed")?;
    disk.sync().map_err(|_| "format failed")?;
    let mut store = open(disk)?;
    let mut durable = Map::new();

    for round in 0..60 {
        let grows = (round / 15) % 2 == 0;
        let mut now = durable.clone();
        let changes = [1, 8, 120][random.below(3)];
        for _ in 0..changes {
            let key = random.key(keys, long);
            if random.chance(if grows { 5 } else { 2 }) {
                let was_there = store.delete(&key).map_err(|e| format!("delete: {e:?}"))?;
                if was_there != now.remove(&key).is_some() {
                    return Err("delete disagrees".into());
                }
            } else {
                let value = random.value(long);
                store.put(&key, &value).map_err(|e| format!("put: {e:?}"))?;
                now.insert(key, value);
            }
        }
        let key = random.key(keys, long);
        if store.get(&key).map_err(|e| format!("get: {e:?}"))?.as_ref() != now.get(&key) {
            return Err("get disagrees".into());
        }
        compare_from(&mut store, &now, &key, 1 + random.below(40))?;

        if random.chance(8) {
            store.rollback();
            compare(&mut store, &durable)?;
            continue;
        }

        // Sometimes something goes wrong at one of the commit's calls. There are 4 besides the nodes' writes.
        if random.chance(3) {
            let calls = random.below(store.fresh_pages() + 5);
            store.disk().cut_after(calls, random.chance(4));
        }
        let is_in_doubt = store.commit().is_err();
        if !is_in_doubt {
            tally.commits += 1;
            durable = now.clone();
            if !store.disk().sync_has_failed() {
                store.disk().revive();
            }
            store.verify().map_err(|e| format!("after a commit: {e:?}"))?;
            compare(&mut store, &durable)?;
            tally.most_pages = tally.most_pages.max(store.pages().0);
            if !store.disk().sync_has_failed() && !random.chance(4) {
                continue;
            }
        }
        let mut disk = store.into_disk();
        if disk.sync_has_failed() {
            tally.failed_syncs += 1;
        }

        // A kill keeps what the kernel has. After a failed sync, only a restart will do.
        if !disk.sync_has_failed() && random.chance(2) {
            disk.revive();
            tally.kills += 1;
        } else {
            disk.crash(&mut random);
            tally.crashes += 1;
        }
        store = open(disk)?;
        store.verify().map_err(|e| format!("after a crash: {e:?}"))?;
        if is_in_doubt {
            if compare(&mut store, &now).is_ok() {
                tally.kept_new += 1;
                durable = now;
            } else {
                tally.kept_old += 1;
            }
        }
        compare(&mut store, &durable).map_err(|e| format!("after a crash: {e}"))?;
    }
    Ok(())
}

fn open(disk: SimDisk) -> Result<Store<SimDisk>, String> {
    Store::open(disk).map_err(|e| format!("open: {e:?}"))
}

fn compare(store: &mut Store<SimDisk>, map: &Map) -> Result<(), String> {
    if store.len() != map.len() as u64 {
        return Err(format!("it has {} entries, and should have {}", store.len(), map.len()));
    }
    compare_from(store, map, &[], usize::MAX)
}

fn compare_from(store: &mut Store<SimDisk>, map: &Map, from: &[u8], limit: usize) -> Result<(), String> {
    let found = store.scan(from, limit).map_err(|e| format!("scan: {e:?}"))?;
    let mut at = 0;
    for (key, value) in map.iter() {
        if key.as_slice() < from {
            continue;
        }
        if at == limit {
            break;
        }
        if at >= found.len() || &found[at].0 != key || &found[at].1 != value {
            return Err("the entries disagree".into());
        }
        at += 1;
    }
    if at != found.len() { Err("it has too many entries".into()) } else { Ok(()) }
}
