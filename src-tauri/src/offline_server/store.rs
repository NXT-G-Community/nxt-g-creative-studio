//! SQLite database and blob folder of the offline studio.
//!
//! One connection behind a mutex: the studio has one user, and every call runs on a blocking thread.
//! File data is stored as zstd-compressed Transit, media as one file per SHA-256.
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::fault::{Fault, Outcome};
use super::transit::Transit;
use crate::error::{Result, StudioError};

/// Migration `n` brings the schema from version `n` to `n + 1` (`PRAGMA user_version`). Never edit a published one.
const MIGRATIONS: &[&str] = &[SCHEMA_V1];

const SCHEMA_V1: &str = "
CREATE TABLE profile (
  id TEXT PRIMARY KEY, fullname TEXT NOT NULL, email TEXT NOT NULL, lang TEXT, theme TEXT, photo_id TEXT,
  props BLOB NOT NULL, team_id TEXT NOT NULL, team_name TEXT NOT NULL,
  created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL
) STRICT;
CREATE TABLE project (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, is_default INTEGER NOT NULL DEFAULT 0, is_pinned INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL, deleted_at INTEGER
) STRICT;
CREATE TABLE file (
  id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE, name TEXT NOT NULL,
  revn INTEGER NOT NULL, vern INTEGER NOT NULL, version INTEGER NOT NULL, features TEXT NOT NULL,
  migrations TEXT NOT NULL, is_shared INTEGER NOT NULL, ignore_sync_until INTEGER, created_at INTEGER NOT NULL,
  modified_at INTEGER NOT NULL, deleted_at INTEGER, data BLOB NOT NULL
) STRICT;
CREATE INDEX file_project ON file(project_id);
CREATE TABLE file_change (
  id TEXT PRIMARY KEY, file_id TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE, session_id TEXT NOT NULL,
  revn INTEGER NOT NULL, created_at INTEGER NOT NULL, changes BLOB NOT NULL
) STRICT;
CREATE INDEX file_change_revn ON file_change(file_id, revn);
CREATE TABLE file_snapshot (
  id TEXT PRIMARY KEY, file_id TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE, label TEXT NOT NULL,
  created_by TEXT NOT NULL, revn INTEGER NOT NULL, version INTEGER NOT NULL, features TEXT NOT NULL,
  migrations TEXT NOT NULL, is_locked INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL,
  modified_at INTEGER NOT NULL, data BLOB NOT NULL
) STRICT;
CREATE INDEX file_snapshot_file ON file_snapshot(file_id);
CREATE TABLE file_library (
  file_id TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE,
  library_id TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE,
  synced_at INTEGER NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY (file_id, library_id)
) STRICT;
CREATE TABLE object (
  id TEXT PRIMARY KEY, sha256 TEXT NOT NULL, size INTEGER NOT NULL, content_type TEXT NOT NULL,
  bucket TEXT NOT NULL, created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX object_hash ON object(sha256);
CREATE TABLE file_media (
  id TEXT PRIMARY KEY, file_id TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE, is_local INTEGER NOT NULL,
  name TEXT NOT NULL, media_id TEXT NOT NULL REFERENCES object(id), thumbnail_id TEXT REFERENCES object(id),
  width INTEGER NOT NULL, height INTEGER NOT NULL, mtype TEXT NOT NULL, created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX file_media_file ON file_media(file_id);
CREATE TABLE file_thumbnail (
  file_id TEXT PRIMARY KEY REFERENCES file(id) ON DELETE CASCADE, revn INTEGER NOT NULL,
  media_id TEXT NOT NULL REFERENCES object(id)
) STRICT;
CREATE TABLE file_object_thumbnail (
  file_id TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE, object_id TEXT NOT NULL, tag TEXT NOT NULL,
  media_id TEXT NOT NULL REFERENCES object(id), PRIMARY KEY (file_id, object_id, tag)
) STRICT;
CREATE TABLE font_variant (
  id TEXT PRIMARY KEY, font_id TEXT NOT NULL, font_family TEXT NOT NULL, font_weight INTEGER NOT NULL,
  font_style TEXT NOT NULL, variant_name TEXT, woff1_file_id TEXT REFERENCES object(id),
  woff2_file_id TEXT REFERENCES object(id), ttf_file_id TEXT REFERENCES object(id),
  otf_file_id TEXT REFERENCES object(id), created_at INTEGER NOT NULL, modified_at INTEGER NOT NULL
) STRICT;
";

/// Change rows older than this many revisions are dropped; the frontend only asks for the latest ones.
const KEPT_CHANGES: i64 = 1000;
/// Files stay in the trash this long before they are removed for good, like on a Penpot server.
pub const TRASH_MILLIS: i64 = 7 * 24 * 60 * 60 * 1000;
/// Decoded files kept in memory, so that saving does not read and decode the whole file every time.
const CACHED_FILES: usize = 2;
/// Largest decompressed size of stored data.
const MAX_DATA: u64 = 1024 * 1024 * 1024;

/// Every migration of Penpot 2.20.0 (`common/files/migrations.cljc`): new files are born with all of them applied.
pub const FILE_MIGRATIONS: &[&str] = &[
    "legacy-2",
    "legacy-3",
    "legacy-5",
    "legacy-6",
    "legacy-7",
    "legacy-8",
    "legacy-9",
    "legacy-10",
    "legacy-11",
    "legacy-12",
    "legacy-13",
    "legacy-14",
    "legacy-16",
    "legacy-17",
    "legacy-18",
    "legacy-19",
    "legacy-25",
    "legacy-26",
    "legacy-27",
    "legacy-28",
    "legacy-29",
    "legacy-31",
    "legacy-32",
    "legacy-33",
    "legacy-34",
    "legacy-37",
    "legacy-38",
    "legacy-39",
    "legacy-40",
    "legacy-41",
    "legacy-42",
    "legacy-43",
    "legacy-44",
    "legacy-45",
    "legacy-46",
    "legacy-47",
    "legacy-48",
    "legacy-49",
    "legacy-50",
    "legacy-51",
    "legacy-52",
    "legacy-53",
    "legacy-54",
    "legacy-55",
    "legacy-56",
    "legacy-57",
    "legacy-59",
    "legacy-62",
    "legacy-65",
    "legacy-66",
    "legacy-67",
    "0001-remove-tokens-from-groups",
    "0002-normalize-bool-content-v2",
    "0002-clean-shape-interactions",
    "0003-fix-root-shape",
    "0003-convert-path-content-v2",
    "0005-deprecate-image-type",
    "0006-fix-old-texts-fills",
    "0008-fix-library-colors-v4",
    "0009-clean-library-colors",
    "0009-add-partial-text-touched-flags",
    "0010-fix-swap-slots-pointing-non-existent-shapes",
    "0011-fix-invalid-text-touched-flags",
    "0012-fix-position-data",
    "0013-fix-component-path",
    "0013-clear-invalid-strokes-and-fills",
    "0014-fix-tokens-lib-duplicate-ids",
    "0014-clear-components-nil-objects",
    "0015-fix-text-attrs-blank-strings",
    "0015-clean-shadow-color",
    "0016-copy-fills-from-position-data-to-text-node",
    "0017-fix-layout-flex-dir",
    "0018-remove-unneeded-objects-from-components",
    "0019-fix-missing-swap-slots",
    "0020-sync-component-id-with-near-main",
    "0022-normalize-component-root-and-resync",
    "0023-repair-token-themes-with-inexistent-sets",
    "0024b-fix-stroke-cap-placement",
    "0025-repair-empty-text-content",
    "0026-fix-svg-raw-shapes-uuids",
    "0027-separate-tokens-status",
    "0028-normalize-constrained-values",
    "0029-move-background-blur-out-of-blur",
    "0030-remove-stroke-per-side-attr",
    "0031-migrate-stroke-width-token-attr",
    "0032-fix-children-not-in-parent",
    "0033-normalize-main-instance-names-v2",
    "0034-fix-path-content-offset",
    "0035-fix-dangling-children",
    "0036-clear-nil-keys-in-objects",
    "0037-fix-shape-svg-attrs-and-defs-v2",
    "0038-sanitize-variant-property-text",
    "0039-align-variant-component-names",
    "0040-repair-collapsed-layout-children",
];

/// `app.common.files.defaults/version`: frozen, newer changes are tracked by migration name.
pub const FILE_VERSION: i64 = 67;

pub fn now_millis() -> i64 {
    let elapsed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or(Duration::ZERO);
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

#[derive(Debug, Clone)]
pub struct FileRow {
    pub id: Uuid,
    pub project_id: Uuid,
    pub name: String,
    pub revn: i64,
    pub vern: i64,
    pub version: i64,
    pub features: Vec<String>,
    pub migrations: Vec<String>,
    pub is_shared: bool,
    pub ignore_sync_until: Option<i64>,
    pub created_at: i64,
    pub modified_at: i64,
    pub deleted_at: Option<i64>,
    /// Thumbnail of the current revision.
    pub thumbnail_id: Option<Uuid>,
}

const FILE_COLUMNS: &str = "f.id, f.project_id, f.name, f.revn, f.vern, f.version, f.features, f.migrations, \
     f.is_shared, f.ignore_sync_until, f.created_at, f.modified_at, f.deleted_at, \
     (SELECT t.media_id FROM file_thumbnail t WHERE t.file_id = f.id AND t.revn = f.revn)";

impl FileRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: uuid_at(row, 0)?,
            project_id: uuid_at(row, 1)?,
            name: row.get(2)?,
            revn: row.get(3)?,
            vern: row.get(4)?,
            version: row.get(5)?,
            features: names_at(row, 6)?,
            migrations: names_at(row, 7)?,
            is_shared: row.get(8)?,
            ignore_sync_until: row.get(9)?,
            created_at: row.get(10)?,
            modified_at: row.get(11)?,
            deleted_at: row.get(12)?,
            thumbnail_id: optional_uuid_at(row, 13)?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ProjectRow {
    pub id: Uuid,
    pub name: String,
    pub is_default: bool,
    pub is_pinned: bool,
    pub created_at: i64,
    pub modified_at: i64,
}

const PROJECT_COLUMNS: &str = "id, name, is_default, is_pinned, created_at, modified_at";

impl ProjectRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: uuid_at(row, 0)?,
            name: row.get(1)?,
            is_default: row.get(2)?,
            is_pinned: row.get(3)?,
            created_at: row.get(4)?,
            modified_at: row.get(5)?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct MediaRow {
    pub id: Uuid,
    pub file_id: Uuid,
    pub is_local: bool,
    pub name: String,
    pub media_id: Uuid,
    pub thumbnail_id: Option<Uuid>,
    pub width: i64,
    pub height: i64,
    pub mtype: String,
    pub created_at: i64,
}

const MEDIA_COLUMNS: &str = "id, file_id, is_local, name, media_id, thumbnail_id, width, height, mtype, created_at";

impl MediaRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: uuid_at(row, 0)?,
            file_id: uuid_at(row, 1)?,
            is_local: row.get(2)?,
            name: row.get(3)?,
            media_id: uuid_at(row, 4)?,
            thumbnail_id: optional_uuid_at(row, 5)?,
            width: row.get(6)?,
            height: row.get(7)?,
            mtype: row.get(8)?,
            created_at: row.get(9)?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ObjectRow {
    pub sha256: String,
    pub size: u64,
    pub content_type: String,
    pub bucket: String,
}

pub fn uuid_at(row: &Row<'_>, index: usize) -> rusqlite::Result<Uuid> {
    let text: String = row.get(index)?;
    Uuid::parse_str(&text).map_err(|error| conversion(index, error))
}

pub fn optional_uuid_at(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Uuid>> {
    let text: Option<String> = row.get(index)?;
    text.map(|text| Uuid::parse_str(&text).map_err(|error| conversion(index, error))).transpose()
}

fn names_at(row: &Row<'_>, index: usize) -> rusqlite::Result<Vec<String>> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text).map_err(|error| conversion(index, error))
}

fn conversion(index: usize, error: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(error))
}

pub fn names_json(names: &[String]) -> String {
    serde_json::Value::from(names).to_string()
}

struct CachedFile {
    id: Uuid,
    revn: i64,
    vern: i64,
    data: Arc<Transit>,
}

pub struct Store {
    connection: Mutex<Connection>,
    blob_dir: PathBuf,
    cache: Mutex<Vec<CachedFile>>,
}

impl Store {
    pub fn open(db_path: &Path, blob_dir: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::create_dir_all(blob_dir)?;
        let mut connection = Connection::open(db_path)?;
        connection.busy_timeout(Duration::from_secs(10))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        // This database is the only copy of the designs: a confirmed save must also survive a power failure.
        connection.pragma_update(None, "synchronous", "FULL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut connection)?;
        let store = Self {
            connection: Mutex::new(connection),
            blob_dir: blob_dir.to_path_buf(),
            cache: Mutex::new(Vec::new()),
        };
        store.ensure_profile()?;
        store.collect_garbage().map_err(StudioError::from)?;
        Ok(store)
    }

    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `work` in one write transaction; an error rolls everything back.
    pub fn write<T>(&self, work: impl FnOnce(&Transaction<'_>) -> Outcome<T>) -> Outcome<T> {
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = work(&transaction)?;
        transaction.commit()?;
        Ok(value)
    }

    pub fn read<T>(&self, work: impl FnOnce(&Connection) -> Outcome<T>) -> Outcome<T> {
        work(&self.lock())
    }

    /// First start: the local user, one team and the drafts project.
    fn ensure_profile(&self) -> Result<()> {
        let connection = self.lock();
        let known: Option<i64> =
            connection.query_row("SELECT 1 FROM profile", [], |row| row.get(0)).optional()?;
        if known.is_some() {
            return Ok(());
        }
        let now = now_millis();
        connection.execute_batch("BEGIN IMMEDIATE")?;
        let props = Transit::map([
            ("onboarding-viewed", Transit::Bool(true)),
            ("onboarding-questions-answered", Transit::Bool(true)),
            ("viewed-tutorial?", Transit::Bool(true)),
            ("viewed-walkthrough?", Transit::Bool(true)),
            ("workspace-visited", Transit::Bool(true)),
            ("release-notes-viewed", Transit::str("2.20")),
            ("v2-info-shown", Transit::Bool(true)),
            ("renderer", Transit::kw("wasm")),
            ("nudge", Transit::map([("big", 10), ("small", 1)])),
        ]);
        connection.execute(
            "INSERT INTO profile (id, fullname, email, lang, theme, photo_id, props, team_id, team_name, created_at, \
             modified_at) VALUES (?1, 'Local User', 'local@offline.invalid', NULL, NULL, NULL, ?2, ?3, 'Default', ?4, ?4)",
            params![Uuid::new_v4().to_string(), props.encode(), Uuid::new_v4().to_string(), now],
        )?;
        connection.execute(
            "INSERT INTO project (id, name, is_default, created_at, modified_at) VALUES (?1, 'Drafts', 1, ?2, ?2)",
            params![Uuid::new_v4().to_string(), now],
        )?;
        connection.execute_batch("COMMIT")?;
        Ok(())
    }

    /// Removes expired trash, objects that nothing refers to and blob files without an object.
    ///
    /// A library stays as long as a file is linked to it, because that file shows its components, styles and tokens.
    fn collect_garbage(&self) -> Outcome<()> {
        let hashes = self.write(|tx| {
            let now = now_millis();
            // Every round can remove the last user of another expired library.
            while tx.execute(
                "DELETE FROM file WHERE deleted_at IS NOT NULL AND deleted_at <= ?1 \
                 AND NOT EXISTS (SELECT 1 FROM file_library r WHERE r.library_id = file.id)",
                [now],
            )? > 0
            {}
            tx.execute(
                "DELETE FROM project WHERE deleted_at IS NOT NULL AND deleted_at <= ?1 \
                 AND NOT EXISTS (SELECT 1 FROM file f WHERE f.project_id = project.id)",
                [now],
            )?;
            tx.execute(
                "DELETE FROM object WHERE id NOT IN (
                   SELECT media_id FROM file_media
                   UNION SELECT thumbnail_id FROM file_media WHERE thumbnail_id IS NOT NULL
                   UNION SELECT media_id FROM file_thumbnail
                   UNION SELECT media_id FROM file_object_thumbnail
                   UNION SELECT photo_id FROM profile WHERE photo_id IS NOT NULL
                   UNION SELECT woff1_file_id FROM font_variant WHERE woff1_file_id IS NOT NULL
                   UNION SELECT woff2_file_id FROM font_variant WHERE woff2_file_id IS NOT NULL
                   UNION SELECT ttf_file_id FROM font_variant WHERE ttf_file_id IS NOT NULL
                   UNION SELECT otf_file_id FROM font_variant WHERE otf_file_id IS NOT NULL)",
                [],
            )?;
            let mut statement = tx.prepare("SELECT DISTINCT sha256 FROM object")?;
            let hashes = statement.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<HashSet<String>>>()?;
            Ok(hashes)
        })?;
        for shard in std::fs::read_dir(&self.blob_dir)?.flatten() {
            let Ok(entries) = std::fs::read_dir(shard.path()) else { continue };
            for entry in entries.flatten() {
                let known = entry.file_name().to_str().is_some_and(|name| hashes.contains(name));
                if !known && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    // A blob that cannot be removed now is retried on the next start.
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        Ok(())
    }

    // --- blobs

    fn blob_path(&self, sha256: &str) -> PathBuf {
        self.blob_dir.join(&sha256[..2]).join(sha256)
    }

    /// Writes `bytes` once per content and returns the SHA-256. The file is complete before it gets its final name.
    fn put_blob(&self, bytes: &[u8]) -> Outcome<String> {
        let sha256 = hex(&Sha256::digest(bytes));
        let path = self.blob_path(&sha256);
        if path.metadata().is_ok_and(|meta| meta.len() == bytes.len() as u64) {
            return Ok(sha256);
        }
        let folder = path.parent().unwrap_or(&self.blob_dir);
        std::fs::create_dir_all(folder)?;
        let temporary = folder.join(format!("{}.tmp", Uuid::new_v4()));
        let written = std::fs::File::create(&temporary)
            .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
            .and_then(|()| std::fs::rename(&temporary, &path));
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temporary);
            return Err(error.into());
        }
        Ok(sha256)
    }

    /// Stores a blob and its object row. Without a reference to the new id in the same transaction the object
    /// disappears on the next start.
    pub fn put_object(&self, tx: &Transaction<'_>, bucket: &str, content_type: &str, bytes: &[u8]) -> Outcome<Uuid> {
        let sha256 = self.put_blob(bytes)?;
        let id = Uuid::new_v4();
        tx.execute(
            "INSERT INTO object (id, sha256, size, content_type, bucket, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id.to_string(), sha256, bytes.len() as i64, content_type, bucket, now_millis()],
        )?;
        Ok(id)
    }

    pub fn object(&self, connection: &Connection, id: Uuid) -> Outcome<Option<ObjectRow>> {
        Ok(connection
            .query_row(
                "SELECT sha256, size, content_type, bucket FROM object WHERE id = ?1",
                [id.to_string()],
                |row| {
                    Ok(ObjectRow {
                        sha256: row.get(0)?,
                        size: row.get::<_, i64>(1)?.unsigned_abs(),
                        content_type: row.get(2)?,
                        bucket: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn object_path(&self, object: &ObjectRow) -> PathBuf {
        self.blob_path(&object.sha256)
    }

    // --- file data

    /// Decoded data of the current revision.
    pub fn file_data(&self, connection: &Connection, file: &FileRow) -> Outcome<Arc<Transit>> {
        if let Some(found) = self.cached(file.id, file.revn, file.vern) {
            return Ok(found);
        }
        let blob: Vec<u8> =
            connection.query_row("SELECT data FROM file WHERE id = ?1", [file.id.to_string()], |row| row.get(0))?;
        let data = Arc::new(unpack(&blob)?);
        self.remember(file.id, file.revn, file.vern, data.clone());
        Ok(data)
    }

    fn cached(&self, id: Uuid, revn: i64, vern: i64) -> Option<Arc<Transit>> {
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.iter().find(|entry| (entry.id, entry.revn, entry.vern) == (id, revn, vern)).map(|entry| entry.data.clone())
    }

    /// Call only with data that is committed: the cache is read without looking at the stored bytes.
    pub fn remember(&self, id: Uuid, revn: i64, vern: i64, data: Arc<Transit>) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.retain(|entry| entry.id != id);
        cache.insert(0, CachedFile { id, revn, vern, data });
        cache.truncate(CACHED_FILES);
    }
}

fn migrate(connection: &mut Connection) -> Result<()> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let version = usize::try_from(version).unwrap_or(usize::MAX);
    if version > MIGRATIONS.len() {
        return Err(StudioError::Offline(
            "the offline database was written by a newer version of NXT-G Creative Studio".into(),
        ));
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", index as i64 + 1)?;
        transaction.commit()?;
    }
    Ok(())
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
        // Writing to a String cannot fail.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

pub fn pack(value: &Transit) -> Outcome<Vec<u8>> {
    Ok(zstd::bulk::compress(&value.encode(), 3)?)
}

pub fn unpack(blob: &[u8]) -> Outcome<Transit> {
    let mut json = Vec::new();
    zstd::stream::read::Decoder::new(blob)?.take(MAX_DATA).read_to_end(&mut json)?;
    Ok(Transit::decode(&json)?)
}

// --- queries used by more than one module

pub fn find_file(connection: &Connection, id: Uuid) -> Outcome<Option<FileRow>> {
    let sql = format!("SELECT {FILE_COLUMNS} FROM file f WHERE f.id = ?1");
    Ok(connection.query_row(&sql, [id.to_string()], FileRow::read).optional()?)
}

/// A file that is not in the trash.
pub fn live_file(connection: &Connection, id: Uuid) -> Outcome<FileRow> {
    find_file(connection, id)?.filter(|file| file.deleted_at.is_none()).ok_or_else(|| Fault::not_found("file", id))
}

/// A file that is not in the trash, or a library in the trash that such a file still uses. The user opens
/// and edits such a library too, for example with "Update main component" in a file that uses it.
pub fn readable_file(connection: &Connection, id: Uuid) -> Outcome<FileRow> {
    let file = find_file(connection, id)?.ok_or_else(|| Fault::not_found("file", id))?;
    let is_used = || {
        connection.query_row(
            "WITH RECURSIVE users(id) AS (
               SELECT file_id FROM file_library WHERE library_id = ?1
               UNION SELECT r.file_id FROM file_library r JOIN users ON r.library_id = users.id)
             SELECT EXISTS (SELECT 1 FROM users JOIN file f ON f.id = users.id WHERE f.deleted_at IS NULL)",
            [id.to_string()],
            |row| row.get::<_, bool>(0),
        )
    };
    if file.deleted_at.is_none() || is_used()? { Ok(file) } else { Err(Fault::not_found("file", id)) }
}

/// The files that are linked to a library, also those in the trash.
pub fn library_users(connection: &Connection, library_id: Uuid) -> Outcome<Vec<FileRow>> {
    let sql = format!(
        "SELECT {FILE_COLUMNS} FROM file_library r JOIN file f ON f.id = r.file_id WHERE r.library_id = ?1 ORDER BY f.name, f.id"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([library_id.to_string()], FileRow::read)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub enum FileFilter {
    Project(Uuid),
    Shared,
    Deleted,
    All,
}

/// Newest change first.
pub fn list_files(connection: &Connection, filter: &FileFilter) -> Outcome<Vec<FileRow>> {
    let live = "f.deleted_at IS NULL AND EXISTS (SELECT 1 FROM project p WHERE p.id = f.project_id AND p.deleted_at IS NULL)";
    let (condition, argument) = match filter {
        FileFilter::Project(id) => (format!("{live} AND f.project_id = ?1"), id.to_string()),
        FileFilter::Shared => (format!("{live} AND f.is_shared = 1 AND ?1 = ''"), String::new()),
        FileFilter::Deleted => ("f.deleted_at IS NOT NULL AND ?1 = ''".to_owned(), String::new()),
        FileFilter::All => (format!("{live} AND ?1 = ''"), String::new()),
    };
    let sql = format!("SELECT {FILE_COLUMNS} FROM file f WHERE {condition} ORDER BY f.modified_at DESC, f.id");
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([argument], FileRow::read)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn list_projects(connection: &Connection) -> Outcome<Vec<ProjectRow>> {
    let sql = format!("SELECT {PROJECT_COLUMNS} FROM project WHERE deleted_at IS NULL ORDER BY modified_at DESC, id");
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([], ProjectRow::read)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn live_project(connection: &Connection, id: Uuid) -> Outcome<ProjectRow> {
    let sql = format!("SELECT {PROJECT_COLUMNS} FROM project WHERE id = ?1 AND deleted_at IS NULL");
    let found = connection.query_row(&sql, [id.to_string()], ProjectRow::read).optional()?;
    found.ok_or_else(|| Fault::not_found("project", id))
}

pub fn insert_project(tx: &Transaction<'_>, name: &str) -> Outcome<ProjectRow> {
    let now = now_millis();
    let project = ProjectRow {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        is_default: false,
        is_pinned: false,
        created_at: now,
        modified_at: now,
    };
    tx.execute(
        "INSERT INTO project (id, name, created_at, modified_at) VALUES (?1, ?2, ?3, ?3)",
        params![project.id.to_string(), project.name, now],
    )?;
    Ok(project)
}

pub fn touch_project(tx: &Transaction<'_>, id: Uuid) -> Outcome<()> {
    tx.execute("UPDATE project SET modified_at = ?2 WHERE id = ?1", params![id.to_string(), now_millis()])?;
    Ok(())
}

pub fn insert_file(tx: &Transaction<'_>, file: &FileRow, data: &Transit) -> Outcome<()> {
    tx.execute(
        "INSERT INTO file (id, project_id, name, revn, vern, version, features, migrations, is_shared, \
         ignore_sync_until, created_at, modified_at, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            file.id.to_string(),
            file.project_id.to_string(),
            file.name,
            file.revn,
            file.vern,
            file.version,
            names_json(&file.features),
            names_json(&file.migrations),
            file.is_shared,
            file.ignore_sync_until,
            file.created_at,
            file.modified_at,
            pack(data)?,
        ],
    )?;
    touch_project(tx, file.project_id)
}

/// One saved revision: the new data, its history row and the dates that the dashboard sorts by.
pub fn save_revision(
    tx: &Transaction<'_>,
    file: &FileRow,
    session_id: Uuid,
    changes: &Transit,
    data: &Transit,
) -> Outcome<()> {
    let (now, revn) = (now_millis(), file.revn + 1);
    tx.execute(
        "UPDATE file SET data = ?2, revn = ?3, modified_at = ?4 WHERE id = ?1",
        params![file.id.to_string(), pack(data)?, revn, now],
    )?;
    tx.execute(
        "INSERT INTO file_change (id, file_id, session_id, revn, created_at, changes) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![Uuid::new_v4().to_string(), file.id.to_string(), session_id.to_string(), revn, now, pack(changes)?],
    )?;
    tx.execute(
        "DELETE FROM file_change WHERE file_id = ?1 AND revn <= ?2",
        params![file.id.to_string(), revn - KEPT_CHANGES],
    )?;
    touch_project(tx, file.project_id)
}

pub struct ChangeRow {
    pub id: Uuid,
    pub revn: i64,
    pub session_id: Uuid,
    pub changes: Transit,
}

pub fn changes_since(connection: &Connection, file_id: Uuid, revn: i64) -> Outcome<Vec<ChangeRow>> {
    let mut statement = connection.prepare(
        "SELECT id, revn, session_id, changes FROM file_change WHERE file_id = ?1 AND revn > ?2 ORDER BY revn, created_at",
    )?;
    let rows = statement
        .query_map(params![file_id.to_string(), revn], |row| {
            Ok((uuid_at(row, 0)?, row.get(1)?, uuid_at(row, 2)?, row.get::<_, Vec<u8>>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(id, revn, session_id, blob)| Ok(ChangeRow { id, revn, session_id, changes: unpack(&blob)? }))
        .collect()
}

pub fn find_media(connection: &Connection, id: Uuid) -> Outcome<Option<MediaRow>> {
    let sql = format!("SELECT {MEDIA_COLUMNS} FROM file_media WHERE id = ?1");
    Ok(connection.query_row(&sql, [id.to_string()], MediaRow::read).optional()?)
}

/// The entry of `file_id` that shows the same stored image as `media`.
pub fn find_same_media(connection: &Connection, file_id: Uuid, media: &MediaRow) -> Outcome<Option<Uuid>> {
    let sql = "SELECT id FROM file_media WHERE file_id = ?1 AND media_id = ?2 AND is_local = ?3 AND name = ?4 LIMIT 1";
    let argument = params![file_id.to_string(), media.media_id.to_string(), media.is_local, media.name];
    Ok(connection.query_row(sql, argument, |row| uuid_at(row, 0)).optional()?)
}

pub fn insert_media(tx: &Transaction<'_>, media: &MediaRow) -> Outcome<()> {
    let sql = format!("INSERT INTO file_media ({MEDIA_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)");
    tx.execute(
        &sql,
        params![
            media.id.to_string(),
            media.file_id.to_string(),
            media.is_local,
            media.name,
            media.media_id.to_string(),
            media.thumbnail_id.map(|id| id.to_string()),
            media.width,
            media.height,
            media.mtype,
            media.created_at,
        ],
    )?;
    Ok(())
}

/// Libraries that `file_id` uses, directly or through another library, with the time of the last sync. A Penpot
/// server copies the used assets into the file when a library is deleted; here the library itself stays available.
pub struct LibraryRow {
    pub file: FileRow,
    pub synced_at: Option<i64>,
    pub is_indirect: bool,
}

pub fn file_libraries(connection: &Connection, file_id: Uuid) -> Outcome<Vec<LibraryRow>> {
    let sql = format!(
        "WITH RECURSIVE libs(id) AS (
           SELECT library_id FROM file_library WHERE file_id = ?1
           UNION SELECT r.library_id FROM file_library r JOIN libs ON r.file_id = libs.id)
         SELECT {FILE_COLUMNS}, d.synced_at, d.file_id IS NULL
           FROM libs JOIN file f ON f.id = libs.id
           LEFT JOIN file_library d ON d.file_id = ?1 AND d.library_id = f.id
          ORDER BY f.name, f.id"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement
        .query_map([file_id.to_string()], |row| {
            Ok(LibraryRow { file: FileRow::read(row)?, synced_at: row.get(14)?, is_indirect: row.get(15)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Direct library ids.
pub fn direct_libraries(connection: &Connection, file_id: Uuid) -> Outcome<Vec<Uuid>> {
    let mut statement =
        connection.prepare("SELECT library_id FROM file_library WHERE file_id = ?1 ORDER BY library_id")?;
    let rows = statement
        .query_map([file_id.to_string()], |row| uuid_at(row, 0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn link_library(tx: &Transaction<'_>, file_id: Uuid, library_id: Uuid) -> Outcome<()> {
    if file_id == library_id {
        return Err(Fault::validation("invalid-library", "A file cannot be linked to itself"));
    }
    if file_libraries(tx, library_id)?.iter().any(|row| row.file.id == file_id) {
        return Err(Fault::validation("circular-library-reference", "linking this library would create a circular dependency"));
    }
    tx.execute(
        "INSERT INTO file_library (file_id, library_id, synced_at, created_at) VALUES (?1, ?2, ?3, ?3) \
         ON CONFLICT (file_id, library_id) DO NOTHING",
        params![file_id.to_string(), library_id.to_string(), now_millis()],
    )?;
    Ok(())
}
