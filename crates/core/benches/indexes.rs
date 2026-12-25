//! Starting, searching, adding and deleting, with few and many, short and long copies.
//! Run: cargo bench -p vstack-core --bench indexes
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use std::{env, fs, process};

use rusqlite::{Connection, params};
use vstack_core::{Item, Limits, Store};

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

/// The middle one of these times, and the slowest.
fn middle(mut times: Vec<f64>) -> (f64, f64) {
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], times[times.len() - 1])
}

fn copy(store: &mut Store, text: String) {
    let formats = vec![("text/plain".to_string(), text.clone().into_bytes())];
    store.add(&Item { id: text.clone(), text, pinned: false, formats, large: Vec::new() }).unwrap();
}

/// Of the whole program, in MB. Only on Linux.
fn resident() -> f64 {
    let pages = fs::read_to_string("/proc/self/statm").ok();
    let pages = pages.and_then(|pages| pages.split(' ').nth(1)?.parse::<f64>().ok());
    pages.unwrap_or(0.0) * 4096.0 / 1e6
}

/// Returns the p95 of a search.
fn measure(path: &Path) -> f64 {
    let (heap, whole) = (USED.load(Ordering::Relaxed), resident());
    let starts = (0..5).map(|_| {
        let start = Instant::now();
        let mut store = Store::open(path).unwrap();
        store.read_words().unwrap();
        ms(start)
    });
    let (ready, _) = middle(starts.collect());
    let mut store = Store::open(path).unwrap();
    store.read_words().unwrap();
    let heap = (USED.load(Ordering::Relaxed) - heap) as f64 / 1e6;
    let whole = resident() - whole;

    let mut all = Vec::new();
    let mut slowest = (0.0, "");
    for query in QUERIES {
        let search = |_| {
            let start = Instant::now();
            std::hint::black_box(store.search(query, 50).unwrap());
            ms(start)
        };
        let times: Vec<f64> = (0..RUNS).map(search).collect();
        let (median, _) = middle(times.clone());
        if median > slowest.0 {
            slowest = (median, query);
        }
        if env::var_os("EACH").is_some() {
            println!("      {query:24} {median:7.2} ms");
        }
        all.extend(times);
    }
    all.sort_by(f64::total_cmp);
    let (median, p95) = (all[all.len() / 2], all[all.len() * 95 / 100]);
    println!(
        "  search: median {median:.2} ms, p95 {p95:.2} ms, slowest query {:.2} ms ({})",
        slowest.0, slowest.1
    );
    println!("  start: {ready:.0} ms, memory: {heap:.1} MB in Rust, {whole:.1} MB with SQLite");

    let mut time = |action: &mut dyn FnMut(&mut Store, usize)| {
        let times = (0..41).map(|n| {
            let start = Instant::now();
            action(&mut store, n);
            store.read_words().unwrap(); // it would slow down the next search
            ms(start)
        });
        middle(times.collect())
    };
    let add = time(&mut |store, n| copy(store, format!("new{n} report")));
    let long = "invoice meeting تقرير ".repeat(400);
    let add_long = time(&mut |store, n| copy(store, format!("{n} {long}")));
    let delete = time(&mut |store, n| {
        let removed = store.remove(&format!("new{n} report")).unwrap();
        store.wipe(removed).unwrap();
    });
    // What the service does while somebody may be waiting for something else.
    let items = store.count().unwrap();
    let limits = Limits { items: items - 1000, seconds: i64::MAX / 4, bytes: i64::MAX };
    let mut steps = Vec::new();
    loop {
        let start = Instant::now();
        if store.expire(&limits, 0).unwrap().is_empty() {
            break;
        }
        steps.push(ms(start));
    }
    let start = Instant::now();
    let cleared = store.clear().unwrap();
    store.wipe(cleared).unwrap();
    let clear = ms(start);
    println!(
        "  add: {:.2} ms (at most {:.2}), 9 KB: {:.2} ms, delete: {:.2} ms (at most {:.2})",
        add.0, add.1, add_long.0, delete.0, delete.1
    );
    let (all, count) = (steps.iter().sum::<f64>(), steps.len());
    let (step, longest) = middle(steps);
    println!(
        "  1,000 over the limit: {all:.0} ms in {count} steps of {step:.1} ms (at most {longest:.1}), clear: {clear:.0} ms"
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
        println!("{name}: {:.1} MB in the file", size(&path));
        // Far over what it takes, because GitHub's computers are slow and busy: only for large mistakes.
        assert!(measure(&path) < 50.0, "searching is too slow");
        fs::remove_file(&path).unwrap();
    }
    fs::remove_dir_all(folder).unwrap();
}
