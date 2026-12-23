mod board;
mod modals;
mod panels;
mod startup_error;
mod theme;

pub use startup_error::StartupErrorApp;

use crate::ai::AiError;
use crate::ai_worker::{AiOutcome, AiWorker, RequestKind};
use crate::app::AppServices;
use crate::config::NetworkConfig;
use crate::db_worker::{DbEvent, DbOperation};
use crate::error::DbError;
use crate::game::{Difficulty, Game, GameError, GameResult};
use crate::game_session::GameSession;
use crate::i18n::Language;
use crate::storage::SaveSummary;
use chess::{ChessMove, Color, Piece, Square};
use eframe::egui;
use rust_i18n::t;
use theme::ANIM_SECS;

struct AnimMove {
    from: Square,
    to: Square,
    piece: Piece,
    started: f64,
}

#[derive(Clone, Debug)]
enum AppError {
    Storage {
        operation: DbOperation,
        error: DbError,
    },
    AiMove(AiError),
    AiHint(AiError),
    AiClient(AiError),
    AiMoveRejected {
        uci: String,
        error: GameError,
    },
    Move(GameError),
    Game(GameError),
}

impl AppError {
    fn database_operation(&self) -> Option<DbOperation> {
        match self {
            Self::Storage { operation, .. } => Some(*operation),
            _ => None,
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Storage { error, .. } => error.fmt(f),
            Self::AiMove(error) | Self::AiHint(error) | Self::AiClient(error) => error.fmt(f),
            Self::AiMoveRejected { uci, error } => f.write_str(
                t!(
                    "errors.ai_move",
                    uci = uci.clone(),
                    detail = error.to_string()
                )
                .as_ref(),
            ),
            Self::Move(error) => {
                f.write_str(t!("errors.move_failed", detail = error.to_string()).as_ref())
            }
            Self::Game(error) => error.fmt(f),
        }
    }
}

/// Status-card message. Stored as an enum so switching the UI language
/// re-renders it immediately.
#[derive(Clone, Debug)]
enum StatusMsg {
    Initial,
    GameStarted,
    AiThinking,
    AiHintThinking,
    HintReady,
    HintFailed,
    AiNoResponse,
    YourTurn,
    MoveMade,
    GameOver(GameResult),
    AiInvalidMove,
    AiIllegalMove,
    SettingsSaved,
    KeyRemoved,
    GameSaved,
    GameLoaded,
}

impl StatusMsg {
    fn text(&self) -> String {
        match self {
            StatusMsg::Initial => t!("status.initial").to_string(),
            StatusMsg::GameStarted => t!("status.game_started").to_string(),
            StatusMsg::AiThinking => t!("status.ai_thinking").to_string(),
            StatusMsg::AiHintThinking => t!("status.ai_hint_thinking").to_string(),
            StatusMsg::HintReady => t!("status.hint_ready").to_string(),
            StatusMsg::HintFailed => t!("status.hint_failed").to_string(),
            StatusMsg::AiNoResponse => t!("status.ai_no_response").to_string(),
            StatusMsg::YourTurn => t!("status.your_turn").to_string(),
            StatusMsg::MoveMade => t!("status.move_made").to_string(),
            StatusMsg::GameOver(GameResult::Win) => t!("result.win").to_string(),
            StatusMsg::GameOver(GameResult::Lose) => t!("result.lose").to_string(),
            StatusMsg::GameOver(GameResult::Draw) => t!("result.draw").to_string(),
            StatusMsg::AiInvalidMove => t!("status.ai_invalid_move").to_string(),
            StatusMsg::AiIllegalMove => t!("status.ai_illegal_move").to_string(),
            StatusMsg::SettingsSaved => t!("status.settings_saved").to_string(),
            StatusMsg::KeyRemoved => t!("status.key_removed").to_string(),
            StatusMsg::GameSaved => t!("status.game_saved").to_string(),
            StatusMsg::GameLoaded => t!("status.game_loaded").to_string(),
        }
    }
}

