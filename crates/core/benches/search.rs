//! Search over 10,000 short items, then clear them. Run: cargo bench -p vstack-core
use std::time::Instant;
use vstack_core::{Item, Store};

const WORDS: &str = "invoice meeting server deploy password customer report budget database function \
    return error message window browser history clipboard project update version release branch \
    commit review design layout button colour picture folder document address phone number \
    تقرير اجتماع مشروع عميل فاتورة ملف صورة رسالة تحديث نسخة";

fn main() {
    let words: Vec<&str> = WORDS.split_whitespace().collect();
    let mut store = Store::open_in_memory().unwrap();
    let mut random = 1u32;
    let mut next = |max: usize| {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random as usize % max
    };
    let start = Instant::now();
    for i in 0..10_000 {
        // Every item also has two words of its own, so the word list is realistically long.
        let mut text: Vec<String> = (0..8).map(|_| words[next(words.len())].to_string()).collect();
        text.push(format!("{:x}", next(usize::MAX >> 34)));
        text.push(format!("item{i}"));
        let text = text.join(" ");
        let formats = vec![("text/plain;charset=utf-8".to_string(), text.clone().into_bytes())];
        store.add(&Item { id: i.to_string(), text, pinned: false, formats }).unwrap();
    }
    println!("add: {:.3} ms each", start.elapsed().as_secs_f64() * 1000.0 / 10_000.0);

    for (name, query) in [
        ("common word", "report"),
        ("part of a word", "atabas"),
        ("two words", "report server"),
        ("Arabic", "فاتورة"),
        ("rare", "item7777"),
        ("one letter", "a"),
        ("two letters, no match", "qq"),
        ("typo", "databsae"),
        ("two typos", "databsae custmer"),
        ("no match", "zzzzzzzz"),
    ] {
        // A new copy, so "first" includes reading the word list again.
        let formats = vec![("text/plain".to_string(), query.into())];
        store.add(&Item { id: "new".into(), text: "copy".into(), pinned: false, formats }).unwrap();
        let mut times: Vec<f64> = (0..200)
            .map(|_| {
                let start = Instant::now();
                std::hint::black_box(store.search(query, 50).unwrap());
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        let first = times[0];
        times.sort_by(f64::total_cmp);
        let found = store.search(query, 50).unwrap().len();
        println!(
            "{name:22} first {first:6.2} ms, median {:6.2} ms, max {:6.2} ms, {found} found",
            times[100], times[199]
        );
    }

    let start = Instant::now();
    store.clear().unwrap();
    let clear = start.elapsed();
    println!("clear: {:.0} ms", clear.as_secs_f64() * 1000.0);
    // The extension waits for it, so it must never go back to taking many seconds.
    assert!(clear.as_secs() < 3, "clearing is too slow");
}
