use crate::database::Database;
pub use crate::error::ConfigError;
use crate::game::{Difficulty, PlayerColor};
use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, Generate, Key, KeyInit},
};
use chess::Color;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    // TODO: NetworkConfig -> LlmConfig, language moves to ConfigSnapshot
    /// Language code ("system", "ru", "en", …); `None` means system locale.
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigSnapshot {
    pub network: NetworkConfig,
    pub autosave_enabled: bool,
    pub difficulty: Difficulty,
    pub human_color: Color,
}

impl Default for ConfigSnapshot {
    fn default() -> Self {
        Self {
            network: NetworkConfig::default(),
            autosave_enabled: true,
            difficulty: Difficulty::Intermediate,
            human_color: Color::White,
        }
    }
}

const DB_FILE: &str = "airook.db";

#[cfg(any(target_os = "macos", target_os = "windows"))]
const APP_DATA_DIR: &str = "AIRook";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const APP_DATA_DIR: &str = "airook";
pub(crate) fn default_db_path() -> Result<PathBuf, ConfigError> {
    data_db_path(APP_DATA_DIR, DB_FILE)
}

fn data_db_path(directory: &str, filename: &str) -> Result<PathBuf, ConfigError> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .ok_or(ConfigError::DataDirectoryUnavailable { variable: "HOME" })?;
        Ok(PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(directory)
            .join(filename))
    }

    #[cfg(target_os = "windows")]
    {
        let app_data = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .ok_or(ConfigError::DataDirectoryUnavailable {
                variable: "APPDATA / LOCALAPPDATA",
            })?;
        Ok(PathBuf::from(app_data).join(directory).join(filename))
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let base = match std::env::var_os("XDG_DATA_HOME") {
            Some(path) => PathBuf::from(path),
            None => {
                let home = std::env::var_os("HOME")
                    .ok_or(ConfigError::DataDirectoryUnavailable { variable: "HOME" })?;
                PathBuf::from(home).join(".local").join("share")
            }
        };
        Ok(base.join(directory).join(filename))
    }
}

pub(crate) fn ensure_parent_dir(path: &Path) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| ConfigError::CreateDataDirectory {
            path: parent.to_path_buf(),
            detail: error.to_string(),
        })?;
    }
    Ok(())
}

pub(crate) fn migrate_project_db(path: &Path) -> Result<(), ConfigError> {
    migrate_project_db_from(path, Path::new(DB_FILE))
}

fn migrate_project_db_from(path: &Path, project_db: &Path) -> Result<(), ConfigError> {
    if path.exists() || !project_db.is_file() || project_db == path {
        return Ok(());
    }
    ensure_parent_dir(path)?;
    std::fs::copy(project_db, path).map_err(|error| ConfigError::MigrateProjectDatabase {
        source: project_db.to_path_buf(),
        destination: path.to_path_buf(),
        detail: error.to_string(),
    })?;
    Ok(())
}

/// The encryption key lives inside the same SQLite file as the encrypted
/// API key. This is obfuscation, not protection: anyone with the file reads
/// both. Kept deliberately simple — no external key store.
pub struct ConfigStore {
    key: Key<Aes256Gcm>,
}

fn db_error(error: impl std::fmt::Display) -> ConfigError {
    crate::error::DatabaseError::sql(crate::error::DatabaseContext::Config, error).into()
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn hex_decode(s: &str) -> Result<Vec<u8>, ConfigError> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return Err(ConfigError::InvalidKeyHexLength);
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        let byte =
            u8::from_str_radix(&s[i..i + 2], 16).map_err(|error| ConfigError::InvalidKeyHex {
                detail: error.to_string(),
            })?;
        out.push(byte);
    }
    Ok(out)
}

impl ConfigStore {
    /// Loads (or creates on first launch) the encryption key from `meta`.
    pub fn new(database: &Database) -> Result<Self, ConfigError> {
        let key = Self::load_or_create_key(database.connection())?;
        Ok(Self { key })
    }

    #[cfg(test)]
    pub fn with_key(key: Key<Aes256Gcm>) -> Self {
        Self { key }
    }

