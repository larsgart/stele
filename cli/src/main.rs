//! Reads and changes a store from the command line. See USAGE.

use std::env;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use store::{Error, FileDisk, FileError, Store};

const USAGE: &str = "usage:
  stele FILE get KEY              print the key's value
  stele FILE put KEY VALUE        add the key, or replace its value
  stele FILE delete KEY
  stele FILE scan [FROM [LIMIT]]  print the entries from a key on, as KEY<tab>VALUE
  stele FILE load                 put every KEY<tab>VALUE line of the input, all or none

It makes the file if there is none, and exits with 1 if a key isn't there.";

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().collect();
    let words: Vec<&str> = arguments.iter().skip(1).map(|word| word.as_str()).collect();
    match run(&words) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::from(2)
        }
    }
}

/// Returns whether it found what was asked for.
fn run(words: &[&str]) -> Result<bool, String> {
    match words {
        [path, "get", key] => match open(path)?.get(key.as_bytes()).map_err(explain)? {
            Some(value) => {
                print(&[&value, b"\n"])?;
                Ok(true)
            }
            None => Ok(false),
        },
        [path, "put", key, value] => {
            let mut store = open(path)?;
            store.put(key.as_bytes(), value.as_bytes()).map_err(explain)?;
            store.commit().map_err(explain)?;
            Ok(true)
        }
        [path, "delete", key] => {
            let mut store = open(path)?;
            let was_there = store.delete(key.as_bytes()).map_err(explain)?;
            store.commit().map_err(explain)?;
            Ok(was_there)
        }
        [path, "scan"] => scan(path, "", usize::MAX),
        [path, "scan", from] => scan(path, from, usize::MAX),
        [path, "scan", from, limit] => {
            scan(path, from, limit.parse().map_err(|_| "LIMIT has to be a number".to_string())?)
        }
        [path, "load"] => load(path),
        _ => Err(USAGE.to_string()),
    }
}

fn open(path: &str) -> Result<Store<FileDisk>, String> {
    store::open(path).map_err(explain)
}

fn scan(path: &str, from: &str, limit: usize) -> Result<bool, String> {
    for (key, value) in open(path)?.scan(from.as_bytes(), limit).map_err(explain)?.iter() {
        print(&[key, b"\t", value, b"\n"])?;
    }
    Ok(true)
}

fn load(path: &str) -> Result<bool, String> {
    let mut store = open(path)?;
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|error| error.to_string())?;
        let Some((key, value)) = line.split_once('\t') else {
            return Err("a line has no tab, so nothing was loaded".to_string());
        };
        store.put(key.as_bytes(), value.as_bytes()).map_err(explain)?;
    }
    store.commit().map_err(explain)?;
    Ok(true)
}

fn print(parts: &[&[u8]]) -> Result<(), String> {
    let mut out = io::stdout();
    for part in parts {
        out.write_all(part).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn explain(error: Error) -> String {
    match error {
        Error::Disk(FileError::Io(error)) => error.to_string(),
        Error::Corrupt(what) => format!("the file is damaged, or no store: {what}"),
        Error::TooLarge => "a key may have 512 bytes, and a value 1,024".to_string(),
        Error::Full => "the file is full".to_string(),
        Error::Disk(FileError::Locked) => "another program has the store open".to_string(),
        Error::Disk(FileError::Short) => "the file ends too early, or the disk is full".to_string(),
        Error::Disk(FileError::Stopped) => "the disk failed. Open the store again".to_string(),
        Error::Broken => "a commit failed. Open the store again".to_string(),
    }
}
