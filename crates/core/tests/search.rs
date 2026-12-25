//! What a search finds, in which order, and what it marks.

use std::path::PathBuf;

use vstack_core::{Item, Mark, Match, Rank, Store, Tab};

fn item(id: &str, text: &str) -> Item {
    let formats = vec![("text/plain;charset=utf-8".into(), text.into())];
    Item { id: id.into(), text: text.into(), pinned: false, formats, large: vec![] }
}

/// The text is also the id. The last one is the newest.
fn store(texts: &[&str]) -> Store {
    let mut store = Store::open_in_memory().unwrap();
    for text in texts {
        store.add(&item(text, text)).unwrap();
    }
    store
}

fn found(store: &mut Store, query: &str) -> Vec<String> {
    store.search(query, 50).unwrap().into_iter().map(|found| found.id).collect()
}

/// With the matches in brackets.
fn shown(found: &Match) -> String {
    let mut shown = String::new();
    for (index, c) in (0..).zip(found.preview.chars().chain([' '])) {
        shown.extend(found.marks.iter().filter(|mark| mark.1 == index).map(|_| ']'));
        shown.extend(found.marks.iter().filter(|mark| mark.0 == index).map(|_| '['));
        shown.push(c);
    }
    shown.trim_end().into()
}

fn marked(store: &mut Store, query: &str) -> Vec<String> {
    store.search(query, 50).unwrap().iter().map(shown).collect()
}

#[test]
fn similar_ones_come_below_a_few_exact_ones() {
    let mut store = store(&["a report", "the repost", "one report", "resort"]);
    assert_eq!(marked(&mut store, "report"), ["one [report]", "a [report]", "[resort]", "the [repost]"]);
    for n in 0..10 {
        store.add(&item(&n.to_string(), &format!("report {n}"))).unwrap();
    }
    assert_eq!(found(&mut store, "report").len(), 12, "with enough exact ones nobody needs them");
}

#[test]
fn finds_typos_in_the_other_layout() {
    let mut store = store(&["مرحبا بالعالم", "hello world"]);
    assert_eq!(marked(&mut store, "lvpfhh"), ["[مرحبا] بالعالم"]);
    assert_eq!(marked(&mut store, "اثممخخ"), ["[hello] world"]);
}

#[test]
fn finds_typos_within_names_in_code() {
    let mut store = store(&["getUserProfile()", "get_user_profile", "get-user-profile", "HTTPServerError"]);
    assert_eq!(
        marked(&mut store, "userprofle"),
        ["get-[user-profile]", "get_[user_profile]", "get[UserProfile]()"]
    );
    assert_eq!(marked(&mut store, "getuserprofile").len(), 3, "without a typo too");
    assert_eq!(
        marked(&mut store, "proflie"),
        ["get-user-[profile]", "get_user_[profile]", "getUser[Profile]()"]
    );
    assert_eq!(marked(&mut store, "sevrer"), ["HTTP[Server]Error"]);
    let secret = "aB3dE6gH9jK2mN5pQ8sT1vW4yZ7";
    store.add(&item("encoded", secret)).unwrap();
    assert_eq!(found(&mut store, secret), ["encoded"], "encoded data is one long word");
}

#[test]
fn three_letters_may_only_be_swapped() {
    let mut store = store(&["git status", "digital", "got it", "gitlab"]);
    // The other one only because of its first letters.
    assert_eq!(marked(&mut store, "gti"), ["[git] status", "[g]o[t] [i]t"]);
    assert_eq!(marked(&mut store, "gti sttaus"), ["[git] [status]"]);
    assert_eq!(found(&mut store, "gut"), [""; 0]);
    assert_eq!(found(&mut store, "gt"), [""; 0]);
}

