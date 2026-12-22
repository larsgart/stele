use crate::random::Random;
use std::time::Instant;
use store::Store;

/// Fills a real file, opens it again, and says how long each part took.
pub fn run(path: &str, entries: u64) {
    let mut store = Store::open_file(path).unwrap();
    println!("opened, with {} entries", store.len());

    let mut random = Random::new(1);
    let started = Instant::now();
    for number in 0..entries {
        store.put(&key(random.next()), &number.to_le_bytes()).unwrap();
        if number % 1000 == 999 {
            store.commit().unwrap();
        }
    }
    store.commit().unwrap();
    println!("{entries} puts, 1,000 to a commit: {:?}", started.elapsed());

    let started = Instant::now();
    for number in 0..100u64 {
        store.put(&key(number), b"alone").unwrap();
        store.commit().unwrap();
    }
    println!("100 commits of one put: {:?}", started.elapsed());

    drop(store);
    let started = Instant::now();
    let mut store = Store::open_file(path).unwrap();
    println!("opened again, with {} entries: {:?}", store.len(), started.elapsed());

    let mut random = Random::new(1);
    let started = Instant::now();
    for _ in 0..entries {
        assert!(store.get(&key(random.next())).unwrap().is_some());
    }
    println!("{entries} gets: {:?}", started.elapsed());
    let (pages, free) = store.pages();
    println!("{pages} pages, {free} of them free");
}

fn key(number: u64) -> [u8; 8] {
    number.to_be_bytes()
}