#[derive(Clone, Debug)]
struct PendingAutosave {
    generation: u64,
    revision: u64,
    snapshot: crate::game_session::GameSnapshot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InFlightAutosave {
    request_id: u64,
    generation: u64,
    revision: u64,
}

pub struct ChessApp {
    services: AppServices,
    backend_text: String,
    settings_open: bool,
    settings_key: String,
    settings_base_url: String,
    settings_model: String,
    settings_language: Language,
    settings_error: Option<DbError>,
    game_session: Option<GameSession>,
    selected: Option<Square>,
    status: StatusMsg,
    error: Option<AppError>,
    hint_text: Option<String>,
    worker: AiWorker,
    next_generation: u64,
    anim: Option<AnimMove>,
    /// Holds a human pawn's source and destination while promotion is chosen.
    pending_promo: Option<(Square, Square)>,
    saves_open: bool,
    saves: Vec<SaveSummary>,
    saves_error: Option<AppError>,
    pending_delete_save: Option<i64>,
    pending_manual_save: Option<(u64, u64)>,
    pending_saves_list: Option<u64>,
    pending_load: Option<u64>,
    pending_save_delete: Option<(u64, i64)>,
    pending_settings: Option<u64>,
    pending_clear_key: Option<u64>,
    pending_autosave_setting: Option<(u64, bool)>,
    pending_preferences: Option<(u64, Difficulty, Color)>,
    autosave_request: Option<InFlightAutosave>,
    queued_autosave: Option<PendingAutosave>,
    last_autosaved: Option<(u64, u64)>,
}

impl ChessApp {
    pub fn new(services: AppServices) -> Self {
        let config = services.config.clone();
        let language = Language::from_code(config.network.language.as_deref());
        crate::i18n::apply(language);
        let backend_text = services.ai_client.describe();
        let worker = AiWorker::new(services.ai_client.clone());
        ChessApp {
            services,
            backend_text,
            settings_open: false,
            settings_key: String::new(),
            settings_base_url: String::new(),
            settings_model: String::new(),
            settings_language: language,
            settings_error: None,
            game_session: None,
            selected: None,
            status: StatusMsg::Initial,
            error: None,
            hint_text: None,
            worker,
            next_generation: 0,
            anim: None,
            pending_promo: None,
            saves_open: false,
            saves: Vec::new(),
            saves_error: None,
            pending_delete_save: None,
            pending_manual_save: None,
            pending_saves_list: None,
            pending_load: None,
            pending_save_delete: None,
            pending_settings: None,
            pending_clear_key: None,
            pending_autosave_setting: None,
            pending_preferences: None,
            autosave_request: None,
            queued_autosave: None,
            last_autosaved: None,
        }
    }

    fn game(&self) -> Option<&Game> {
        self.game_session.as_ref().map(|session| &session.game)
    }

