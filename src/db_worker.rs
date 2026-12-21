use crate::config::{ConfigSnapshot, ConfigStore};
use crate::database::Database;
#[cfg(test)]
use crate::database::TestDatabase;
use crate::error::DbError;
use crate::game::Difficulty;
use crate::game_session::GameSnapshot;
use crate::storage::{GameStore, SaveSummary, SavedGame};
use chess::Color;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbOperation {
    SaveManual,
    Autosave,
    ListSaves,
    LoadGame,
    DeleteGame,
    SaveSettings,
    SetAutosave,
    SavePreferences,
    ClearKey,
}

#[derive(Debug)]
pub enum DbEvent {
    ManualSaved {
        request_id: u64,
        generation: u64,
        id: i64,
    },
    Autosaved {
        request_id: u64,
    },
    SavesListed {
        request_id: u64,
        saves: Vec<SaveSummary>,
    },
    GameLoaded {
        request_id: u64,
        saved: SavedGame,
    },
    GameDeleted {
        request_id: u64,
        id: i64,
    },
    SettingsSaved {
        request_id: u64,
        config: ConfigSnapshot,
    },
    AutosaveChanged {
        request_id: u64,
        enabled: bool,
    },
    PreferencesChanged {
        request_id: u64,
        difficulty: Difficulty,
        human_color: Color,
    },
    KeyCleared {
        request_id: u64,
        config: ConfigSnapshot,
    },
    Error {
        request_id: u64,
        operation: DbOperation,
        generation: Option<u64>,
        error: DbError,
    },
    Stopped,
}

impl DbEvent {
    fn request_id(&self) -> Option<u64> {
        match self {
            Self::ManualSaved { request_id, .. }
            | Self::Autosaved { request_id, .. }
            | Self::SavesListed { request_id, .. }
            | Self::GameLoaded { request_id, .. }
            | Self::GameDeleted { request_id, .. }
            | Self::SettingsSaved { request_id, .. }
            | Self::AutosaveChanged { request_id, .. }
            | Self::PreferencesChanged { request_id, .. }
            | Self::KeyCleared { request_id, .. }
            | Self::Error { request_id, .. } => Some(*request_id),
            Self::Stopped => None,
        }
    }

    fn from_result<T, E: Into<DbError>>(
        request_id: u64,
        operation: DbOperation,
        generation: Option<u64>,
        result: Result<T, E>,
        success: impl FnOnce(T) -> Self,
    ) -> Self {
        match result {
            Ok(value) => success(value),
            Err(error) => Self::Error {
                request_id,
                operation,
                generation,
                error: error.into(),
            },
        }
    }
}

enum DbCommand {
    SaveManual {
        request_id: u64,
        generation: u64,
        snapshot: GameSnapshot,
        existing_id: Option<i64>,
        base_name: String,
    },
    Autosave {
        request_id: u64,
        generation: u64,
        snapshot: GameSnapshot,
    },
    ListSaves {
        request_id: u64,
    },
    LoadGame {
        request_id: u64,
        id: i64,
    },
    DeleteGame {
        request_id: u64,
        id: i64,
    },
    SaveSettings {
        request_id: u64,
        key: Option<String>,
        base_url: Option<String>,
        model: Option<String>,
        language: String,
    },
    SetAutosave {
        request_id: u64,
        enabled: bool,
    },
    SavePreferences {
        request_id: u64,
        difficulty: Difficulty,
        human_color: Color,
    },
    ClearKey {
        request_id: u64,
    },
    Shutdown,
}

/// UI-side handle. SQLite itself is created, used, and dropped on the worker thread.
struct Stores {
    database: Database,
    config: ConfigStore,
}

impl Stores {
    fn open_default() -> Result<(Self, ConfigSnapshot), DbError> {
        let database = Database::open_default()?;
        Self::open(database)
    }

    #[cfg(test)]
    fn open_test(uri: String) -> Result<(Self, ConfigSnapshot), DbError> {
        let database = Database::open_in_memory(&uri)?;
        Self::open(database)
    }

