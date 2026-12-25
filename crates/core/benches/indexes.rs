//! The search index in the file against the one in memory, with few and many, short and long copies.
//! Run: cargo bench -p vstack-core --bench indexes
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use std::{env, fs, process};

use rusqlite::{Connection, params};
use vstack_core::{Item, Store};

const WORDS: &str = "invoice meeting server deploy password customer report budget database function \
    return error message window browser history clipboard project update version release branch \
    commit review design layout button colour picture folder document address phone number \
    تقرير اجتماع مشروع عميل فاتوره ملف صوره رساله تحديث نسخه";

const QUERIES: [&str; 16] = [
    "report",
    "atabas",
    "report server",
    "server report invoice",
    "فاتورة",
    "own3777",
    "own3",
    "a",
    "in",
    "qq",
    "databsae",
    "databsae custmer",
    "zzzzzzzz",
    "thj,vm",
    "own37x7",
    "clipboard histroy",
];
const RUNS: usize = 25;

/// Counts what Rust uses. SQLite has its own memory.
struct Counting;
static USED: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        USED.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static MEMORY: Counting = Counting;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// Fast, because it is all one change.
fn fill(path: &Path, items: usize, words_each: usize) {
    drop(Store::open(path).unwrap());
    let words: Vec<&str> = WORDS.split_whitespace().collect();
    let mut random = 1u32;
    let mut next = |max: usize| {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random as usize % max
    };
    let mut db = Connection::open(path).unwrap();
    let tx = db.transaction().unwrap();
    for i in 0..items {
        // Every item also has two words of its own, so there are as many different ones as in real life.
        let mut text: Vec<String> = (0..words_each).map(|_| words[next(words.len())].to_string()).collect();
        text.push(format!("{:x}", next(usize::MAX >> 34)));
        text.push(format!("own{i}"));
        let text = text.join(" ");
        tx.prepare_cached(
            "INSERT INTO items (n, id, seq, used_at, pinned, size, text, folded, kind, paste_count)
             VALUES (?1, ?1, ?1, 0, 0, ?2, ?3, ?3, 'text', 0)",
        )
        .unwrap()
        .execute(params![i as i64 + 1, text.len() as i64, text])
        .unwrap();
        tx.prepare_cached("INSERT INTO formats VALUES (?, 0, 'text/plain;charset=utf-8', ?)")
            .unwrap()
            .execute(params![i as i64 + 1, text.as_bytes()])
            .unwrap();
    }
    tx.commit().unwrap();
}

fn size(path: &Path) -> f64 {
    fs::metadata(path).unwrap().len() as f64 / 1e6
}

/// What the file would be without its indexes, and also without the folded text.
fn sizes_without(path: &Path) -> (f64, f64) {
    let copy = path.with_extension("copy");
    fs::copy(path, &copy).unwrap();
    let db = Connection::open(&copy).unwrap();
    db.execute_batch(
        "DROP TRIGGER items_added; DROP TRIGGER items_deleted; DROP TABLE vocabulary; DROP TABLE substrings;
         DROP TABLE words; VACUUM;",
    )
    .unwrap();
    let without = size(&copy);
    db.execute_batch("UPDATE items SET folded = ''; VACUUM;").unwrap();
    let both = size(&copy);
    drop(db); // Windows doesn't delete a file that is open
    fs::remove_file(copy).unwrap();
    (without, both)
}

/// Returns the p95.
fn measure(path: &Path, in_memory: bool) -> f64 {
    let before = USED.load(Ordering::Relaxed);
    let start = Instant::now();
    let mut store = Store::open(path).unwrap();
    if in_memory {
        store.search_in_memory().unwrap();
    }
    store.read_words().unwrap();
    let ready = ms(start);
    let memory = (USED.load(Ordering::Relaxed) - before) as f64 / 1e6;
    let mut all = Vec::new();
    let mut slowest = (0.0, "");
    for query in QUERIES {
        let mut times: Vec<f64> = (0..RUNS)
            .map(|_| {
                let start = Instant::now();
                std::hint::black_box(store.search(query, 50).unwrap());
                ms(start)
            })
            .collect();
        times.sort_by(f64::total_cmp);
        if times[RUNS / 2] > slowest.0 {
            slowest = (times[RUNS / 2], query);
        }
        if env::var_os("EACH").is_some() {
            println!("      {query:24} {:7.2} ms", times[RUNS / 2]);
        }
        all.extend(times);
    }
    all.sort_by(f64::total_cmp);
    let (median, p95) = (all[all.len() / 2], all[all.len() * 95 / 100]);
    // What has to be learned after each new copy.
    let mut news: Vec<f64> = (0..15)
        .map(|n| {
            let text = format!("new{n} report");
            let formats = vec![("text/plain".to_string(), text.clone().into_bytes())];
            store.add(&Item { id: text.clone(), text, pinned: false, formats, large: Vec::new() }).unwrap();
            let start = Instant::now();
            store.read_words().unwrap();
            ms(start)
        })
        .collect();
    news.sort_by(f64::total_cmp);
    println!(
        "  {:7} median {median:6.2} ms, p95 {p95:6.2} ms, slowest {:6.2} ms ({}), start {ready:5.0} ms, \
         after a copy {:5.2} ms, memory {memory:5.1} MB",
        if in_memory { "memory:" } else { "file:" },
        slowest.0,
        slowest.1,
        news[7]
    );
    p95
}

fn main() {
    let folder: PathBuf = env::temp_dir().join(format!("vstack-indexes-{}", process::id()));
    fs::create_dir_all(&folder).unwrap();
    for (name, items, words_each) in
        [("5,000 short", 5000, 8), ("5,000 of 1.2 KB", 5000, 165), ("100,000 short", 100_000, 8)]
    {
        if env::var("ONLY").is_ok_and(|only| !name.starts_with(&only)) {
            continue;
        }
        let path = folder.join("history.db");
        fill(&path, items, words_each);
        let (without, both) = sizes_without(&path);
        println!(
            "{name}: {:.1} MB in the file, {without:.1} without the indexes, {both:.1} also without the folded text",
            size(&path)
        );
        // Far over what they take, because GitHub's computers are slow and busy: only for large mistakes.
        let (file, memory) = (measure(&path, false), measure(&path, true));
        assert!(file < 500.0, "searching with the indexes in the file is too slow");
        assert!(memory < 50.0, "searching with the index in memory is too slow");
        fs::remove_file(&path).unwrap();
    }
    fs::remove_dir_all(folder).unwrap();
}
