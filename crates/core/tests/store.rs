use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use vstack_core::{Added, Item, Limits, Mark, Store, Tab, is_damage, set_aside};

const TEXT: &str = "text/plain;charset=utf-8";

fn item(id: &str, text: &str) -> Item {
    Item {
        id: id.into(),
        text: text.into(),
        pinned: false,
        formats: vec![(TEXT.into(), text.into())],
        large: vec![],
    }
}

fn store(texts: &[&str]) -> Store {
    let mut store = Store::open_in_memory().unwrap();
    for text in texts {
        store.add(&item(text, text)).unwrap();
    }
    store
}

fn order(store: &Store) -> Vec<String> {
    store.recent(0, 1000, usize::MAX).unwrap().into_iter().map(|item| item.id).collect()
}

fn found(store: &mut Store, query: &str) -> Vec<String> {
    store.search(query, 50).unwrap().into_iter().map(|item| item.id).collect()
}

#[test]
fn bytes_come_back_unchanged() {
    let mut store = Store::open_in_memory().unwrap();
    let text = "\tif (x)\r\n\t  مرحبا 🎉  \r\n\n   \t";
    let all_bytes: Vec<u8> = (0..=255).collect();
    let copy = Item {
        id: "a".into(),
        text: text.into(),
        pinned: true,
        formats: vec![
            (TEXT.into(), text.into()),
            ("text/html".into(), "<b>\r\n\tمرحبا</b> ".into()),
            ("text/rtf".into(), all_bytes),
            ("application/empty".into(), vec![]),
        ],
        large: vec![],
    };
    store.add(&copy).unwrap();
    assert_eq!(store.get("a").unwrap().unwrap(), copy);
    assert_eq!(store.recent(0, 10, 0).unwrap(), [copy]);
    assert_eq!(store.get("b").unwrap(), None);
}

#[test]
fn identical_copy_moves_up_with_its_new_id_and_pin() {
    let mut store = store(&["a", "b", "c"]);
    store.set_pinned("a", true).unwrap();
    assert!(store.add(&item("new", "a")).unwrap(), "keeps the pin");
    assert_eq!(order(&store), ["new", "c", "b"]);

    let mut rich = item("rich", "a");
    rich.formats.push(("text/html".into(), "<b>a</b>".into()));
    assert!(!store.add(&rich).unwrap());
    store.add(&item("space", "a ")).unwrap();
    assert_eq!(order(&store), ["space", "rich", "new", "c", "b"], "not identical");
}

#[test]
fn repeating_an_operation_is_harmless() {
    let mut store = store(&["a", "b"]);
    for _ in 0..2 {
        store.add(&item("c", "c")).unwrap();
        store.touch("a").unwrap();
        store.remove("b").unwrap();
    }
    store.touch("b").unwrap();
    store.set_pinned("b", true).unwrap();
    assert_eq!(order(&store), ["a", "c"], "nothing brings a removed item back");
    // An id that is reused for other content replaces the old item.
    store.add(&item("a", "other")).unwrap();
    store.add(&item("c", "other")).unwrap();
    assert_eq!(order(&store), ["c"]);
}

#[test]
fn clear_keeps_pinned() {
    let mut store = store(&["a", "b", "c"]);
    store.set_pinned("b", true).unwrap();
    store.clear().unwrap();
    assert_eq!(order(&store), ["b"]);
    assert_eq!(found(&mut store, "c"), [""; 0]);
}

#[test]
fn a_removed_item_can_come_back_until_it_is_wiped() {
    let mut store = store(&["a", "b", "c"]);
    store.set_pinned("b", true).unwrap();
    store.set_app("b", "Kate").unwrap();
    let before = store.recent(0, 9, usize::MAX).unwrap();
    let batch = store.remove("b").unwrap();
    assert!(batch.is_some() && store.remove("b").unwrap().is_none(), "removed once");
    assert_eq!((order(&store), found(&mut store, "b")), (vec!["c".into(), "a".into()], vec![]));
    assert!(store.get("b").unwrap().is_none() && store.origins(&["b".into()]).unwrap().is_empty());
    assert!(store.pinned(0, 9, usize::MAX).unwrap().is_empty());

    store.restore("b").unwrap();
    store.restore("b").unwrap();
    assert_eq!(store.recent(0, 9, usize::MAX).unwrap(), before, "same place, same pin");
    assert_eq!(store.origins(&["b".into()]).unwrap()[0].app, "Kate");
    let again = store.remove("b").unwrap();
    store.wipe(batch).unwrap();
    store.restore("b").unwrap();
    assert_eq!(order(&store), ["c", "b", "a"], "the first time doesn't count any more");
    store.remove("b").unwrap();
    store.wipe(again.map(|batch| batch + 1)).unwrap();
    store.restore("b").unwrap();
    assert_eq!(order(&store), ["c", "a"], "too late");
}

#[test]
fn clearing_can_be_undone_separately() {
    let mut store = store(&["a", "b", "c", "d"]);
    store.set_pinned("d", true).unwrap();
    store.remove("a").unwrap();
    let cleared = store.clear().unwrap().unwrap();
    assert!(store.clear().unwrap().is_none(), "nothing left");
    store.add(&item("new", "b")).unwrap();
    assert_eq!(order(&store), ["new", "d"], "a new copy doesn't bring back the old one");
    store.restore_batch(cleared).unwrap();
    // "new" is the same as "b". They used to be both listed.
    assert_eq!(order(&store), ["b", "d", "c"], "not the one that was removed before");
    store.wipe(None).unwrap();
    store.restore("a").unwrap();
    assert_eq!(order(&store), ["b", "d", "c"]);
}