    fn next_generation(&mut self) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1);
        self.next_generation
    }

    fn set_error(&mut self, error: AppError) {
        self.error = Some(error);
    }

    fn set_storage_error(&mut self, operation: DbOperation, error: DbError) {
        let error = AppError::Storage { operation, error };
        self.saves_error = Some(error.clone());
        self.set_error(error);
    }

    fn clear_storage_error(&mut self, operation: DbOperation) {
        if self
            .saves_error
            .as_ref()
            .and_then(AppError::database_operation)
            == Some(operation)
        {
            self.saves_error = None;
        }
        if self.error.as_ref().and_then(AppError::database_operation) == Some(operation) {
            self.error = None;
        }
    }

    fn set_saves_error(&mut self, operation: DbOperation, error: DbError) {
        self.saves_error = Some(AppError::Storage { operation, error });
    }

    fn autosave_enabled(&self) -> bool {
        self.pending_autosave_setting
            .map(|(_, enabled)| enabled)
            .unwrap_or(self.services.config.autosave_enabled)
    }

    fn save_game(&mut self) {
        let Some(session) = self.game_session.as_ref() else {
            return;
        };
        let generation = session.generation;
        let active_save_id = session.active_save_id;
        let snapshot = match session.snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.set_error(AppError::Game(error));
                return;
            }
        };
        if self
            .pending_manual_save
            .is_some_and(|(_, pending_generation)| pending_generation == generation)
        {
            return;
        }
        let base_name = t!("saves.default_name").to_string();
        match self
            .services
            .db
            .save_manual(generation, snapshot, active_save_id, base_name)
        {
            Ok(request_id) => {
                self.pending_manual_save = Some((request_id, generation));
            }
            Err(error) => self.set_storage_error(DbOperation::SaveManual, error),
        }
    }

    fn autosave_current_game(&mut self) {
        if !self.autosave_enabled() {
            return;
        }
        let Some(session) = self.game_session.as_ref() else {
            return;
        };
        let generation = session.generation;
        let revision = session.revision;
        let snapshot = match session.snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.set_error(AppError::Game(error));
                return;
            }
        };
        if self.last_autosaved == Some((generation, revision))
            || self.autosave_request.is_some_and(|request| {
                request.generation == generation && request.revision == revision
            })
            || self.queued_autosave.as_ref().is_some_and(|request| {
                request.generation == generation && request.revision == revision
            })
        {
            return;
        }

        let pending = PendingAutosave {
            generation,
            revision,
            snapshot,
        };
        if self.autosave_request.is_some() {
            // Keep only the newest state while SQLite is busy. Intermediate
            // positions are obsolete as soon as another move is applied.
            self.queued_autosave = Some(pending);
        } else {
            self.send_autosave(pending);
        }
    }

    fn send_autosave(&mut self, pending: PendingAutosave) {
        let PendingAutosave {
            generation,
            revision,
            snapshot,
        } = pending;
        match self.services.db.autosave(generation, snapshot) {
            Ok(request_id) => {
                self.autosave_request = Some(InFlightAutosave {
                    request_id,
                    generation,
                    revision,
                });
            }
            Err(error) => {
                self.autosave_request = None;
                if self.game_session.as_ref().map(|session| session.generation) == Some(generation)
                {
                    self.set_storage_error(DbOperation::Autosave, error);
                }
            }
        }
    }

    fn flush_queued_autosave(&mut self) {
        if self.autosave_request.is_some() || !self.autosave_enabled() {
            return;
        }
        if let Some(pending) = self.queued_autosave.take() {
            self.send_autosave(pending);
        }
    }

    fn refresh_saves(&mut self) {
        match self.services.db.list_saves() {
            Ok(request_id) => self.pending_saves_list = Some(request_id),
            Err(error) => self.set_saves_error(DbOperation::ListSaves, error),
        }
    }

    fn open_saves(&mut self) {
        self.saves_open = true;
        self.refresh_saves();
        self.pending_delete_save = None;
    }

    fn load_saved_game(&mut self, id: i64) {
        match self.services.db.load_game(id) {
            Ok(request_id) => {
                self.pending_load = Some(request_id);
                self.saves_error = None;
            }
            Err(error) => self.set_saves_error(DbOperation::LoadGame, error),
        }
    }

    fn install_saved_game(&mut self, saved: crate::storage::SavedGame) {
        let generation = self.next_generation.wrapping_add(1);
        let active_save_id = if saved.is_autosave {
            None
        } else {
            Some(saved.id)
        };
        let session = match GameSession::restore(saved.snapshot, active_save_id, generation) {
            Ok(session) => session,
            Err(error) => {
                self.saves_error = Some(AppError::Game(error));
                return;
            }
        };
        let should_spawn_ai = session.can_request_ai_move();
        let capabilities_changed = self.services.config.difficulty != session.game.difficulty;
        if capabilities_changed {
            self.worker.invalidate_model_capabilities();
        }
        self.services.config.difficulty = session.game.difficulty;
        self.services.config.human_color = session.game.human_color;

        // Install a fully restored session only after every parsing step passed.
        self.next_generation = generation;
        self.worker.cancel();
        self.game_session = Some(session);
        self.selected = None;
        self.hint_text = None;
        self.error = None;
        self.anim = None;
        self.pending_promo = None;
        self.saves_open = false;
        self.pending_delete_save = None;
        self.saves_error = None;
        self.status = StatusMsg::GameLoaded;
        self.save_preferences();
        self.autosave_current_game();
        if should_spawn_ai {
            self.spawn_ai_move();
        } else if capabilities_changed {
            self.spawn_model_capabilities();
        }
    }

    fn delete_saved_game(&mut self, id: i64) {
        match self.services.db.delete_game(id) {
            Ok(request_id) => self.pending_save_delete = Some((request_id, id)),
            Err(error) => self.set_saves_error(DbOperation::DeleteGame, error),
        }
    }

    fn set_autosave(&mut self, enabled: bool) {
        if self.pending_autosave_setting.is_some() {
            return;
        }
        if !enabled {
            self.queued_autosave = None;
        }
        match self.services.db.set_autosave(enabled) {
            Ok(request_id) => self.pending_autosave_setting = Some((request_id, enabled)),
            Err(error) => self.set_storage_error(DbOperation::SetAutosave, error),
        }
    }

    fn set_difficulty(&mut self, difficulty: Difficulty) {
        if self.services.config.difficulty == difficulty {
            return;
        }
        self.services.config.difficulty = difficulty;
        self.preferences_changed(true);
    }

    fn set_human_color(&mut self, human_color: Color) {
        if self.services.config.human_color == human_color {
            return;
        }
        self.services.config.human_color = human_color;
        self.preferences_changed(false);
    }

    fn preferences_changed(&mut self, capabilities_changed: bool) {
        self.worker.cancel();
        if capabilities_changed {
            self.worker.invalidate_model_capabilities();
        }
        self.selected = None;
        self.hint_text = None;
        self.pending_promo = None;
        let difficulty = self.services.config.difficulty;
        let human_color = self.services.config.human_color;
        let should_spawn_ai = if let Some(session) = self.game_session.as_mut() {
            session.set_preferences(difficulty, human_color);
            self.status = match session.game.result() {
                Some(result) => StatusMsg::GameOver(result),
                None => StatusMsg::YourTurn,
            };
            session.can_request_ai_move()
        } else {
            false
        };
        self.save_preferences();
        self.autosave_current_game();
        if should_spawn_ai {
            self.spawn_ai_move();
        } else if capabilities_changed {
            self.spawn_model_capabilities();
        }
    }

    fn save_preferences(&mut self) {
        let difficulty = self.services.config.difficulty;
        let human_color = self.services.config.human_color;
        match self.services.db.save_preferences(difficulty, human_color) {
            Ok(request_id) => {
                self.pending_preferences = Some((request_id, difficulty, human_color));
            }
            Err(error) => self.set_storage_error(DbOperation::SavePreferences, error),
        }
    }

    fn apply_network_config(&mut self, config: NetworkConfig) {
        self.worker.cancel();
        match self.services.update_network_config(config) {
            Ok(()) => {
                self.backend_text = self.services.ai_client.describe();
                self.worker.update_client(self.services.ai_client.clone());
            }
            Err(error) => self.set_error(AppError::AiClient(error)),
        }
    }

    fn drain_database(&mut self) -> bool {
        let events = self.services.db.poll();
        let drained = !events.is_empty();
        for event in events {
            match event {
                DbEvent::ManualSaved {
                    request_id,
                    generation,
                    id,
                } => {
                    if self.pending_manual_save != Some((request_id, generation)) {
                        continue;
                    }
                    self.pending_manual_save = None;
                    if self.game_session.as_ref().map(|session| session.generation)
                        != Some(generation)
                    {
                        continue;
                    }
                    if let Some(session) = self.game_session.as_mut() {
                        session.active_save_id = Some(id);
                    }
                    self.status = StatusMsg::GameSaved;
                    self.clear_storage_error(DbOperation::SaveManual);
                    if self.saves_open {
                        self.refresh_saves();
                    }
                }
                DbEvent::Autosaved { request_id } => {
                    let Some(request) = self.autosave_request else {
                        continue;
                    };
                    if request.request_id != request_id {
                        continue;
                    }
                    self.autosave_request = None;
                    self.last_autosaved = Some((request.generation, request.revision));
                    if self.game_session.as_ref().map(|session| session.generation)
                        == Some(request.generation)
                    {
                        self.clear_storage_error(DbOperation::Autosave);
                    }
                    self.flush_queued_autosave();
                }
                DbEvent::SavesListed { request_id, saves } => {
                    if self.pending_saves_list != Some(request_id) {
                        continue;
                    }
                    self.pending_saves_list = None;
                    if self.saves_open {
                        self.saves = saves;
                        self.clear_storage_error(DbOperation::ListSaves);
                    }
                }
                DbEvent::GameLoaded { request_id, saved } => {
                    if self.pending_load == Some(request_id) {
                        self.pending_load = None;
                        self.install_saved_game(saved);
                    }
                }
                DbEvent::GameDeleted { request_id, id } => {
                    if self.pending_save_delete == Some((request_id, id)) {
                        self.pending_save_delete = None;
                        self.pending_delete_save = None;
                        self.clear_storage_error(DbOperation::DeleteGame);
                    }
                    if let Some(session) = self.game_session.as_mut()
                        && session.active_save_id == Some(id)
                    {
                        session.active_save_id = None;
                    }
                    if self.saves_open {
                        self.refresh_saves();
                    }
                }
                DbEvent::SettingsSaved { request_id, config } => {
                    if self.pending_settings != Some(request_id) {
                        continue;
                    }
                    self.pending_settings = None;
                    let language = Language::from_code(config.network.language.as_deref());
                    crate::i18n::apply(language);
                    self.apply_network_config(config.network);
                    self.settings_language = language;
                    self.settings_open = false;
                    self.settings_error = None;
                    self.status = StatusMsg::SettingsSaved;
                }
                DbEvent::AutosaveChanged {
                    request_id,
                    enabled,
                } => {
                    if self.pending_autosave_setting.map(|(id, _)| id) != Some(request_id) {
                        continue;
                    }
                    self.pending_autosave_setting = None;
                    self.services.config.autosave_enabled = enabled;
                    self.clear_storage_error(DbOperation::SetAutosave);
                    if enabled {
                        self.autosave_current_game();
                    } else {
                        self.queued_autosave = None;
                    }
                }
                DbEvent::PreferencesChanged {
                    request_id,
                    difficulty,
                    human_color,
                } => {
                    if self.pending_preferences.map(|(id, _, _)| id) != Some(request_id) {
                        continue;
                    }
                    self.pending_preferences = None;
                    let capabilities_changed = self.services.config.difficulty != difficulty;
                    if capabilities_changed {
                        self.worker.invalidate_model_capabilities();
                    }
                    self.services.config.difficulty = difficulty;
                    self.services.config.human_color = human_color;
                    if let Some(session) = self.game_session.as_mut() {
                        session.game.difficulty = difficulty;
                        session.game.human_color = human_color;
                    }
                    self.clear_storage_error(DbOperation::SavePreferences);
                    if capabilities_changed {
                        self.spawn_model_capabilities();
                    }
                }
                DbEvent::KeyCleared { request_id, config } => {
                    if self.pending_clear_key != Some(request_id) {
                        continue;
                    }
                    self.pending_clear_key = None;
                    self.apply_network_config(config.network);
                    self.settings_key.clear();
                    self.settings_error = None;
                    self.status = StatusMsg::KeyRemoved;
                }
                DbEvent::Error {
                    request_id,
                    operation,
                    generation,
                    error,
                } => {
                    self.handle_database_error(request_id, operation, generation, error);
                }
                DbEvent::Stopped => {
                    self.pending_manual_save = None;
                    self.pending_saves_list = None;
                    self.pending_load = None;
                    self.pending_save_delete = None;
                    self.pending_settings = None;
                    self.pending_clear_key = None;
                    self.pending_autosave_setting = None;
                    self.pending_preferences = None;
                    self.autosave_request = None;
                    self.queued_autosave = None;
                    if self.settings_open {
                        self.settings_error = Some(DbError::WorkerStopped);
                    }
                    self.set_storage_error(DbOperation::ListSaves, DbError::WorkerStopped);
                }
            }
        }
        drained
    }

    fn handle_database_error(
        &mut self,
        request_id: u64,
        operation: DbOperation,
        generation: Option<u64>,
        error: DbError,
    ) {
        match operation {
            DbOperation::SaveManual => {
                let Some(generation) = generation else {
                    return;
                };
                if self.pending_manual_save != Some((request_id, generation)) {
                    return;
                }
                self.pending_manual_save = None;
                if self.game_session.as_ref().map(|session| session.generation) == Some(generation)
                {
                    self.set_storage_error(operation, error);
                }
            }
            DbOperation::Autosave => {
                if self.autosave_request.map(|request| request.request_id) != Some(request_id) {
                    return;
                }
                self.autosave_request = None;
                if generation.is_some()
                    && self.game_session.as_ref().map(|session| session.generation) == generation
                {
                    self.set_storage_error(operation, error);
                }
                self.flush_queued_autosave();
            }
            DbOperation::ListSaves => {
                if self.pending_saves_list == Some(request_id) {
                    self.pending_saves_list = None;
                    self.set_saves_error(operation, error);
                }
            }
            DbOperation::LoadGame => {
                if self.pending_load == Some(request_id) {
                    self.pending_load = None;
                    self.set_saves_error(operation, error);
                }
            }
            DbOperation::DeleteGame => {
                if self.pending_save_delete.map(|(id, _)| id) == Some(request_id) {
                    self.pending_save_delete = None;
                    self.pending_delete_save = None;
                    self.set_saves_error(operation, error);
                }
            }
            DbOperation::SaveSettings => {
                if self.pending_settings == Some(request_id) {
                    self.pending_settings = None;
                    self.settings_error = Some(error);
                }
            }
            DbOperation::SetAutosave => {
                if self.pending_autosave_setting.map(|(id, _)| id) == Some(request_id) {
                    self.pending_autosave_setting = None;
                    self.set_storage_error(operation, error);
                }
            }
            DbOperation::SavePreferences => {
                if self.pending_preferences.map(|(id, _, _)| id) == Some(request_id) {
                    self.pending_preferences = None;
                    self.set_storage_error(operation, error);
                }
            }
            DbOperation::ClearKey => {
                if self.pending_clear_key == Some(request_id) {
                    self.pending_clear_key = None;
                    self.settings_error = Some(error);
                }
            }
        }
    }

    fn new_game(&mut self) {
        self.worker.cancel();
        self.pending_load = None;
        let generation = self.next_generation();
        self.selected = None;
        self.hint_text = None;
        self.error = None;
        self.anim = None;
        self.pending_promo = None;
        self.game_session = Some(GameSession::new(
            self.services.config.difficulty,
            self.services.config.human_color,
            generation,
        ));
        self.backend_text = self.services.ai_client.describe();
        self.status = StatusMsg::GameStarted;
        self.autosave_current_game();
        if self
            .game_session
            .as_ref()
            .is_some_and(GameSession::can_request_ai_move)
        {
            self.spawn_ai_move();
        }
    }

    fn spawn_model_capabilities(&mut self) {
        let difficulty = self.services.config.difficulty;
        let generation = self
            .game_session
            .as_ref()
            .map_or(self.next_generation, |session| session.generation);
        match self.worker.request_capabilities(difficulty, generation) {
            Ok(true) => {
                self.error = None;
                self.status = StatusMsg::AiThinking;
            }
            Ok(false) => {}
            Err(error) => self.set_error(AppError::AiClient(error)),
        }
    }

    fn restore_status_after_capabilities(&mut self) {
        self.status = match self.game_session.as_ref() {
            Some(session) => match session.game.result() {
                Some(result) => StatusMsg::GameOver(result),
                None => StatusMsg::YourTurn,
            },
            None => StatusMsg::Initial,
        };
    }

    fn spawn_ai_move(&mut self) {
        let Some(session) = self.game_session.as_ref() else {
            return;
        };
        match self.worker.request_move(session) {
            Ok(true) => {
                self.error = None;
                self.status = StatusMsg::AiThinking;
            }
            Ok(false) => {}
            Err(error) => self.set_error(AppError::AiMove(error)),
        }
    }

    fn spawn_hint(&mut self) {
        let Some(session) = self.game_session.as_ref() else {
            return;
        };
        let language = Language::from_code(self.services.config.network.language.as_deref());
        match self.worker.request_hint(session, language) {
            Ok(true) => {
                self.error = None;
                self.status = StatusMsg::AiHintThinking;
            }
            Ok(false) => {}
            Err(error) => self.set_error(AppError::AiHint(error)),
        }
    }

    /// Drain all pending AI results; returns true if anything was consumed.
    fn drain_channel(&mut self, now: f64) -> bool {
        let outcomes = self.worker.poll();
        let drained = !outcomes.is_empty();
        for outcome in outcomes {
            match outcome {
                AiOutcome::Move {
                    generation,
                    result,
                    session: ai_session,
                    ..
                } => {
                    if self.game_session.as_ref().map(|s| s.generation) != Some(generation) {
                        continue;
                    }
                    match result {
                        Ok(uci) => {
                            if self.apply_ai_move(&uci, now) {
                                if let Some(session) = self.game_session.as_mut() {
                                    session.ai_session = ai_session;
                                }
                                self.autosave_current_game();
                            }
                        }
                        Err(error) => {
                            self.status = StatusMsg::AiNoResponse;
                            self.set_error(AppError::AiMove(error));
                        }
                    }
                }
                AiOutcome::Hint {
                    generation,
                    result,
                    session: ai_session,
                    ..
                } => {
                    if self.game_session.as_ref().map(|s| s.generation) != Some(generation) {
                        continue;
                    }
                    match result {
                        Ok(text) => {
                            self.hint_text = Some(text);
                            self.status = StatusMsg::HintReady;
                            if let Some(session) = self.game_session.as_mut() {
                                session.ai_session = ai_session;
                            }
                        }
                        Err(error) => {
                            self.status = StatusMsg::HintFailed;
                            self.set_error(AppError::AiHint(error));
                        }
                    }
                }
                AiOutcome::Capabilities { result, .. } => match result {
                    Ok(()) => self.restore_status_after_capabilities(),
                    Err(error) => {
                        self.status = StatusMsg::AiNoResponse;
                        self.set_error(AppError::AiClient(error));
                    }
                },
                AiOutcome::Stopped {
                    generation, kind, ..
                } => {
                    if kind == RequestKind::Capabilities {
                        self.status = StatusMsg::AiNoResponse;
                        self.set_error(AppError::AiClient(AiError::WorkerStopped));
                        continue;
                    }
                    if self.game_session.as_ref().map(|session| session.generation)
                        != Some(generation)
                    {
                        continue;
                    }
                    let error = match kind {
                        RequestKind::Move => {
                            self.status = StatusMsg::AiNoResponse;
                            AppError::AiMove(AiError::WorkerStopped)
                        }
                        RequestKind::Hint => {
                            self.status = StatusMsg::HintFailed;
                            AppError::AiHint(AiError::WorkerStopped)
                        }
                        RequestKind::Capabilities => unreachable!(),
                    };
                    self.set_error(error);
                }
            }
        }
        drained
    }

    /// Returns true if the move was applied to the game.
    fn apply_ai_move(&mut self, uci: &str, now: f64) -> bool {
        let Some(session) = self.game_session.as_mut() else {
            return false;
        };
        match session.apply_ai_uci(uci) {
            Ok(applied) => {
                self.anim = Some(AnimMove {
                    from: applied.from(),
                    to: applied.to(),
                    piece: applied.piece,
                    started: now,
                });
                self.status = match session.game.result() {
                    Some(result) => StatusMsg::GameOver(result),
                    None => StatusMsg::YourTurn,
                };
                self.hint_text = None;
                self.error = None;
                true
            }
            Err(error) => {
                self.status = if matches!(error, GameError::BadUci(_)) {
                    StatusMsg::AiInvalidMove
                } else {
                    StatusMsg::AiIllegalMove
                };
                self.set_error(AppError::AiMoveRejected {
                    uci: uci.to_string(),
                    error,
                });
                false
            }
        }
    }

    /// Apply a human move, autosave it, and hand the turn to the AI.
    fn apply_human_move(&mut self, mv: ChessMove, now: f64) {
        let Some(session) = self.game_session.as_mut() else {
            return;
        };
        match session.apply_human_move(mv) {
            Ok(applied) => {
                self.selected = None;
                self.hint_text = None;
                self.error = None;
                self.anim = Some(AnimMove {
                    from: applied.from(),
                    to: applied.to(),
                    piece: applied.piece,
                    started: now,
                });
                let should_spawn_ai = match session.game.result() {
                    Some(result) => {
                        self.status = StatusMsg::GameOver(result);
                        false
                    }
                    None => {
                        self.status = StatusMsg::MoveMade;
                        session.can_request_ai_move()
                    }
                };
                // Save before waiting for the network response. If the app closes
                // now, loading this slot will request the AI move again.
                self.autosave_current_game();
                if should_spawn_ai {
                    self.spawn_ai_move();
                }
            }
            Err(error) => {
                self.set_error(AppError::Move(error));
            }
        }
    }

    fn on_click(&mut self, square: Square, now: f64) {
        if self.pending_promo.is_some() {
            return;
        }
        let Some(game) = self.game() else {
            return;
        };
        if !game.is_human_turn() || game.is_over() || self.worker.is_in_flight() {
            return;
        }

        if let Some(selected) = self.selected {
            if selected == square {
                self.selected = None;
                return;
            }
            if let Some(mv) = game.pick_human_move(selected, square) {
                if mv.get_promotion().is_some() {
                    self.selected = None;
                    self.pending_promo = Some((mv.get_source(), mv.get_dest()));
                    return;
                }
                self.apply_human_move(mv, now);
                return;
            }
            self.selected =
                (game.board.color_on(square) == Some(game.human_color)).then_some(square);
            return;
        }

        if game.board.color_on(square) == Some(game.human_color) {
            self.selected = Some(square);
        }
    }

    fn ui_layout(&mut self, ui: &mut egui::Ui, now: f64) {
        let available = ui.available_size();
        let panel_width = 330.0_f32.min(available.x * 0.44).max(240.0);
        let board_size = (available.x - panel_width - 32.0)
            .min(available.y - 70.0)
            .clamp(220.0, 620.0);

        ui.horizontal(|ui| {
            ui.vertical(|ui| self.draw_board(ui, board_size, now));
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_max_width(panel_width);
                self.draw_side_panel(ui, now);
            });
        });
    }
}

