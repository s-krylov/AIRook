use rust_i18n::t;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseContext {
    Open,
    Migrate,
    Config,
    Saves,
}

impl DatabaseContext {
    fn label(self) -> String {
        match self {
            Self::Open => t!("errors.database_context_open").to_string(),
            Self::Migrate => t!("errors.database_context_migrate").to_string(),
            Self::Config => t!("errors.database_context_config").to_string(),
            Self::Saves => t!("errors.database_context_saves").to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum DatabaseError {
    Sql {
        context: DatabaseContext,
        detail: String,
    },
    UnsupportedSchemaVersion {
        version: u32,
    },
}

impl DatabaseError {
    pub fn sql(context: DatabaseContext, error: impl std::fmt::Display) -> Self {
        Self::Sql {
            context,
            detail: error.to_string(),
        }
    }
}

impl std::fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Sql { context, detail } => t!(
                "errors.database_sql",
                context = context.label(),
                detail = detail.clone()
            )
            .to_string(),
            Self::UnsupportedSchemaVersion { version } => {
                t!("errors.database_newer_schema", version = *version).to_string()
            }
        };
        f.write_str(&message)
    }
}

impl std::error::Error for DatabaseError {}

#[derive(Clone, Debug)]
pub enum ConfigError {
    Database(DatabaseError),
    DataDirectoryUnavailable {
        variable: &'static str,
    },
    CreateDataDirectory {
        path: PathBuf,
        detail: String,
    },
    MigrateProjectDatabase {
        source: PathBuf,
        destination: PathBuf,
        detail: String,
    },
    InvalidKeyHexLength,
    InvalidKeyHex {
        detail: String,
    },
    InvalidKeyLength {
        actual: usize,
    },
    IncompleteKeyMaterial,
    InvalidPlayerColor {
        value: String,
    },
    InvalidDifficulty {
        value: String,
    },
    Crypto {
        detail: String,
    },
}

impl From<DatabaseError> for ConfigError {
    fn from(error: DatabaseError) -> Self {
        Self::Database(error)
    }
}

impl From<crate::game::InvalidPlayerColorCode> for ConfigError {
    fn from(error: crate::game::InvalidPlayerColorCode) -> Self {
        Self::InvalidPlayerColor { value: error.value }
    }
}

impl From<crate::game::InvalidDifficultyCode> for ConfigError {
    fn from(error: crate::game::InvalidDifficultyCode) -> Self {
        Self::InvalidDifficulty { value: error.value }
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Database(error) => return error.fmt(f),
            Self::DataDirectoryUnavailable { variable } => {
                t!("errors.data_directory_unavailable", variable = *variable).to_string()
            }
            Self::CreateDataDirectory { path, detail } => t!(
                "errors.create_data_directory",
                path = path.display().to_string(),
                detail = detail.clone()
            )
            .to_string(),
            Self::MigrateProjectDatabase {
                source,
                destination,
                detail,
            } => t!(
                "errors.migrate_legacy_database",
                source = source.display().to_string(),
                destination = destination.display().to_string(),
                detail = detail.clone()
            )
            .to_string(),
            Self::InvalidKeyHexLength => t!("errors.config_hex_length").to_string(),
            Self::InvalidKeyHex { detail } => {
                t!("errors.config_hex_value", detail = detail.clone()).to_string()
            }
            Self::InvalidKeyLength { actual } => {
                t!("errors.config_key_length", actual = *actual).to_string()
            }
            Self::IncompleteKeyMaterial => t!("errors.config_incomplete_key").to_string(),
            Self::InvalidPlayerColor { value } => {
                t!("errors.config_player_color", value = value.clone()).to_string()
            }
            Self::InvalidDifficulty { value } => {
                t!("errors.config_difficulty", value = value.clone()).to_string()
            }
            Self::Crypto { detail } => {
                t!("errors.config_crypto", detail = detail.clone()).to_string()
            }
        };
        f.write_str(&message)
    }
}

impl std::error::Error for ConfigError {}

#[derive(Clone, Debug)]
pub enum StorageError {
    Database(DatabaseError),
    InvalidPlayerColor { value: String },
    InvalidPiece { value: String },
    InvalidDifficulty { value: String },
    InvalidLastMove { value: String },
    InvalidMoveCount { value: i64 },
    InvalidHistory { detail: String },
    InvalidCaptures { detail: String },
    EncodeHistory { detail: String },
    EncodeCaptures { detail: String },
    NotFound { id: i64 },
}

impl From<DatabaseError> for StorageError {
    fn from(error: DatabaseError) -> Self {
        Self::Database(error)
    }
}

impl From<crate::game::InvalidPlayerColorCode> for StorageError {
    fn from(error: crate::game::InvalidPlayerColorCode) -> Self {
        Self::InvalidPlayerColor { value: error.value }
    }
}

impl From<crate::game::InvalidDifficultyCode> for StorageError {
    fn from(error: crate::game::InvalidDifficultyCode) -> Self {
        Self::InvalidDifficulty { value: error.value }
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::Database(error) => return error.fmt(f),
            Self::InvalidPlayerColor { value } => {
                t!("errors.saved_player_color", value = value.clone()).to_string()
            }
            Self::InvalidPiece { value } => {
                t!("errors.saved_piece", value = value.clone()).to_string()
            }
            Self::InvalidDifficulty { value } => {
                t!("errors.saved_difficulty", value = value.clone()).to_string()
            }
            Self::InvalidLastMove { value } => {
                t!("errors.saved_last_move", value = value.clone()).to_string()
            }
            Self::InvalidMoveCount { value } => {
                t!("errors.saved_move_count", value = *value).to_string()
            }
            Self::InvalidHistory { detail } => {
                t!("errors.saved_history", detail = detail.clone()).to_string()
            }
            Self::InvalidCaptures { detail } => {
                t!("errors.saved_captures", detail = detail.clone()).to_string()
            }
            Self::EncodeHistory { detail } => {
                t!("errors.encode_history", detail = detail.clone()).to_string()
            }
            Self::EncodeCaptures { detail } => {
                t!("errors.encode_captures", detail = detail.clone()).to_string()
            }
            Self::NotFound { id } => t!("errors.saved_game_not_found", id = *id).to_string(),
        };
        f.write_str(&message)
    }
}

impl std::error::Error for StorageError {}

#[derive(Clone, Debug)]
pub enum DbError {
    Config(ConfigError),
    Storage(StorageError),
    WorkerStart { detail: String },
    WorkerStopped,
}

impl From<ConfigError> for DbError {
    fn from(error: ConfigError) -> Self {
        Self::Config(error)
    }
}

impl From<StorageError> for DbError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(error) => error.fmt(f),
            Self::Storage(error) => error.fmt(f),
            Self::WorkerStart { detail } => {
                f.write_str(t!("errors.db_worker_start", detail = detail.clone()).as_ref())
            }
            Self::WorkerStopped => f.write_str(t!("errors.db_worker_stopped").as_ref()),
        }
    }
}

impl std::error::Error for DbError {}