#[test]
fn finds_the_first_letters_of_words() {
    let mut store = store(&["git checkout main", "go to commit", "docker compose up -d", "get CloudOutput"]);
    assert_eq!(marked(&mut store, "gco"), ["[g]et [C]loud[O]utput", "[g]it [c]heck[o]ut main"]);
    assert_eq!(marked(&mut store, "dcu"), ["[d]ocker [c]ompose [u]p -d"]);
    assert_eq!(
        marked(&mut store, "gtc"),
        ["[g]e[t] [C]loudOutput", "[g]o [t]o [c]ommit", "[g]i[t] [c]heckout main"]
    );
    assert_eq!(found(&mut store, "gc"), [""; 0], "two letters are too few");
    assert_eq!(found(&mut store, "gmn"), [""; 0], "the words follow each other");
    store.add(&item("long", &format!("{}\nnpm run build\n", "nothing here\n".repeat(20)))).unwrap();
    assert_eq!(marked(&mut store, "nrb"), ["…[n]pm [r]un [b]uild"]);
}

#[test]
fn the_best_matches_come_first() {
    let mut store = store(&[
        "gitcommit",       // exact, though the oldest
        "go into the car", // first letters
        "مرحبا",
        "gitcomimt",
        "gitcomxmxt",
    ]);
    store.add(&item("gitcommmit", "gitcommmit")).unwrap();
    assert_eq!(found(&mut store, "gitcommit"), ["gitcommit", "gitcommmit", "gitcomimt", "gitcomxmxt"]);
    let ranks: Vec<Rank> =
        store.search("gitcommit", 50).unwrap().into_iter().map(|found| found.rank).collect();
    assert_eq!(ranks, [Rank::Whole, Rank::Typos, Rank::Typos, Rank::Typos]);
    store.add(&item("lvpfh", "lvpfh")).unwrap();
    store.add(&item("lvpfhs", "lvpxfh")).unwrap();
    assert_eq!(found(&mut store, "lvpfh"), ["lvpfh", "مرحبا", "lvpfhs"]);
}

#[test]
fn an_item_is_only_found_once() {
    let mut store = store(&["gco git checkout gcoo", "firefox"]);
    store.set_app("firefox", "Firefox").unwrap();
    assert_eq!(found(&mut store, "gco").len(), 1);
    assert_eq!(marked(&mut store, "firefox"), ["[firefox]"]);
}

#[test]
fn finds_the_app() {
    let mut store = store(&["first invoice", "a cat", "invoice of firefox", "second invoice", "old"]);
    for id in ["first invoice", "a cat"] {
        store.set_app(id, "Firefox").unwrap();
    }
    store.set_app("second invoice", "Google Chrome").unwrap();
    assert_eq!(marked(&mut store, "FIREFOX invoice"), ["[invoice] of [firefox]", "first [invoice]"]);
    assert_eq!(marked(&mut store, "firefox"), ["invoice of [firefox]", "a cat", "first invoice"]);
    assert_eq!(found(&mut store, "chrome"), ["second invoice"]);
    assert_eq!(found(&mut store, "google chrome inv"), ["second invoice"]);
    assert_eq!(found(&mut store, "chrome cat"), [""; 0]);
    assert_eq!(found(&mut store, "fi"), ["invoice of firefox", "first invoice"], "two letters are no app");
    let found = store.search("firefox", 50).unwrap();
    assert_eq!(found[1].rank, Rank::Origin);
}

#[test]
fn finds_the_day() {
    let mut store = store(&["just now", "what happened today"]);
    let expected = ["what happened today", "just now"];
    for today in ["today", "TODAY", "اليوم", "النهاردة"] {
        assert_eq!(found(&mut store, today), expected, "{today}");
    }
    assert_eq!(marked(&mut store, "today now"), ["just [now]"]);
    assert_eq!(found(&mut store, "yesterday"), [""; 0]);
}

#[test]
fn finds_images_and_files_of_an_app_or_day() {
    let mut store = store(&["some text"]);
    let image = Item {
        text: "Image 1 × 1".into(),
        formats: vec![("image/png".into(), vec![1])],
        ..item("image", "")
    };
    store.add(&image).unwrap();
    let file = Item { formats: vec![("text/uri-list".into(), vec![1])], ..item("file", "/tmp/a.txt") };
    store.add(&file).unwrap();
    for id in ["some text", "image", "file"] {
        store.set_app(id, "Firefox").unwrap();
    }
    let mut ids = |query: &str, tab| -> Vec<String> {
        store.search_in(query, tab, 50).unwrap().into_iter().map(|found| found.id).collect()
    };
    assert_eq!(ids("firefox today", Tab::Images), ["image"]);
    assert_eq!(ids("firefox", Tab::Files), ["file"]);
    assert_eq!(ids("firefox today", Tab::All), ["file", "image", "some text"]);
}

