use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, ToSql, Transaction, params};
use vstack_kind::{Kind, fold};

use crate::memory::Index;
use crate::words::searchable;
use crate::{Error, Item, Result, is_damage, large};

/// The latest items only expire because of their age. What was just copied has to stay, even if the
/// pinned items alone are over the other limits.
const ALWAYS_KEPT: u32 = 200;
/// The same for those with large contents.
const ALWAYS_KEPT_LARGE: u32 = 20;
/// Per step of `expire`: taking an item out of the search indexes is slow, and others are waiting.
const STEP_ITEMS: u32 = 20;
const STEP_BYTES: usize = 200_000;

/// Of each text in `older`.
const GLANCE_CHARS: usize = 10_000;

/// How long passwords and keys are kept after they were last used, unless they are pinned.
pub const SECRET_SECONDS: i64 = 60;

/// The same for codes to log in once, if the user wants to hide those.
pub const CODE_SECONDS: i64 = 5 * 60;

/// Of the history file. A program that only knows older ones refuses it, see [`is_newer`].
pub const VERSION: i64 = 8;

/// A later version of Vstack made the file, so nobody knows here what is in it.
#[derive(Debug)]
struct Newer;

impl std::fmt::Display for Newer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("this history was made by a newer Vstack")
    }
}

impl std::error::Error for Newer {}

/// Whether the history can only be opened by a newer Vstack. It isn't damaged, and wasn't changed.
pub fn is_newer(error: &Error) -> bool {
    matches!(error, Error::ToSqlConversionFailure(reason) if reason.is::<Newer>())
}

/// Why an item is treated as a password or key, or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// It looks like one. It is only hidden.
    Guess,
    /// It is one: it is hidden, and deleted soon.
    Certain,
    /// It is a code to log in once: hidden, and deleted a bit later.
    Code,
    /// The user says that it is one.
    Yes,
    /// The user says that it isn't. That stays, whatever else is found out about it.
    No,
}

/// Instead of a time in `items.expires`.
const GUESSED: i64 = -1;
const REFUSED: i64 = -2;

/// What became of an item that was added.
#[derive(Debug, PartialEq)]
pub struct Added {
    pub pinned: bool,
    /// The id that the same contents had until now.
    pub before: Option<String>,
}

pub struct Origin {
    pub id: String,
    /// The name of the app, or empty if it isn't known.
    pub app: String,
    /// In seconds since 1970, like the other times. When it was last copied or pasted.
    pub used_at: i64,
    /// The name of its [`Kind`].
    pub kind: String,
    /// None if that was before the history remembered it. The same for the others.
    pub copied_at: Option<i64>,
    /// Also none if it never was.
    pub pasted_at: Option<i64>,
    pub paste_count: Option<i64>,
}

/// How much history to keep. Pinned items count, but are never removed.
pub struct Limits {
    pub items: u32,
    /// Since the item was last copied or pasted.
    pub seconds: i64,
    /// Of the database with its search indexes, and of large contents.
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

/// Version 4: contents that are too large for `formats`. `file` is also the name of the file.
const ADD_LARGE: &str = "
CREATE TABLE large (
    file INTEGER PRIMARY KEY AUTOINCREMENT,
    item INTEGER NOT NULL REFERENCES items(n) ON DELETE CASCADE,
    mime TEXT NOT NULL,
    size INTEGER NOT NULL
);
CREATE INDEX large_item ON large(item);
PRAGMA user_version = 4;
";

/// Version 5: when a password or key is deleted, 0 for everything else, or `GUESSED` or `REFUSED`.
const ADD_SECRETS: &str = "
ALTER TABLE items ADD COLUMN expires INTEGER NOT NULL DEFAULT 0;
CREATE INDEX items_expires ON items(expires) WHERE expires != 0;
PRAGMA user_version = 5;
";

/// Version 6: what each item is, and when and how often it was used. What isn't known of older ones stays
/// NULL. Their kinds are filled in by `find_kinds`.
const ADD_USES: &str = "
ALTER TABLE items ADD COLUMN kind TEXT NOT NULL DEFAULT '';
ALTER TABLE items ADD COLUMN copied_at INTEGER;
ALTER TABLE items ADD COLUMN pasted_at INTEGER;
ALTER TABLE items ADD COLUMN paste_count INTEGER;
CREATE INDEX items_kind ON items(kind, seq);
PRAGMA user_version = 6;
";

/// Version 8: how many seconds a password, key or code is kept after its last use.
const ADD_LASTS: &str = "
ALTER TABLE items ADD COLUMN lasts INTEGER NOT NULL DEFAULT 60;
PRAGMA user_version = 8;
";

const DELETE_TRIGGER: &str = "
CREATE TRIGGER items_deleted AFTER DELETE ON items BEGIN
    INSERT INTO substrings(substrings, rowid, folded) VALUES ('delete', old.n, old.folded);
    INSERT INTO words(words, rowid, folded) VALUES ('delete', old.n, old.folded);
END;
";

pub struct Store {
    pub(crate) db: Connection,
    /// What isn't in the file. It is made for the first search.
    pub(crate) index: Option<Index>,
    /// Whether it is also used instead of the index in the file.
    pub(crate) is_in_memory: bool,
    last_batch: i64,
    /// Where large contents are.
    folder: PathBuf,
}

impl Store {
    /// Wipes what was removed before the last stop.
    pub fn open(path: &Path) -> Result<Self> {
        let mut store = Self::resume(path)?;
        store.wipe(None)?;
        Ok(store)
    }