    fn load_or_create_key(conn: &Connection) -> Result<Key<Aes256Gcm>, ConfigError> {
        let stored = conn
            .query_row("SELECT encryption_key FROM meta WHERE id = 1", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(db_error)?;

        if let Some(hex) = stored {
            let bytes = hex_decode(&hex)?;
            if bytes.len() != 32 {
                return Err(ConfigError::InvalidKeyLength {
                    actual: bytes.len(),
                });
            }
            return Key::<Aes256Gcm>::try_from(bytes.as_slice()).map_err(|e| ConfigError::Crypto {
                detail: e.to_string(),
            });
        }

        let key = Key::<Aes256Gcm>::generate();
        conn.execute(
            "INSERT INTO meta (id, encryption_key) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET encryption_key = excluded.encryption_key",
            params![hex_encode(key.as_ref())],
        )
        .map_err(db_error)?;
        Ok(key)
    }

    pub fn load(&self, database: &Database) -> Result<ConfigSnapshot, ConfigError> {
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached(
                "SELECT base_url, model, language, key_nonce, key_ciphertext, autosave_enabled,
                        difficulty, human_color
                 FROM config WHERE id = 1",
            )
            .map_err(db_error)?;
        let row = stmt
            .query_row([], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<Vec<u8>>>(3)?,
                    row.get::<_, Option<Vec<u8>>>(4)?,
                    row.get::<_, bool>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                ))
            })
            .optional()
            .map_err(db_error)?;

        let Some((
            base_url,
            model,
            language,
            nonce_bytes,
            ciphertext,
            autosave_enabled,
            difficulty,
            human_color,
        )) = row
        else {
            return Ok(ConfigSnapshot::default());
        };

        let api_key = match (nonce_bytes, ciphertext) {
            (Some(nonce_bytes), Some(ciphertext)) => {
                let cipher = Aes256Gcm::new(&self.key);
                let nonce =
                    Nonce::try_from(nonce_bytes.as_slice()).map_err(|e| ConfigError::Crypto {
                        detail: e.to_string(),
                    })?;
                let plaintext = cipher.decrypt(&nonce, ciphertext.as_slice()).map_err(|e| {
                    ConfigError::Crypto {
                        detail: e.to_string(),
                    }
                })?;
                Some(
                    String::from_utf8(plaintext).map_err(|e| ConfigError::Crypto {
                        detail: e.to_string(),
                    })?,
                )
            }
            (None, None) => None,
            _ => return Err(ConfigError::IncompleteKeyMaterial),
        };

        let difficulty = Difficulty::try_from(difficulty.as_str())?;
        let human_color = PlayerColor::try_from(human_color.as_str())?;

        Ok(ConfigSnapshot {
            network: NetworkConfig {
                api_key,
                base_url,
                model,
                language,
            },
            autosave_enabled,
            difficulty,
            human_color: *human_color,
        })
    }

    pub fn save(
        &self,
        database: &Database,
        key: Option<&str>,
        base_url: Option<&str>,
        model: Option<&str>,
        language: Option<&str>,
    ) -> Result<(), ConfigError> {
        let conn = database.connection();
        let (nonce_bytes, ciphertext) = match key {
            Some(k) if !k.trim().is_empty() => {
                let cipher = Aes256Gcm::new(&self.key);
                let nonce = Nonce::generate();
                let ct = cipher.encrypt(&nonce, k.trim().as_bytes()).map_err(|e| {
                    ConfigError::Crypto {
                        detail: e.to_string(),
                    }
                })?;
                let arr: [u8; 12] = nonce.into();
                (Some(arr.to_vec()), Some(ct))
            }
            _ => (None, None),
        };
        let mut stmt = conn
            .prepare_cached(
                "INSERT INTO config (id, base_url, model, language, key_nonce, key_ciphertext)
                 VALUES (1, ?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                    base_url = excluded.base_url,
                    model = excluded.model,
                    language = excluded.language,
                    key_nonce = excluded.key_nonce,
                    key_ciphertext = excluded.key_ciphertext",
            )
            .map_err(db_error)?;
        stmt.execute(params![base_url, model, language, nonce_bytes, ciphertext])
            .map_err(db_error)?;
        Ok(())
    }

    pub fn set_autosave(&self, database: &Database, enabled: bool) -> Result<(), ConfigError> {
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached(
                "INSERT INTO config (id, autosave_enabled) VALUES (1, ?1)
                 ON CONFLICT(id) DO UPDATE SET autosave_enabled = excluded.autosave_enabled",
            )
            .map_err(db_error)?;
        stmt.execute(params![enabled]).map_err(db_error)?;
        Ok(())
    }

    pub fn set_game_preferences(
        &self,
        database: &Database,
        difficulty: Difficulty,
        human_color: Color,
    ) -> Result<(), ConfigError> {
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached(
                "INSERT INTO config (id, difficulty, human_color) VALUES (1, ?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET
                    difficulty = excluded.difficulty,
                    human_color = excluded.human_color",
            )
            .map_err(db_error)?;
        stmt.execute(params![
            difficulty.as_str(),
            PlayerColor::from(human_color).as_str()
        ])
        .map_err(db_error)?;
        Ok(())
    }

    pub fn clear_key(&self, database: &Database) -> Result<(), ConfigError> {
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached(
                "UPDATE config SET key_nonce = NULL, key_ciphertext = NULL WHERE id = 1",
            )
            .map_err(db_error)?;
        stmt.execute([]).map_err(db_error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::TestDatabase;

    fn test_key() -> Key<Aes256Gcm> {
        Key::<Aes256Gcm>::try_from([7u8; 32].as_slice()).unwrap()
    }

    struct TestStore {
        store: ConfigStore,
        database: Database,
        _test_db: TestDatabase,
    }

    fn store(name: &str) -> TestStore {
        let db = TestDatabase::new(name);
        TestStore {
            store: ConfigStore::with_key(test_key()),
            database: db.open().unwrap(),
            _test_db: db,
        }
    }

    #[test]
    fn save_and_load_roundtrip() {
        let store = store("roundtrip");
        store
            .store
            .save(
                &store.database,
                Some("sk-test-key"),
                Some("https://api.openai.com/v1"),
                Some("gpt-4o-mini"),
                None,
            )
            .unwrap();
        let cfg = store.store.load(&store.database).unwrap();
        assert_eq!(cfg.network.api_key.as_deref(), Some("sk-test-key"));
        assert_eq!(
            cfg.network.base_url.as_deref(),
            Some("https://api.openai.com/v1")
        );
        assert_eq!(cfg.network.model.as_deref(), Some("gpt-4o-mini"));
        assert_eq!(cfg.network.language, None);
    }

    #[test]
    fn language_roundtrip() {
        let store = store("language");
        store
            .store
            .save(&store.database, None, None, None, Some("de"))
            .unwrap();
        let cfg = store.store.load(&store.database).unwrap();
        assert_eq!(cfg.network.language.as_deref(), Some("de"));
        store
            .store
            .save(&store.database, None, None, None, Some("system"))
            .unwrap();
        let cfg = store.store.load(&store.database).unwrap();
        assert_eq!(cfg.network.language.as_deref(), Some("system"));
    }

    #[test]
    fn legacy_database_gets_language_column() {
        // Simulate a database created before the language column existed.
        let db = TestDatabase::new("legacy");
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
                INSERT INTO meta (id, encryption_key) VALUES (1, '0707070707070707070707070707070707070707070707070707070707070707');
                INSERT INTO config (id, base_url, model) VALUES (1, 'http://localhost:11434/v1', 'qwen2.5');",
            )
            .unwrap();
        }
        {
            let database = db.open().unwrap();
            let store = ConfigStore::new(&database).unwrap();
            let cfg = store.load(&database).unwrap();
            assert_eq!(
                cfg.network.base_url.as_deref(),
                Some("http://localhost:11434/v1")
            );
            assert_eq!(cfg.network.language, None);
            store
                .save(
                    &database,
                    None,
                    Some("http://localhost:11434/v1"),
                    Some("qwen2.5"),
                    Some("fr"),
                )
                .unwrap();
            let cfg = store.load(&database).unwrap();
            assert_eq!(cfg.network.language.as_deref(), Some("fr"));
        }
    }

    #[test]
    fn invalid_config_row_is_reported_not_replaced_by_defaults() {
        let store = store("invalid-row");
        store
            .store
            .save(&store.database, None, None, None, None)
            .unwrap();
        let conn = store.database.connection();
        conn.execute(
            "UPDATE config SET autosave_enabled = 'broken' WHERE id = 1",
            [],
        )
        .unwrap();
        assert!(store.store.load(&store.database).is_err());
    }

    #[test]
    fn corrupt_encryption_key_is_not_silently_regenerated() {
        let db = TestDatabase::new("corrupt-key");
        {
            let database = db.open().unwrap();
            ConfigStore::new(&database).unwrap();
        }
        let conn = db.connection();
        conn.execute(
            "UPDATE meta SET encryption_key = 'not-hex' WHERE id = 1",
            [],
        )
        .unwrap();
        assert!(ConfigStore::new(&db.open().unwrap()).is_err());
        let stored: String = conn
            .query_row("SELECT encryption_key FROM meta WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(stored, "not-hex");
    }

    #[test]
    fn autosave_setting_survives_regular_config_save() {
        let store = store("autosave-setting");
        assert!(store.store.load(&store.database).unwrap().autosave_enabled);
        store.store.set_autosave(&store.database, false).unwrap();
        assert!(!store.store.load(&store.database).unwrap().autosave_enabled);
        store
            .store
            .save(
                &store.database,
                None,
                Some("http://localhost:11434/v1"),
                None,
                Some("ru"),
            )
            .unwrap();
        let config = store.store.load(&store.database).unwrap();
        assert!(!config.autosave_enabled);
        assert_eq!(
            config.network.base_url.as_deref(),
            Some("http://localhost:11434/v1")
        );
        store.store.set_autosave(&store.database, true).unwrap();
        assert!(store.store.load(&store.database).unwrap().autosave_enabled);
    }

    #[test]
    fn game_preferences_survive_other_config_changes() {
        let store = store("game-preferences");
        store
            .store
            .set_game_preferences(&store.database, Difficulty::Expert, Color::Black)
            .unwrap();
        store.store.set_autosave(&store.database, false).unwrap();
        store
            .store
            .save(
                &store.database,
                None,
                Some("http://localhost:11434/v1"),
                None,
                Some("ru"),
            )
            .unwrap();

        let config = store.store.load(&store.database).unwrap();
        assert_eq!(config.difficulty, Difficulty::Expert);
        assert_eq!(config.human_color, Color::Black);
        assert!(!config.autosave_enabled);
        assert_eq!(config.network.language.as_deref(), Some("ru"));
    }

    #[test]
    fn invalid_game_preferences_are_reported() {
        let store = store("invalid-game-preferences");
        store
            .store
            .save(&store.database, None, None, None, None)
            .unwrap();
        store
            .database
            .connection()
            .execute(
                "UPDATE config SET difficulty = 'impossible' WHERE id = 1",
                [],
            )
            .unwrap();
        assert!(matches!(
            store.store.load(&store.database),
            Err(ConfigError::InvalidDifficulty { .. })
        ));

        store
            .database
            .connection()
            .execute(
                "UPDATE config SET difficulty = 'expert', human_color = 'green' WHERE id = 1",
                [],
            )
            .unwrap();
        assert!(matches!(
            store.store.load(&store.database),
            Err(ConfigError::InvalidPlayerColor { .. })
        ));
    }

    #[test]
    fn load_without_row_returns_default() {
        let store = store("empty");
        let cfg = store.store.load(&store.database).unwrap();
        assert_eq!(cfg, ConfigSnapshot::default());
    }

    #[test]
    fn save_without_key_stores_no_key() {
        let store = store("nokey");
        store
            .store
            .save(
                &store.database,
                None,
                Some("http://localhost:11434/v1"),
                Some("qwen2.5"),
                None,
            )
            .unwrap();
        let cfg = store.store.load(&store.database).unwrap();
        assert_eq!(cfg.network.api_key, None);
        assert_eq!(
            cfg.network.base_url.as_deref(),
            Some("http://localhost:11434/v1")
        );
        assert_eq!(cfg.network.model.as_deref(), Some("qwen2.5"));
    }

    #[test]
    fn clear_key_removes_key_but_keeps_fields() {
        let store = store("clear");
        store
            .store
            .save(
                &store.database,
                Some("sk-secret"),
                Some("https://api.openai.com/v1"),
                Some("gpt-4o-mini"),
                None,
            )
            .unwrap();
        store.store.clear_key(&store.database).unwrap();
        let cfg = store.store.load(&store.database).unwrap();
        assert_eq!(cfg.network.api_key, None);
        assert_eq!(
            cfg.network.base_url.as_deref(),
            Some("https://api.openai.com/v1")
        );
        assert_eq!(cfg.network.model.as_deref(), Some("gpt-4o-mini"));
    }

    #[test]
    fn save_without_key_overwrites_previous_key() {
        let store = store("overwrite");
        store
            .store
            .save(&store.database, Some("sk-old"), None, None, None)
            .unwrap();
        store
            .store
            .save(&store.database, None, None, None, None)
            .unwrap();
        let cfg = store.store.load(&store.database).unwrap();
        assert_eq!(cfg.network.api_key, None);
    }

    #[test]
    fn encryption_key_persists_in_sqlite_across_stores() {
        let db = TestDatabase::new("persist");
        {
            let database = db.open().unwrap();
            let store = ConfigStore::new(&database).unwrap();
            store
                .save(
                    &database,
                    Some("sk-secret"),
                    Some("https://api.openai.com/v1"),
                    Some("gpt-4o-mini"),
                    None,
                )
                .unwrap();
        }
        {
            let database = db.open().unwrap();
            let store = ConfigStore::new(&database).unwrap();
            let cfg = store.load(&database).unwrap();
            assert_eq!(cfg.network.api_key.as_deref(), Some("sk-secret"));
            assert_eq!(
                cfg.network.base_url.as_deref(),
                Some("https://api.openai.com/v1")
            );
        }
    }

    #[test]
    fn ensure_parent_dir_creates_missing_directories() {
        let root = std::env::temp_dir().join(format!("airook-parent-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("nested").join("config.db");
        ensure_parent_dir(&path).unwrap();
        assert!(path.parent().unwrap().is_dir());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn project_database_is_copied_and_preserved() {
        let root =
            Path::new("target").join(format!("airook-migration-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project_db = root.join("project").join(DB_FILE);
        std::fs::create_dir_all(project_db.parent().unwrap()).unwrap();
        let destination = root.join("AIRook").join(DB_FILE);
        std::fs::write(&project_db, b"existing saves").unwrap();

        migrate_project_db_from(&destination, &project_db).unwrap();

        assert_eq!(std::fs::read(&project_db).unwrap(), b"existing saves");
        assert_eq!(std::fs::read(&destination).unwrap(), b"existing saves");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn migration_does_not_replace_existing_database() {
        let root =
            Path::new("target").join(format!("airook-migration-existing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project_db = root.join("project").join(DB_FILE);
        std::fs::create_dir_all(project_db.parent().unwrap()).unwrap();
        let destination = root.join(DB_FILE);
        std::fs::write(&project_db, b"old saves").unwrap();
        std::fs::write(&destination, b"current saves").unwrap();

        migrate_project_db_from(&destination, &project_db).unwrap();

        assert_eq!(std::fs::read(&destination).unwrap(), b"current saves");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn incomplete_encrypted_key_material_is_rejected() {
        let store = store("incomplete-key-material");
        for statement in [
            "UPDATE config SET key_nonce = NULL WHERE id = 1",
            "UPDATE config SET key_ciphertext = NULL WHERE id = 1",
        ] {
            store
                .store
                .save(&store.database, Some("sk-secret"), None, None, None)
                .unwrap();
            store.database.connection().execute(statement, []).unwrap();
            assert!(matches!(
                store.store.load(&store.database),
                Err(ConfigError::IncompleteKeyMaterial)
            ));
        }
    }

    #[test]
    fn hex_roundtrip_and_length_check() {
        let bytes = [0xde, 0xad, 0xbe, 0xef, 0x00, 0xff];
        let hex = hex_encode(&bytes);
        assert_eq!(hex, "deadbeef00ff");
        assert_eq!(hex_decode(&hex).unwrap(), bytes);
        assert!(hex_decode("zz").is_err());
        assert!(hex_decode("abc").is_err()); // odd length
    }
}
