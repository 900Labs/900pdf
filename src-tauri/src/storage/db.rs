//! SQLite database initialization and schema management.
//!
//! This module wraps a `rusqlite` connection and provides the [`Database`] struct
//! that is stored in [`crate::AppState`].  All other storage modules in this
//! crate (annotations, bookmarks, settings) operate on a shared `Database`
//! reference rather than opening their own connections.
//!
//! # Schema Overview
//!
//! Four tables are created and maintained by [`Database::run_migrations`]:
//!
//! | Table           | Purpose |
//! |-----------------|---------|
//! | `annotations`   | User-added highlights, notes, shapes, and drawings on PDF pages |
//! | `bookmarks`     | User-created page bookmarks with optional labels |
//! | `recent_files`  | History of recently opened files for the home screen |
//! | `settings`      | Application-wide key-value preferences store |
//!
//! # Migration Strategy
//!
//! The `run_migrations` function is idempotent: it uses `CREATE TABLE IF NOT EXISTS`
//! and `CREATE INDEX IF NOT EXISTS` statements so it can be safely called on
//! every application start.  For future schema changes, a `schema_version`
//! pragma is checked and incremental migration scripts are applied in order.
//!
//! # Thread Safety
//!
//! `rusqlite::Connection` is `!Send`.  The `Database` struct is wrapped in a
//! `Mutex<Database>` inside `AppState`, ensuring that only one thread accesses
//! the connection at a time.
//!
//! The SQLite connection is opened with `PRAGMA journal_mode = WAL` (Write-Ahead
//! Logging), which dramatically improves concurrent read performance while still
//! serializing writes.

use std::path::Path;

use rusqlite::Connection;

use crate::utils::error::{AppError, AppResult};

/// The current schema version.  Increment this whenever `run_migrations` adds
/// a new migration step.
const CURRENT_SCHEMA_VERSION: u32 = 4;

// ─────────────────────────────────────────────────────────────────────────────
// Database struct
// ─────────────────────────────────────────────────────────────────────────────

/// A wrapper around a `rusqlite::Connection` with a fully initialized schema.
///
/// Obtain an instance via [`Database::new`].  All storage operations in the
/// `storage` sub-modules accept a `&Database` argument.
pub struct Database {
    /// The underlying SQLite connection.
    ///
    /// Exposed as `pub(crate)` so sibling storage modules can use it directly
    /// through `prepare` / `execute` / `query_row` etc.
    pub(crate) conn: Connection,
}