    /// Goes on where the last one stopped: what it removed can still be brought back, and has to be wiped
    /// later. See [`Store::removals`].
    pub fn resume(path: &Path) -> Result<Self> {
        Self::new(Connection::open(path)?, large::folder(path))
    }

    /// Without large contents.
    pub fn open_in_memory() -> Result<Self> {
        Self::new(Connection::open_in_memory()?, PathBuf::new())
    }

    fn new(mut db: Connection, folder: PathBuf) -> Result<Self> {
        // Before anything is changed.
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > VERSION {
            return Err(Error::ToSqlConversionFailure(Newer.into()));
        }
        // Not WAL: it would keep deleted copies around in a second file. Temporary data stays in
        // memory, so copies don't end up in files elsewhere.
        db.execute_batch(
            "PRAGMA journal_mode = TRUNCATE; PRAGMA secure_delete = ON; PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;",
        )?;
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
        if version < 4 {
            let tx = db.transaction()?;
            tx.execute_batch(ADD_LARGE)?;
            tx.commit()?;
        }
        if version < 5 {
            let tx = db.transaction()?;
            tx.execute_batch(ADD_SECRETS)?;
            tx.commit()?;
        }
        if version < 6 {
            let tx = db.transaction()?;
            tx.execute_batch(ADD_USES)?;
            find_kinds(&tx)?;
            tx.commit()?;
        }
        if version < 7 {
            let tx = db.transaction()?;
            fold_digits(&tx)?;
            tx.execute_batch("PRAGMA user_version = 7")?;
            tx.commit()?;
        }
        if version < VERSION {
            let tx = db.transaction()?;
            tx.execute_batch(ADD_LASTS)?;
            tx.commit()?;
        }
        let last_batch =
            db.query_row("SELECT coalesce(max(abs(batch)), 0) FROM removed", [], |row| row.get(0))?;
        let store = Self { db, index: None, is_in_memory: false, last_batch, folder };
        let _ = store.sweep(); // what a crash left behind. It is tried again
        Ok(store)
    }

    /// Search with an index in memory from now on, instead of the ones in the file. They find the same.
    /// This is a prototype, to compare them: the ones in the file are still kept up to date.
    pub fn search_in_memory(&mut self) -> Result<()> {
        self.is_in_memory = true;
        self.index = None;
        self.read_words()
    }

    /// After something was deleted, so that it isn't in memory any longer than in the file.
    fn forget(&mut self) -> Result<()> {
        match &mut self.index {
            Some(index) => index.refresh(&self.db),
            None => Ok(()),
        }
    }

    /// Save a copy as the newest item. An identical one is moved to the top instead, takes over
    /// the new id and keeps its pin. Returns whether the item is pinned. Safe to repeat.
    pub fn add(&mut self, item: &Item) -> Result<bool> {
        self.add_large(item, &[]).map(|added| added.pinned)
    }

    /// The same for an item with large contents, which are in these files.
    pub fn add_large(&mut self, item: &Item, files: &[&File]) -> Result<Added> {
        let added = self.insert(item, files);
        if added.is_err() && !files.is_empty() {
            let _ = self.sweep(); // it tells the first error
        }
        added
    }

