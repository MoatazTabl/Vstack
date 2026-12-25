//! Search over as many short items as are kept, then clear them. Run: cargo bench -p vstack-core
use std::time::Instant;
use vstack_core::{Item, Store};

const WORDS: &str = "invoice meeting server deploy password customer report budget database function \
    return error message window browser history clipboard project update version release branch \
    commit review design layout button colour picture folder document address phone number \
    تقرير اجتماع مشروع عميل فاتورة ملف صورة رسالة تحديث نسخة";

/// The limit in the daemon.
const ITEMS: usize = 5000;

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
    for i in 0..ITEMS {
        // Every item also has two words of its own, so the word list is realistically long.
        let mut text: Vec<String> = (0..8).map(|_| words[next(words.len())].to_string()).collect();
        text.push(format!("{:x}", next(usize::MAX >> 34)));
        text.push(format!("item{i}"));
        if i % 50 == 0 {
            text.push(["getUserProfile", "user_profile", "git checkout"][i / 50 % 3].into());
        }
        let text = text.join(" ");
        let formats = vec![("text/plain;charset=utf-8".to_string(), text.clone().into_bytes())];
        let id = i.to_string();
        store.add(&Item { id: id.clone(), text, pinned: false, formats, large: Vec::new() }).unwrap();
        store.set_app(&id, ["Firefox", "Konsole", "Google Chrome", "", "Kate"][next(5)]).unwrap();
    }
    println!("add: {:.3} ms each", start.elapsed().as_secs_f64() * 1000.0 / ITEMS as f64);

    let mut words_time: f64 = 0.0;
    for (name, query) in [
        ("common word", "report"),
        ("part of a word", "atabas"),
        ("two words", "report server"),
        ("Arabic", "فاتورة"),
        ("rare", "item3777"),
        ("one letter", "a"),
        ("two letters, no match", "qq"),
        ("typo", "databsae"),
        ("two typos", "databsae custmer"),
        ("no match", "zzzzzzzz"),
        ("other layout", "thj,vm"),
        ("typo in that", "thjj,vm"),
        ("typo within a name", "userprofle"),
        ("swapped letters", "gti"),
        ("first letters", "gco"),
        ("app", "firefox"),
        ("app and word", "firefox invoice"),
        ("app and short word", "firefox in"),
        ("app and rare word", "chrome item3777"),
        ("day", "today"),
        ("app, day and word", "firefox today invoice"),
        ("day without any", "yesterday"),
    ] {
        // A new copy changes the word list. The daemon reads it again right after that.
        let formats = vec![("text/plain".to_string(), query.into())];
        store
            .add(&Item { id: "new".into(), text: "copy".into(), pinned: false, formats, large: Vec::new() })
            .unwrap();
        let start = Instant::now();
        store.read_words().unwrap();
        words_time = words_time.max(start.elapsed().as_secs_f64() * 1000.0);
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
        // The aim is 3 ms. Computers that run tests for others can be much slower.
        assert!(times[100] < 30.0, "searching is too slow");
    }

    println!("reading the words: at most {words_time:.2} ms");

    let start = Instant::now();
    let batch = store.clear().unwrap();
    println!("hide all: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    let start = Instant::now();
    store.wipe(batch).unwrap();
    let clear = start.elapsed();
    println!("wipe all: {:.0} ms", clear.as_secs_f64() * 1000.0);
    // Everything else waits for it, so it must never go back to taking many seconds.
    assert!(clear.as_secs() < 3, "clearing is too slow");
}
