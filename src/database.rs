use crate::config::{ConfigError, ensure_parent_dir, migrate_project_db};
use crate::error::{DatabaseContext, DatabaseError};
#[cfg(test)]
use rusqlite::OpenFlags;
use rusqlite::{Connection, TransactionBehavior};
use std::path::Path;
use std::time::Duration;

const SCHEMA_VERSION: u32 = 2;

/// A SQLite connection owned exclusively by the database worker thread.
pub struct Database {
    connection: Connection,
}

fn db_error(context: DatabaseContext, error: impl std::fmt::Display) -> ConfigError {
    DatabaseError::sql(context, error).into()
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, ConfigError> {
        ensure_parent_dir(path)?;
        let connection = Connection::open(path).map_err(|error| {
            db_error(
                DatabaseContext::Open,
                format!("{}: {error}", path.display()),
            )
        })?;
        Self::from_connection(connection)
    }

    #[cfg(test)]
    pub(crate) fn open_in_memory(uri: &str) -> Result<Self, ConfigError> {
        let connection = open_memory_connection(uri).map_err(|error| {
            db_error(
                DatabaseContext::Open,
                format!("in-memory database {uri}: {error}"),
            )
        })?;
        Self::from_connection(connection)
    }

    fn from_connection(mut connection: Connection) -> Result<Self, ConfigError> {
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|error| db_error(DatabaseContext::Open, error))?;
        migrate(&mut connection)?;
        Ok(Self { connection })
    }

    pub fn open_default() -> Result<Self, ConfigError> {
        let path = crate::config::default_db_path()?;
        migrate_project_db(&path)?;
        Self::open(&path)
    }

    pub(crate) fn connection(&self) -> &Connection {
        &self.connection
    }

    pub(crate) fn connection_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool, ConfigError> {
    conn.prepare(&format!(
        "SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"
    ))
    .map_err(|error| db_error(DatabaseContext::Migrate, error))?
    .exists(rusqlite::params![column])
    .map_err(|error| db_error(DatabaseContext::Migrate, error))
}

fn migrate(conn: &mut Connection) -> Result<(), ConfigError> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
    let version = tx
        .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
        .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
    if version > SCHEMA_VERSION {
        return Err(DatabaseError::UnsupportedSchemaVersion { version }.into());
    }

    if version == 0 {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS config (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                base_url TEXT,
                model TEXT,
                key_nonce BLOB,
                key_ciphertext BLOB,
                language TEXT,
                autosave_enabled INTEGER NOT NULL DEFAULT 1,
                difficulty TEXT NOT NULL DEFAULT 'intermediate',
                human_color TEXT NOT NULL DEFAULT 'white'
            );
            CREATE TABLE IF NOT EXISTS meta (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                encryption_key TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS saved_games (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                is_autosave INTEGER NOT NULL DEFAULT 0,
                fen TEXT NOT NULL,
                human_color TEXT NOT NULL,
                difficulty TEXT NOT NULL,
                history_json TEXT NOT NULL,
                last_move TEXT,
                session_json TEXT,
                move_count INTEGER NOT NULL,
                created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
                captures_json TEXT
            );
            CREATE UNIQUE INDEX IF NOT EXISTS idx_saved_games_autosave
                ON saved_games(is_autosave) WHERE is_autosave = 1;",
        )
        .map_err(|error| db_error(DatabaseContext::Migrate, error))?;

        if !has_column(&tx, "config", "language")? {
            tx.execute("ALTER TABLE config ADD COLUMN language TEXT", [])
                .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
        }
        if !has_column(&tx, "config", "autosave_enabled")? {
            tx.execute(
                "ALTER TABLE config ADD COLUMN autosave_enabled INTEGER NOT NULL DEFAULT 1",
                [],
            )
            .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
        }
        if !has_column(&tx, "saved_games", "captures_json")? {
            tx.execute("ALTER TABLE saved_games ADD COLUMN captures_json TEXT", [])
                .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
        }
    }

    if version < 2 {
        if !has_column(&tx, "config", "difficulty")? {
            tx.execute(
                "ALTER TABLE config ADD COLUMN difficulty TEXT NOT NULL DEFAULT 'intermediate'",
                [],
            )
            .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
        }
        if !has_column(&tx, "config", "human_color")? {
            tx.execute(
                "ALTER TABLE config ADD COLUMN human_color TEXT NOT NULL DEFAULT 'white'",
                [],
            )
            .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
        }
    }

    tx.execute_batch("PRAGMA user_version = 2")
        .map_err(|error| db_error(DatabaseContext::Migrate, error))?;

    tx.commit()
        .map_err(|error| db_error(DatabaseContext::Migrate, error))?;
    Ok(())
}