    fn insert(&mut self, item: &Item, files: &[&File]) -> Result<Added> {
        let size: usize = item.formats.iter().map(|(_, data)| data.len()).sum();
        let tx = self.db.transaction()?;
        let replaced;
        let added = match find_identical(&tx, item, size, files, &self.folder)? {
            Some((n, id, pinned)) => {
                replaced = tx.execute("DELETE FROM items WHERE id = ? AND n != ?", params![item.id, n])?;
                tx.execute(
                    "UPDATE items SET id = ?1, pinned = pinned OR ?2 WHERE n = ?3",
                    params![item.id, item.pinned, n],
                )?;
                Added { pinned: pinned || item.pinned, before: Some(id).filter(|id| *id != item.id) }
            }
            None => {
                replaced = tx.execute("DELETE FROM items WHERE id = ?", [&item.id])?;
                let folded = fold(searchable(&item.text).chars());
                let mimes = item.formats.iter().map(|(mime, _)| mime);
                let kind = Kind::of_formats(mimes.chain(item.large.iter().map(|(mime, _)| mime)), &item.text);
                tx.execute(
                    "INSERT INTO items (id, seq, used_at, pinned, size, text, folded, kind, paste_count)
                     VALUES (?, 0, 0, ?, ?, ?, ?, ?, 0)",
                    params![item.id, item.pinned, size as i64, item.text, folded, kind.name()],
                )?;
                let n = tx.last_insert_rowid();
                for (position, (mime, data)) in item.formats.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO formats VALUES (?, ?, ?, ?)",
                        params![n, position as i64, mime, data],
                    )?;
                }
                if !files.is_empty() {
                    fs::create_dir_all(&self.folder).map_err(file_error)?;
                }
                for ((mime, size), file) in item.large.iter().zip(files) {
                    tx.execute(
                        "INSERT INTO large (item, mime, size) VALUES (?, ?, ?)",
                        params![n, mime, *size as i64],
                    )?;
                    let name = tx.last_insert_rowid().to_string();
                    large::save(file, *size, &self.folder.join(name)).map_err(file_error)?;
                }
                Added { pinned: item.pinned, before: None }
            }
        };
        to_top(&tx, &item.id)?;
        tx.execute("UPDATE items SET copied_at = used_at WHERE id = ?", [&item.id])?;
        tx.commit()?;
        if replaced > 0 {
            self.sweep()?;
        }
        Ok(added)
    }

    /// The large contents of an item, opened for reading.
    pub fn open_large(&self, id: &str) -> Result<Vec<(String, File)>> {
        let mut query = self.db.prepare_cached(
            "SELECT mime, file FROM large WHERE item = (SELECT n FROM kept WHERE id = ?) ORDER BY file",
        )?;
        let mut rows = query.query([id])?;
        let mut files = Vec::new();
        while let Some(row) = rows.next()? {
            let path = self.folder.join(row.get::<_, i64>(1)?.to_string());
            files.push((row.get(0)?, File::open(path).map_err(file_error)?));
        }
        Ok(files)
    }

    /// Delete the files of items that are gone.
    fn sweep(&self) -> Result<()> {
        let used = self
            .db
            .prepare("SELECT file FROM large")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<HashSet<_>>>()?;
        large::sweep(&self.folder, &used).map_err(file_error)
    }

    pub fn touch(&mut self, id: &str) -> Result<()> {
        to_top(&self.db, id)
    }

    /// Move an item to the top because it was pasted, at this time in seconds since 1970. Safe to repeat with
    /// the same time.
    /// shortcut: a second paste of the same item in the same second isn't counted
    pub fn pasted(&mut self, id: &str, at: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        to_top(&tx, id)?;
        // An unknown count stays unknown: NULL + 1 is NULL.
        tx.execute(
            "UPDATE items SET pasted_at = ?1, paste_count = paste_count + 1
             WHERE id = ?2 AND pasted_at IS NOT ?1",
            params![at, id],
        )?;
        tx.commit()
    }

    /// Take an item out of the history. Its contents stay in the file until [`Store::wipe`] is called
    /// with the number that this returns. None if there is no such item.
    pub fn remove(&mut self, id: &str) -> Result<Option<i64>> {
        self.hide(self.last_batch + 1, "id = ?2", id)
    }

    /// The same for everything that isn't pinned.
    pub fn clear(&mut self) -> Result<Option<i64>> {
        self.clear_as(self.last_batch + 1)
    }

    /// The same with a number of the caller's, above 0, so that repeating it is harmless.
    pub fn clear_as(&mut self, number: i64) -> Result<Option<i64>> {
        // Below 0, so it can be told apart later.
        self.hide(-number, "NOT pinned AND ?2 = ''", "")
    }

    /// The numbers of everything that isn't wiped yet, and the one of the last `clear` among them.
    pub fn removals(&self) -> Result<(Vec<i64>, Option<i64>)> {
        let mut query = self.db.prepare("SELECT DISTINCT batch FROM removed ORDER BY abs(batch)")?;
        let all: Vec<i64> = query.query_map([], |row| row.get(0))?.collect::<Result<_>>()?;
        let cleared = all.iter().rfind(|number| **number < 0).copied();
        Ok((all, cleared))
    }

    fn hide(&mut self, batch: i64, which: &str, value: &str) -> Result<Option<i64>> {
        let sql = format!("INSERT INTO removed SELECT n, ?1 FROM kept WHERE {which}");
        let removed = self.db.execute(&sql, params![batch, value])?;
        self.last_batch = self.last_batch.max(batch.abs());
        Ok((removed > 0).then_some(batch))
    }

    /// Bring a removed item back to its old place, if it wasn't wiped yet. If the same was copied again
    /// meanwhile, it takes that one's place, and is pinned if either was.
    pub fn restore(&mut self, id: &str) -> Result<()> {
        self.bring_back("removed.n = (SELECT n FROM items WHERE id = ?1)", id)
    }

    /// The same for everything that was removed together.
    pub fn restore_batch(&mut self, batch: i64) -> Result<()> {
        self.bring_back("removed.batch = ?1", batch)
    }

    fn bring_back(&mut self, which: &str, value: impl ToSql) -> Result<()> {
        let tx = self.db.transaction()?;
        let twice = format!(
            "SELECT old.n, new.n FROM removed JOIN items old USING (n)
             JOIN kept new ON new.size = old.size AND new.text = old.text WHERE {which}"
        );
        let twice: Vec<(i64, i64)> = tx
            .prepare(&twice)?
            .query_map([&value], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_>>()?;
        for (old, new) in twice {
            // Clients can't compare large contents, so they wouldn't know. Then both are listed.
            if large_formats(&tx, old)?.is_empty()
                && large_formats(&tx, new)?.is_empty()
                && formats(&tx, old)? == formats(&tx, new)?
            {
                merge(&tx, old, new)?;
            }
        }
        tx.execute(&format!("DELETE FROM removed WHERE {which}"), [&value])?;
        tx.commit()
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
        self.db.execute(&format!("DELETE FROM items WHERE {WIPED}"), [batch])?;
        self.forget()?;
        self.sweep()
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<()> {
        self.db.execute("UPDATE items SET pinned = ? WHERE id = ?", params![pinned, id])?;
        if !pinned {
            // It would be gone at once.
            self.db.execute(
                "UPDATE items SET expires = ? + lasts WHERE id = ? AND expires > 0",
                params![now(), id],
            )?;
        }
        Ok(())
    }

    /// Hide a password or key, or show it again.
    pub fn mark(&mut self, id: &str, mark: Mark) -> Result<()> {
        let soon = now() + SECRET_SECONDS;
        let (expires, lasts, only) = match mark {
            Mark::Guess => (GUESSED, SECRET_SECONDS, "expires = 0"),
            Mark::Certain => (soon, SECRET_SECONDS, "expires != -2"),
            // Not later than what is already known about it.
            Mark::Code => (now() + CODE_SECONDS, CODE_SECONDS, "expires IN (0, -1)"),
            Mark::Yes => (soon, SECRET_SECONDS, "true"),
            Mark::No => (REFUSED, SECRET_SECONDS, "true"),
        };
        let sql = format!("UPDATE items SET expires = ?, lasts = ? WHERE id = ? AND {only}");
        self.db.execute(&sql, params![expires, lasts, id])?;
        Ok(())
    }

    /// The ids of everything that is hidden: what is deleted soon, and what is only a guess.
    pub fn secrets(&self) -> Result<(Vec<String>, Vec<String>)> {
        let ids = |test: &str| -> Result<Vec<String>> {
            let sql = format!("SELECT id FROM kept WHERE expires != 0 AND {test}");
            self.db.prepare_cached(&sql)?.query_map([], |row| row.get(0))?.collect()
        };
        Ok((ids("expires > 0")?, ids("expires = -1")?))
    }

    /// Treat them like everything else from now on, except for codes.
    pub fn forget_secrets(&mut self) -> Result<()> {
        let sql = "UPDATE items SET expires = 0 WHERE expires != 0 AND expires != -2 AND lasts != ?";
        self.db.execute(sql, [CODE_SECONDS])?;
        Ok(())
    }

    /// The same for codes.
    pub fn forget_codes(&mut self) -> Result<()> {
        let sql = "UPDATE items SET expires = 0 WHERE expires != 0 AND expires != -2 AND lasts = ?";
        self.db.execute(sql, [CODE_SECONDS])?;
        Ok(())
    }

    /// In how many seconds the next one has to be deleted, or none if there are only pinned ones.
    pub fn next_secret(&self, now: i64) -> Result<Option<i64>> {
        // More than it lasts, if the clock was set back.
        const NEXT: &str = "SELECT min(CASE WHEN expires - ?1 > lasts THEN 0 ELSE max(expires - ?1, 0) END)
            FROM kept WHERE expires != 0 AND expires > 0 AND NOT pinned";
        self.db.query_row(NEXT, [now], |row| row.get(0))
    }

    /// Delete the ones whose time is up, and return their ids.
    pub fn expire_secrets(&mut self, now: i64) -> Result<Vec<String>> {
        const OVER: &str =
            "expires != 0 AND expires > 0 AND NOT pinned AND expires NOT BETWEEN ?1 + 1 AND ?1 + lasts";
        let ids = {
            let mut over = self.db.prepare(&format!("SELECT id FROM kept WHERE {OVER}"))?;
            over.query_map([now], |row| row.get(0))?.collect::<Result<Vec<String>>>()?
        };
        if !ids.is_empty() {
            let tx = self.db.transaction()?;
            for id in &ids {
                tx.execute("DELETE FROM items WHERE id = ?", [id])?;
            }
            tx.commit()?;
            self.forget()?;
        }
        Ok(ids)
    }

    /// Remember which app an item was copied from.
    pub fn set_app(&mut self, id: &str, app: &str) -> Result<()> {
        self.db.execute("UPDATE items SET app = ? WHERE id = ?", [app, id])?;
        Ok(())
    }

    /// Where these items were copied from, and how they were used. Unknown ids are left out.
    pub fn origins(&self, ids: &[String]) -> Result<Vec<Origin>> {
        let mut query = self.db.prepare_cached(
            "SELECT app, used_at, kind, copied_at, pasted_at, paste_count FROM kept WHERE id = ?",
        )?;
        let mut origins = Vec::new();
        for id in ids {
            let origin = query.query_row([id], |row| {
                Ok(Origin {
                    id: id.clone(),
                    app: row.get(0)?,
                    used_at: row.get(1)?,
                    kind: row.get(2)?,
                    copied_at: row.get(3)?,
                    pasted_at: row.get(4)?,
                    paste_count: row.get(5)?,
                })
            });
            origins.extend(origin.optional()?);
        }
        Ok(origins)
    }

    /// Delete many items and give the space back. Fast if not much is left. `which` is fixed SQL.
    fn remove_most(&mut self, which: &str, value: Option<i64>) -> Result<()> {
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
        self.forget()?;
        self.sweep()?;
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
            let over = self.count()?.saturating_sub(limits.items);
            let too_large = self.used_bytes()? > limits.bytes;
            let step = if too_large { STEP_ITEMS } else { over.min(STEP_ITEMS) };
            let older = "seq <= (SELECT seq FROM kept ORDER BY seq DESC LIMIT 1 OFFSET ?1)";
            if step > 0 {
                items = self.oldest(older, ALWAYS_KEPT.into(), step)?;
            }
            if items.is_empty() && too_large {
                let large = format!("{older} AND n IN (SELECT item FROM large)");
                items = self.oldest(&large, ALWAYS_KEPT_LARGE.into(), 1)?;
            }
        }
        if !items.is_empty() {
            let tx = self.db.transaction()?;
            for id in &items {
                tx.execute("DELETE FROM items WHERE id = ?", [id])?;
            }
            tx.commit()?;
            self.forget()?;
            self.sweep()?;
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
        let query = format!(
            "SELECT id, size + (SELECT ifnull(sum(size), 0) FROM large WHERE item = n) FROM kept
             WHERE NOT pinned AND {which} ORDER BY seq LIMIT ?2"
        );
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

    pub fn count(&self) -> Result<u32> {
        self.db.query_row("SELECT count(*) FROM kept", [], |row| row.get(0))
    }

    /// Without the space that removed items left behind in the file. New items use that first.
    pub fn used_bytes(&self) -> Result<i64> {
        self.db.query_row(
            "SELECT (page_count - freelist_count) * page_size + (SELECT ifnull(sum(size), 0) FROM large)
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

    /// The items after this one, newest first, for who only wants to look: of the formats only the types,
    /// and only the start of a long text. Stops early like `recent`. Nothing if there is no such item.
    pub fn older(&self, id: &str, limit: u32, max_bytes: usize) -> Result<Vec<Item>> {
        let mut query = self.db.prepare_cached(
            "SELECT n, id, text, pinned FROM kept WHERE seq < (SELECT seq FROM items WHERE id = ?)
             ORDER BY seq DESC LIMIT ?",
        )?;
        let mut types =
            self.db.prepare_cached("SELECT mime FROM formats WHERE item = ? ORDER BY position")?;
        let mut rows = query.query(params![id, limit])?;
        let (mut items, mut bytes) = (Vec::new(), 0);
        while let Some(row) = rows.next()? {
            let (n, mut text): (i64, String) = (row.get(0)?, row.get(2)?);
            let mimes: Vec<String> = types.query_map([n], |row| row.get(0))?.collect::<Result<_>>()?;
            // Of files, the text is where they are.
            if !mimes.iter().any(|mime| mime == "text/uri-list")
                && let Some((end, _)) = text.char_indices().nth(GLANCE_CHARS)
            {
                text.truncate(end);
            }
            bytes += text.len();
            if bytes > max_bytes && !items.is_empty() {
                break;
            }
            let formats = mimes.into_iter().map(|mime| (mime, Vec::new())).collect();
            let large = large_formats(&self.db, n)?;
            items.push(Item { id: row.get(1)?, text, pinned: row.get(3)?, formats, large });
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
            large: large_formats(&self.db, row.get(0)?)?,
        })
    }
}

/// What the items are that were saved before that was remembered, also the removed ones.
fn find_kinds(tx: &Transaction) -> Result<()> {
    let mut items = tx.prepare(&format!("SELECT n, substr(text, 1, {}) FROM items", vstack_kind::CHARS))?;
    let mut types = tx.prepare(
        "SELECT mime FROM formats WHERE item = ?1 UNION ALL SELECT mime FROM large WHERE item = ?1",
    )?;
    let mut save = tx.prepare("UPDATE items SET kind = ? WHERE n = ?")?;
    // Collected first, because the rows change.
    let texts = items.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    for (n, text) in texts.collect::<Result<Vec<(i64, String)>>>()? {
        let mimes = types.query_map([n], |row| row.get(0))?.collect::<Result<Vec<String>>>()?;
        save.execute(params![Kind::of_formats(mimes.iter(), &text).name(), n])?;
    }
    Ok(())
}

/// Version 7: Arabic digits are found like the others. Only what has some is indexed again.
fn fold_digits(tx: &Transaction) -> Result<()> {
    let mut items = tx.prepare("SELECT n, folded FROM items WHERE folded GLOB '*[٠-٩۰-۹]*'")?;
    let items: Vec<(i64, String)> =
        items.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_>>()?;
    for (n, before) in items {
        let folded = fold(before.chars());
        for index in ["substrings", "words"] {
            // This has to be exactly what is in there.
            tx.prepare_cached(&format!(
                "INSERT INTO {index}({index}, rowid, folded) VALUES ('delete', ?, ?)"
            ))?
            .execute(params![n, before])?;
            tx.prepare_cached(&format!("INSERT INTO {index}(rowid, folded) VALUES (?, ?)"))?
                .execute(params![n, folded])?;
        }
        tx.execute("UPDATE items SET folded = ? WHERE n = ?", params![folded, n])?;
    }
    Ok(())
}

fn formats(db: &Connection, n: i64) -> Result<Vec<(String, Vec<u8>)>> {
    db.prepare_cached("SELECT mime, data FROM formats WHERE item = ? ORDER BY position")?
        .query_map([n], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

fn large_formats(db: &Connection, n: i64) -> Result<Vec<(String, u64)>> {
    db.prepare_cached("SELECT mime, size FROM large WHERE item = ? ORDER BY file")?
        .query_map([n], |row| Ok((row.get(0)?, row.get::<_, i64>(1)? as u64)))?
        .collect()
}

/// Its number, id and pin.
fn find_identical(
    tx: &Transaction,
    item: &Item,
    size: usize,
    files: &[&File],
    folder: &Path,
) -> Result<Option<(i64, String, bool)>> {
    let mut query = tx.prepare_cached("SELECT n, id, pinned FROM kept WHERE size = ? AND text = ?")?;
    let mut rows = query.query(params![size as i64, item.text])?;
    while let Some(row) = rows.next()? {
        let n = row.get(0)?;
        if large_formats(tx, n)? == item.large
            && formats(tx, n)? == item.formats
            && (files.is_empty() || same_files(tx, n, files, folder)?)
        {
            return Ok(Some((n, row.get(1)?, row.get(2)?)));
        }
    }
    Ok(None)
}

/// Whether the large contents of an item are the same as these.
fn same_files(db: &Connection, n: i64, files: &[&File], folder: &Path) -> Result<bool> {
    let mut query = db.prepare_cached("SELECT file FROM large WHERE item = ? ORDER BY file")?;
    let names = query.query_map([n], |row| row.get::<_, i64>(0))?.collect::<Result<Vec<_>>>()?;
    for (name, file) in names.iter().zip(files) {
        // One that is missing can't be pasted any more, so it is not the same.
        let Ok(saved) = File::open(folder.join(name.to_string())) else { return Ok(false) };
        if !large::same(&saved, file).map_err(file_error)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Two items with the same contents become one: the old one, at the place of the new one.
fn merge(tx: &Transaction, old: i64, new: i64) -> Result<()> {
    // The counts add up, unless one isn't known. Of the times, the latest that is known counts.
    tx.execute(
        "UPDATE items SET paste_count = items.paste_count + new.paste_count,
             copied_at = max(ifnull(items.copied_at, new.copied_at), ifnull(new.copied_at, items.copied_at)),
             pasted_at = max(ifnull(items.pasted_at, new.pasted_at), ifnull(new.pasted_at, items.pasted_at))
         FROM (SELECT copied_at, pasted_at, paste_count FROM items WHERE n = ?2) AS new WHERE n = ?1",
        [old, new],
    )?;
    let sql = "SELECT seq, used_at, pinned, app, expires, lasts FROM items WHERE n = ?";
    let (seq, used_at, pinned, app, expires, lasts): (i64, i64, bool, String, i64, i64) =
        tx.query_row(sql, [new], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
        })?;
    tx.execute("DELETE FROM items WHERE n = ?", [new])?;
    // What the user said about the old one still counts. Otherwise, the new one was looked at last.
    tx.execute(
        "UPDATE items SET seq = ?2, used_at = ?3, pinned = pinned OR ?4, app = iif(?5 = '', app, ?5),
             expires = CASE WHEN expires = ?7 THEN expires WHEN ?6 != 0 THEN ?6
                            WHEN expires > 0 THEN ?8 + lasts ELSE expires END,
             lasts = iif(?6 = 0, lasts, ?9)
         WHERE n = ?1",
        params![old, seq, used_at, pinned, app, expires, REFUSED, now(), lasts],
    )?;
    Ok(())
}

fn file_error(error: io::Error) -> Error {
    Error::ToSqlConversionFailure(error.into())
}

fn to_top(db: &Connection, id: &str) -> Result<()> {
    let now = now();
    db.execute(
        "UPDATE items SET used_at = ?, seq = (SELECT max(seq) + 1 FROM items) WHERE id = ?",
        params![now, id],
    )?;
    db.execute("UPDATE items SET expires = ? + lasts WHERE id = ? AND expires > 0", params![now, id])?;
    Ok(())
}

pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}
