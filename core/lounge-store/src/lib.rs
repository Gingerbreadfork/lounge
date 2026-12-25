//! Durable state: one SQLite database owned by the core.

use lounge_graph::{Item, Layout};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("serialisation: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

impl StoreError {
    /// SQLite cannot read the file as a database at all, so only starting a new one helps.
    pub fn is_corrupt(&self) -> bool {
        matches!(
            self,
            StoreError::Db(rusqlite::Error::SqliteFailure(e, _))
                if matches!(e.code, rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
        )
    }

    /// The disk is full or would not read or write, which a full disk most often causes. The file
    /// may well be sound, so setting it aside would not help.
    pub fn is_disk_full(&self) -> bool {
        match self {
            StoreError::Db(rusqlite::Error::SqliteFailure(e, _)) => {
                matches!(e.code, rusqlite::ErrorCode::DiskFull | rusqlite::ErrorCode::SystemIoFailure)
            }
            StoreError::Io(e) => e.kind() == std::io::ErrorKind::StorageFull,
            _ => false,
        }
    }

    fn is_cannot_open(&self) -> bool {
        matches!(self, StoreError::Db(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::CannotOpen)
    }
}

/// An item already serialised for the `items` table.
pub struct EncodedItem {
    pub id: String,
    pub kind: String,
    pub json: String,
}

pub fn encode_items(items: &[Item]) -> Result<Vec<EncodedItem>> {
    items
        .iter()
        .map(|it| Ok(EncodedItem { id: it.id.clone(), kind: format!("{:?}", it.kind), json: serde_json::to_string(it)? }))
        .collect()
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS items (
    id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    kind TEXT NOT NULL,
    json TEXT NOT NULL,
    updated_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS items_source ON items(source);
CREATE TABLE IF NOT EXISTS layout (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS app_usage (
    package TEXT PRIMARY KEY,
    last_used_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS artwork (
    src_path TEXT PRIMARY KEY,
    src_len INTEGER NOT NULL,
    src_mtime_ms INTEGER NOT NULL,
    out_json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS snapshot (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL,
    json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS plugins (
    id TEXT PRIMARY KEY,
    manifest TEXT NOT NULL,
    publisher TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0,
    built_in INTEGER NOT NULL DEFAULT 0,
    installed_ms INTEGER NOT NULL,
    last_refresh_ms INTEGER,
    last_error TEXT,
    last_success_ms INTEGER
);
CREATE TABLE IF NOT EXISTS plugin_kv (
    plugin TEXT NOT NULL,
    key TEXT NOT NULL,
    value BLOB NOT NULL,
    PRIMARY KEY (plugin, key)
);
CREATE TABLE IF NOT EXISTS plugin_settings (
    plugin TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (plugin, key)
);
CREATE TABLE IF NOT EXISTS usage_hours (
    package TEXT NOT NULL,
    hour INTEGER NOT NULL,
    count INTEGER NOT NULL,
    PRIMARY KEY (package, hour)
);
CREATE TABLE IF NOT EXISTS channels_opened (
    id TEXT PRIMARY KEY,
    opened_ms INTEGER NOT NULL
);
"#;

const SCHEMA_VERSION: i64 = 5;

/// Every table, and whether it holds what the person chose rather than what Lounge can gather again.
const TABLES: [(&str, bool); 11] = [
    ("meta", true),
    ("layout", true),
    ("plugins", true),
    ("plugin_settings", true),
    ("plugin_kv", true),
    ("app_usage", false),
    ("usage_hours", false),
    ("channels_opened", false),
    ("items", false),
    ("artwork", false),
    ("snapshot", false),
];

const UPSERT_USAGE: &str = "INSERT INTO app_usage(package, last_used_ms) VALUES (?1, ?2)
     ON CONFLICT(package) DO UPDATE SET last_used_ms = MAX(last_used_ms, excluded.last_used_ms)";

/// How many opened channels are remembered.
const MAX_CHANNELS_OPENED: i64 = 100;

/// The columns of a plugin's row, in the order `plugin_row` reads them.
const PLUGIN_COLUMNS: &str = "id, manifest, publisher, enabled, built_in, installed_ms, last_refresh_ms, last_error, last_success_ms";

fn plugin_row(r: &rusqlite::Row) -> rusqlite::Result<PluginRow> {
    Ok(PluginRow {
        id: r.get(0)?,
        manifest_json: r.get(1)?,
        publisher: r.get(2)?,
        enabled: r.get::<_, i64>(3)? != 0,
        built_in: r.get::<_, i64>(4)? != 0,
        installed_ms: r.get(5)?,
        last_refresh_ms: r.get(6)?,
        last_error: r.get(7)?,
        last_success_ms: r.get(8)?,
    })
}

/// The tables that hold a time for each thing used, with the column it is known by and the time's.
const TIMES_NOTED: [(&str, &str, &str); 2] = [("app_usage", "package", "last_used_ms"), ("channels_opened", "id", "opened_ms")];

/// The app uses and channel openings whose times [`Store::pull_back_times`] moved, each with its
/// time as it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimesMoved {
    pub apps: Vec<(String, i64)>,
    pub channels: Vec<(String, i64)>,
}

pub struct Store {
    conn: Connection,
    path: PathBuf,
}

/// One installed plugin as the store remembers it.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginRow {
    pub id: String,
    pub manifest_json: String,
    pub publisher: String,
    pub enabled: bool,
    pub built_in: bool,
    pub installed_ms: i64,
    /// When the last refresh finished, whether it worked or not.
    pub last_refresh_ms: Option<i64>,
    pub last_error: Option<String>,
    /// When the last refresh that worked finished.
    pub last_success_ms: Option<i64>,
}

/// How an installed plugin's refreshes stand.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginRefresh {
    pub id: String,
    pub enabled: bool,
    /// When the last refresh finished, whether it worked or not.
    pub last_refresh_ms: Option<i64>,
    pub last_error: Option<String>,
    /// When the last refresh that worked finished.
    pub last_success_ms: Option<i64>,
}

/// `path` with `suffix` after its whole name.
fn with(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Where `Store::rebuild` writes the database that takes the place of the one at `path`.
fn rebuilt(path: &Path) -> PathBuf {
    path.with_extension("rebuilt")
}

fn clear_rebuilt(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(with(&rebuilt(path), suffix));
    }
}

/// Where the store notes when settings were lost, until the person has answered.
pub const LOST_AT: &str = "settings_lost_at";

impl Store {
    /// Whether `open` finds a database for `path`: the one there, or a rebuilt one still to be put in its place.
    pub fn exists(path: &Path) -> bool {
        path.exists() || rebuilt(path).exists()
    }

    pub fn open(path: &Path) -> Result<Store> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Store::finish_rebuild(path)?;
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        let store = Store {
            conn,
            path: path.to_path_buf(),
        };
        store.migrate()?;
        Ok(store)
    }

    /// Puts a new database in place of the damaged one at `path`, with every row that still reads,
    /// and sets the old one aside. Returns whether something the person chose may have been lost.
    pub fn rebuild(path: &Path) -> Result<bool> {
        let fresh = rebuilt(path);
        clear_rebuilt(path);
        // The damaged file opened, so one that cannot be made beside it has no room.
        let new = Store::open(&fresh).map_err(|e| if e.is_cannot_open() { StoreError::Io(std::io::ErrorKind::StorageFull.into()) } else { e });
        let copied = new.and_then(|new| {
            let old = Connection::open(path)?;
            let mut lost = false;
            for (table, chosen) in TABLES {
                let whole = new.copy_table(&old, table)?;
                if !whole {
                    tracing::warn!("part of the {table} table could not be read");
                }
                lost |= chosen && !whole;
            }
            // Noted here as well, since the power can go before the caller hears of it.
            if lost {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                new.set_meta(LOST_AT, &now.as_millis().to_string())?;
            }
            // The rows leave the journal, so the file alone can be moved.
            new.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
            Ok(lost)
        });
        let lost = copied.inspect_err(|_| clear_rebuilt(path))?;
        Store::move_aside(path)?;
        std::fs::rename(&fresh, path)?;
        Ok(lost)
    }

    /// As `rebuild`, but where nothing can be saved the damaged database is set aside and the next
    /// `open` starts empty. With no space it fails instead: space can be made, and the damaged file
    /// still holds what can be saved.
    pub fn replace_damaged(path: &Path) -> Result<bool> {
        match Store::rebuild(path) {
            // With the damaged file already moved away, the rebuilt one waits for the next `open`.
            Err(e) if !e.is_disk_full() && path.exists() => {
                let aside = Store::set_aside(path)?;
                tracing::error!("nothing could be saved ({e}); moved to {} and starting empty", aside.display());
                Ok(true)
            }
            other => other,
        }
    }

    /// Puts a rebuilt database in place when the power went after the damaged one was moved away.
    fn finish_rebuild(path: &Path) -> Result<()> {
        let fresh = rebuilt(path);
        if fresh != path && !path.exists() && fresh.exists() {
            // A journal left from the damaged database is not this one's.
            for suffix in ["-wal", "-shm"] {
                let _ = std::fs::remove_file(with(path, suffix));
            }
            std::fs::rename(&fresh, path)?;
        }
        Ok(())
    }

    /// Reads through `tables` and their indexes, and fails as a damaged database does when a part
    /// of one cannot be read.
    pub fn check(&self, tables: &[&str]) -> Result<()> {
        for table in tables {
            let found: String = self.conn.query_row(&format!("PRAGMA quick_check({table})"), [], |r| r.get(0))?;
            if found != "ok" {
                let corrupt = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT);
                return Err(StoreError::Db(rusqlite::Error::SqliteFailure(corrupt, Some(format!("{table}: {found}")))));
            }
        }
        Ok(())
    }

    /// As `replace_damaged`, for the open database, which goes on with what was saved.
    pub fn rebuild_in_place(&mut self) -> Result<bool> {
        // Until the file opens again the store is one in memory, with every table in it and
        // closed to writes: what follows a failed repair reads nothing, and a save says it failed.
        let empty = Store::open_in_memory()?.conn;
        empty.execute_batch("PRAGMA query_only = ON")?;
        self.conn = empty;
        let lost = Store::replace_damaged(&self.path);
        self.conn = Store::open(&self.path)?.conn;
        lost
    }

    /// Looks for damage among the prepared pictures and their index, and starts them afresh
    /// where there is some. Says whether it did. Nothing else in the store is touched.
    pub fn mend_artwork(&self) -> Result<bool> {
        match self.check(&["artwork"]) {
            Err(e) if e.is_corrupt() => self.reset_artwork().map(|()| true),
            _ => Ok(false),
        }
    }

    /// Empties the table of prepared pictures by making it anew, which a damaged page in it or
    /// in its index needs. The pictures are prepared again as they are wanted.
    fn reset_artwork(&self) -> Result<()> {
        // Dropping the table would free every page its damaged tree points to, and one of those
        // may belong to another table. Its entry is taken from the list of tables instead, and
        // its pages are left unused in the file.
        let removed = self.conn.execute_batch("PRAGMA writable_schema = ON; DELETE FROM sqlite_master WHERE tbl_name = 'artwork';");
        self.conn.execute_batch("PRAGMA writable_schema = RESET")?;
        removed?;
        self.conn.execute_batch(SCHEMA)?;
        Ok(())
    }

    /// Copies the rows of `table` that `old` can still read, and says whether that was all of them.
    /// Only a failure to write is an error.
    fn copy_table(&self, old: &Connection, table: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        // From one end up to the damage, then from the other end down to it.
        let whole = self.copy_rows(old, table, "ASC")? || {
            self.copy_rows(old, table, "DESC")?;
            false
        };
        tx.commit()?;
        Ok(whole)
    }

    fn copy_rows(&self, old: &Connection, table: &str, order: &str) -> Result<bool> {
        let Ok(mut read) = old.prepare(&format!("SELECT * FROM {table} NOT INDEXED ORDER BY rowid {order}")) else { return Ok(false) };
        // An older database may lack a column that a new one has.
        let columns: Vec<String> = read.column_names().map(str::to_string).collect();
        let places = vec!["?"; columns.len()].join(", ");
        let mut write = self.conn.prepare(&format!("INSERT OR IGNORE INTO {table}({}) VALUES ({places})", columns.join(", ")))?;
        let Ok(mut rows) = read.query([]) else { return Ok(false) };
        loop {
            let row = match rows.next() {
                Ok(Some(row)) => row,
                Ok(None) => return Ok(true),
                Err(_) => return Ok(false),
            };
            let values: rusqlite::Result<Vec<rusqlite::types::Value>> = (0..columns.len()).map(|i| row.get(i)).collect();
            let Ok(values) = values else { return Ok(false) };
            write.execute(rusqlite::params_from_iter(values))?;
        }
    }

    /// Moves the database at `path` and its journal files to `<path>.broken`, replacing an earlier
    /// copy, and returns where it went. The next `open` starts an empty database.
    pub fn set_aside(path: &Path) -> Result<PathBuf> {
        clear_rebuilt(path);
        Store::move_aside(path)
    }

    fn move_aside(path: &Path) -> Result<PathBuf> {
        let aside = with(path, ".broken");
        // An earlier copy goes first, whatever it is: a rename cannot replace a file with a directory.
        let _ = std::fs::remove_file(&aside);
        let _ = std::fs::remove_dir_all(&aside);
        for suffix in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(with(&aside, suffix));
        }
        std::fs::rename(path, &aside)?;
        for suffix in ["-wal", "-shm"] {
            let journal = with(path, suffix);
            if journal.exists() {
                std::fs::rename(&journal, with(&aside, suffix))?;
            }
        }
        Ok(aside)
    }

    pub fn open_in_memory() -> Result<Store> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        let store = Store {
            conn,
            path: PathBuf::from(":memory:"),
        };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        let current: i64 = self
            .meta("schema_version")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if current < 4 {
            // Prepared artwork changed (JPEGs at 2, the baked Stage vignette at 3, the lowered
            // Stage's light at 4); let it re-prepare.
            self.conn.execute("DELETE FROM artwork", [])?;
        }
        if current < 5 && !self.has_column("plugins", "last_success_ms")? {
            // A new database has the column already. In an older one, a refresh that left no
            // error was a successful one.
            self.conn.execute_batch(
                "ALTER TABLE plugins ADD COLUMN last_success_ms INTEGER;
                 UPDATE plugins SET last_success_ms = last_refresh_ms WHERE last_error IS NULL;",
            )?;
        }
        if current < SCHEMA_VERSION {
            self.set_meta("schema_version", &SCHEMA_VERSION.to_string())?;
        }
        Ok(())
    }

    fn has_column(&self, table: &str, column: &str) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
            params![table, column],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    pub fn db_bytes(&self) -> u64 {
        if self.path.as_os_str() == ":memory:" {
            return 0;
        }
        let mut total = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        for suffix in ["-wal", "-shm"] {
            let mut p = self.path.as_os_str().to_owned();
            p.push(suffix);
            total += std::fs::metadata(PathBuf::from(p)).map(|m| m.len()).unwrap_or(0);
        }
        total
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// The saved layout, or the default one when none is saved or it cannot be read.
    pub fn load_layout(&self) -> Result<Layout> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT json FROM layout WHERE id = 1", [], |r| r.get(0))
            .optional()?;
        let Some(json) = json else { return Ok(Layout::default()) };
        match serde_json::from_str(&json) {
            Ok(layout) => Ok(layout),
            Err(e) => {
                // Kept in meta so the next saved change does not lose it for good.
                tracing::warn!("stored layout is unreadable, using the default: {e}");
                let _ = self.set_meta("unreadable_layout", &json);
                Ok(Layout::default())
            }
        }
    }

    pub fn save_layout(&self, layout: &Layout) -> Result<()> {
        let json = serde_json::to_string(layout)?;
        self.conn.execute(
            "INSERT INTO layout(id, json) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET json = excluded.json",
            params![json],
        )?;
        Ok(())
    }

    pub fn replace_items(&mut self, source: &str, items: &[Item], now_ms: i64) -> Result<()> {
        let rows = encode_items(items)?;
        self.replace_items_encoded(source, &rows, now_ms)
    }

    /// As `replace_items`, with the JSON already encoded so the encoding happens before the store's
    /// lock is taken.
    pub fn replace_items_encoded(&mut self, source: &str, rows: &[EncodedItem], now_ms: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM items WHERE source = ?1", params![source])?;
        {
            // A repeated id keeps its first row rather than failing the whole write.
            let mut stmt = tx.prepare_cached(
                "INSERT INTO items(id, source, kind, json, updated_ms) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(id) DO NOTHING",
            )?;
            for r in rows {
                stmt.execute(params![r.id, source, r.kind, r.json, now_ms])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// As `upsert_items` for rows of one source, with the JSON already encoded.
    pub fn upsert_items_encoded(&mut self, source: &str, rows: &[EncodedItem], now_ms: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO items(id, source, kind, json, updated_ms) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET source = excluded.source, kind = excluded.kind, json = excluded.json, updated_ms = excluded.updated_ms",
            )?;
            for r in rows {
                stmt.execute(params![r.id, source, r.kind, r.json, now_ms])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Insert or update items without touching the rest of their source.
    pub fn upsert_items(&mut self, items: &[Item], now_ms: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO items(id, source, kind, json, updated_ms) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET source = excluded.source, kind = excluded.kind, json = excluded.json, updated_ms = excluded.updated_ms",
            )?;
            for it in items {
                stmt.execute(params![
                    it.id,
                    it.source,
                    format!("{:?}", it.kind),
                    serde_json::to_string(it)?,
                    now_ms
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Keep only the `keep` most recently updated items of a source, and each owner's own latest
    /// `per_owner` besides; returns the ids removed.
    pub fn prune_source(&mut self, source: &str, keep: usize, per_owner: usize) -> Result<Vec<String>> {
        #[derive(serde::Deserialize)]
        struct Owned {
            owner: Option<String>,
        }
        let mut removed = Vec::new();
        {
            let mut stmt = self.conn.prepare("SELECT id, json FROM items WHERE source = ?1 ORDER BY updated_ms DESC")?;
            let rows = stmt.query_map(params![source], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut of_owner: HashMap<Option<String>, usize> = HashMap::new();
            for (place, row) in rows.enumerate() {
                let (id, json) = row?;
                let owner = serde_json::from_str::<Owned>(&json).ok().and_then(|o| o.owner);
                let own = of_owner.entry(owner).or_default();
                *own += 1;
                if place >= keep && *own > per_owner {
                    removed.push(id);
                }
            }
        }
        self.remove_items(&removed)?;
        Ok(removed)
    }

    pub fn remove_items(&mut self, ids: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached("DELETE FROM items WHERE id = ?1")?;
            for id in ids {
                stmt.execute(params![id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Every stored item this build can read. A row it cannot read, such as one a newer version
    /// wrote, is skipped rather than failing the load.
    pub fn load_items(&self) -> Result<Vec<Item>> {
        let mut stmt = self.conn.prepare("SELECT id, json FROM items")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        let mut unreadable = 0;
        for row in rows {
            let (id, json) = row?;
            match serde_json::from_str(&json) {
                Ok(item) => out.push(item),
                Err(e) => {
                    unreadable += 1;
                    if unreadable == 1 {
                        tracing::warn!("stored item {id} is unreadable: {e}");
                    }
                }
            }
        }
        if unreadable > 1 {
            tracing::warn!("{unreadable} stored items were unreadable and skipped");
        }
        Ok(out)
    }

    /// Record when apps were last used. A use newer than the one stored also counts towards the
    /// app's habit at `local_hour(ms)`; each package and hour counted is returned.
    pub fn set_usage(&mut self, usage: &[(String, i64)], local_hour: impl Fn(i64) -> u32) -> Result<Vec<(String, u32)>> {
        let tx = self.conn.transaction()?;
        let mut counted = Vec::new();
        {
            let mut prev = tx.prepare("SELECT last_used_ms FROM app_usage WHERE package = ?1")?;
            let mut stmt = tx.prepare(UPSERT_USAGE)?;
            let mut habit = tx.prepare(
                "INSERT INTO usage_hours(package, hour, count) VALUES (?1, ?2, 1)
                 ON CONFLICT(package, hour) DO UPDATE SET count = count + 1",
            )?;
            for (pkg, ms) in usage {
                let before: Option<i64> = prev.query_row(params![pkg], |r| r.get(0)).optional()?;
                // Uses less than ten minutes apart are one sitting, not two.
                if before.is_none_or(|b| *ms > b + 600_000) {
                    let hour = local_hour(*ms) % 24;
                    habit.execute(params![pkg, hour])?;
                    counted.push((pkg.clone(), hour));
                }
                stmt.execute(params![pkg, ms])?;
            }
        }
        tx.commit()?;
        Ok(counted)
    }

    /// Record when apps were last used without counting towards their habits, for a use that
    /// carries on one already counted.
    pub fn touch_usage(&mut self, usage: &[(String, i64)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(UPSERT_USAGE)?;
            for (pkg, ms) in usage {
                stmt.execute(params![pkg, ms])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// How many times each app was opened in each local hour.
    pub fn load_habits(&self) -> Result<std::collections::HashMap<String, [u32; 24]>> {
        let mut stmt = self.conn.prepare("SELECT package, hour, count FROM usage_hours")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
        let mut out: std::collections::HashMap<String, [u32; 24]> = std::collections::HashMap::new();
        for r in rows {
            let (pkg, hour, count) = r?;
            if (0..24).contains(&hour) {
                out.entry(pkg).or_insert([0; 24])[hour as usize] = count.max(0) as u32;
            }
        }
        Ok(out)
    }

    pub fn load_usage(&self) -> Result<Vec<(String, i64)>> {
        let mut stmt = self.conn.prepare("SELECT package, last_used_ms FROM app_usage")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Remembers when a channel was opened, by its item id, and lets go of the oldest past
    /// [`MAX_CHANNELS_OPENED`].
    pub fn set_channel_opened(&self, id: &str, opened_ms: i64) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO channels_opened(id, opened_ms) VALUES (?1, ?2)", params![id, opened_ms])?;
        self.conn.execute(
            "DELETE FROM channels_opened WHERE id NOT IN (SELECT id FROM channels_opened ORDER BY opened_ms DESC LIMIT ?1)",
            params![MAX_CHANNELS_OPENED],
        )?;
        Ok(())
    }

    pub fn load_channels_opened(&self) -> Result<Vec<(String, i64)>> {
        let mut stmt = self.conn.prepare("SELECT id, opened_ms FROM channels_opened")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The newest time noted for an app's use or a channel's opening that is later than `after_ms`.
    pub fn newest_time_after(&self, after_ms: i64) -> Result<Option<i64>> {
        let mut newest = None;
        for (table, _, time) in TIMES_NOTED {
            let found: Option<i64> = self.conn.query_row(&format!("SELECT MAX({time}) FROM {table} WHERE {time} > ?1"), params![after_ms], |r| r.get(0))?;
            newest = newest.max(found);
        }
        Ok(newest)
    }

    /// Moves every app use and channel opening noted later than `after_ms` back by one amount,
    /// so that the newest of them lands just before `to_ms`. Their order and the time between
    /// them stay, and none lands on or before a time noted earlier than `to_ms`.
    pub fn pull_back_times(&mut self, after_ms: i64, to_ms: i64) -> Result<TimesMoved> {
        let Some(newest) = self.newest_time_after(after_ms)? else { return Ok(TimesMoved::default()) };
        let back = newest - (to_ms - 1);
        let tx = self.conn.transaction()?;
        let mut moved = [Vec::new(), Vec::new()];
        for ((table, key, time), moved) in TIMES_NOTED.into_iter().zip(&mut moved) {
            let below: Option<i64> = tx.query_row(&format!("SELECT MAX({time}) FROM {table} WHERE {time} < ?1"), params![to_ms], |r| r.get(0))?;
            let ahead: Vec<(String, i64)> = {
                let mut stmt = tx.prepare(&format!("SELECT {key}, {time} FROM {table} WHERE {time} > ?1 ORDER BY {time}, {key}"))?;
                let rows = stmt.query_map(params![after_ms], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            let mut write = tx.prepare(&format!("UPDATE {table} SET {time} = ?2 WHERE {key} = ?1"))?;
            // The last one moved, as it was and as it is. Two noted at one time stay at one time.
            let mut last: Option<(i64, i64)> = None;
            for (name, was) in ahead {
                let at = match last {
                    Some((before, at)) if before == was => at,
                    Some((_, at)) => (was - back).max(at + 1),
                    None => below.map_or(was - back, |below| (was - back).max(below + 1)),
                };
                write.execute(params![name, at])?;
                last = Some((was, at));
                moved.push((name, at));
            }
        }
        tx.commit()?;
        let [apps, channels] = moved;
        Ok(TimesMoved { apps, channels })
    }

    /// The remembered result for a source as stored, unparsed: a prepared picture's JSON, or
    /// `null` for a source that could not be prepared.
    pub fn artwork_cached_json(&self, src_path: &str, src_len: u64, src_mtime_ms: i64) -> Result<Option<String>> {
        let mut stmt = self.conn.prepare_cached("SELECT src_len, src_mtime_ms, out_json FROM artwork WHERE src_path = ?1")?;
        let row: Option<(i64, i64, String)> = stmt
            .query_row(params![src_path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        Ok(row.filter(|(len, mtime, _)| *len == src_len as i64 && *mtime == src_mtime_ms).map(|(_, _, json)| json))
    }

    /// Every remembered artwork row, as its source key and JSON.
    pub fn artwork_rows(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT src_path, out_json FROM artwork")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn artwork_forget(&mut self, keys: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached("DELETE FROM artwork WHERE src_path = ?1")?;
            for k in keys {
                stmt.execute(params![k])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Remember several prepared pictures in one transaction: (source path key, length, mtime, JSON).
    pub fn artwork_put_many(&self, rows: &[(String, u64, i64, String)]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO artwork(src_path, src_len, src_mtime_ms, out_json) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(src_path) DO UPDATE SET src_len = excluded.src_len, src_mtime_ms = excluded.src_mtime_ms, out_json = excluded.out_json",
            )?;
            for (path, len, mtime, json) in rows {
                stmt.execute(params![path, *len as i64, mtime, json])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn plugin_upsert(&self, row: &PluginRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO plugins(id, manifest, publisher, enabled, built_in, installed_ms, last_refresh_ms, last_error, last_success_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET manifest = excluded.manifest, publisher = excluded.publisher, built_in = excluded.built_in,
             last_refresh_ms = NULL, last_error = NULL, last_success_ms = NULL",
            params![row.id, row.manifest_json, row.publisher, row.enabled as i64, row.built_in as i64, row.installed_ms, row.last_refresh_ms, row.last_error, row.last_success_ms],
        )?;
        Ok(())
    }

    pub fn plugins(&self) -> Result<Vec<PluginRow>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {PLUGIN_COLUMNS} FROM plugins ORDER BY installed_ms"))?;
        let rows = stmt.query_map([], plugin_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// One installed plugin, or none under that id.
    pub fn plugin(&self, id: &str) -> Result<Option<PluginRow>> {
        Ok(self.conn.query_row(&format!("SELECT {PLUGIN_COLUMNS} FROM plugins WHERE id = ?1"), params![id], plugin_row).optional()?)
    }

    /// How every installed plugin's refreshes stand, read without the manifests.
    pub fn plugin_refreshes(&self) -> Result<Vec<PluginRefresh>> {
        let mut stmt = self.conn.prepare_cached("SELECT id, enabled, last_refresh_ms, last_error, last_success_ms FROM plugins ORDER BY installed_ms")?;
        let rows = stmt.query_map([], |r| {
            Ok(PluginRefresh { id: r.get(0)?, enabled: r.get::<_, i64>(1)? != 0, last_refresh_ms: r.get(2)?, last_error: r.get(3)?, last_success_ms: r.get(4)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// When the plugin's last refresh that worked finished.
    pub fn plugin_last_success(&self, id: &str) -> Result<Option<i64>> {
        let mut stmt = self.conn.prepare_cached("SELECT last_success_ms FROM plugins WHERE id = ?1")?;
        Ok(stmt.query_row(params![id], |r| r.get::<_, Option<i64>>(0)).optional()?.flatten())
    }

    pub fn plugin_remove(&mut self, id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM plugins WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM plugin_kv WHERE plugin = ?1", params![id])?;
        tx.execute("DELETE FROM plugin_settings WHERE plugin = ?1", params![id])?;
        tx.execute("DELETE FROM items WHERE source = ?1", params![format!("plugin:{id}")])?;
        let prefix = format!("plugin:{id}:");
        tx.execute("DELETE FROM channels_opened WHERE substr(id, 1, length(?1)) = ?1", params![prefix])?;
        tx.commit()?;
        Ok(())
    }

    pub fn plugin_set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.conn.execute("UPDATE plugins SET enabled = ?2 WHERE id = ?1", params![id, enabled as i64])?;
        Ok(())
    }

    /// Record a finished refresh; only one without an error moves `last_success_ms`.
    pub fn plugin_set_refresh(&self, id: &str, at_ms: i64, error: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE plugins SET last_refresh_ms = ?2, last_error = ?3,
             last_success_ms = CASE WHEN ?3 IS NULL THEN ?2 ELSE last_success_ms END WHERE id = ?1",
            params![id, at_ms, error],
        )?;
        Ok(())
    }

    pub fn plugin_kv_get(&self, plugin: &str, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM plugin_kv WHERE plugin = ?1 AND key = ?2", params![plugin, key], |r| r.get(0))
            .optional()?)
    }

    /// Stores `value` under `key`. Returns false, storing nothing, when `key` is new and the
    /// plugin already has `max_keys` keys.
    pub fn plugin_kv_set(&self, plugin: &str, key: &str, value: &[u8], max_keys: usize) -> Result<bool> {
        let count: i64 = self.conn.query_row("SELECT COUNT(*) FROM plugin_kv WHERE plugin = ?1", params![plugin], |r| r.get(0))?;
        let exists: bool = self
            .conn
            .query_row("SELECT 1 FROM plugin_kv WHERE plugin = ?1 AND key = ?2", params![plugin, key], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists && count as usize >= max_keys {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO plugin_kv(plugin, key, value) VALUES (?1, ?2, ?3) ON CONFLICT(plugin, key) DO UPDATE SET value = excluded.value",
            params![plugin, key, value],
        )?;
        Ok(true)
    }

    pub fn plugin_kv_delete(&self, plugin: &str, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM plugin_kv WHERE plugin = ?1 AND key = ?2", params![plugin, key])?;
        Ok(())
    }

    /// Deletes what `plugin` keeps under each of `keys`, all of them or none.
    pub fn plugin_kv_forget(&mut self, plugin: &str, keys: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for key in keys {
            tx.execute("DELETE FROM plugin_kv WHERE plugin = ?1 AND key = ?2", params![plugin, key])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether `plugin` has a value under any of `keys`. An empty value is the same as none.
    pub fn plugin_kv_holds_any(&self, plugin: &str, keys: &[String]) -> Result<bool> {
        if keys.is_empty() {
            return Ok(false);
        }
        let places = vec!["?"; keys.len()].join(", ");
        let sql = format!("SELECT 1 FROM plugin_kv WHERE plugin = ? AND key IN ({places}) AND length(value) > 0 LIMIT 1");
        let named = std::iter::once(plugin).chain(keys.iter().map(String::as_str));
        Ok(self.conn.prepare_cached(&sql)?.exists(rusqlite::params_from_iter(named))?)
    }

    pub fn plugin_setting(&self, plugin: &str, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM plugin_settings WHERE plugin = ?1 AND key = ?2", params![plugin, key], |r| r.get(0))
            .optional()?)
    }

    pub fn plugin_settings(&self, plugin: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM plugin_settings WHERE plugin = ?1")?;
        let rows = stmt.query_map(params![plugin], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn plugin_setting_set(&self, plugin: &str, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => {
                self.conn.execute(
                    "INSERT INTO plugin_settings(plugin, key, value) VALUES (?1, ?2, ?3) ON CONFLICT(plugin, key) DO UPDATE SET value = excluded.value",
                    params![plugin, key, v],
                )?;
            }
            None => {
                self.conn.execute("DELETE FROM plugin_settings WHERE plugin = ?1 AND key = ?2", params![plugin, key])?;
            }
        }
        Ok(())
    }

    pub fn save_snapshot(&self, revision: u64, json: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO snapshot(id, revision, json) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET revision = excluded.revision, json = excluded.json",
            params![revision as i64, json],
        )?;
        Ok(())
    }

    pub fn load_snapshot(&self) -> Result<Option<(u64, String)>> {
        Ok(self
            .conn
            .query_row("SELECT revision, json FROM snapshot WHERE id = 1", [], |r| {
                Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?))
            })
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lounge_graph::Item;

    /// A database with some of everything in it.
    fn filled(dir: &Path) -> PathBuf {
        let path = dir.join("lounge.db");
        let mut s = Store::open(&path).unwrap();
        let mut l = Layout::default();
        l.pinned_apps.push("com.netflix.ninja".into());
        s.save_layout(&l).unwrap();
        s.set_meta("kids_code", "1234").unwrap();
        s.plugin_setting_set("jellyfin", "server", Some("http://nas:8096")).unwrap();
        let items: Vec<EncodedItem> = (0..400).map(|i| EncodedItem { id: format!("i{i:03}"), kind: "Movie".into(), json: "x".repeat(300) }).collect();
        s.replace_items_encoded("a", &items, 1).unwrap();
        s.save_snapshot(7, &"y".repeat(20_000)).unwrap();
        let pictures: Vec<_> = (0..400).map(|i| (format!("/data/pictures/p{i:03}.png#wide"), 100, 1, "z".repeat(200))).collect();
        s.artwork_put_many(&pictures).unwrap();
        s.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        path
    }

    /// The page a table or an index starts on, counted from nothing.
    fn first_page(path: &Path, name: &str) -> usize {
        let db = Connection::open(path).unwrap();
        db.query_row("SELECT rootpage FROM sqlite_master WHERE name = ?1", [name], |r| r.get::<_, i64>(0)).unwrap() as usize - 1
    }

    /// A database with some of everything, and the page a table starts on spoilt.
    fn damaged(dir: &Path, table: &str) -> PathBuf {
        let path = filled(dir);
        let root = first_page(&path, table);
        let mut bytes = std::fs::read(&path).unwrap();
        let size = u16::from_be_bytes([bytes[16], bytes[17]]) as usize;
        // The items fill many pages, so one that holds some of their rows is spoilt.
        let page = if table == "items" { bytes.windows(10).position(|w| w == b"i200aMovie").unwrap() / size } else { root };
        bytes[page * size..(page + 1) * size].fill(0x5a);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_damaged_page_costs_only_what_was_on_it() {
        for table in ["snapshot", "items", "layout"] {
            let dir = tempfile::tempdir().unwrap();
            let path = damaged(dir.path(), table);
            let spoilt = Store::open(&path).unwrap();
            assert_eq!(spoilt.check(&["layout"]).is_err(), table == "layout");
            let fails = match table {
                "snapshot" => spoilt.load_snapshot().err(),
                "items" => spoilt.load_items().err(),
                _ => spoilt.load_layout().err(),
            };
            assert!(fails.unwrap().is_corrupt(), "{table}");
            drop(spoilt);
            assert_eq!(Store::rebuild(&path).unwrap(), table == "layout", "{table}");
            let s = Store::open(&path).unwrap();
            assert_eq!(s.meta("kids_code").unwrap().as_deref(), Some("1234"), "{table}");
            assert_eq!(s.plugin_setting("jellyfin", "server").unwrap().as_deref(), Some("http://nas:8096"));
            assert_eq!(s.load_layout().unwrap().pinned_apps.is_empty(), table == "layout");
            assert_eq!(s.load_snapshot().unwrap().is_some(), table != "snapshot");
            let items: i64 = s.conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0)).unwrap();
            // The rows on both sides of the damage are kept.
            assert!(if table == "items" { (350..400).contains(&items) } else { items == 400 }, "{table}: {items}");
            assert!(s.conn.query_row("SELECT 1 FROM items WHERE id = 'i399'", [], |_| Ok(())).is_ok());
            assert!(dir.path().join("lounge.db.broken").exists() && !dir.path().join("lounge.rebuilt").exists());
        }
    }

    #[test]
    fn damaged_pictures_start_afresh_with_the_rest_as_it_was() {
        for part in ["artwork", "sqlite_autoindex_artwork_1"] {
            let dir = tempfile::tempdir().unwrap();
            let s = Store::open(&damaged(dir.path(), part)).unwrap();
            assert!(s.check(&["artwork"]).is_err_and(|e| e.is_corrupt()), "{part}");
            assert!(s.mend_artwork().unwrap(), "{part}");
            s.check(&["artwork", "meta", "layout", "items"]).unwrap();
            assert!(s.artwork_rows().unwrap().is_empty(), "{part}");
            s.artwork_put_many(&[("x.png".to_string(), 100, 1, "[]".to_string())]).unwrap();
            assert_eq!(s.artwork_cached_json("x.png", 100, 1).unwrap().as_deref(), Some("[]"), "{part}");
            assert_eq!(s.meta("kids_code").unwrap().as_deref(), Some("1234"), "{part}");
            assert_eq!(s.conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get::<_, i64>(0)).unwrap(), 400, "{part}");
        }
    }

    #[test]
    fn sound_pictures_are_left_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        // Damage elsewhere is not the pictures' to mend.
        for path in [filled(&dir.path().join("sound")), damaged(&dir.path().join("items"), "items")] {
            let s = Store::open(&path).unwrap();
            assert!(!s.mend_artwork().unwrap());
            assert_eq!(s.artwork_rows().unwrap().len(), 400);
        }
    }

    #[test]
    fn damaged_pictures_that_point_into_another_table_leave_it_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = filled(dir.path());
        let (pictures, settings) = (first_page(&path, "artwork"), first_page(&path, "plugin_settings"));
        // The last branch of the pictures' tree is made to lead to the page that holds the settings.
        let mut bytes = std::fs::read(&path).unwrap();
        let size = u16::from_be_bytes([bytes[16], bytes[17]]) as usize;
        let top = pictures * size;
        assert_eq!(bytes[top], 5, "the pictures fill more than one page");
        bytes[top + 8..top + 12].copy_from_slice(&(settings as u32 + 1).to_be_bytes());
        std::fs::write(&path, bytes).unwrap();

        let s = Store::open(&path).unwrap();
        assert!(s.check(&["artwork"]).is_err_and(|e| e.is_corrupt()));
        s.check(&["plugin_settings"]).unwrap();
        assert!(s.mend_artwork().unwrap());
        let again: Vec<_> = (0..400).map(|i| (format!("/data/pictures/q{i:03}.png#wide"), 100, 1, "z".repeat(200))).collect();
        s.artwork_put_many(&again).unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        s.check(&["artwork", "plugin_settings", "meta", "layout", "items"]).unwrap();
        assert_eq!(s.plugin_setting("jellyfin", "server").unwrap().as_deref(), Some("http://nas:8096"));
        assert_eq!(s.artwork_rows().unwrap().len(), 400);
    }

    #[test]
    fn a_store_in_use_is_rebuilt_and_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&damaged(dir.path(), "items")).unwrap();
        assert!(!s.rebuild_in_place().unwrap());
        s.set_meta("after", "1").unwrap();
        drop(s);
        let s = Store::open(&dir.path().join("lounge.db")).unwrap();
        assert_eq!((s.meta("after").unwrap().as_deref(), s.meta("kids_code").unwrap().as_deref()), (Some("1"), Some("1234")));
    }

    #[test]
    fn a_store_in_use_that_cannot_be_rebuilt_starts_empty_and_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = damaged(dir.path(), "items");
        // A column this version does not know has no place in the new database.
        Connection::open(&path).unwrap().execute("ALTER TABLE plugins ADD COLUMN later TEXT", []).unwrap();
        assert!(Store::rebuild(&path).is_err_and(|e| !e.is_disk_full()));
        let mut s = Store::open(&path).unwrap();
        assert!(s.rebuild_in_place().unwrap());
        s.set_meta("after", "1").unwrap();
        s.load_items().unwrap();
        drop(s);
        assert_eq!(Store::open(&path).unwrap().meta("after").unwrap().as_deref(), Some("1"));
        assert!(dir.path().join("lounge.db.broken").exists());
    }

    #[test]
    fn a_check_finds_damage_in_a_table_or_its_index() {
        for name in ["plugin_settings", "sqlite_autoindex_plugin_settings_1"] {
            let dir = tempfile::tempdir().unwrap();
            let path = damaged(dir.path(), name);
            let s = Store::open(&path).unwrap();
            assert!(s.check(&["meta", "layout"]).is_ok());
            assert!(s.check(&["meta", "plugin_settings"]).unwrap_err().is_corrupt(), "{name}");
            drop(s);
            // The rows are whole when only the index is damaged.
            assert_eq!(Store::rebuild(&path).unwrap(), name == "plugin_settings");
            let s = Store::open(&path).unwrap();
            s.check(&["plugin_settings"]).unwrap();
            assert_eq!(s.plugin_setting("jellyfin", "server").unwrap().is_some(), name != "plugin_settings");
        }
    }

    #[test]
    fn a_rebuilt_database_is_found_after_the_power_went() {
        let dir = tempfile::tempdir().unwrap();
        let path = damaged(dir.path(), "items");
        Store::rebuild(&path).unwrap();
        std::fs::rename(&path, rebuilt(&path)).unwrap();
        std::fs::write(with(&path, "-wal"), "old").unwrap();
        assert!(!path.exists() && Store::exists(&path));
        assert_eq!(Store::open(&path).unwrap().meta("kids_code").unwrap().as_deref(), Some("1234"));
        // Setting the database aside asks for an empty one, so a copy half made is not found.
        std::fs::write(rebuilt(&path), "half").unwrap();
        Store::set_aside(&path).unwrap();
        assert_eq!(Store::open(&path).unwrap().meta("kids_code").unwrap(), None);
    }

    #[test]
    fn a_copy_that_cannot_be_made_leaves_the_damaged_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = damaged(dir.path(), "items");
        // A folder in the way stands in for a TV with no room for one more file.
        std::fs::create_dir(rebuilt(&path)).unwrap();
        assert!(Store::rebuild(&path).unwrap_err().is_disk_full());
        assert!(path.exists() && !dir.path().join("lounge.db.broken").exists());
    }

    #[test]
    fn a_store_that_could_not_be_mended_refuses_what_it_cannot_keep() {
        let dir = tempfile::tempdir().unwrap();
        let path = damaged(dir.path(), "items");
        let mut s = Store::open(&path).unwrap();
        // The file has become one that will not open, and there is no room to copy it.
        std::fs::write(&path, vec![0x5a; 8192]).unwrap();
        for suffix in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(with(&path, suffix));
        }
        std::fs::create_dir(rebuilt(&path)).unwrap();
        assert!(s.rebuild_in_place().is_err());
        assert_eq!(s.meta("kids_code").unwrap(), None);
        assert!(s.set_meta("after", "1").is_err());
        assert!(s.plugin_setting_set("jellyfin", "server", Some("http://other")).is_err());
    }

    #[test]
    fn a_file_that_is_no_database_leaves_nothing_to_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lounge.db");
        std::fs::write(&path, vec![0x5a; 8192]).unwrap();
        assert!(Store::rebuild(&path).unwrap());
        assert!(Store::open(&path).unwrap().plugins().unwrap().is_empty());
    }

    #[test]
    fn layout_roundtrip() {
        let s = Store::open_in_memory().unwrap();
        let mut l = Layout::default();
        l.pinned_apps.push("com.netflix.ninja".into());
        l.hidden.insert("app:x".into());
        s.save_layout(&l).unwrap();
        assert_eq!(s.load_layout().unwrap(), l);
    }

    #[test]
    fn an_unreadable_layout_falls_back_and_is_kept() {
        let s = Store::open_in_memory().unwrap();
        s.conn.execute("INSERT INTO layout(id, json) VALUES (1, '{\"hidden\": 3}')", []).unwrap();
        assert_eq!(s.load_layout().unwrap(), Layout::default());
        assert_eq!(s.meta("unreadable_layout").unwrap().as_deref(), Some("{\"hidden\": 3}"));
    }

    #[test]
    fn a_file_that_is_not_a_database_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lounge.db");
        std::fs::write(&path, vec![0x5a; 8192]).unwrap();
        let err = Store::open(&path).err().expect("a file of noise must not open");
        assert!(err.is_corrupt(), "{err}");
        assert_eq!(Store::set_aside(&path).unwrap(), dir.path().join("lounge.db.broken"));
        assert!(!path.exists());
        let s = Store::open(&path).unwrap();
        assert_eq!(s.load_layout().unwrap(), Layout::default());
    }

    #[test]
    fn a_full_disk_is_not_a_corrupt_database() {
        let s = Store::open_in_memory().unwrap();
        let pages: i64 = s.conn.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
        s.conn.execute_batch(&format!("PRAGMA max_page_count = {pages}")).unwrap();
        let err = s.save_snapshot(1, &"x".repeat(100_000)).unwrap_err();
        assert!(err.is_disk_full() && !err.is_corrupt(), "{err}");
        assert!(StoreError::Io(std::io::ErrorKind::StorageFull.into()).is_disk_full());
        assert!(!StoreError::Io(std::io::ErrorKind::PermissionDenied.into()).is_disk_full());
    }

    #[test]
    fn setting_aside_takes_the_journal_and_replaces_an_earlier_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name);
        for name in ["lounge.db", "lounge.db-wal", "lounge.db.broken", "lounge.db.broken-shm"] {
            std::fs::write(file(name), name).unwrap();
        }
        Store::set_aside(&file("lounge.db")).unwrap();
        assert_eq!(std::fs::read_to_string(file("lounge.db.broken")).unwrap(), "lounge.db");
        assert_eq!(std::fs::read_to_string(file("lounge.db.broken-wal")).unwrap(), "lounge.db-wal");
        assert!(!file("lounge.db.broken-shm").exists());
        assert!(!file("lounge.db").exists() && !file("lounge.db-wal").exists());
    }

    #[test]
    fn setting_aside_replaces_an_earlier_copy_of_another_kind() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("lounge.db")).unwrap();
        std::fs::write(dir.path().join("lounge.db.broken"), b"older").unwrap();
        Store::set_aside(&dir.path().join("lounge.db")).unwrap();
        assert!(dir.path().join("lounge.db.broken").is_dir());
        assert!(Store::open(&dir.path().join("lounge.db")).is_ok());
    }

    #[test]
    fn items_replace_by_source() {
        let mut s = Store::open_in_memory().unwrap();
        s.replace_items("apps", &[Item::app("a", "A", "A"), Item::app("b", "B", "B")], 1)
            .unwrap();
        let mut c = Item::app("c", "C", "C");
        c.source = "tif".into();
        s.replace_items("tif", &[c], 1).unwrap();
        assert_eq!(s.load_items().unwrap().len(), 3);
        s.replace_items("apps", &[], 2).unwrap();
        let left = s.load_items().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].source, "tif");
    }

    #[test]
    fn upsert_and_prune_by_recency() {
        let mut s = Store::open_in_memory().unwrap();
        let mut items = Vec::new();
        for i in 0..5 {
            let mut it = Item::app(&format!("p{i}"), "A", "A");
            it.source = "sessions".into();
            items.push(it);
        }
        for (i, it) in items.iter().enumerate() {
            s.upsert_items(std::slice::from_ref(it), i as i64).unwrap();
        }
        let removed = s.prune_source("sessions", 2, 0).unwrap();
        assert_eq!(removed.len(), 3);
        let left: Vec<String> = s.load_items().unwrap().into_iter().map(|i| i.id).collect();
        assert!(left.contains(&"app:p4".to_string()) && left.contains(&"app:p3".to_string()));
    }

    #[test]
    fn one_busy_owner_does_not_push_out_the_others() {
        let mut s = Store::open_in_memory().unwrap();
        let mut put = |id: &str, owner: Option<&str>, at: i64| {
            let mut it = Item::app(id, "A", "A");
            it.source = "sessions".into();
            it.owner = owner.map(str::to_string);
            s.upsert_items(std::slice::from_ref(&it), at).unwrap();
        };
        put("film", Some("film.app"), 0);
        put("nameless", None, 1);
        for i in 0..6 {
            put(&format!("clip{i}"), Some("clips.app"), 10 + i);
        }
        let mut removed = s.prune_source("sessions", 3, 1).unwrap();
        removed.sort();
        assert_eq!(removed, ["app:clip0", "app:clip1", "app:clip2"]);
    }

    #[test]
    fn usage_keeps_max() {
        let mut s = Store::open_in_memory().unwrap();
        s.set_usage(&[("p".into(), 10)], |_| 0).unwrap();
        s.set_usage(&[("p".into(), 5)], |_| 0).unwrap();
        assert_eq!(s.load_usage().unwrap(), vec![("p".to_string(), 10)]);
    }

    #[test]
    fn habits_count_each_sitting_once() {
        let mut s = Store::open_in_memory().unwrap();
        let hour = |ms: i64| ((ms / 3_600_000) % 24) as u32;
        let nine = 21 * 3_600_000;
        assert_eq!(s.set_usage(&[("p".into(), nine)], hour).unwrap(), vec![("p".to_string(), 21)]);
        // The same sitting reported again, and a few minutes later, counts once.
        assert!(s.set_usage(&[("p".into(), nine)], hour).unwrap().is_empty());
        assert!(s.set_usage(&[("p".into(), nine + 300_000)], hour).unwrap().is_empty());
        s.set_usage(&[("p".into(), nine + 86_400_000)], hour).unwrap();
        assert_eq!(s.load_habits().unwrap()["p"][21], 2);
    }

    #[test]
    fn times_noted_while_the_clock_was_ahead_move_back_in_their_order() {
        let mut s = Store::open_in_memory().unwrap();
        let (day, now) = (86_400_000_i64, 1_800_000_000_000_i64);
        let ahead = now + 400 * day;
        // Two apps used before the clock went wrong, three while it was a year ahead, two of them at one moment.
        let uses = [("old", now - 30 * day), ("older", now - 60 * day), ("first", ahead), ("twin", ahead + 3_600_000), ("other", ahead + 3_600_000), ("last", ahead + 2 * day)];
        s.touch_usage(&uses.map(|(package, at)| (package.to_string(), at))).unwrap();
        s.set_channel_opened("news", now - 5 * day).unwrap();
        s.set_channel_opened("film", ahead + day).unwrap();
        assert_eq!(s.newest_time_after(now + 60_000).unwrap(), Some(ahead + 2 * day));
        assert_eq!(s.newest_time_after(ahead + 2 * day).unwrap(), None);

        let moved = s.pull_back_times(now + 60_000, now).unwrap();
        // The newest lands just before the clock's reading, and the others as long before it as they were.
        let back = ahead + 2 * day - (now - 1);
        assert_eq!(moved.apps, [("first".to_string(), ahead - back), ("other".to_string(), ahead + 3_600_000 - back), ("twin".to_string(), ahead + 3_600_000 - back), ("last".to_string(), now - 1)]);
        assert_eq!(moved.channels, [("film".to_string(), ahead + day - back)]);
        let mut usage = s.load_usage().unwrap();
        usage.sort_by_key(|(_, at)| *at);
        assert_eq!(usage.iter().map(|(package, _)| package.as_str()).filter(|p| !["twin", "other"].contains(p)).collect::<Vec<_>>(), ["older", "old", "first", "last"]);
        assert!(usage.iter().all(|(_, at)| *at < now));
        assert_eq!(s.newest_time_after(now + 60_000).unwrap(), None);
        // With nothing ahead, nothing moves.
        assert_eq!(s.pull_back_times(now + 60_000, now).unwrap(), TimesMoved::default());
        let mut again = s.load_usage().unwrap();
        again.sort_by_key(|(_, at)| *at);
        assert_eq!(again, usage);
    }

    #[test]
    fn a_time_moved_back_stays_after_every_time_noted_before_it() {
        let mut s = Store::open_in_memory().unwrap();
        let (day, now) = (86_400_000_i64, 1_800_000_000_000_i64);
        // The uses ahead span a week, and one noted three days ago is not among them.
        s.touch_usage(&[("before".to_string(), now - 3 * day), ("early".to_string(), now + 100 * day), ("mid".to_string(), now + 101 * day), ("late".to_string(), now + 107 * day)]).unwrap();
        let moved = s.pull_back_times(now + 60_000, now).unwrap();
        assert_eq!(moved.apps, [("early".to_string(), now - 3 * day + 1), ("mid".to_string(), now - 3 * day + 2), ("late".to_string(), now - 1)]);
        let at = |s: &Store, package: &str| s.load_usage().unwrap().into_iter().find(|(p, _)| p == package).unwrap().1;
        assert_eq!(at(&s, "before"), now - 3 * day);
        // One used since the clock was put right is left where it is, above them.
        s.touch_usage(&[("since".to_string(), now + 1_000), ("far".to_string(), now + 50 * day)]).unwrap();
        s.pull_back_times(now + 600_000, now).unwrap();
        assert_eq!(at(&s, "since"), now + 1_000);
        assert!(at(&s, "late") < at(&s, "far") && at(&s, "far") < at(&s, "since"));
    }

    #[test]
    fn a_repeated_id_does_not_fail_the_write() {
        let mut s = Store::open_in_memory().unwrap();
        let mut a = Item::app("a", "A", "First");
        a.source = "plugin:x".into();
        let mut b = a.clone();
        b.title = "Second".into();
        s.replace_items("plugin:x", &[a, b], 1).unwrap();
        let items = s.load_items().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "First");
    }

    #[test]
    fn unreadable_rows_are_skipped() {
        let mut s = Store::open_in_memory().unwrap();
        s.replace_items("apps", &[Item::app("a", "A", "A")], 1).unwrap();
        s.conn.execute("INSERT INTO items(id, source, kind, json, updated_ms) VALUES ('z', 'x', 'Future', '{\"kind\":\"Hologram\"}', 1)", []).unwrap();
        assert_eq!(s.load_items().unwrap().len(), 1);
    }

    #[test]
    fn artwork_cache_invalidates_on_change() {
        let s = Store::open_in_memory().unwrap();
        s.artwork_put_many(&[("x.png".to_string(), 100, 1, "[\"a\"]".to_string())]).unwrap();
        assert_eq!(s.artwork_cached_json("x.png", 100, 1).unwrap().as_deref(), Some("[\"a\"]"));
        assert!(s.artwork_cached_json("x.png", 101, 1).unwrap().is_none());
    }

    #[test]
    fn plugin_tables() {
        let mut s = Store::open_in_memory().unwrap();
        let row = PluginRow { id: "tv.lounge.iptv".into(), manifest_json: "{}".into(), publisher: "ab".into(), enabled: false, built_in: true, installed_ms: 1, last_refresh_ms: None, last_error: None, last_success_ms: None };
        s.plugin_upsert(&row).unwrap();
        s.plugin_set_enabled("tv.lounge.iptv", true).unwrap();
        s.plugin_setting_set("tv.lounge.iptv", "playlist_url", Some("http://x")).unwrap();
        s.plugin_kv_set("tv.lounge.iptv", "token", b"t", 8).unwrap();
        assert!(s.plugins().unwrap()[0].enabled);
        // One read by its id is the row the list has.
        s.plugin_upsert(&PluginRow { id: "tv.lounge.other".into(), installed_ms: 2, ..row.clone() }).unwrap();
        s.plugin_set_refresh("tv.lounge.iptv", 7, Some("no answer")).unwrap();
        let listed = s.plugins().unwrap();
        assert_eq!(listed.len(), 2);
        for one in &listed {
            assert_eq!(s.plugin(&one.id).unwrap().as_ref(), Some(one));
        }
        assert_eq!(s.plugin("tv.lounge.iptv").unwrap().unwrap().last_error.as_deref(), Some("no answer"));
        assert!(s.plugin("tv.lounge.none").unwrap().is_none());
        s.plugin_remove("tv.lounge.other").unwrap();
        // An update keeps the plugin's place among the others.
        s.plugin_upsert(&PluginRow { installed_ms: 99, ..row.clone() }).unwrap();
        assert_eq!(s.plugins().unwrap()[0].installed_ms, 1);
        assert_eq!(s.plugin_settings("tv.lounge.iptv").unwrap(), vec![("playlist_url".to_string(), "http://x".to_string())]);
        assert_eq!(s.plugin_kv_get("tv.lounge.iptv", "token").unwrap(), Some(b"t".to_vec()));
        let keys = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        assert!(s.plugin_kv_holds_any("tv.lounge.iptv", &keys(&["servers", "token"])).unwrap());
        assert!(!s.plugin_kv_holds_any("tv.lounge.iptv", &keys(&["servers"])).unwrap());
        assert!(!s.plugin_kv_holds_any("tv.lounge.iptv", &[]).unwrap());
        assert!(!s.plugin_kv_holds_any("tv.lounge.other", &keys(&["token"])).unwrap());
        s.plugin_kv_set("tv.lounge.iptv", "servers", b"", 8).unwrap();
        assert!(!s.plugin_kv_holds_any("tv.lounge.iptv", &keys(&["servers"])).unwrap());
        s.plugin_kv_set("tv.lounge.iptv", "servers", b"s", 8).unwrap();
        s.plugin_kv_set("tv.lounge.iptv", "cache", b"c", 8).unwrap();
        s.plugin_kv_forget("tv.lounge.iptv", &keys(&["servers", "token", "never"])).unwrap();
        assert!(!s.plugin_kv_holds_any("tv.lounge.iptv", &keys(&["servers", "token"])).unwrap());
        assert_eq!(s.plugin_kv_get("tv.lounge.iptv", "cache").unwrap(), Some(b"c".to_vec()));
        s.plugin_kv_set("tv.lounge.iptv", "token", b"t", 8).unwrap();
        s.plugin_remove("tv.lounge.iptv").unwrap();
        assert!(s.plugins().unwrap().is_empty());
        assert!(s.plugin_kv_get("tv.lounge.iptv", "token").unwrap().is_none());
    }

    #[test]
    fn a_full_plugin_store_refuses_a_new_key() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..256 {
            assert!(s.plugin_kv_set("p", &format!("k{i}"), b"v", 256).unwrap());
        }
        assert!(!s.plugin_kv_set("p", "k256", b"v", 256).unwrap());
        assert!(s.plugin_kv_get("p", "k256").unwrap().is_none());
        assert!(s.plugin_kv_set("p", "k0", b"changed", 256).unwrap());
        assert_eq!(s.plugin_kv_get("p", "k0").unwrap(), Some(b"changed".to_vec()));
        assert!(s.plugin_kv_set("other", "k256", b"v", 256).unwrap());
    }

    #[test]
    fn a_failed_refresh_keeps_the_last_success() {
        let s = Store::open_in_memory().unwrap();
        let row = PluginRow { id: "p".into(), manifest_json: "{}".into(), publisher: "ab".into(), enabled: true, built_in: false, installed_ms: 1, last_refresh_ms: None, last_error: None, last_success_ms: None };
        s.plugin_upsert(&row).unwrap();
        s.plugin_set_refresh("p", 10, None).unwrap();
        s.plugin_set_refresh("p", 20, Some("offline")).unwrap();
        let got = &s.plugins().unwrap()[0];
        assert_eq!((got.last_refresh_ms, got.last_success_ms), (Some(20), Some(10)));
        assert_eq!(got.last_error.as_deref(), Some("offline"));
        s.plugin_set_refresh("p", 30, None).unwrap();
        let got = &s.plugins().unwrap()[0];
        assert_eq!((got.last_refresh_ms, got.last_success_ms, got.last_error.as_deref()), (Some(30), Some(30), None));
    }

    #[test]
    fn how_refreshes_stand_reads_the_same_without_the_manifests() {
        let s = Store::open_in_memory().unwrap();
        let row = PluginRow { id: "late".into(), manifest_json: "{}".into(), publisher: "ab".into(), enabled: true, built_in: false, installed_ms: 2, last_refresh_ms: None, last_error: None, last_success_ms: None };
        s.plugin_upsert(&row).unwrap();
        s.plugin_upsert(&PluginRow { id: "early".into(), enabled: false, installed_ms: 1, ..row.clone() }).unwrap();
        s.plugin_upsert(&PluginRow { id: "new".into(), installed_ms: 3, ..row }).unwrap();
        s.plugin_set_refresh("late", 10, None).unwrap();
        s.plugin_set_refresh("late", 20, Some("offline")).unwrap();
        s.plugin_set_refresh("early", 30, None).unwrap();
        let whole: Vec<PluginRefresh> = s
            .plugins()
            .unwrap()
            .into_iter()
            .map(|r| PluginRefresh { id: r.id, enabled: r.enabled, last_refresh_ms: r.last_refresh_ms, last_error: r.last_error, last_success_ms: r.last_success_ms })
            .collect();
        assert_eq!(s.plugin_refreshes().unwrap(), whole);
        assert_eq!(whole.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["early", "late", "new"]);
        assert_eq!((whole[1].enabled, whole[1].last_refresh_ms, whole[1].last_error.as_deref(), whole[1].last_success_ms), (true, Some(20), Some("offline"), Some(10)));
        assert_eq!([s.plugin_last_success("late").unwrap(), s.plugin_last_success("new").unwrap(), s.plugin_last_success("gone").unwrap()], [Some(10), None, None]);
    }

    #[test]
    fn an_older_database_gains_the_last_success() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lounge.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta VALUES ('schema_version', '4');
                 CREATE TABLE plugins (id TEXT PRIMARY KEY, manifest TEXT NOT NULL, publisher TEXT NOT NULL,
                     enabled INTEGER NOT NULL DEFAULT 0, built_in INTEGER NOT NULL DEFAULT 0,
                     installed_ms INTEGER NOT NULL, last_refresh_ms INTEGER, last_error TEXT);
                 INSERT INTO plugins VALUES ('ok', '{}', 'ab', 1, 0, 1, 10, NULL);
                 INSERT INTO plugins VALUES ('failed', '{}', 'ab', 1, 0, 2, 20, 'offline');",
            )
            .unwrap();
        }
        let s = Store::open(&path).unwrap();
        let rows = s.plugins().unwrap();
        assert_eq!(rows[0].last_success_ms, Some(10));
        assert_eq!(rows[1].last_success_ms, None);
        assert_eq!(s.meta("schema_version").unwrap().as_deref(), Some("5"));
        drop(s);
        assert!(Store::open(&path).is_ok());
    }

    #[test]
    fn snapshot_roundtrip_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("lounge.db");
        let s = Store::open(&path).unwrap();
        s.save_snapshot(7, "{\"ok\":true}").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.load_snapshot().unwrap(), Some((7, "{\"ok\":true}".to_string())));
        assert!(s.db_bytes() > 0);
    }
}