#[test]
fn undoing_a_removal_merges_it_with_a_later_copy_of_the_same() {
    let mut store = store(&["a", "b"]);
    store.set_pinned("a", true).unwrap();
    store.remove("a").unwrap();
    store.add(&item("again", "a")).unwrap();
    store.add(&item("c", "c")).unwrap();
    assert_eq!(order(&store), ["c", "again", "b"]);
    store.restore("a").unwrap();
    assert_eq!(order(&store), ["c", "a", "b"], "one of them, where the later one was");
    assert!(store.get("a").unwrap().unwrap().pinned);

    store.set_pinned("a", false).unwrap();
    let cleared = store.clear().unwrap().unwrap();
    store.add(&item("new", "b")).unwrap();
    store.set_pinned("new", true).unwrap();
    store.restore_batch(cleared).unwrap();
    assert_eq!(order(&store), ["b", "c", "a"]);
    assert!(store.get("b").unwrap().unwrap().pinned);
}

#[test]
fn each_clear_is_undone_by_its_own_number() {
    let mut store = store(&["a"]);
    store.clear_as(700).unwrap();
    store.add(&item("b", "b")).unwrap();
    store.clear_as(800).unwrap();
    store.clear_as(900).unwrap(); // there is nothing left
    store.restore_batch(-900).unwrap();
    assert!(order(&store).is_empty());
    store.restore_batch(-800).unwrap();
    store.restore_batch(-800).unwrap(); // sent again, because the reply got lost
    assert_eq!(order(&store), ["b"]);
    store.restore_batch(-700).unwrap();
    assert_eq!(order(&store), ["b", "a"]);
}

