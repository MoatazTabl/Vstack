use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::search::fold;
use crate::{Item, Result, is_damage};

/// shortcut: only the start of a very long text is searchable, raise it if someone misses a match
const SEARCHABLE_CHARS: usize = 100_000;

/// The latest items only expire because of their age. What was just copied has to stay, even if the
/// pinned items alone are over the other limits.
const ALWAYS_KEPT: u32 = 200;
/// Per step of `expire`: taking an item out of the search indexes is slow, and others are waiting.
const STEP_ITEMS: u32 = 20;
const STEP_BYTES: usize = 200_000;

pub struct Origin {
    pub id: String,
    /// The name of the app, or empty if it isn't known.
    pub app: String,
    /// In seconds since 1970.
    pub used_at: i64,
}

/// How much history to keep. Pinned items count, but are never removed.
pub struct Limits {
    pub items: u32,
    /// Since the item was last copied or pasted.
    pub seconds: i64,
    /// Of the database, with its search indexes.
    pub bytes: i64,
}

// `seq` is the order: the highest is the newest. `folded` is what both indexes contain.
const SCHEMA: &str = "
CREATE TABLE items (
    n INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    seq INTEGER NOT NULL UNIQUE,
    used_at INTEGER NOT NULL,
    pinned INTEGER NOT NULL,
    size INTEGER NOT NULL,
    text TEXT NOT NULL,
    folded TEXT NOT NULL
);
CREATE INDEX items_size ON items(size);
CREATE TABLE formats (
    item INTEGER NOT NULL REFERENCES items(n) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    mime TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (item, position)
);
CREATE VIRTUAL TABLE substrings USING fts5(
    folded, content='items', content_rowid='n', tokenize='trigram remove_diacritics 1');
CREATE VIRTUAL TABLE words USING fts5(
    folded, content='items', content_rowid='n', detail=none, tokenize='unicode61');
CREATE VIRTUAL TABLE vocabulary USING fts5vocab(words, row);
-- Without this, words of deleted copies would stay readable in the file.
INSERT INTO substrings(substrings, rank) VALUES ('secure-delete', 1);
INSERT INTO words(words, rank) VALUES ('secure-delete', 1);
CREATE TRIGGER items_added AFTER INSERT ON items BEGIN
    INSERT INTO substrings(rowid, folded) VALUES (new.n, new.folded);
    INSERT INTO words(rowid, folded) VALUES (new.n, new.folded);
END;
PRAGMA user_version = 1;
";

/// Version 2: the name of the app that each item was copied from, or empty.
const ADD_APP: &str = "
ALTER TABLE items ADD COLUMN app TEXT NOT NULL DEFAULT '';
PRAGMA user_version = 2;
";

/// Version 3: removed items stay for a while, so that can be undone. In a table of its own, because
/// changing an item means writing all of it again.
const ADD_REMOVED: &str = "
CREATE TABLE removed (
    n INTEGER PRIMARY KEY REFERENCES items(n) ON DELETE CASCADE,
    batch INTEGER NOT NULL
);
CREATE VIEW kept AS SELECT * FROM items WHERE n NOT IN (SELECT n FROM removed);
PRAGMA user_version = 3;
";

const DELETE_TRIGGER: &str = "
CREATE TRIGGER items_deleted AFTER DELETE ON items BEGIN
    INSERT INTO substrings(substrings, rowid, folded) VALUES ('delete', old.n, old.folded);
    INSERT INTO words(words, rowid, folded) VALUES ('delete', old.n, old.folded);
END;
";