impl Drop for ChessApp {
    fn drop(&mut self) {
        // DbWorker drains its command queue on drop. Force the coalesced final
        // snapshot into that queue even if an earlier autosave is still active.
        if let Some(pending) = self.queued_autosave.take() {
            let _ = self
                .services
                .db
                .autosave(pending.generation, pending.snapshot);
        }
    }
}

impl eframe::App for ChessApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.time();
        if self.drain_channel(now) | self.drain_database() {
            ctx.request_repaint();
        }
        if let Some(anim) = &self.anim {
            if now - anim.started < ANIM_SECS {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else {
                self.anim = None;
            }
        }
        if self.worker.is_in_flight() {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        if self.services.db.is_in_flight() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        theme::apply_visuals(ui.ctx());
        let now = ui.ctx().time();
        ui.vertical(|ui| {
            self.draw_top_bar(ui);
            ui.add_space(10.0);
            if self.game_session.is_none() {
                self.draw_empty_state(ui);
                return;
            }
            self.ui_layout(ui, now);
        });
        self.draw_settings_modal(ui);
        self.draw_saves_modal(ui);
        self.draw_promotion_modal(ui, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::AiClient;
    use crate::ai::test_support::mock_chat_response;
    use crate::database::TestDatabase;
    use crate::db_worker::DbWorker;
    use crate::storage::GameStore;
    use std::str::FromStr;
    use std::time::{Duration, Instant};

    fn test_app(name: &str) -> (ChessApp, TestDatabase) {
        let db = TestDatabase::new(name);
        let (db_worker, config) = DbWorker::start_in_memory(&db).unwrap();
        let ai_client = AiClient::from_network_config(&config.network).unwrap();
        let app = ChessApp::new(AppServices {
            config,
            db: db_worker,
            ai_client,
        });
        (app, db)
    }

    fn mock_capability_probe(app: &mut ChessApp) -> std::thread::JoinHandle<String> {
        let (base_url, server) = mock_chat_response("200 OK", "{}");
        app.services.ai_client = AiClient::from_network_config(&NetworkConfig {
            base_url: Some(base_url),
            model: Some("test-model".to_string()),
            ..NetworkConfig::default()
        })
        .unwrap();
        app.worker.update_client(app.services.ai_client.clone());
        server
    }

    fn install_test_game(app: &mut ChessApp) {
        app.game_session = Some(GameSession::new(Difficulty::Intermediate, Color::White, 7));
    }

    fn apply_two_moves(app: &mut ChessApp) {
        let session = app.game_session.as_mut().unwrap();
        session
            .apply_human_move(ChessMove::from_str("e2e4").unwrap())
            .unwrap();
        app.autosave_current_game();
        let session = app.game_session.as_mut().unwrap();
        session
            .apply_ai_move(ChessMove::from_str("d7d5").unwrap())
            .unwrap();
        app.autosave_current_game();
    }

    fn drain_until_idle(app: &mut ChessApp) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.drain_database();
            if !app.services.db.is_in_flight() && app.autosave_request.is_none() {
                return;
            }
            assert!(Instant::now() < deadline, "autosave queue timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn drain_ai_until_idle(app: &mut ChessApp) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.drain_channel(0.0);
            if !app.worker.is_in_flight() {
                return;
            }
            assert!(Instant::now() < deadline, "AI worker timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn load_autosave(database: &TestDatabase) -> crate::game_session::GameSnapshot {
        let database = database.open().unwrap();
        let saves = GameStore::list(&database).unwrap();
        assert_eq!(saves.len(), 1);
        assert!(saves[0].is_autosave);
        GameStore::load(&database, saves[0].id).unwrap().snapshot
    }

    #[test]
    fn storage_errors_are_cleared_only_for_their_operation() {
        let (mut app, _db) = test_app("error-operations");
        app.set_storage_error(DbOperation::Autosave, DbError::WorkerStopped);
        app.clear_storage_error(DbOperation::SaveManual);
        assert!(app.saves_error.is_some());
        assert!(app.error.is_some());

        app.clear_storage_error(DbOperation::Autosave);
        assert!(app.saves_error.is_none());
        assert!(app.error.is_none());
        drop(app);
    }

    #[test]
    fn autosave_coalesces_moves_to_the_latest_snapshot() {
        let (mut app, db) = test_app("coalesce");
        install_test_game(&mut app);
        app.autosave_current_game();
        apply_two_moves(&mut app);
        assert!(app.autosave_request.is_some());
        assert_eq!(app.queued_autosave.as_ref().unwrap().revision, 2);

        let expected = app.game_session.as_ref().unwrap().snapshot().unwrap();
        drain_until_idle(&mut app);
        assert!(app.queued_autosave.is_none());
        assert_eq!(app.last_autosaved, Some((7, 2)));
        drop(app);
        assert_eq!(load_autosave(&db), expected);
    }

    #[test]
    fn game_preferences_are_saved_and_restored_on_startup() {
        let (mut app, db) = test_app("game-preferences");
        install_test_game(&mut app);
        let beginner_probe = mock_capability_probe(&mut app);
        app.set_difficulty(Difficulty::Beginner);
        assert!(app.worker.is_in_flight());
        assert!(matches!(app.status, StatusMsg::AiThinking));
        beginner_probe.join().unwrap();
        drain_ai_until_idle(&mut app);

        let expert_probe = mock_capability_probe(&mut app);
        app.set_difficulty(Difficulty::Expert);
        assert!(app.worker.is_in_flight());
        assert!(matches!(app.status, StatusMsg::AiThinking));
        expert_probe.join().unwrap();
        drain_ai_until_idle(&mut app);

        app.set_human_color(Color::Black);
        // This test covers persistence, not the AI move triggered by Black's turn.
        app.worker.cancel();
        assert_eq!(app.services.config.difficulty, Difficulty::Expert);
        assert_eq!(app.services.config.human_color, Color::Black);
        let session = app.game_session.as_ref().unwrap();
        assert_eq!(session.game.difficulty, Difficulty::Expert);
        assert_eq!(session.game.human_color, Color::Black);
        drain_until_idle(&mut app);
        assert!(app.pending_preferences.is_none());
        drop(app);

        let autosave = load_autosave(&db);
        assert_eq!(autosave.difficulty, Difficulty::Expert);
        assert_eq!(autosave.human_color, Color::Black);

        let (db, config) = DbWorker::start_in_memory(&db).unwrap();
        assert_eq!(config.difficulty, Difficulty::Expert);
        assert_eq!(config.human_color, Color::Black);
        let ai_client = AiClient::from_network_config(&config.network).unwrap();
        let app = ChessApp::new(AppServices {
            config,
            db,
            ai_client,
        });
        assert_eq!(app.services.config.difficulty, Difficulty::Expert);
        assert_eq!(app.services.config.human_color, Color::Black);
        drop(app);
    }

    #[test]
    fn network_config_response_preserves_newer_local_preferences() {
        let (mut app, _db) = test_app("network-config-preferences");
        app.services.config.difficulty = Difficulty::Expert;
        app.services.config.human_color = Color::Black;
        app.services.config.autosave_enabled = false;

        app.apply_network_config(NetworkConfig {
            api_key: Some("sk-new".to_string()),
            base_url: Some("https://example.test/v1".to_string()),
            model: Some("new-model".to_string()),
            language: Some("ru".to_string()),
        });

        assert_eq!(
            app.services.config.network.api_key.as_deref(),
            Some("sk-new")
        );
        assert_eq!(
            app.services.config.network.base_url.as_deref(),
            Some("https://example.test/v1")
        );
        assert_eq!(
            app.services.config.network.model.as_deref(),
            Some("new-model")
        );
        assert_eq!(app.services.config.network.language.as_deref(), Some("ru"));
        assert_eq!(app.services.config.difficulty, Difficulty::Expert);
        assert_eq!(app.services.config.human_color, Color::Black);
        assert!(!app.services.config.autosave_enabled);
        drop(app);
    }

    #[test]
    fn drop_flushes_the_coalesced_final_snapshot() {
        let (mut app, db) = test_app("drop-coalesced");
        install_test_game(&mut app);
        app.autosave_current_game();
        apply_two_moves(&mut app);
        assert!(app.autosave_request.is_some());
        assert_eq!(app.queued_autosave.as_ref().unwrap().revision, 2);

        let expected = app.game_session.as_ref().unwrap().snapshot().unwrap();
        drop(app);
        assert_eq!(load_autosave(&db), expected);
    }
}