#[test]
fn removals_can_be_undone_after_a_restart() {
    let path = std::env::temp_dir().join(format!("vstack-resume-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut store = Store::open(&path).unwrap();
    ["a", "b", "c"].iter().for_each(|text| assert!(!store.add(&item(text, text)).unwrap()));
    store.remove("a").unwrap();
    store.clear().unwrap();
    drop(store);
    let mut store = Store::resume(&path).unwrap();
    let (all, cleared) = store.removals().unwrap();
    assert_eq!((all.len(), cleared), (2, Some(all[1])));
    store.restore_batch(cleared.unwrap()).unwrap();
    assert_eq!(order(&store), ["c", "b"]);
    store.wipe(Some(all[0])).unwrap();
    store.restore("a").unwrap();
    assert_eq!(order(&store), ["c", "b"], "too late");
    drop(store); // Windows deletes no open files
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn what_was_removed_is_wiped_at_the_next_start() {
    let path = std::env::temp_dir().join(format!("vstack-wipe-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut store = Store::open(&path).unwrap();
    store.add(&item("secret", "zqxjkvhunter")).unwrap();
    store.add(&item("keep", "ordinary")).unwrap();
    store.remove("secret").unwrap();
    drop(store);
    let mut store = Store::open(&path).unwrap();
    store.restore("secret").unwrap();
    assert_eq!(order(&store), ["keep"]);
    let file = std::fs::read(&path).unwrap();
    assert!(!file.windows(12).any(|bytes| bytes == b"zqxjkvhunter"));
    drop(store);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn recent_pages_by_count_and_bytes() {
    let store = store(&["aaaa", "bbbb", "cccc", "dddd"]);
    let page = |offset, limit, bytes| -> Vec<String> {
        store.recent(offset, limit, bytes).unwrap().into_iter().map(|item| item.id).collect()
    };
    assert_eq!(page(0, 2, 100), ["dddd", "cccc"]);
    assert_eq!(page(2, 9, 100), ["bbbb", "aaaa"]);
    assert_eq!(page(0, 9, 11), ["dddd", "cccc"]);
    assert_eq!(page(4, 9, 100), [""; 0]);
}

#[test]
fn pinned_items_have_pages_of_their_own() {
    let mut store = store(&["aaaa", "bbbb", "cccc", "dddd"]);
    ["aaaa", "bbbb", "dddd"].iter().for_each(|id| store.set_pinned(id, true).unwrap());
    let page = |offset, limit, bytes| -> Vec<String> {
        store.pinned(offset, limit, bytes).unwrap().into_iter().map(|item| item.id).collect()
    };
    assert_eq!(page(0, 9, 100), ["dddd", "bbbb", "aaaa"]);
    assert_eq!(page(1, 1, 100), ["bbbb"]);
    assert_eq!(page(0, 9, 4), ["dddd"]);
    assert_eq!(page(3, 9, 100), [""; 0]);
}

#[test]
fn older_items_follow_one_another_without_contents() {
    let long = "x".repeat(20_000);
    let mut store = store(&["a", "b", &long, "d", "e"]);
    store.set_pinned("b", true).unwrap();
    store.remove("d").unwrap();
    let ids = |items: Vec<Item>| items.into_iter().map(|item| item.id).collect::<Vec<_>>();
    let all = store.older("e", 9, usize::MAX).unwrap();
    assert_eq!((all[0].text.len(), all[1].pinned), (10_000, true));
    assert_eq!(all[1].formats, [(TEXT.to_string(), Vec::new())]);
    assert_eq!(ids(all), [long.as_str(), "b", "a"]);
    assert_eq!(ids(store.older("d", 1, usize::MAX).unwrap()), [long.as_str()], "from a removed one too");
    assert_eq!(ids(store.older(&long, 9, 1).unwrap()), ["b"], "at least one");
    assert!(store.older("a", 9, usize::MAX).unwrap().is_empty());
    assert!(store.older("unknown", 9, usize::MAX).unwrap().is_empty());
    assert_eq!(store.count().unwrap(), 4);
}

#[test]
fn search_finds_parts_of_words_and_every_term() {
    let mut store =
        store(&["push git later", "JavaScript", "git push origin", "foo.bar(\"x\") AND 100%", "git pull"]);
    assert_eq!(found(&mut store, "SCRIPT"), ["JavaScript"]);
    assert_eq!(found(&mut store, "git push"), ["git push origin", "push git later"], "whole phrase first");
    assert_eq!(found(&mut store, "r(\"x"), ["foo.bar(\"x\") AND 100%"]);
    assert_eq!(found(&mut store, "0%"), ["foo.bar(\"x\") AND 100%"], "short");
    assert_eq!(found(&mut store, "*"), [""; 0], "no wildcards");
    assert_eq!(found(&mut store, "gi pul"), ["git pull"], "short and long");
    for odd in ["", "  ", "\"", "* OR NOT", "%", "'; DROP TABLE items", "-", "NEAR("] {
        store.search(odd, 50).unwrap();
    }
}

#[test]
fn search_shows_similar_ones_below_a_few_matches() {
    let mut store =
        store(&["hallo there", "hello world", "quarterly report", "help wanted", "تقرير المبيعات النهائي"]);
    assert_eq!(found(&mut store, "hexlo wrld"), ["hello world"]);
    assert_eq!(found(&mut store, "quartrely"), ["quarterly report"]);
    assert_eq!(found(&mut store, "المبيغات"), ["تقرير المبيعات النهائي"]);
    // Until now, one exact match was enough to hide all similar ones. Then a clip with the typo in it, or the
    // other of two spellings, could not be found. They come below, and only if there are fewer than ten.
    assert_eq!(found(&mut store, "hello"), ["hello world", "hallo there"], "the exact one first");
    assert_eq!(found(&mut store, "hello zebra"), [""; 0], "every word has to match");
    assert_eq!(found(&mut store, "xyz"), [""; 0]);
    store.read_words().unwrap();
    store.remove("hello world").unwrap();
    assert_eq!(found(&mut store, "hexlo"), [""; 0], "a removed item is not found");
    store.wipe(None).unwrap();
    store.add(&item("new", "yellow")).unwrap();
    assert_eq!(found(&mut store, "hexlo"), [""; 0], "the word list follows removals");
    assert_eq!(found(&mut store, "yelolw"), ["new"], "and additions");
}

#[test]
fn search_tries_the_other_keyboard_layout() {
    let mut store = store(&["مرحبا بالعالم", "hello world", "turn right", "سﻻم عليكم", "Report 2026"]);
    assert_eq!(found(&mut store, "lvpfh"), ["مرحبا بالعالم"]);
    assert_eq!(found(&mut store, "اثممخ صخقمي"), ["hello world"]);
    assert_eq!(found(&mut store, "قهلاف"), ["turn right"], "G and H, not B");
    assert_eq!(found(&mut store, "قثحخقف"), ["Report 2026"]);
    assert_eq!(found(&mut store, "سلام"), ["سﻻم عليكم"], "lam and alef as one character");
    assert_eq!(found(&mut store, "sbl"), ["سﻻم عليكم"]);
    store.add(&item("typed", "lvpfh")).unwrap();
    assert_eq!(found(&mut store, "lvpfh"), ["typed", "مرحبا بالعالم"], "an exact match comes first");
    assert_eq!(found(&mut store, "wrold"), ["hello world"], "typos still work");
    for odd in ["َ", "ًٌ", "لالالالالالا", "؟", "ﻻ"] {
        store.search(odd, 50).unwrap();
    }
}

#[test]
fn search_shows_where_the_match_is() {
    let long = format!("{}\nthe secret plan\nmore", "something else ".repeat(100));
    let mut store = store(&["a plan", &long]);
    let mut search = |query: &str| {
        let found = store.search(query, 50).unwrap();
        found.into_iter().map(|item| (item.preview, item.marks)).collect::<Vec<_>>()
    };
    assert_eq!(search("plan")[0], ("…the secret plan\nmore".into(), vec![(12, 16)]));
    assert_eq!(search("plan")[1], ("a plan".into(), vec![(2, 6)]));
    assert_eq!(search("sercet")[0].1, [(5, 11)], "a similar word");
    assert_eq!(search("حمشى")[1].1, [(2, 6)], "the other layout");
}

#[test]
fn search_ignores_arabic_spelling_variants() {
    let mut store = store(&["ذهبَ أحمد إلى المدرسة"]);
    for query in ["احمد", "الى", "المدرسه", "أحمد إلي"] {
        assert_eq!(found(&mut store, query).len(), 1, "{query}");
    }
}

#[test]
fn deleted_text_is_gone_from_the_file() {
    let path = std::env::temp_dir().join(format!("vstack-test-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut store = Store::open(&path).unwrap();
    store.add(&item("keep", "ordinary text")).unwrap();
    store.add(&item("secret", "zqxjkvhunter")).unwrap();
    // Whole and in the index, where neighbouring terms share their first letters.
    let traces = || {
        let file = std::fs::read(&path).unwrap();
        ["zqxjkvhunter", "qxjkvhunter", "xjk"]
            .map(|part| file.windows(part.len()).any(|bytes| bytes == part.as_bytes()))
    };
    assert!(traces()[0]);
    let batch = store.remove("secret").unwrap();
    assert!(traces()[0], "until it can't be undone any more");
    store.wipe(batch).unwrap();
    assert_eq!(traces(), [false; 3]);

    drop(store);
    let store = Store::open(&path).unwrap();
    assert_eq!(order(&store), ["keep"], "opens again");
    drop(store);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_damaged_file_is_noticed_and_kept() {
    let folder = std::env::temp_dir().join(format!("vstack-damage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("history.db");

    std::fs::write(&path, "not a database").unwrap();
    assert!(is_damage(&Store::open(&path).err().unwrap()), "noticed when opening");
    std::fs::write(folder.join("history.db-journal"), "journal").unwrap();
    let kept = set_aside(&path).unwrap();
    assert_eq!(kept, folder.join("history-damaged-1.db"));
    assert_eq!(std::fs::read(&kept).unwrap(), b"not a database", "kept as it was");
    assert!(!folder.join("history.db-journal").exists(), "an old journal can't reach the new file");

    let mut store = Store::open(&path).unwrap();
    for n in 0..200 {
        store.add(&item(&n.to_string(), &format!("copy {n} {}", "word ".repeat(40)))).unwrap();
    }
    drop(store);
    // Everything but the first page, which is all that opening reads.
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[4096..].fill(0x55);
    std::fs::write(&path, bytes).unwrap();
    let used = Store::open(&path).and_then(|mut store| store.add(&item("new", "new")));
    assert!(is_damage(&used.unwrap_err()), "noticed when used");
    assert_eq!(set_aside(&path).unwrap(), folder.join("history-damaged-2.db"), "older ones are not replaced");

    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn clear_shrinks_the_file_and_keeps_the_index_right() {
    let path = std::env::temp_dir().join(format!("vstack-clear-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut store = Store::open(&path).unwrap();
    store.add(&Item { pinned: true, ..item("pin", "mnbgfdkeeper words") }).unwrap();
    for n in 0..200 {
        store.add(&item(&n.to_string(), &format!("zqxjkvhunter {n} {}", "word ".repeat(100)))).unwrap();
    }
    let traces = |text: &str| {
        let file = std::fs::read(&path).unwrap();
        file.windows(text.len()).any(|bytes| bytes == text.as_bytes())
    };
    let size = || std::fs::metadata(&path).unwrap().len();
    let full = size();
    assert!(traces("zqxjkvhunter"));

    let batch = store.clear().unwrap();
    store.wipe(batch).unwrap();
    assert!(size() < full / 2, "{full} bytes before, {} after", size());
    assert!(!traces("zqxjkvhunter") && !traces("qxjkvhunter") && !traces("xjk"));
    assert_eq!(order(&store), ["pin"]);
    assert_eq!(found(&mut store, "bgfdkeep"), ["pin"]);
    assert_eq!(found(&mut store, "mnbgfdkeepre"), ["pin"], "typo search");
    assert!(found(&mut store, "zqxjkvhunter").is_empty());

    // Later changes still reach the indexes.
    store.add(&item("secret", "wvutsrqhunter")).unwrap();
    assert_eq!(found(&mut store, "wvutsrq"), ["secret"]);
    store.remove("secret").unwrap();
    store.wipe(None).unwrap();
    assert!(!traces("wvutsrqhunter") && !traces("vutsrqhunter"), "removed from the indexes too");
    store.clear().unwrap();
    store.remove("pin").unwrap();
    store.wipe(None).unwrap();
    assert!(!traces("mnbgfdkeeper"), "also after clearing with nothing to clear");

    drop(store);
    std::fs::remove_file(&path).unwrap();
}

const NO_LIMITS: Limits = Limits { items: u32::MAX, seconds: i64::MAX, bytes: i64::MAX };

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

/// Returns how many items were removed.
fn expire(store: &mut Store, limits: &Limits, now: i64) -> usize {
    std::iter::from_fn(|| Some(store.expire(limits, now).unwrap().len()).filter(|&removed| removed > 0)).sum()
}

#[test]
fn old_items_expire_but_pinned_ones_never_do() {
    let mut store = store(&["a", "b", "c"]);
    store.set_pinned("b", true).unwrap();
    let limits = Limits { seconds: 1000, ..NO_LIMITS };
    assert_eq!(expire(&mut store, &limits, now() + 900), 0);
    assert_eq!(expire(&mut store, &limits, now() + 1100), 2);
    assert_eq!(order(&store), ["b"]);
    assert_eq!(found(&mut store, "a"), [""; 0], "not in the search index either");
    assert_eq!(found(&mut store, "b"), ["b"]);
    // Only a small part is too old: nothing else is touched.
    store.set_pinned("b", false).unwrap();
    store.add(&item("long", &"new ".repeat(100))).unwrap();
    assert_eq!(expire(&mut store, &limits, now() + 900), 0);
    assert_eq!(expire(&mut store, &NO_LIMITS, now()), 0);
}

#[test]
fn secrets_are_deleted_a_minute_after_their_last_use() {
    let mut store = store(&["a", "b", "c", "d"]);
    let left = |store: &mut Store, seconds: i64| {
        let ids = store.expire_secrets(now() + seconds).unwrap();
        (ids, store.next_secret(now()).unwrap())
    };
    assert_eq!(left(&mut store, 1000), (vec![], None), "only what is one");
    for id in ["a", "b", "c"] {
        store.mark(id, Mark::Certain).unwrap();
    }
    store.set_pinned("b", true).unwrap();
    assert_eq!(store.secrets().unwrap().0.len(), 3);
    let (ids, next) = left(&mut store, 50);
    assert!(ids.is_empty() && next.is_some_and(|next| (58..=60).contains(&next)), "{ids:?} {next:?}");
    assert_eq!(left(&mut store, 62), (vec!["a".into(), "c".into()], None));
    assert_eq!(order(&store), ["d", "b"]);
    assert_eq!(found(&mut store, "a"), [""; 0]);
    assert_eq!(store.expire(&Limits { ..NO_LIMITS }, now()).unwrap(), [""; 0]);

    store.set_pinned("b", false).unwrap();
    assert!(store.next_secret(now()).unwrap() > Some(50), "a new minute without the pin");
    let batch = store.remove("b").unwrap();
    assert_eq!((store.next_secret(now()).unwrap(), store.secrets().unwrap()), (None, (vec![], vec![])));
    store.restore("b").unwrap();
    store.wipe(batch).unwrap();
    assert_eq!(store.next_secret(now() - 1000).unwrap(), Some(0), "the clock was set back");
    store.forget_secrets().unwrap();
    assert_eq!(left(&mut store, 1000), (vec![], None));
    assert_eq!(order(&store), ["d", "b"]);
}

#[test]
fn a_code_is_kept_for_five_minutes_after_its_last_use() {
    let mut store = store(&["code", "pin", "key", "refused"]);
    for id in ["code", "pin", "refused"] {
        store.mark(id, Mark::Code).unwrap();
    }
    store.mark("key", Mark::Certain).unwrap();
    store.mark("key", Mark::Code).unwrap(); // it stays what it was
    store.mark("refused", Mark::No).unwrap();
    store.mark("refused", Mark::Code).unwrap();
    store.set_pinned("pin", true).unwrap();
    assert!((55..=60).contains(&store.next_secret(now()).unwrap().unwrap()), "the key is first");
    assert_eq!(store.expire_secrets(now() + 70).unwrap(), ["key"]);
    assert!((290..=300).contains(&store.next_secret(now()).unwrap().unwrap()));
    store.forget_secrets().unwrap();
    assert_eq!(store.secrets().unwrap().0.len(), 2, "that is another setting");
    store.touch("code").unwrap();
    assert!(store.next_secret(now()).unwrap() > Some(290), "not only a minute");
    assert_eq!(store.expire_secrets(now() + 290).unwrap(), [""; 0]);
    assert_eq!(store.expire_secrets(now() + 310).unwrap(), ["code"]);
    store.set_pinned("pin", false).unwrap();
    assert!(store.next_secret(now()).unwrap() > Some(290));
    assert_eq!(store.next_secret(now() - 1000).unwrap(), Some(0), "the clock was set back");
    store.forget_codes().unwrap();
    assert_eq!(store.secrets().unwrap(), (vec![], vec![]));
    assert_eq!(order(&store), ["pin", "refused"].into_iter().rev().collect::<Vec<_>>());
}

#[test]
fn a_guess_is_never_deleted_and_the_user_knows_best() {
    let mut store = store(&["a", "b", "c"]);
    let ids = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
    store.mark("a", Mark::Guess).unwrap();
    store.mark("b", Mark::Certain).unwrap();
    store.mark("b", Mark::Guess).unwrap();
    assert_eq!(store.secrets().unwrap(), (ids(&["b"]), ids(&["a"])));
    store.mark("b", Mark::No).unwrap();
    store.touch("a").unwrap();
    store.set_pinned("a", false).unwrap();
    assert_eq!(store.next_secret(now()).unwrap(), None);
    assert_eq!(store.expire_secrets(now() + 1_000_000).unwrap(), [""; 0]);
    assert_eq!(store.secrets().unwrap(), (vec![], ids(&["a"])));

    // It is copied again, and still isn't one. It has another id now.
    store.add(&item("b2", "b")).unwrap();
    store.mark("b2", Mark::Certain).unwrap();
    store.mark("b2", Mark::Guess).unwrap();
    store.forget_secrets().unwrap();
    store.mark("b2", Mark::Guess).unwrap();
    assert_eq!(store.secrets().unwrap(), (vec![], vec![]));
    store.mark("b2", Mark::Yes).unwrap();
    assert_eq!(store.expire_secrets(now() + 1000).unwrap(), ["b2"]);
    assert_eq!(order(&store), ["a", "c"]);
}

#[test]
fn the_oldest_items_go_when_there_are_too_many() {
    let texts: Vec<String> = (0..300).map(|n| format!("copy {n}")).collect();
    let mut store = store(&texts.iter().map(String::as_str).collect::<Vec<_>>());
    store.set_pinned("copy 0", true).unwrap();
    store.touch("copy 1").unwrap();
    assert_eq!(expire(&mut store, &Limits { items: 250, ..NO_LIMITS }, now()), 50);
    let left = order(&store);
    assert_eq!((left.len(), left[0].as_str(), left[249].as_str()), (250, "copy 1", "copy 0"));
    assert!(store.get("copy 51").unwrap().is_none() && store.get("copy 52").unwrap().is_some());
    // The latest 200 stay, and the pinned one.
    assert_eq!(expire(&mut store, &Limits { items: 0, ..NO_LIMITS }, now()), 49);
    assert_eq!(store.recent(0, 1000, usize::MAX).unwrap().len(), 201);
}

#[test]
fn the_oldest_items_go_when_they_use_too_much_space() {
    let texts: Vec<String> = (0..260).map(|n| format!("{n} ").repeat(1000)).collect();
    let mut store = store(&texts.iter().map(String::as_str).collect::<Vec<_>>());
    let full = store.used_bytes().unwrap();
    let limit = full * 95 / 100;
    let removed = expire(&mut store, &Limits { bytes: limit, ..NO_LIMITS }, now());
    assert!((1..60).contains(&removed), "{removed}");
    assert!(store.used_bytes().unwrap() <= limit);
    assert!(store.get(&texts[0]).unwrap().is_none() && store.get(&texts[259]).unwrap().is_some());
}

#[test]
fn knows_which_app_an_item_came_from() {
    let mut store = store(&["a", "b"]);
    store.set_app("a", "Kate").unwrap();
    let ids = ["b", "gone", "a"].map(String::from);
    let origins = store.origins(&ids).unwrap();
    let origins: Vec<_> = origins.iter().map(|origin| (origin.id.as_str(), origin.app.as_str())).collect();
    assert_eq!(origins, [("b", ""), ("a", "Kate")]);
    assert!((now() - store.origins(&ids).unwrap()[0].used_at).abs() < 5);
}

/// A folder for a test with real files, and a file in it with these bytes.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("vstack-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn file(folder: &Path, bytes: &[u8]) -> File {
    let path = folder.join("source");
    std::fs::write(&path, bytes).unwrap();
    File::open(path).unwrap()
}

fn image(id: &str, size: usize) -> Item {
    Item { formats: Vec::new(), large: vec![("image/png".into(), size as u64)], ..item(id, "Image") }
}

fn saved_files(folder: &Path) -> usize {
    std::fs::read_dir(folder.join("history.files")).map_or(0, Iterator::count)
}

#[test]
fn large_contents_come_back_unchanged() {
    let folder = folder("large");
    let mut store = Store::open(&folder.join("history.db")).unwrap();
    let bytes: Vec<u8> = (0..1_000_000u32).map(|n| (n.wrapping_mul(n) >> 7) as u8).collect();
    let source = file(&folder, &bytes);
    let mut copy = image("a", bytes.len());
    copy.formats.push(("text/html".into(), "<img>".into()));
    // Whoever sends it may have moved on in the file.
    (&source).read_exact(&mut [0; 999]).unwrap();
    assert_eq!(store.add_large(&copy, &[&source]).unwrap(), Added { pinned: false, before: None });
    assert_eq!(store.get("a").unwrap().unwrap(), copy);
    let mut back = Vec::new();
    let (mime, mut saved) = store.open_large("a").unwrap().remove(0);
    saved.read_to_end(&mut back).unwrap();
    assert!(mime == "image/png" && back == bytes);
    assert_eq!(store.search("image", 9).unwrap()[0].mimes, ["text/html", "image/png"]);

    // The same again takes over the item, and other bytes of the same size don't.
    store.set_pinned("a", true).unwrap();
    let again = store.add_large(&Item { id: "b".into(), ..copy.clone() }, &[&source]).unwrap();
    assert_eq!(again, Added { pinned: true, before: Some("a".into()) });
    assert_eq!((order(&store), saved_files(&folder)), (vec!["b".into()], 1));
    let mut other = bytes.clone();
    other[999_999] ^= 1;
    let other = file(&folder, &other);
    assert_eq!(store.add_large(&Item { id: "c".into(), ..copy }, &[&other]).unwrap().before, None);
    assert_eq!((order(&store).len(), saved_files(&folder)), (2, 2));

    // Less than promised is an error, and leaves nothing behind.
    assert!(store.add_large(&image("d", 2_000_000), &[&source]).is_err());
    assert_eq!((order(&store).len(), saved_files(&folder)), (2, 2));
    drop(store); // Windows deletes no open files
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn large_contents_are_deleted_with_their_item() {
    let folder = folder("large-gone");
    let path = folder.join("history.db");
    let mut store = Store::open(&path).unwrap();
    for id in ["a", "b", "c"] {
        store.add_large(&image(id, 5), &[&file(&folder, format!("img {id}").as_bytes())]).unwrap();
    }
    let removed = store.remove("a").unwrap();
    assert!(saved_files(&folder) == 3 && store.open_large("a").unwrap().is_empty());
    store.restore("a").unwrap();
    assert_eq!(store.open_large("a").unwrap().len(), 1, "undone");
    store.wipe(removed).unwrap();
    assert_eq!(saved_files(&folder), 3);
    let removed = store.remove("a").unwrap();
    store.wipe(removed).unwrap();
    assert_eq!(saved_files(&folder), 2);
    drop(store);
    std::fs::write(folder.join("history.files/77"), "left behind by a crash").unwrap();
    let mut store = Store::open(&path).unwrap();
    assert_eq!((saved_files(&folder), order(&store)), (2, vec!["c".into(), "b".into()]));
    let removed = store.clear().unwrap();
    store.wipe(removed).unwrap();
    assert_eq!(saved_files(&folder), 0);
    store.add_large(&image("d", 1), &[&file(&folder, b"d")]).unwrap();
    drop(store);
    let kept = set_aside(&path).unwrap();
    assert!(saved_files(&folder) == 0 && kept.with_extension("files").exists());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn thumbnails_go_with_their_image_and_never_show_a_hidden_one() {
    let folder = folder("thumbnails");
    let path = folder.join("history.db");
    let mut store = Store::open(&path).unwrap();
    for id in ["a", "b", "c"] {
        store.add_large(&image(id, 5), &[&file(&folder, format!("img {id}").as_bytes())]).unwrap();
        store.keep_thumbnail(id, id.as_bytes()).unwrap();
    }
    store.keep_thumbnail("a", b"again").unwrap();
    assert_eq!(store.thumbnail("a").unwrap().unwrap(), b"again");
    assert_eq!(saved_files(&folder), 6);
    // Not for what has no image, or isn't there.
    store.add(&item("text", "text")).unwrap();
    for id in ["text", "nothing"] {
        store.keep_thumbnail(id, b"x").unwrap();
        assert_eq!(store.thumbnail(id).unwrap(), None);
    }
    assert_eq!(saved_files(&folder), 6);

    // They survive a restart, and an undone delete.
    let removed = store.remove("a").unwrap();
    assert_eq!(store.thumbnail("a").unwrap(), None);
    store.restore("a").unwrap();
    store.wipe(removed).unwrap();
    drop(store);
    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.thumbnail("a").unwrap().unwrap(), b"again");
    let removed = store.remove("a").unwrap();
    store.wipe(removed).unwrap();
    assert_eq!(saved_files(&folder), 4);

    // Hiding deletes it, and there is no new one until the user shows it again.
    for mark in [Mark::Guess, Mark::Yes] {
        store.mark("b", Mark::No).unwrap();
        store.mark("b", Mark::Yes).unwrap();
        store.mark("b", mark).unwrap();
        store.keep_thumbnail("b", b"hidden").unwrap();
        assert_eq!((store.thumbnail("b").unwrap(), saved_files(&folder)), (None, 3));
    }
    store.mark("b", Mark::No).unwrap();
    store.keep_thumbnail("b", b"shown").unwrap();
    assert_eq!(store.thumbnail("b").unwrap().unwrap(), b"shown");

    // A hidden image leaves nothing when its time is up.
    store.mark("b", Mark::Yes).unwrap();
    assert_eq!(store.expire_secrets(i64::MAX / 2).unwrap(), ["b"]);
    assert_eq!(saved_files(&folder), 2);
    drop(store);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn large_contents_survive_if_a_damaged_file_is_only_half_set_aside() {
    let folder = folder("large-half");
    let path = folder.join("history.db");
    let mut store = Store::open(&path).unwrap();
    store.add_large(&image("a", 5), &[&file(&folder, b"img a")]).unwrap();
    drop(store);
    // Renaming the database fails, as if we were stopped just before.
    std::fs::rename(&path, folder.join("elsewhere")).unwrap();
    assert!(set_aside(&path).is_err());
    drop(Store::open(&path).unwrap());
    let kept = std::fs::read_dir(folder.join("history-damaged-1.files")).unwrap().next().unwrap().unwrap();
    assert_eq!(std::fs::read(kept.path()).unwrap(), b"img a");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_oldest_large_items_go_when_they_use_too_much_space() {
    let folder = folder("large-limit");
    let mut store = Store::open(&folder.join("history.db")).unwrap();
    store.add(&item("text", "older than all images")).unwrap();
    for n in 0..30u8 {
        store.add_large(&image(&format!("i{n}"), 100_000), &[&file(&folder, &[n; 100_000])]).unwrap();
    }
    let limits = Limits { bytes: 2_600_000, ..NO_LIMITS };
    let removed = expire(&mut store, &limits, now());
    assert!((4..9).contains(&removed), "{removed}");
    assert!(store.used_bytes().unwrap() <= limits.bytes);
    assert!(store.get("text").unwrap().is_some() && store.get("i0").unwrap().is_none());
    expire(&mut store, &Limits { bytes: 0, ..NO_LIMITS }, now());
    assert_eq!((order(&store).len(), saved_files(&folder)), (21, 20), "the latest always stay");
    drop(store); // Windows deletes no open files
    std::fs::remove_dir_all(folder).unwrap();
}

/// What version 5 made, with a pinned, a removed, a secret and a large item, as that version wrote them.
const VERSION_5: &str = "
CREATE TABLE items (
    n INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, seq INTEGER NOT NULL UNIQUE, used_at INTEGER NOT NULL,
    pinned INTEGER NOT NULL, size INTEGER NOT NULL, text TEXT NOT NULL, folded TEXT NOT NULL,
    app TEXT NOT NULL DEFAULT '', expires INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX items_size ON items(size);
CREATE INDEX items_expires ON items(expires) WHERE expires != 0;
CREATE TABLE formats (
    item INTEGER NOT NULL REFERENCES items(n) ON DELETE CASCADE,
    position INTEGER NOT NULL, mime TEXT NOT NULL, data BLOB NOT NULL, PRIMARY KEY (item, position)
);
CREATE VIRTUAL TABLE substrings USING fts5(
    folded, content='items', content_rowid='n', tokenize='trigram remove_diacritics 1');
CREATE VIRTUAL TABLE words USING fts5(
    folded, content='items', content_rowid='n', detail=none, tokenize='unicode61');
CREATE VIRTUAL TABLE vocabulary USING fts5vocab(words, row);
INSERT INTO substrings(substrings, rank) VALUES ('secure-delete', 1);
INSERT INTO words(words, rank) VALUES ('secure-delete', 1);
CREATE TRIGGER items_added AFTER INSERT ON items BEGIN
    INSERT INTO substrings(rowid, folded) VALUES (new.n, new.folded);
    INSERT INTO words(rowid, folded) VALUES (new.n, new.folded);
END;
CREATE TRIGGER items_deleted AFTER DELETE ON items BEGIN
    INSERT INTO substrings(substrings, rowid, folded) VALUES ('delete', old.n, old.folded);
    INSERT INTO words(words, rowid, folded) VALUES ('delete', old.n, old.folded);
END;
CREATE TABLE removed (n INTEGER PRIMARY KEY REFERENCES items(n) ON DELETE CASCADE, batch INTEGER NOT NULL);
CREATE VIEW kept AS SELECT * FROM items WHERE n NOT IN (SELECT n FROM removed);
CREATE TABLE large (
    file INTEGER PRIMARY KEY AUTOINCREMENT, item INTEGER NOT NULL REFERENCES items(n) ON DELETE CASCADE,
    mime TEXT NOT NULL, size INTEGER NOT NULL
);
CREATE INDEX large_item ON large(item);
INSERT INTO items VALUES
    (1, 'link', 1, 1000, 0, 19, 'https://example.com', 'https://example.com', 'Firefox', 0),
    (2, 'pin', 2, 2000, 1, 20, 'cargo build ٢٠٢٦', 'cargo build ٢٠٢٦', '', 0),
    (3, 'gone', 3, 3000, 0, 16, 'removed ۷۱۹۳', 'removed ۷۱۹۳', '', 0),
    (4, 'secret', 4, 4000, 1, 7, 'hunter2', 'hunter2', 'KeePassXC', 4060),
    (5, 'image', 5, 5000, 0, 0, 'Image 1 × 1', 'image 1 × 1', '', 0),
    (6, 'files', 6, 6000, 0, 14, '/tmp/a.txt', '/tmp/a.txt', '', 0),
    (7, 'color', 7, 7000, 0, 7, '#2F6FB0', '#2f6fb0', '', -2),
    (8, 'text', 8, 8000, 0, 5, 'hello', 'hello', '', 0);
INSERT INTO formats SELECT n, 0, 'text/plain', CAST(text AS BLOB) FROM items WHERE id NOT IN ('image', 'files');
INSERT INTO formats VALUES (6, 0, 'text/uri-list', CAST('file:///tmp/a.txt' AS BLOB));
INSERT INTO large VALUES (1, 5, 'image/png', 4);
INSERT INTO removed VALUES (3, 1);
PRAGMA user_version = 5;
";

fn origin(store: &Store, id: &str) -> vstack_core::Origin {
    store.origins(&[id.into()]).unwrap().pop().unwrap()
}

#[test]
fn opens_a_history_of_version_5() {
    let folder = folder("version5");
    let path = folder.join("history.db");
    std::fs::create_dir_all(folder.join("history.files")).unwrap();
    std::fs::write(folder.join("history.files/1"), b"\x89PNG").unwrap();
    rusqlite::Connection::open(&path).unwrap().execute_batch(VERSION_5).unwrap();

    for time in ["the first time", "again"] {
        let store = Store::resume(&path).unwrap();
        assert_eq!(order(&store), ["text", "color", "files", "image", "secret", "pin", "link"], "{time}");
        let kinds =
            ["text", "color", "files", "image", "secret", "pin", "link"].map(|id| origin(&store, id).kind);
        assert_eq!(kinds, ["text", "color", "files", "image", "text", "code", "link"]);
        // Nobody knows when it was copied, or how often it was pasted.
        let old = origin(&store, "link");
        assert_eq!((old.app.as_str(), old.used_at), ("Firefox", 1000));
        assert_eq!((old.copied_at, old.pasted_at, old.paste_count), (None, None, None));
        let pins: Vec<String> =
            store.pinned(0, 9, usize::MAX).unwrap().into_iter().map(|item| item.id).collect();
        assert_eq!(pins, ["secret", "pin"]);
        assert_eq!(store.secrets().unwrap(), (vec!["secret".into()], Vec::new()));
        assert_eq!(store.open_large("image").unwrap().len(), 1);
        assert_eq!(store.removals().unwrap(), (vec![1], None));
    }
    let mut store = Store::resume(&path).unwrap();
    assert_eq!(found(&mut store, "2026"), ["pin"], "Arabic digits are indexed again");
    assert_eq!(found(&mut store, "firefox"), ["link"]);
    assert!(found(&mut store, "removed").is_empty() && found(&mut store, "7193").is_empty());
    store.restore("gone").unwrap();
    assert_eq!(found(&mut store, "removed"), ["gone"]);
    assert_eq!(found(&mut store, "7193"), ["gone"]);
    assert_eq!(origin(&store, "gone").kind, "text");
    // It is known from now on, except for how often: that was never counted.
    store.pasted("link", 9000).unwrap();
    let used = origin(&store, "link");
    assert_eq!((used.copied_at, used.pasted_at, used.paste_count), (None, Some(9000), None));
    drop(store); // Windows deletes no open files
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn knows_when_an_item_was_copied_and_pasted() {
    let mut store = store(&["one", "two"]);
    let start = now();
    let new = origin(&store, "one");
    assert!(new.copied_at.is_some_and(|at| (start - 5..=start).contains(&at)), "{:?}", new.copied_at);
    assert_eq!((new.pasted_at, new.paste_count), (None, Some(0)));
    store.pasted("one", start).unwrap();
    store.pasted("one", start).unwrap(); // sent again, because the reply got lost
    assert_eq!(order(&store), ["one", "two"], "it moves to the top");
    let used = origin(&store, "one");
    assert_eq!((used.copied_at, used.pasted_at, used.paste_count), (new.copied_at, Some(start), Some(1)));
    store.pasted("one", start + 7).unwrap();
    // The same is copied again: still the same item.
    store.add(&item("again", "one")).unwrap();
    let used = origin(&store, "again");
    assert_eq!((used.pasted_at, used.paste_count), (Some(start + 7), Some(2)));
    // Moving it is neither.
    store.touch("two").unwrap();
    assert_eq!(origin(&store, "two").paste_count, Some(0));
    store.pasted("unknown", start).unwrap();
}

#[test]
fn two_items_that_become_one_were_pasted_as_often_as_both() {
    let mut store = store(&["same"]);
    store.pasted("same", 100).unwrap();
    store.remove("same").unwrap();
    store.add(&item("new", "same")).unwrap();
    store.pasted("new", 300).unwrap();
    store.pasted("new", 400).unwrap();
    store.restore("same").unwrap();
    assert_eq!(order(&store), ["same"]);
    let merged = origin(&store, "same");
    assert_eq!((merged.pasted_at, merged.paste_count), (Some(400), Some(3)));
}

#[test]
fn a_search_in_a_tab_finds_what_is_older_than_many_others() {
    let mut store = Store::open_in_memory().unwrap();
    store.add(&item("link", "https://example.com/report")).unwrap();
    store.add_large(&Item { text: "Image report".into(), ..image("image", 0) }, &[]).unwrap();
    store.set_pinned("link", true).unwrap();
    for n in 0..60 {
        store.add(&item(&n.to_string(), &format!("a report about {n}"))).unwrap();
    }
    let mut found = |query: &str, tab| -> Vec<String> {
        store
            .search_in(query, tab, 50)
            .unwrap()
            .into_iter()
            .map(|found| format!("{} {}", found.id, found.kind))
            .collect()
    };
    assert_eq!(found("report", Tab::Links), ["link link"]);
    assert_eq!(found("report", Tab::Images), ["image image"]);
    assert_eq!(found("report", Tab::Pinned), ["link link"]);
    assert_eq!(found("report", Tab::Files), [""; 0]);
    assert_eq!(found("report", Tab::All).len(), 50);
    assert_eq!(found("reprot", Tab::Links), ["link link"], "with a typo");
}

#[test]
fn a_history_of_a_newer_version_is_left_alone() {
    let folder = folder("newer");
    let path = folder.join("history.db");
    Store::open(&path).unwrap().add(&item("a", "kept")).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
    assert_eq!(version, vstack_core::VERSION, "what is made here can be opened here");
    // This is in the file as well, and the first thing that would be changed.
    db.execute_batch(&format!("PRAGMA journal_mode = WAL; PRAGMA user_version = {}", version + 1)).unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    for _ in 0..3 {
        let error = Store::resume(&path).err().unwrap();
        assert!(vstack_core::is_newer(&error) && !vstack_core::is_damage(&error), "{error}");
    }
    assert!(std::fs::read(&path).unwrap() == before, "not one byte is different");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "and nothing is beside it");

    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!("PRAGMA user_version = {version}"))
        .unwrap();
    assert_eq!(order(&Store::resume(&path).unwrap()), ["a"]);
    std::fs::remove_dir_all(folder).unwrap();
}
