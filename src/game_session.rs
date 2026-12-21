use crate::ai::Session;
use crate::game::{AppliedMove, Difficulty, Game, GameError, MoveRecord};
use chess::{ChessMove, Color, Piece, Square};
use std::str::FromStr;

/// Serializable game state shared with storage. Capture lists are optional
/// only for backwards compatibility with saves created before exact tracking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSnapshot {
    pub fen: String,
    pub human_color: Color,
    pub difficulty: Difficulty,
    pub history: Vec<MoveRecord>,
    pub last_move: Option<(Square, Square)>,
    pub session_json: Option<String>,
    pub captured_white: Option<Vec<Piece>>,
    pub captured_black: Option<Vec<Piece>>,
}

/// Pure game-flow state. It has no dependency on egui, threads, or SQLite.
#[derive(Debug)]
pub struct GameSession {
    pub game: Game,
    pub ai_session: Session,
    pub history: Vec<MoveRecord>,
    pub last_move: Option<(Square, Square)>,
    captured_white: Vec<Piece>,
    captured_black: Vec<Piece>,
    pub active_save_id: Option<i64>,
    pub generation: u64,
    /// Monotonically increases after each applied move. Autosave uses it to
    /// avoid sending a snapshot that is already queued or persisted.
    pub revision: u64,
}

impl GameSession {
    pub fn new(difficulty: Difficulty, human_color: Color, generation: u64) -> Self {
        Self {
            game: Game::new(difficulty, human_color),
            ai_session: Session::new(),
            history: Vec::new(),
            last_move: None,
            captured_white: Vec::new(),
            captured_black: Vec::new(),
            active_save_id: None,
            generation,
            revision: 0,
        }
    }

    pub fn restore(
        snapshot: GameSnapshot,
        active_save_id: Option<i64>,
        generation: u64,
    ) -> Result<Self, GameError> {
        let GameSnapshot {
            fen,
            human_color,
            difficulty,
            history,
            last_move,
            session_json,
            captured_white,
            captured_black,
        } = snapshot;
        let game = Game::from_fen(&fen, difficulty, human_color)?;
        let captured_white =
            captured_white.unwrap_or_else(|| game.infer_captured_by_material(Color::White));
        let captured_black =
            captured_black.unwrap_or_else(|| game.infer_captured_by_material(Color::Black));
        let ai_session = session_json
            .as_deref()
            .map(Session::from_json)
            .transpose()
            .map_err(|error| GameError::InvalidAiSession {
                detail: error.to_string(),
            })?
            .unwrap_or_default();
        Ok(Self {
            game,
            ai_session,
            history,
            last_move,
            captured_white,
            captured_black,
            active_save_id,
            generation,
            revision: 0,
        })
    }

    pub fn snapshot(&self) -> Result<GameSnapshot, GameError> {
        Ok(GameSnapshot {
            fen: self.game.fen(),
            human_color: self.game.human_color,
            difficulty: self.game.difficulty,
            history: self.history.clone(),
            last_move: self.last_move,
            session_json: Some(self.ai_session.to_json().map_err(|error| {
                GameError::EncodeAiSession {
                    detail: error.to_string(),
                }
            })?),
            captured_white: Some(self.captured_white.clone()),
            captured_black: Some(self.captured_black.clone()),
        })
    }

    pub fn can_request_ai_move(&self) -> bool {
        !self.game.is_over() && !self.game.is_human_turn()
    }

    pub fn can_request_hint(&self) -> bool {
        !self.game.is_over() && self.game.is_human_turn()
    }