#[cfg(test)]
fn open_memory_connection(uri: &str) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI,
    )
}

/// An isolated shared in-memory database that remains alive while tests open
/// additional connections or move the main connection into the DB worker.
#[cfg(test)]
pub(crate) struct TestDatabase {
    uri: String,
    _keeper: Connection,
}

#[cfg(test)]
impl TestDatabase {
    pub(crate) fn new(name: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};

        static COUNTER: AtomicU32 = AtomicU32::new(0);

        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let uri = format!(
            "file:airook-test-{}-{name}-{n}?mode=memory&cache=shared",
            std::process::id()
        );
        let keeper = open_memory_connection(&uri).unwrap();
        Self {
            uri,
            _keeper: keeper,
        }
    }

    pub(crate) fn open(&self) -> Result<Database, ConfigError> {
        Database::open_in_memory(&self.uri)
    }

    pub(crate) fn connection(&self) -> Connection {
        open_memory_connection(&self.uri).unwrap()
    }

    pub(crate) fn uri(&self) -> &str {
        &self.uri
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_database_records_schema_version() {
        let db = TestDatabase::new("migration-fresh");
        let database = db.open().unwrap();
        let version = database
            .connection()
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn legacy_database_is_upgraded_and_versioned() {
        let db = TestDatabase::new("migration-legacy");
        {
            let conn = db.connection();
            conn.execute_batch(
                "CREATE TABLE config (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    base_url TEXT,
                    model TEXT,
                    key_nonce BLOB,
                    key_ciphertext BLOB
                );
                CREATE TABLE meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    encryption_key TEXT NOT NULL
                );
                CREATE TABLE saved_games (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL,
                    is_autosave INTEGER NOT NULL DEFAULT 0,
                    fen TEXT NOT NULL,
                    human_color TEXT NOT NULL,
                    difficulty TEXT NOT NULL,
                    history_json TEXT NOT NULL,
                    last_move TEXT,
                    session_json TEXT,
                    move_count INTEGER NOT NULL,
                    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
                    updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
                );
                INSERT INTO config (id, base_url) VALUES (1, 'legacy-url');",
            )
            .unwrap();
        }

        let database = db.open().unwrap();
        let version = database
            .connection()
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert!(has_column(database.connection(), "config", "language").unwrap());
        assert!(has_column(database.connection(), "config", "autosave_enabled").unwrap());
        assert!(has_column(database.connection(), "saved_games", "captures_json").unwrap());
        let base_url = database
            .connection()
            .query_row("SELECT base_url FROM config WHERE id = 1", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap();
        assert_eq!(base_url, "legacy-url");
    }

    #[test]
    fn version_one_database_gets_game_preferences() {
        let db = TestDatabase::new("migration-version-one");
        {
            let conn = db.connection();
            conn.execute_batch(
                "PRAGMA user_version = 1;
                 CREATE TABLE config (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    base_url TEXT,
                    model TEXT,
                    key_nonce BLOB,
                    key_ciphertext BLOB,
                    language TEXT,
                    autosave_enabled INTEGER NOT NULL DEFAULT 1
                 );
                 CREATE TABLE meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    encryption_key TEXT NOT NULL
                 );
                 INSERT INTO config (id, base_url) VALUES (1, 'version-one-url');",
            )
            .unwrap();
        }

        let database = db.open().unwrap();
        assert_eq!(
            database
                .connection()
                .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        let (base_url, difficulty, human_color) = database
            .connection()
            .query_row(
                "SELECT base_url, difficulty, human_color FROM config WHERE id = 1",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(base_url, "version-one-url");
        assert_eq!(difficulty, "intermediate");
        assert_eq!(human_color, "white");
    }

    #[test]
    fn newer_schema_is_rejected_without_modification() {
        let db = TestDatabase::new("migration-newer");
        {
            let conn = db.connection();
            conn.execute_batch("PRAGMA user_version = 99;").unwrap();
        }

        assert!(matches!(
            db.open(),
            Err(ConfigError::Database(
                DatabaseError::UnsupportedSchemaVersion { version: 99 }
            ))
        ));
        let conn = db.connection();
        let version = conn
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .unwrap();
        assert_eq!(version, 99);
    }
}
