use vstack_core::{Item, Store, is_damage, set_aside};

const TEXT: &str = "text/plain;charset=utf-8";

fn item(id: &str, text: &str) -> Item {
    Item { id: id.into(), text: text.into(), pinned: false, formats: vec![(TEXT.into(), text.into())] }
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
fn search_forgives_typos_only_when_nothing_matches() {
    let mut store = store(&["hello world", "quarterly report", "help wanted", "تقرير المبيعات النهائي"]);
    assert_eq!(found(&mut store, "hexlo wrld"), ["hello world"]);
    assert_eq!(found(&mut store, "quartrely"), ["quarterly report"]);
    assert_eq!(found(&mut store, "المبيغات"), ["تقرير المبيعات النهائي"]);
    assert_eq!(found(&mut store, "hello"), ["hello world"], "exact match, so no similar ones");
    assert_eq!(found(&mut store, "hello zebra"), [""; 0], "every word has to match");
    assert_eq!(found(&mut store, "xyz"), [""; 0]);
    store.remove("hello world").unwrap();
    store.add(&item("new", "yellow")).unwrap();
    assert_eq!(found(&mut store, "hexlo"), [""; 0], "the word list follows removals");
    assert_eq!(found(&mut store, "yelolw"), ["new"], "and additions");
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
    store.remove("secret").unwrap();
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
    let mut store = Store::open(&path).unwrap();
    assert!(is_damage(&store.add(&item("new", "new")).unwrap_err()), "noticed when used");
    drop(store);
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

    store.clear().unwrap();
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
    assert!(!traces("wvutsrqhunter") && !traces("vutsrqhunter"), "removed from the indexes too");
    store.clear().unwrap();
    store.remove("pin").unwrap();
    assert!(!traces("mnbgfdkeeper"), "also after clearing with nothing to clear");

    drop(store);
    std::fs::remove_file(&path).unwrap();
}