    pub fn set_preferences(&mut self, difficulty: Difficulty, human_color: Color) {
        if self.game.difficulty == difficulty && self.game.human_color == human_color {
            return;
        }
        self.game.difficulty = difficulty;
        self.game.human_color = human_color;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn apply_human_move(&mut self, mv: ChessMove) -> Result<AppliedMove, GameError> {
        if self.game.is_over() {
            return Err(GameError::GameOver);
        }
        if !self.game.is_human_turn() {
            return Err(GameError::WrongTurn);
        }
        self.apply_move(mv)
    }

    pub fn apply_ai_move(&mut self, mv: ChessMove) -> Result<AppliedMove, GameError> {
        if self.game.is_over() {
            return Err(GameError::GameOver);
        }
        if self.game.is_human_turn() {
            return Err(GameError::WrongTurn);
        }
        self.apply_move(mv)
    }

    pub fn apply_ai_uci(&mut self, uci: &str) -> Result<AppliedMove, GameError> {
        let mv = ChessMove::from_str(uci).map_err(|e| GameError::BadUci(format!("{uci} ({e})")))?;
        self.apply_ai_move(mv)
    }

    fn apply_move(&mut self, mv: ChessMove) -> Result<AppliedMove, GameError> {
        let applied = self.game.apply_move(mv)?;
        if let Some(captured) = applied.record.captured {
            match applied.record.mover {
                Color::White => self.captured_white.push(captured),
                Color::Black => self.captured_black.push(captured),
            }
        }
        self.last_move = Some((applied.from(), applied.to()));
        self.history.push(applied.record.clone());
        self.revision = self.revision.wrapping_add(1);
        Ok(applied)
    }

    pub fn captured_by(&self, color: Color) -> &[Piece] {
        match color {
            Color::White => &self.captured_white,
            Color::Black => &self.captured_black,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_and_ai_moves_share_history_and_capture_tracking() {
        let mut session = GameSession::new(Difficulty::Intermediate, Color::White, 1);
        session
            .apply_human_move(ChessMove::from_str("e2e4").unwrap())
            .unwrap();
        assert!(
            session
                .apply_human_move(ChessMove::from_str("d7d5").unwrap())
                .is_err()
        );
        session
            .apply_ai_move(ChessMove::from_str("d7d5").unwrap())
            .unwrap();
        session
            .apply_human_move(ChessMove::from_str("e4d5").unwrap())
            .unwrap();
        assert_eq!(session.history.len(), 3);
        assert_eq!(session.revision, 3);
        assert_eq!(session.history[2].san, "exd5");
        assert_eq!(session.captured_by(Color::White), &[Piece::Pawn]);
        assert!(session.captured_by(Color::Black).is_empty());
        assert!(
            session
                .apply_ai_move(ChessMove::from_str("g8f6").unwrap())
                .is_ok()
        );
    }

    #[test]
    fn snapshot_roundtrip_preserves_exact_captures() {
        let mut session = GameSession::new(Difficulty::Expert, Color::White, 4);
        session
            .apply_human_move(ChessMove::from_str("e2e4").unwrap())
            .unwrap();
        session
            .apply_ai_move(ChessMove::from_str("d7d5").unwrap())
            .unwrap();
        session
            .apply_human_move(ChessMove::from_str("e4d5").unwrap())
            .unwrap();
        let snapshot = session.snapshot().unwrap();
        let restored = GameSession::restore(snapshot.clone(), Some(7), 5).unwrap();
        assert_eq!(restored.snapshot().unwrap(), snapshot);
        assert_eq!(restored.active_save_id, Some(7));
        assert_eq!(restored.generation, 5);
        assert_eq!(restored.revision, 0);
    }

    #[test]
    fn preferences_update_game_and_revision() {
        let mut session = GameSession::new(Difficulty::Intermediate, Color::White, 1);
        session.set_preferences(Difficulty::Expert, Color::Black);
        assert_eq!(session.game.difficulty, Difficulty::Expert);
        assert_eq!(session.game.human_color, Color::Black);
        assert_eq!(session.revision, 1);
        assert_eq!(session.snapshot().unwrap().difficulty, Difficulty::Expert);
        assert_eq!(session.snapshot().unwrap().human_color, Color::Black);

        session.set_preferences(Difficulty::Expert, Color::Black);
        assert_eq!(session.revision, 1);
    }

    #[test]
    fn human_castling_by_rook_target_updates_board_and_history() {
        let snapshot = GameSnapshot {
            fen: "r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R w KQkq - 0 1".to_string(),
            ..GameSession::new(Difficulty::Intermediate, Color::White, 1)
                .snapshot()
                .unwrap()
        };
        let mut session = GameSession::restore(snapshot, None, 1).unwrap();
        let mv = session
            .game
            .pick_human_move(Square::E1, Square::H1)
            .unwrap();
        let applied = session.apply_human_move(mv).unwrap();

        assert_eq!(applied.chess_move.to_string(), "e1g1");
        assert_eq!(session.history.last().unwrap().san, "O-O");
        assert_eq!(session.last_move, Some((Square::E1, Square::G1)));
        assert_eq!(session.game.board.piece_on(Square::G1), Some(Piece::King));
        assert_eq!(session.game.board.piece_on(Square::F1), Some(Piece::Rook));
        assert_eq!(session.game.board.piece_on(Square::E1), None);
        assert_eq!(session.game.board.piece_on(Square::H1), None);
    }

    #[test]
    fn invalid_fen_is_rejected_before_session_creation() {
        let snapshot = GameSession::new(Difficulty::Beginner, Color::White, 1)
            .snapshot()
            .unwrap();
        let invalid = GameSnapshot {
            fen: "broken".to_string(),
            ..snapshot
        };
        assert!(GameSession::restore(invalid, None, 2).is_err());
    }

    #[test]
    fn invalid_ai_session_is_rejected() {
        let snapshot = GameSnapshot {
            session_json: Some("broken".to_string()),
            ..GameSession::new(Difficulty::Beginner, Color::White, 1)
                .snapshot()
                .unwrap()
        };
        assert!(matches!(
            GameSession::restore(snapshot, None, 2),
            Err(GameError::InvalidAiSession { .. })
        ));
    }

    #[test]
    fn legacy_save_without_ai_session_remains_loadable() {
        let snapshot = GameSnapshot {
            session_json: None,
            ..GameSession::new(Difficulty::Beginner, Color::White, 1)
                .snapshot()
                .unwrap()
        };
        let restored = GameSession::restore(snapshot, None, 2).unwrap();
        assert_eq!(restored.ai_session.messages(), Session::new().messages());
    }
}