pub struct Store {
    pub(crate) db: Connection,
    /// Every distinct word, one per line. Read on the first typo search after a change.
    pub(crate) vocabulary: Option<String>,
    last_batch: i64,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::new(Connection::open_in_memory()?)
    }

    fn new(mut db: Connection) -> Result<Self> {
        // Not WAL: it would keep deleted copies around in a second file. Temporary data stays in
        // memory, so copies don't end up in files elsewhere.
        db.execute_batch(
            "PRAGMA journal_mode = TRUNCATE; PRAGMA secure_delete = ON; PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;",
        )?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version == 0 {
            let tx = db.transaction()?;
            tx.execute_batch(SCHEMA)?;
            tx.execute_batch(DELETE_TRIGGER)?;
            tx.commit()?;
        }
        if version < 2 {
            let tx = db.transaction()?;
            tx.execute_batch(ADD_APP)?;
            tx.commit()?;
        }
        if version < 3 {
            let tx = db.transaction()?;
            tx.execute_batch(ADD_REMOVED)?;
            tx.commit()?;
        }
        let mut store = Self { db, vocabulary: None, last_batch: 0 };
        // Nobody can undo what was removed before the last stop.
        store.wipe(None)?;
        Ok(store)
    }

    /// Save a copy as the newest item. An identical one is moved to the top instead, takes over
    /// the new id and keeps its pin. Returns whether the item is pinned. Safe to repeat.
    pub fn add(&mut self, item: &Item) -> Result<bool> {
        self.vocabulary = None;
        let size: usize = item.formats.iter().map(|(_, data)| data.len()).sum();
        let tx = self.db.transaction()?;
        let pinned = match find_identical(&tx, item, size)? {
            Some((n, pinned)) => {
                tx.execute("DELETE FROM items WHERE id = ? AND n != ?", params![item.id, n])?;
                tx.execute("UPDATE items SET id = ? WHERE n = ?", params![item.id, n])?;
                pinned
            }
            None => {
                tx.execute("DELETE FROM items WHERE id = ?", [&item.id])?;
                let folded = fold(item.text.chars().take(SEARCHABLE_CHARS));
                tx.execute(
                    "INSERT INTO items (id, seq, used_at, pinned, size, text, folded)
                     VALUES (?, 0, 0, ?, ?, ?, ?)",
                    params![item.id, item.pinned, size as i64, item.text, folded],
                )?;
                let n = tx.last_insert_rowid();
                for (position, (mime, data)) in item.formats.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO formats VALUES (?, ?, ?, ?)",
                        params![n, position as i64, mime, data],
                    )?;
                }
                item.pinned
            }
        };
        to_top(&tx, &item.id)?;
        tx.commit()?;
        Ok(pinned)
    }

    pub fn touch(&mut self, id: &str) -> Result<()> {
        to_top(&self.db, id)
    }

    /// Take an item out of the history. Its contents stay in the file until [`Store::wipe`] is called
    /// with the number that this returns. None if there is no such item.
    pub fn remove(&mut self, id: &str) -> Result<Option<i64>> {
        self.hide("id = ?2", id)
    }

    /// The same for everything that isn't pinned.
    pub fn clear(&mut self) -> Result<Option<i64>> {
        self.hide("NOT pinned AND ?2 = ''", "")
    }

    fn hide(&mut self, which: &str, value: &str) -> Result<Option<i64>> {
        let batch = self.last_batch + 1;
        let sql = format!("INSERT INTO removed SELECT n, ?1 FROM kept WHERE {which}");
        let removed = self.db.execute(&sql, params![batch, value])?;
        self.last_batch = batch;
        Ok((removed > 0).then_some(batch))
    }

    /// Bring a removed item back to its old place, if it wasn't wiped yet.
    // shortcut: if the same was copied again meanwhile, both are listed. Merge them if someone minds
    pub fn restore(&mut self, id: &str) -> Result<()> {
        self.db.execute("DELETE FROM removed WHERE n = (SELECT n FROM items WHERE id = ?)", [id])?;
        Ok(())
    }

    /// The same for everything that was removed together.
    pub fn restore_batch(&mut self, batch: i64) -> Result<()> {
        self.db.execute("DELETE FROM removed WHERE batch = ?", [batch])?;
        Ok(())
    }

    /// Overwrite what was removed, together or altogether, unless it was brought back.
    pub fn wipe(&mut self, batch: Option<i64>) -> Result<()> {
        const WIPED: &str = "n IN (SELECT n FROM removed WHERE batch = ?1 OR ?1 IS NULL)";
        let count = format!("SELECT count(*), total(size) FROM items WHERE {WIPED}");
        let (items, bytes): (u32, f64) =
            self.db.query_row(&count, [batch], |row| Ok((row.get(0)?, row.get(1)?)))?;
        if items == 0 {
            return Ok(());
        }
        if items > STEP_ITEMS || (items > 1 && bytes > STEP_BYTES as f64) {
            return self.remove_most(WIPED, batch);
        }
        self.vocabulary = None;
        self.db.execute(&format!("DELETE FROM items WHERE {WIPED}"), [batch])?;
        Ok(())
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<()> {
        self.db.execute("UPDATE items SET pinned = ? WHERE id = ?", params![pinned, id])?;
        Ok(())
    }

    /// Remember which app an item was copied from.
    pub fn set_app(&mut self, id: &str, app: &str) -> Result<()> {
        self.db.execute("UPDATE items SET app = ? WHERE id = ?", [app, id])?;
        Ok(())
    }

    /// Where these items were copied from, and when they were last used. Unknown ids are left out.
    pub fn origins(&self, ids: &[String]) -> Result<Vec<Origin>> {
        let mut query = self.db.prepare_cached("SELECT app, used_at FROM kept WHERE id = ?")?;
        let mut origins = Vec::new();
        for id in ids {
            let origin = query
                .query_row([id], |row| Ok(Origin { id: id.clone(), app: row.get(0)?, used_at: row.get(1)? }));
            origins.extend(origin.optional()?);
        }
        Ok(origins)
    }

    /// Delete many items and give the space back. Fast if not much is left. `which` is fixed SQL.
    fn remove_most(&mut self, which: &str, value: Option<i64>) -> Result<()> {
        self.vocabulary = None;
        // Taking items out of the indexes one by one is very slow: 2,000 short ones took 15 s.
        // Instead, the indexes are emptied and filled again with what is left.
        let tx = self.db.transaction()?;
        tx.execute_batch("DROP TRIGGER items_deleted")?;
        tx.execute(&format!("DELETE FROM items WHERE {which}"), [value])?;
        tx.execute_batch(
            "INSERT INTO substrings(substrings) VALUES ('rebuild');
             INSERT INTO words(words) VALUES ('rebuild');",
        )?;
        tx.execute_batch(DELETE_TRIGGER)?;
        tx.commit()?;
        // The copies are gone by now. A file that can't shrink, on a full disk for example, is no
        // reason to report that clearing failed.
        match self.db.execute_batch("VACUUM") {
            Err(error) if is_damage(&error) => Err(error),
            _ => Ok(()),
        }
    }

    /// Remove some of the oldest unpinned items that are over a limit, and return their ids. Repeat
    /// until nothing is left to remove.
    pub fn expire(&mut self, limits: &Limits, now: i64) -> Result<Vec<String>> {
        let before = now.saturating_sub(limits.seconds);
        let mut items = self.oldest("used_at < ?1", before, STEP_ITEMS)?;
        if !items.is_empty() && self.is_mostly_older(before)? {
            // After a holiday, for example. One by one could take minutes.
            items = {
                let mut old = self.db.prepare("SELECT id FROM kept WHERE NOT pinned AND used_at < ?")?;
                old.query_map([before], |row| row.get(0))?.collect::<Result<_>>()?
            };
            self.remove_most("NOT pinned AND used_at < ?", Some(before))?;
            return Ok(items);
        }
        if items.is_empty() {
            let count: u32 = self.db.query_row("SELECT count(*) FROM kept", [], |row| row.get(0))?;
            let over = count.saturating_sub(limits.items);
            let step = if self.used_bytes()? > limits.bytes { STEP_ITEMS } else { over.min(STEP_ITEMS) };
            if step > 0 {
                let older = "seq <= (SELECT seq FROM kept ORDER BY seq DESC LIMIT 1 OFFSET ?1)";
                items = self.oldest(older, ALWAYS_KEPT.into(), step)?;
            }
        }
        if !items.is_empty() {
            self.vocabulary = None;
            let tx = self.db.transaction()?;
            for id in &items {
                tx.execute("DELETE FROM items WHERE id = ?", [id])?;
            }
            tx.commit()?;
        }
        Ok(items)
    }

    /// Whether removing the unpinned items from before a time leaves less than a tenth.
    fn is_mostly_older(&self, before: i64) -> Result<bool> {
        self.db.query_row(
            "SELECT total(size) FILTER (WHERE NOT pinned AND used_at < ?) > 0.9 * total(size) FROM kept",
            [before],
            |row| row.get(0),
        )
    }

    /// Unpinned items, oldest first, but not much more than `STEP_BYTES`.
    fn oldest(&self, which: &str, value: i64, limit: u32) -> Result<Vec<String>> {
        let query = format!("SELECT id, size FROM kept WHERE NOT pinned AND {which} ORDER BY seq LIMIT ?2");
        let mut query = self.db.prepare_cached(&query)?;
        let mut rows = query.query(params![value, limit])?;
        let (mut items, mut bytes) = (Vec::new(), 0);
        while bytes < STEP_BYTES
            && let Some(row) = rows.next()?
        {
            items.push(row.get(0)?);
            bytes += row.get::<_, i64>(1)? as usize;
        }
        Ok(items)
    }

    /// Without the space that removed items left behind in the file. New items use that first.
    pub fn used_bytes(&self) -> Result<i64> {
        self.db.query_row(
            "SELECT (page_count - freelist_count) * page_size
             FROM pragma_page_count, pragma_freelist_count, pragma_page_size",
            [],
            |row| row.get(0),
        )
    }

    /// Newest first. Stops early once `max_bytes` is reached, but always returns at least one
    /// item if there is one, so a caller can page until it gets nothing.
    pub fn recent(&self, offset: u32, limit: u32, max_bytes: usize) -> Result<Vec<Item>> {
        const RECENT: &str = "SELECT n, id, text, pinned, size FROM kept ORDER BY seq DESC LIMIT ? OFFSET ?";
        self.page(RECENT, offset, limit, max_bytes)
    }

    /// Only the pinned ones, in the same way.
    pub fn pinned(&self, offset: u32, limit: u32, max_bytes: usize) -> Result<Vec<Item>> {
        const PINNED: &str =
            "SELECT n, id, text, pinned, size FROM kept WHERE pinned ORDER BY seq DESC LIMIT ? OFFSET ?";
        self.page(PINNED, offset, limit, max_bytes)
    }

    fn page(&self, query: &str, offset: u32, limit: u32, max_bytes: usize) -> Result<Vec<Item>> {
        let mut query = self.db.prepare_cached(query)?;
        let mut rows = query.query([limit, offset])?;
        let mut items = Vec::new();
        let mut bytes = 0;
        while let Some(row) = rows.next()? {
            bytes += row.get::<_, i64>(4)? as usize;
            if bytes > max_bytes && !items.is_empty() {
                break;
            }
            items.push(self.item(row)?);
        }
        Ok(items)
    }

    pub fn get(&self, id: &str) -> Result<Option<Item>> {
        self.db
            .query_row("SELECT n, id, text, pinned FROM kept WHERE id = ?", [id], |row| self.item(row))
            .optional()
    }

    fn item(&self, row: &Row) -> Result<Item> {
        Ok(Item {
            id: row.get(1)?,
            text: row.get(2)?,
            pinned: row.get(3)?,
            formats: formats(&self.db, row.get(0)?)?,
        })
    }
}

fn formats(db: &Connection, n: i64) -> Result<Vec<(String, Vec<u8>)>> {
    db.prepare_cached("SELECT mime, data FROM formats WHERE item = ? ORDER BY position")?
        .query_map([n], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

fn find_identical(tx: &Transaction, item: &Item, size: usize) -> Result<Option<(i64, bool)>> {
    let mut query = tx.prepare_cached("SELECT n, pinned FROM kept WHERE size = ? AND text = ?")?;
    let mut rows = query.query(params![size as i64, item.text])?;
    while let Some(row) = rows.next()? {
        let n = row.get(0)?;
        if formats(tx, n)? == item.formats {
            return Ok(Some((n, row.get(1)?)));
        }
    }
    Ok(None)
}

fn to_top(db: &Connection, id: &str) -> Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
    db.execute(
        "UPDATE items SET used_at = ?, seq = (SELECT max(seq) + 1 FROM items) WHERE id = ?",
        params![now, id],
    )?;
    Ok(())
}
