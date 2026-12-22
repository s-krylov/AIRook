use crate::ai::{AiClient, AiError, RequestControl};
use crate::config::{ConfigSnapshot, NetworkConfig};
use crate::db_worker::DbWorker;
use crate::error::DbError;

#[derive(Debug)]
pub enum AppServicesError {
    Database(DbError),
    Ai(AiError),
}

impl From<DbError> for AppServicesError {
    fn from(error: DbError) -> Self {
        Self::Database(error)
    }
}

impl From<AiError> for AppServicesError {
    fn from(error: AiError) -> Self {
        Self::Ai(error)
    }
}

impl std::fmt::Display for AppServicesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => error.fmt(f),
            Self::Ai(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for AppServicesError {}

/// Long-lived dependencies created once and reused by the UI and workers.
pub struct AppServices {
    pub config: ConfigSnapshot,
    pub db: DbWorker,
    pub ai_client: AiClient,
}

impl AppServices {
    pub fn new() -> Result<Self, AppServicesError> {
        let (db, config) = DbWorker::start()?;
        let mut ai_client = AiClient::from_network_config(&config.network)?;
        ai_client.ensure_model(&RequestControl::new())?;
        Ok(Self {
            config,
            db,
            ai_client,
        })
    }

    pub fn update_network_config(&mut self, config: NetworkConfig) -> Result<(), AiError> {
        let mut ai_client = AiClient::from_network_config(&config)?;
        ai_client.ensure_model(&RequestControl::new())?;
        self.ai_client = ai_client;
        self.config.network = config;
        Ok(())
    }
}