impl Database {
    /// Opens (or creates) the SQLite database at the standard application data path
    /// and runs all pending migrations.
    ///
    /// # Parameters
    ///
    /// - `app_data_dir` — The directory returned by Tauri's
    ///   `app_data_dir()` API.  The database file is created at
    ///   `<app_data_dir>/900pdf.db`.
    ///
    /// # Errors
    ///
    /// - [`AppError::FileSystem`] — `app_data_dir` does not exist and could not
    ///   be created.
    /// - [`AppError::Database`]   — The SQLite connection could not be opened or
    ///   migrations failed.
    pub fn new(app_data_dir: &Path) -> AppResult<Self> {
        // Ensure the application data directory exists.
        std::fs::create_dir_all(app_data_dir).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to create app data directory '{}': {}",
                app_data_dir.display(),
                e
            ))
        })?;

        let db_path = app_data_dir.join("900pdf.db");
        log::info!("Opening SQLite database at {}", db_path.display());

        let conn = Connection::open(&db_path).map_err(|e| {
            AppError::Database(format!(
                "Failed to open database at '{}': {}",
                db_path.display(),
                e
            ))
        })?;

        Self::initialize(conn)
    }

    /// Opens an isolated database with the same schema for ephemeral sessions.
    pub fn in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;
        Self::initialize(conn)
    }

    fn initialize(conn: Connection) -> AppResult<Self> {
        let mut db = Self { conn };
        db.configure()?;
        db.run_migrations()?;

        Ok(db)
    }

    // ─── Configuration ────────────────────────────────────────────────────────

    /// Applies performance and reliability PRAGMAs to a fresh connection.
    ///
    /// Called once immediately after opening the connection, before any
    /// user code runs.
    fn configure(&mut self) -> AppResult<()> {
        // WAL mode: readers don't block writers and vice-versa.
        self.conn.execute_batch("PRAGMA journal_mode = WAL;")?;

        // Synchronous = NORMAL is a good balance between safety and performance
        // for a desktop app.  Data is not lost on OS crashes, only on power loss.
        self.conn.execute_batch("PRAGMA synchronous = NORMAL;")?;

        // Enable foreign key constraint enforcement (off by default in SQLite).
        self.conn.execute_batch("PRAGMA foreign_keys = ON;")?;

        // Use 4 MB page cache — reasonable for a desktop application.
        self.conn.execute_batch("PRAGMA cache_size = -4096;")?;

        log::debug!("SQLite PRAGMAs applied");
        Ok(())
    }

    // ─── Migrations ───────────────────────────────────────────────────────────

    /// Creates all application tables and indices if they do not already exist,
    /// then applies any incremental schema upgrades.
    ///
    /// This function is idempotent: calling it multiple times on the same
    /// database is safe.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::Database`] if any DDL statement fails.
    pub fn run_migrations(&mut self) -> AppResult<()> {
        // Read the current schema version stored in the database.
        let current_version: u32 = self
            .conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .unwrap_or(0);

        log::debug!(
            "Database schema version: current={}, target={}",
            current_version,
            CURRENT_SCHEMA_VERSION
        );

        if current_version < 1 {
            self.migrate_v1()?;
        }

        if current_version < 2 {
            self.migrate_v2()?;
        }

        if current_version < 3 {
            self.migrate_v3()?;
        }

        if current_version < 4 {
            let transaction = self.conn.transaction()?;
            transaction.execute_batch(
                "ALTER TABLE annotations ADD COLUMN stroke TEXT; PRAGMA user_version = 4;",
            )?;
            transaction.commit()?;
        }

        // Stamp the final schema version.
        self.conn.execute_batch(&format!(
            "PRAGMA user_version = {};",
            CURRENT_SCHEMA_VERSION
        ))?;

        log::info!(
            "Database migrations complete (schema v{})",
            CURRENT_SCHEMA_VERSION
        );
        Ok(())
    }

    /// Persistent ownership of the annotation objects in a saved PDF snapshot.
    fn migrate_v3(&mut self) -> AppResult<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS embedded_annotation_ids (
                doc_id TEXT NOT NULL,
                annotation_id TEXT NOT NULL,
                PRIMARY KEY (doc_id, annotation_id)
            );",
        )?;
        Ok(())
    }

    /// Initial schema: creates all tables and indices for schema version 1.
    fn migrate_v1(&mut self) -> AppResult<()> {
        log::info!("Running database migration v1");

        self.conn.execute_batch(
            r#"
            -- ────────────────────────────────────────────────────────
            -- annotations
            -- Stores user-created annotations (highlights, notes, etc.)
            -- ────────────────────────────────────────────────────────
            CREATE TABLE IF NOT EXISTS annotations (
                id               TEXT    PRIMARY KEY NOT NULL,
                doc_id           TEXT    NOT NULL,
                page_index       INTEGER NOT NULL,
                annotation_type  TEXT    NOT NULL,
                status           TEXT    NOT NULL DEFAULT 'open',
                color            TEXT    NOT NULL DEFAULT '#FFFF00',
                content          TEXT,
                bounds_x         REAL    NOT NULL,
                bounds_y         REAL    NOT NULL,
                bounds_width     REAL    NOT NULL,
                bounds_height    REAL    NOT NULL,
                created_at       TEXT    NOT NULL,
                updated_at       TEXT    NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_annotations_doc_id
                ON annotations (doc_id);

            CREATE INDEX IF NOT EXISTS idx_annotations_doc_page
                ON annotations (doc_id, page_index);

            CREATE INDEX IF NOT EXISTS idx_annotations_doc_status
                ON annotations (doc_id, status);

            CREATE TABLE IF NOT EXISTS annotation_replies (
                id             TEXT    PRIMARY KEY NOT NULL,
                annotation_id  TEXT    NOT NULL,
                author         TEXT    NOT NULL DEFAULT '',
                content        TEXT    NOT NULL,
                created_at     TEXT    NOT NULL,
                FOREIGN KEY(annotation_id) REFERENCES annotations(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_annotation_replies_annotation_id
                ON annotation_replies (annotation_id, created_at);

            -- ────────────────────────────────────────────────────────
            -- bookmarks
            -- User-created named page markers.
            -- ────────────────────────────────────────────────────────
            CREATE TABLE IF NOT EXISTS bookmarks (
                id          TEXT    PRIMARY KEY NOT NULL,
                doc_id      TEXT    NOT NULL,
                page_index  INTEGER NOT NULL,
                label       TEXT    NOT NULL DEFAULT '',
                created_at  TEXT    NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_bookmarks_doc_id
                ON bookmarks (doc_id);

            CREATE UNIQUE INDEX IF NOT EXISTS idx_bookmarks_doc_page
                ON bookmarks (doc_id, page_index);

            -- ────────────────────────────────────────────────────────
            -- recent_files
            -- List of recently opened PDF files for the home screen.
            -- ────────────────────────────────────────────────────────
            CREATE TABLE IF NOT EXISTS recent_files (
                path         TEXT    PRIMARY KEY NOT NULL,
                title        TEXT    NOT NULL DEFAULT '',
                last_opened  TEXT    NOT NULL,
                page_count   INTEGER NOT NULL DEFAULT 0
            );

            CREATE INDEX IF NOT EXISTS idx_recent_files_last_opened
                ON recent_files (last_opened DESC);

            -- ────────────────────────────────────────────────────────
            -- settings
            -- Application-wide key-value preference store.
            -- ────────────────────────────────────────────────────────
            CREATE TABLE IF NOT EXISTS settings (
                key    TEXT PRIMARY KEY NOT NULL,
                value  TEXT NOT NULL
            );

            -- Seed default settings.  INSERT OR IGNORE so that existing
            -- user-customized values are not overwritten on upgrade.
            INSERT OR IGNORE INTO settings (key, value) VALUES ('theme',             'system');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('default_zoom_mode', 'fit-width');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('default_zoom_level','1.0');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('sidebar_visible',   'true');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('sidebar_width',     '260');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('language',          'en');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('recent_files_max',  '20');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('scroll_mode',       'continuous');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('show_page_numbers', 'true');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('smooth_scroll',     'true');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('high_quality_render','false');
            "#,
        )?;

        Ok(())
    }

    /// Sprint 9 review metadata: annotation status and threaded replies.
    fn migrate_v2(&mut self) -> AppResult<()> {
        log::info!("Running database migration v2");

        if !self.column_exists("annotations", "status")? {
            self.conn.execute_batch(
                r#"
                ALTER TABLE annotations
                    ADD COLUMN status TEXT NOT NULL DEFAULT 'open';
                "#,
            )?;
        }

        self.conn.execute_batch(
            r#"
            CREATE INDEX IF NOT EXISTS idx_annotations_doc_status
                ON annotations (doc_id, status);

            CREATE TABLE IF NOT EXISTS annotation_replies (
                id             TEXT    PRIMARY KEY NOT NULL,
                annotation_id  TEXT    NOT NULL,
                author         TEXT    NOT NULL DEFAULT '',
                content        TEXT    NOT NULL,
                created_at     TEXT    NOT NULL,
                FOREIGN KEY(annotation_id) REFERENCES annotations(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_annotation_replies_annotation_id
                ON annotation_replies (annotation_id, created_at);
            "#,
        )?;

        Ok(())
    }

    fn column_exists(&self, table: &str, column: &str) -> AppResult<bool> {
        let mut stmt = self
            .conn
            .prepare(&format!("PRAGMA table_info({})", table))?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;

        for row in rows {
            if row? == column {
                return Ok(true);
            }
        }

        Ok(false)
    }
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::Database;
    use rusqlite::Connection;
    use std::fs;
    use std::path::PathBuf;

    fn temp_app_dir() -> PathBuf {
        std::env::temp_dir().join(format!("900pdf-db-migration-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn interrupted_stroke_migration_rolls_back_and_retries() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE annotations (id TEXT); PRAGMA user_version=3; BEGIN; ALTER TABLE annotations ADD COLUMN stroke TEXT; PRAGMA user_version=4; ROLLBACK;").unwrap();
        let mut db = Database { conn };
        assert_eq!(
            db.conn
                .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
                .unwrap(),
            3
        );
        db.run_migrations().unwrap();
        assert_eq!(
            db.conn
                .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
                .unwrap(),
            4
        );
        assert_eq!(
            db.conn
                .query_row(
                    "SELECT count(*) FROM pragma_table_info('annotations') WHERE name='stroke'",
                    [],
                    |row| row.get::<_, u32>(0)
                )
                .unwrap(),
            1
        );
    }

    #[test]
    fn migration_v2_adds_review_columns_and_replies_to_v1_database() {
        let app_dir = temp_app_dir();
        fs::create_dir_all(&app_dir).expect("test app dir should be writable");
        let db_path = app_dir.join("900pdf.db");
        let conn = Connection::open(&db_path).expect("test database should open");
        conn.execute_batch(
            r#"
            CREATE TABLE annotations (
                id               TEXT    PRIMARY KEY NOT NULL,
                doc_id           TEXT    NOT NULL,
                page_index       INTEGER NOT NULL,
                annotation_type  TEXT    NOT NULL,
                color            TEXT    NOT NULL DEFAULT '#FFFF00',
                content          TEXT,
                bounds_x         REAL    NOT NULL,
                bounds_y         REAL    NOT NULL,
                bounds_width     REAL    NOT NULL,
                bounds_height    REAL    NOT NULL,
                created_at       TEXT    NOT NULL,
                updated_at       TEXT    NOT NULL
            );
            PRAGMA user_version = 1;
            "#,
        )
        .expect("v1 annotation schema should initialize");
        drop(conn);

        let db = Database::new(&app_dir).expect("migration should upgrade v1 database");
        assert!(db
            .column_exists("annotations", "status")
            .expect("status column check should succeed"));
        let reply_table_count: u32 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'annotation_replies'",
                [],
                |row| row.get(0),
            )
            .expect("reply table lookup should succeed");
        assert_eq!(reply_table_count, 1);
        let user_version: u32 = db
            .conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .expect("user_version should be readable");
        assert_eq!(user_version, super::CURRENT_SCHEMA_VERSION);

        let _ = fs::remove_dir_all(app_dir);
    }
}