#[test]
fn does_not_reveal_passwords() {
    let mut store = store(&["correct horse battery", "hunter two"]);
    store.set_app("correct horse battery", "KeePassXC").unwrap();
    store.mark("correct horse battery", Mark::Certain).unwrap();
    store.mark("hunter two", Mark::Guess).unwrap();
    // Guesses don't lead to them.
    for query in ["corretc", "hutner", "chb", "ؤخققثؤف", "htw"] {
        assert_eq!(found(&mut store, query), [""; 0], "{query}");
    }
    // Who knows it, or where it is from, still finds it, but doesn't get to see it.
    for query in ["horse", "keepassxc"] {
        let found = store.search(query, 50).unwrap();
        assert_eq!(
            (found[0].id.as_str(), found[0].preview.as_str()),
            ("correct horse battery", ""),
            "{query}"
        );
        assert_eq!(found[0].marks, []);
    }
    store.mark("hunter two", Mark::No).unwrap();
    assert_eq!(marked(&mut store, "hutner"), ["[hunter] two"]);
}

#[test]
fn finds_arabic_digits() {
    let mut store = store(&["سنة ٢٠٢٦", "year 2026", "۲۰۲۶"]);
    assert_eq!(marked(&mut store, "2026"), ["[۲۰۲۶]", "year [2026]", "سنة [٢٠٢٦]"]);
    assert_eq!(found(&mut store, "٢٠٢٦").len(), 3);
}

#[test]
fn finds_arabic_digits_that_were_saved_before() {
    let folder: PathBuf = std::env::temp_dir().join(format!("vstack-digits-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("history.db");
    let mut store = Store::open(&path).unwrap();
    for text in ["سنة ٢٠٢٦", "pinned ۴۸۱۷", "removed ٧١٩٣", "plain 3350"] {
        store.add(&item(text, text)).unwrap();
    }
    store.set_pinned("pinned ۴۸۱۷", true).unwrap();
    store.remove("removed ٧١٩٣").unwrap();
    drop(store);
    // As version 6 had them.
    let db = rusqlite::Connection::open(&path).unwrap();
    for (from, to) in [("2026", "٢٠٢٦"), ("4817", "۴۸۱۷"), ("7193", "٧١٩٣")] {
        let row: (i64, String) = db
            .query_row("SELECT n, folded FROM items WHERE folded LIKE ?", [format!("%{from}")], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        let old = row.1.replace(from, to);
        for index in ["substrings", "words"] {
            db.execute(
                &format!("INSERT INTO {index}({index}, rowid, folded) VALUES ('delete', ?, ?)"),
                rusqlite::params![row.0, row.1],
            )
            .unwrap();
            db.execute(
                &format!("INSERT INTO {index}(rowid, folded) VALUES (?, ?)"),
                rusqlite::params![row.0, old],
            )
            .unwrap();
        }
        db.execute("UPDATE items SET folded = ? WHERE n = ?", rusqlite::params![old, row.0]).unwrap();
    }
    db.execute_batch("ALTER TABLE items DROP COLUMN lasts; PRAGMA user_version = 6").unwrap();
    drop(db);

    let mut store = Store::resume(&path).unwrap();
    assert_eq!(found(&mut store, "2026"), ["سنة ٢٠٢٦"]);
    assert_eq!(found(&mut store, "4817"), ["pinned ۴۸۱۷"]);
    assert_eq!(found(&mut store, "7193"), [""; 0], "it is still removed");
    store.restore("removed ٧١٩٣").unwrap();
    assert_eq!(found(&mut store, "7193"), ["removed ٧١٩٣"]);
    // The index is right: it would tell otherwise.
    store.wipe(None).unwrap();
    drop(store);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("INSERT INTO substrings(substrings, rank) VALUES ('integrity-check', 1)").unwrap();
    db.execute_batch("INSERT INTO words(words, rank) VALUES ('integrity-check', 1)").unwrap();
    drop(db);
    std::fs::remove_dir_all(folder).unwrap();
}