    fn open(database: Database) -> Result<(Self, ConfigSnapshot), DbError> {
        let config = ConfigStore::new(&database)?;
        let snapshot = config.load(&database)?;
        Ok((Self { database, config }, snapshot))
    }
}

/// UI-side handle. SQLite itself is created, used, and dropped on the worker thread.
pub struct DbWorker {
    sender: Sender<DbCommand>,
    receiver: Receiver<DbEvent>,
    next_request_id: u64,
    in_flight: usize,
    stopped: bool,
    join: Option<JoinHandle<()>>,
}

impl DbWorker {
    pub fn start() -> Result<(Self, ConfigSnapshot), DbError> {
        Self::start_with(Stores::open_default)
    }

    #[cfg(test)]
    pub(crate) fn start_in_memory(
        database: &TestDatabase,
    ) -> Result<(Self, ConfigSnapshot), DbError> {
        let uri = database.uri().to_string();
        Self::start_with(move || Stores::open_test(uri))
    }

    fn start_with(
        open_store: impl FnOnce() -> Result<(Stores, ConfigSnapshot), DbError> + Send + 'static,
    ) -> Result<(Self, ConfigSnapshot), DbError> {
        let (sender, command_receiver) = mpsc::channel();
        let (event_sender, receiver) = mpsc::channel();
        let (startup_sender, startup_receiver) = mpsc::sync_channel(1);
        let join = thread::Builder::new()
            .name("airook-db".to_string())
            .spawn(move || {
                let (mut stores, config) = match open_store() {
                    Ok(started) => started,
                    Err(error) => {
                        let _ = startup_sender.send(Err(error));
                        return;
                    }
                };
                if startup_sender.send(Ok(config)).is_err() {
                    return;
                }

                while let Ok(command) = command_receiver.recv() {
                    if matches!(command, DbCommand::Shutdown) {
                        break;
                    }
                    let event = handle_command(&mut stores, command);
                    if event_sender.send(event).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| DbError::WorkerStart {
                detail: error.to_string(),
            })?;

        let config = startup_receiver
            .recv()
            .map_err(|_| DbError::WorkerStopped)??;
        Ok((
            Self {
                sender,
                receiver,
                next_request_id: 0,
                in_flight: 0,
                stopped: false,
                join: Some(join),
            },
            config,
        ))
    }

    pub fn save_manual(
        &mut self,
        generation: u64,
        snapshot: GameSnapshot,
        existing_id: Option<i64>,
        base_name: String,
    ) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::SaveManual {
            request_id,
            generation,
            snapshot,
            existing_id,
            base_name,
        })
    }

    pub fn autosave(&mut self, generation: u64, snapshot: GameSnapshot) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::Autosave {
            request_id,
            generation,
            snapshot,
        })
    }

    pub fn list_saves(&mut self) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::ListSaves { request_id })
    }

    pub fn load_game(&mut self, id: i64) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::LoadGame { request_id, id })
    }

    pub fn delete_game(&mut self, id: i64) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::DeleteGame { request_id, id })
    }

    pub fn save_settings(
        &mut self,
        key: Option<String>,
        base_url: Option<String>,
        model: Option<String>,
        language: String,
    ) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::SaveSettings {
            request_id,
            key,
            base_url,
            model,
            language,
        })
    }

    pub fn set_autosave(&mut self, enabled: bool) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::SetAutosave {
            request_id,
            enabled,
        })
    }

    pub fn save_preferences(
        &mut self,
        difficulty: Difficulty,
        human_color: Color,
    ) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::SavePreferences {
            request_id,
            difficulty,
            human_color,
        })
    }

    pub fn clear_key(&mut self) -> Result<u64, DbError> {
        self.send(|request_id| DbCommand::ClearKey { request_id })
    }

    pub fn poll(&mut self) -> Vec<DbEvent> {
        if self.stopped {
            return Vec::new();
        }
        let mut events = Vec::new();
        loop {
            match self.receiver.try_recv() {
                Ok(event) => {
                    if event.request_id().is_some() {
                        self.in_flight = self.in_flight.saturating_sub(1);
                    }
                    events.push(event);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.in_flight = 0;
                    self.stopped = true;
                    events.push(DbEvent::Stopped);
                    break;
                }
            }
        }
        events
    }

    pub fn is_in_flight(&self) -> bool {
        self.in_flight > 0
    }

    fn send(&mut self, build: impl FnOnce(u64) -> DbCommand) -> Result<u64, DbError> {
        if self.stopped {
            return Err(DbError::WorkerStopped);
        }
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let request_id = self.next_request_id;
        self.sender
            .send(build(request_id))
            .map_err(|_| DbError::WorkerStopped)?;
        self.in_flight += 1;
        Ok(request_id)
    }
}

impl Drop for DbWorker {
    fn drop(&mut self) {
        let _ = self.sender.send(DbCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn handle_command(stores: &mut Stores, command: DbCommand) -> DbEvent {
    match command {
        DbCommand::SaveManual {
            request_id,
            generation,
            snapshot,
            existing_id,
            base_name,
        } => {
            let result =
                GameStore::save_manual(&mut stores.database, &snapshot, existing_id, &base_name);
            DbEvent::from_result(
                request_id,
                DbOperation::SaveManual,
                Some(generation),
                result,
                |id| DbEvent::ManualSaved {
                    request_id,
                    generation,
                    id,
                },
            )
        }
        DbCommand::Autosave {
            request_id,
            generation,
            snapshot,
        } => {
            let result = GameStore::autosave(&stores.database, &snapshot);
            DbEvent::from_result(
                request_id,
                DbOperation::Autosave,
                Some(generation),
                result,
                |()| DbEvent::Autosaved { request_id },
            )
        }
        DbCommand::ListSaves { request_id } => {
            let result = GameStore::list(&stores.database);
            DbEvent::from_result(request_id, DbOperation::ListSaves, None, result, |saves| {
                DbEvent::SavesListed { request_id, saves }
            })
        }
        DbCommand::LoadGame { request_id, id } => {
            let result = GameStore::load(&stores.database, id);
            DbEvent::from_result(request_id, DbOperation::LoadGame, None, result, |saved| {
                DbEvent::GameLoaded { request_id, saved }
            })
        }
        DbCommand::DeleteGame { request_id, id } => {
            let result = GameStore::delete(&stores.database, id);
            DbEvent::from_result(request_id, DbOperation::DeleteGame, None, result, |()| {
                DbEvent::GameDeleted { request_id, id }
            })
        }
        DbCommand::SaveSettings {
            request_id,
            key,
            base_url,
            model,
            language,
        } => {
            let result = stores
                .config
                .save(
                    &stores.database,
                    key.as_deref(),
                    base_url.as_deref(),
                    model.as_deref(),
                    Some(&language),
                )
                .and_then(|()| stores.config.load(&stores.database));
            DbEvent::from_result(
                request_id,
                DbOperation::SaveSettings,
                None,
                result,
                |config| DbEvent::SettingsSaved { request_id, config },
            )
        }
        DbCommand::SetAutosave {
            request_id,
            enabled,
        } => {
            let result = stores.config.set_autosave(&stores.database, enabled);
            DbEvent::from_result(request_id, DbOperation::SetAutosave, None, result, |()| {
                DbEvent::AutosaveChanged {
                    request_id,
                    enabled,
                }
            })
        }
        DbCommand::SavePreferences {
            request_id,
            difficulty,
            human_color,
        } => {
            let result =
                stores
                    .config
                    .set_game_preferences(&stores.database, difficulty, human_color);
            DbEvent::from_result(
                request_id,
                DbOperation::SavePreferences,
                None,
                result,
                |()| DbEvent::PreferencesChanged {
                    request_id,
                    difficulty,
                    human_color,
                },
            )
        }
        DbCommand::ClearKey { request_id } => {
            let result = stores
                .config
                .clear_key(&stores.database)
                .and_then(|()| stores.config.load(&stores.database));
            DbEvent::from_result(request_id, DbOperation::ClearKey, None, result, |config| {
                DbEvent::KeyCleared { request_id, config }
            })
        }
        DbCommand::Shutdown => unreachable!("shutdown is handled by the worker loop"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_session::GameSession;
    use std::time::{Duration, Instant};

    fn next_event(worker: &mut DbWorker) -> DbEvent {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let events = worker.poll();
            if !events.is_empty() {
                assert_eq!(events.len(), 1);
                return events.into_iter().next().unwrap();
            }
            assert!(Instant::now() < deadline, "database worker timed out");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn worker_roundtrips_settings_and_saved_games() {
        let db = TestDatabase::new("db-worker-roundtrip");
        let (mut worker, initial) = DbWorker::start_in_memory(&db).unwrap();
        assert_eq!(initial, ConfigSnapshot::default());

        let settings_id = worker
            .save_settings(
                Some("sk-test".to_string()),
                Some("https://example.test/v1".to_string()),
                Some("test-model".to_string()),
                "ru".to_string(),
            )
            .unwrap();
        match next_event(&mut worker) {
            DbEvent::SettingsSaved { request_id, config } => {
                assert_eq!(request_id, settings_id);
                assert_eq!(config.network.api_key.as_deref(), Some("sk-test"));
                assert_eq!(config.network.language.as_deref(), Some("ru"));
            }
            event => panic!("unexpected event: {event:?}"),
        }

        let snapshot = GameSession::new(Difficulty::Intermediate, Color::White, 1)
            .snapshot()
            .unwrap();
        let save_id = worker
            .save_manual(1, snapshot, None, "Game".to_string())
            .unwrap();
        let saved_id = match next_event(&mut worker) {
            DbEvent::ManualSaved {
                request_id,
                generation,
                id,
            } => {
                assert_eq!(request_id, save_id);
                assert_eq!(generation, 1);
                id
            }
            event => panic!("unexpected event: {event:?}"),
        };

        let load_id = worker.load_game(saved_id).unwrap();
        match next_event(&mut worker) {
            DbEvent::GameLoaded { request_id, saved } => {
                assert_eq!(request_id, load_id);
                assert_eq!(saved.id, saved_id);
                assert!(!saved.is_autosave);
            }
            event => panic!("unexpected event: {event:?}"),
        }
        assert!(!worker.is_in_flight());
    }

    #[test]
    fn operation_errors_are_events_and_worker_keeps_running() {
        let db = TestDatabase::new("db-worker-errors");
        let (mut worker, _) = DbWorker::start_in_memory(&db).unwrap();
        let missing_id = worker.load_game(999).unwrap();
        match next_event(&mut worker) {
            DbEvent::Error {
                request_id,
                operation,
                ..
            } => {
                assert_eq!(request_id, missing_id);
                assert_eq!(operation, DbOperation::LoadGame);
            }
            event => panic!("unexpected event: {event:?}"),
        }

        let list_id = worker.list_saves().unwrap();
        match next_event(&mut worker) {
            DbEvent::SavesListed { request_id, saves } => {
                assert_eq!(request_id, list_id);
                assert!(saves.is_empty());
            }
            event => panic!("unexpected event: {event:?}"),
        }
    }

    #[test]
    fn drop_flushes_queued_autosave() {
        let db = TestDatabase::new("db-worker-shutdown");
        let (mut worker, _) = DbWorker::start_in_memory(&db).unwrap();
        let snapshot = GameSession::new(Difficulty::Expert, Color::Black, 7)
            .snapshot()
            .unwrap();
        worker.autosave(7, snapshot.clone()).unwrap();
        drop(worker);

        let database = db.open().unwrap();
        let _config = ConfigStore::new(&database).unwrap();
        let saves = GameStore::list(&database).unwrap();
        assert_eq!(saves.len(), 1);
        assert!(saves[0].is_autosave);
        let saved = GameStore::load(&database, saves[0].id).unwrap();
        assert_eq!(saved.snapshot, snapshot);
    }
}
