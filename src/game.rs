use chess::{Board, ChessMove, Color, MoveGen, Piece, Square};
use rust_i18n::t;
use std::ops::Deref;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Beginner,
    Intermediate,
    Expert,
}

impl Difficulty {
    /// Localized label for the UI.
    pub fn label(&self) -> String {
        match self {
            Difficulty::Beginner => t!("difficulty.beginner").to_string(),
            Difficulty::Intermediate => t!("difficulty.intermediate").to_string(),
            Difficulty::Expert => t!("difficulty.expert").to_string(),
        }
    }

    /// Stable code used by persistent storage.
    pub fn as_str(&self) -> &'static str {
        match self {
            Difficulty::Beginner => "beginner",
            Difficulty::Intermediate => "intermediate",
            Difficulty::Expert => "expert",
        }
    }

    /// Prompt instruction describing the playing level.
    pub fn prompt_description(&self) -> &'static str {
        match self {
            Difficulty::Beginner => {
                "beginner amateur (~800-1000 ELO): simple, safe moves, no risky tactics"
            }
            Difficulty::Intermediate => {
                "intermediate club player (~1400-1600 ELO): balanced tactics and position"
            }
            Difficulty::Expert => {
                "strong player (~2000+ ELO). Analyze silently before answering. First identify \
                 the opponent's immediate threats. Then generate promising legal candidates, \
                 prioritizing checks, captures, forcing threats, and necessary defenses; compare \
                 at least three candidates when available. For every candidate, calculate each \
                 considered combination 3-4 full moves ahead (6-8 plies), including the strongest \
                 replies by both sides. Continue forcing variations until the position is quiet, \
                 always considering the opponent's strongest reply. \
                 Evaluate material, king safety, and tactical weaknesses after each line. Before \
                 choosing, perform a final blunder check: the move must not hang material, allow \
                 a forced mate, or miss a stronger forcing continuation. Choose the objectively \
                 strongest move, not merely a plausible one"
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidDifficultyCode {
    pub value: String,
}

impl TryFrom<&str> for Difficulty {
    type Error = InvalidDifficultyCode;

    fn try_from(code: &str) -> Result<Self, Self::Error> {
        match code {
            "beginner" => Ok(Difficulty::Beginner),
            "intermediate" => Ok(Difficulty::Intermediate),
            "expert" => Ok(Difficulty::Expert),
            _ => Err(InvalidDifficultyCode {
                value: code.to_string(),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidPlayerColorCode(pub String);

/// Validated player color used at persistence boundaries. Deref keeps the
/// underlying `chess::Color` available without exposing unchecked parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerColor(Color);

impl PlayerColor {
    /// Stable code used by persistent storage.
    pub fn as_str(&self) -> &'static str {
        match self.0 {
            Color::White => "white",
            Color::Black => "black",
        }
    }
}

impl Deref for PlayerColor {
    type Target = Color;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<Color> for PlayerColor {
    fn from(color: Color) -> Self {
        Self(color)
    }
}

impl TryFrom<&str> for PlayerColor {
    type Error = InvalidPlayerColorCode;

    fn try_from(code: &str) -> Result<Self, Self::Error> {
        match code {
            "white" => Ok(Self(Color::White)),
            "black" => Ok(Self(Color::Black)),
            _ => Err(InvalidPlayerColorCode(code.to_string())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameResult {
    Win,
    Lose,
    Draw,
}

#[derive(Clone, Debug)]
pub enum GameError {
    BadUci(String),
    BadFen(String),
    Illegal(String),
    InvalidAiSession(String),
    EncodeAiSession(String),
    WrongTurn,
    GameOver,
}

impl std::fmt::Display for GameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            GameError::BadUci(detail) => {
                t!("errors.game_bad_uci", detail = detail.clone()).to_string()
            }
            GameError::BadFen(detail) => {
                t!("errors.game_bad_fen", detail = detail.clone()).to_string()
            }
            GameError::Illegal(detail) => {
                t!("errors.game_illegal", detail = detail.clone()).to_string()
            }
            GameError::InvalidAiSession(detail) => {
                t!("errors.saved_ai_session", detail = detail.clone()).to_string()
            }
            GameError::EncodeAiSession(detail) => {
                t!("errors.encode_ai_session", detail = detail.clone()).to_string()
            }
            GameError::WrongTurn => t!("errors.game_wrong_turn").to_string(),
            GameError::GameOver => t!("errors.game_over").to_string(),
        };
        write!(f, "{msg}")
    }
}

impl std::error::Error for GameError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveRecord {
    pub uci: String,
    pub san: String,
    pub mover: Color,
    pub captured: Option<Piece>,
}

#[derive(Clone, Debug)]
pub struct AppliedMove {
    pub chess_move: ChessMove,
    pub piece: Piece,
    pub record: MoveRecord,
}

impl AppliedMove {
    pub fn from(&self) -> Square {
        self.chess_move.get_source()
    }

    pub fn to(&self) -> Square {
        self.chess_move.get_dest()
    }
}

#[derive(Debug)]
pub struct Game {
    pub board: Board,
    pub human_color: Color,
    pub difficulty: Difficulty,
}

pub(crate) fn piece_code(piece: Piece) -> String {
    format!("{piece}").to_ascii_uppercase()
}

fn board_pieces_of(board: &Board, piece: Piece, color: Color) -> usize {
    (board.pieces(piece) & board.color_combined(color)).popcnt() as usize
}

impl Game {
    pub fn new(difficulty: Difficulty, human_color: Color) -> Self {
        Game {
            board: Board::default(),
            human_color,
            difficulty,
        }
    }

    pub fn from_fen(
        fen: &str,
        difficulty: Difficulty,
        human_color: Color,
    ) -> Result<Self, GameError> {
        let board = Board::from_str(fen).map_err(|e| GameError::BadFen(format!("{fen} ({e})")))?;
        Ok(Game {
            board,
            human_color,
            difficulty,
        })
    }

    pub fn side_to_move(&self) -> Color {
        self.board.side_to_move()
    }

    pub fn is_human_turn(&self) -> bool {
        self.board.side_to_move() == self.human_color
    }

    pub fn fen(&self) -> String {
        self.board.to_string()
    }

    pub fn status(&self) -> chess::BoardStatus {
        self.board.status()
    }

    pub fn is_over(&self) -> bool {
        !matches!(self.status(), chess::BoardStatus::Ongoing)
    }

    /// Outcome for the game-over screen, if the game is over. The UI renders
    /// the localized text.
    pub fn result(&self) -> Option<GameResult> {
        match self.status() {
            chess::BoardStatus::Checkmate => {
                // side to move is checkmated; the other side won
                if self.side_to_move() != self.human_color {
                    Some(GameResult::Win)
                } else {
                    Some(GameResult::Lose)
                }
            }
            chess::BoardStatus::Stalemate => Some(GameResult::Draw),
            chess::BoardStatus::Ongoing => None,
        }
    }

    /// UCI list of all legal moves for the side to move (for the prompt).
    pub fn legal_moves_uci(&self) -> Vec<String> {
        MoveGen::new_legal(&self.board)
            .map(|m| m.to_string())
            .collect()
    }

    /// Find the legal move from `source` to `dest` (prefers queen promotion).
    pub fn pick_legal(&self, source: Square, dest: Square) -> Option<ChessMove> {
        let mut matches: Vec<ChessMove> = MoveGen::new_legal(&self.board)
            .filter(|m| m.get_source() == source && m.get_dest() == dest)
            .collect();
        if matches.is_empty() {
            return None;
        }
        matches.sort_by_key(|m| match m.get_promotion() {
            Some(Piece::Queen) => 0,
            Some(_) => 1,
            None => 2,
        });
        matches.first().copied()
    }

    /// Return the rook involved when `mv` is a standard castling move.
    pub fn castling_rook_source(&self, mv: &ChessMove) -> Option<Square> {
        let source = mv.get_source();
        let dest = mv.get_dest();
        if self.board.piece_on(source) != Some(Piece::King) {
            return None;
        }
        let file_delta = dest.get_file().to_index() as i32 - source.get_file().to_index() as i32;
        let rook_file = match file_delta {
            2 => chess::File::H,
            -2 => chess::File::A,
            _ => return None,
        };
        Some(Square::make_square(source.get_rank(), rook_file))
    }

    /// Find a move selected through the UI. Besides the king's final square,
    /// castling can be selected by clicking the king and then its rook.
    pub fn pick_human_move(&self, source: Square, dest: Square) -> Option<ChessMove> {
        self.pick_legal(source, dest).or_else(|| {
            MoveGen::new_legal(&self.board)
                .find(|mv| mv.get_source() == source && self.castling_rook_source(mv) == Some(dest))
        })
    }

    /// Apply a legal move and return all information needed by history and UI.
    pub fn apply_move(&mut self, mv: ChessMove) -> Result<AppliedMove, GameError> {
        if !self.board.legal(mv) {
            return Err(GameError::Illegal(mv.to_string()));
        }
        let mover = self.board.side_to_move();
        let source = mv.get_source();
        let dest = mv.get_dest();
        let piece = self
            .board
            .piece_on(source)
            .ok_or_else(|| GameError::Illegal(mv.to_string()))?;
        let san = self.san(&mv);
        let is_en_passant = piece == Piece::Pawn
            && self.board.piece_on(dest).is_none()
            && source.get_file() != dest.get_file();
        let captured = if is_en_passant {
            Some(Piece::Pawn)
        } else {
            self.board.piece_on(dest)
        };
        let record = MoveRecord {
            uci: mv.to_string(),
            san,
            mover,
            captured,
        };
        self.board = self.board.make_move_new(mv);
        Ok(AppliedMove {
            chess_move: mv,
            piece,
            record,
        })
    }

    /// Apply a UCI move. Returns the applied move or a GameError.
    #[cfg(test)]
    pub fn try_move(&mut self, uci: &str) -> Result<ChessMove, GameError> {
        let mv = ChessMove::from_str(uci).map_err(|e| GameError::BadUci(format!("{uci} ({e})")))?;
        self.apply_move(mv).map(|applied| applied.chess_move)
    }
    /// SAN notation for a move about to be played (before it is applied).
    pub fn san(&self, mv: &ChessMove) -> String {
        let board = &self.board;
        let source = mv.get_source();
        let dest = mv.get_dest();
        let piece = board
            .piece_on(source)
            .expect("source square must hold a piece");

        // Castling: king moving two files.
        if piece == Piece::King
            && (source.get_file().to_index() as i32 - dest.get_file().to_index() as i32).abs() == 2
        {
            let mut san = if dest.get_file() == chess::File::C {
                "O-O-O"
            } else {
                "O-O"
            }
            .to_string();
            let after = board.make_move_new(*mv);
            if after.checkers().popcnt() > 0 {
                san.push(if after.status() == chess::BoardStatus::Checkmate {
                    '#'
                } else {
                    '+'
                });
            }
            return san;
        }

        let is_pawn = piece == Piece::Pawn;
        let mut san = String::new();
        if !is_pawn {
            san.push_str(&piece_code(piece));
        }

        // SAN disambiguation: prefer file, then rank, then both when neither
        // coordinate alone distinguishes the moving piece.
        let mut ambiguous = false;
        let mut file_unique = true;
        let mut rank_unique = true;
        for m in MoveGen::new_legal(board) {
            if m.get_dest() == dest
                && m.get_source() != source
                && board.piece_on(m.get_source()) == Some(piece)
            {
                ambiguous = true;
                if m.get_source().get_file() == source.get_file() {
                    file_unique = false;
                }
                if m.get_source().get_rank() == source.get_rank() {
                    rank_unique = false;
                }
            }
        }
        if ambiguous {
            if file_unique || !rank_unique {
                san.push((b'a' + source.get_file().to_index() as u8) as char);
            }
            if !file_unique {
                san.push((b'1' + source.get_rank().to_index() as u8) as char);
            }
        }

        // Capture detection (en passant = pawn moving diagonally to an empty square).
        let dest_occupied = board.piece_on(dest).is_some();
        let is_en_passant = is_pawn && !dest_occupied && source.get_file() != dest.get_file();
        if dest_occupied || is_en_passant {
            if is_pawn {
                san.push((b'a' + source.get_file().to_index() as u8) as char);
            }
            san.push('x');
        }

        san.push_str(&dest.to_string());

        if let Some(promo) = mv.get_promotion() {
            san.push('=');
            san.push_str(&piece_code(promo));
        }

        let after = board.make_move_new(*mv);
        if after.checkers().popcnt() > 0 {
            san.push(if after.status() == chess::BoardStatus::Checkmate {
                '#'
            } else {
                '+'
            });
        }
        san
    }

    /// Infer captured pieces from missing starting material. Promotions make
    /// this fallback approximate; exact capture history lives in GameSession.
    pub fn infer_captured_by_material(&self, color: Color) -> Vec<Piece> {
        let opponent = !color;
        let initial = [
            (Piece::Queen, 1usize),
            (Piece::Rook, 2),
            (Piece::Bishop, 2),
            (Piece::Knight, 2),
            (Piece::Pawn, 8),
        ];
        let mut out = Vec::new();
        for (piece, count) in initial {
            let present = board_pieces_of(&self.board, piece, opponent);
            for _ in 0..count.saturating_sub(present) {
                out.push(piece);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistence_codes_use_typed_conversions() {
        for (code, difficulty) in [
            ("beginner", Difficulty::Beginner),
            ("intermediate", Difficulty::Intermediate),
            ("expert", Difficulty::Expert),
        ] {
            assert_eq!(Difficulty::try_from(code).unwrap(), difficulty);
            assert_eq!(difficulty.as_str(), code);
        }
        assert!(Difficulty::try_from("impossible").is_err());

        for (code, color) in [("white", Color::White), ("black", Color::Black)] {
            let parsed = PlayerColor::try_from(code).unwrap();
            assert_eq!(*parsed, color);
            assert_eq!(parsed.as_str(), code);
        }
        assert!(PlayerColor::try_from("green").is_err());
    }

    #[test]
    fn initial_game_is_ongoing_and_has_legal_moves() {
        let g = Game::new(Difficulty::Intermediate, Color::White);
        assert!(!g.is_over());
        assert_eq!(g.legal_moves_uci().len(), 20);
        assert!(g.is_human_turn()); // white human, white to move
    }

    #[test]
    fn game_restores_from_fen() {
        let fen = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";
        let game = Game::from_fen(fen, Difficulty::Expert, Color::Black).unwrap();
        assert_eq!(game.board, Board::from_str(fen).unwrap());
        assert_eq!(game.difficulty, Difficulty::Expert);
        assert_eq!(game.human_color, Color::Black);
        assert!(!game.is_human_turn());
        assert!(Game::from_fen("not a FEN", Difficulty::Beginner, Color::White).is_err());
    }

    #[test]
    fn legal_move_applies() {
        let mut g = Game::new(Difficulty::Beginner, Color::White);
        let mv = g.try_move("e2e4").expect("e2e4 is legal");
        assert_eq!(mv.get_dest().to_string(), "e4");
        assert!(!g.is_human_turn());
    }

    #[test]
    fn illegal_move_is_rejected() {
        let mut g = Game::new(Difficulty::Beginner, Color::White);
        assert!(g.try_move("e2e5").is_err());
    }

    #[test]
    fn checkmate_detected() {
        // Fool's mate: f3 e5 g4 Qh4#
        let mut g = Game::new(Difficulty::Expert, Color::White);
        g.try_move("f2f3").unwrap();
        g.try_move("e7e5").unwrap();
        g.try_move("g2g4").unwrap();
        g.try_move("d8h4").unwrap();
        assert!(g.is_over());
        assert_eq!(g.status(), chess::BoardStatus::Checkmate);
        assert_eq!(g.result(), Some(GameResult::Lose));
    }

    #[test]
    fn san_simple_move() {
        let g = Game::new(Difficulty::Intermediate, Color::White);
        let mv = ChessMove::from_str("e2e4").unwrap();
        assert_eq!(g.san(&mv), "e4");
    }

    #[test]
    fn san_knight_capture() {
        let mut g = Game::new(Difficulty::Intermediate, Color::White);
        g.board = Board::from_str("8/8/8/8/3n4/5N2/8/4K2k w - - 0 1").unwrap();
        let mv = ChessMove::from_str("f3d4").unwrap();
        assert_eq!(g.san(&mv), "Nxd4");
    }

    #[test]
    fn san_castling() {
        let mut g = Game::new(Difficulty::Intermediate, Color::White);
        g.board = Board::from_str("r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R w KQkq - 0 1").unwrap();
        let mv = ChessMove::from_str("e1g1").unwrap();
        assert_eq!(g.san(&mv), "O-O");
    }

    #[test]
    fn san_checkmate() {
        let mut g = Game::new(Difficulty::Intermediate, Color::White);
        g.try_move("f2f3").unwrap();
        g.try_move("e7e5").unwrap();
        g.try_move("g2g4").unwrap();
        let mv = ChessMove::from_str("d8h4").unwrap();
        assert_eq!(g.san(&mv), "Qh4#");
    }

    #[test]
    fn san_promotion() {
        let mut g = Game::new(Difficulty::Intermediate, Color::White);
        g.board = Board::from_str("7k/P7/8/8/8/8/8/7K w - - 0 1").unwrap();
        let mv = ChessMove::from_str("a7a8q").unwrap();
        assert_eq!(g.san(&mv), "a8=Q+");
    }

    #[test]
    fn san_en_passant() {
        let mut g = Game::new(Difficulty::Intermediate, Color::White);
        g.board = Board::from_str("8/8/8/3pP2p/8/8/8/4K2k w - d6 0 1").unwrap();
        let mv = ChessMove::from_str("e5d6").unwrap();
        assert_eq!(g.san(&mv), "exd6");
    }

    #[test]
    fn san_disambiguation_by_file() {
        let mut g = Game::new(Difficulty::Intermediate, Color::White);
        g.board = Board::from_str("k7/8/8/8/8/5N1N/8/K7 w - - 0 1").unwrap();
        let mv = ChessMove::from_str("f3g5").unwrap();
        assert_eq!(g.san(&mv), "Nfg5");
    }

    #[test]
    fn san_disambiguation_uses_file_and_rank_when_needed() {
        let g = Game::from_fen(
            "k7/8/8/1N6/8/1N3N2/8/K7 w - - 0 1",
            Difficulty::Intermediate,
            Color::White,
        )
        .unwrap();
        let mv = ChessMove::from_str("b3d4").unwrap();
        assert_eq!(g.san(&mv), "Nb3d4");
    }

    #[test]
    fn captured_by_handles_promoted_material() {
        let g = Game::from_fen(
            "k7/8/8/8/8/8/6q1/K6q w - - 0 1",
            Difficulty::Intermediate,
            Color::White,
        )
        .unwrap();
        assert_eq!(
            g.infer_captured_by_material(Color::White)
                .into_iter()
                .filter(|piece| *piece == Piece::Queen)
                .count(),
            0
        );
    }

    #[test]
    fn captured_by_is_empty_at_start() {
        let g = Game::new(Difficulty::Intermediate, Color::White);
        assert!(g.infer_captured_by_material(Color::White).is_empty());
        assert!(g.infer_captured_by_material(Color::Black).is_empty());
    }

    #[test]
    fn captured_by_tracks_pawn_and_knight_captures() {
        let mut g = Game::new(Difficulty::Intermediate, Color::White);
        // Realistic capture: 1.e4 d5 2.exd5 — white captures black d-pawn.
        g.try_move("e2e4").unwrap();
        g.try_move("d7d5").unwrap();
        g.try_move("e4d5").unwrap();
        let cap = g.infer_captured_by_material(Color::White);
        assert_eq!(cap, vec![Piece::Pawn]);
        let cap_black = g.infer_captured_by_material(Color::Black);
        assert!(cap_black.is_empty());
    }

    #[test]
    fn promotion_is_legal() {
        // Set up a pawn on 7th rank via a FEN
        let fen = "7k/P7/8/8/8/8/8/7K w - - 0 1";
        let mut g = Game::new(Difficulty::Expert, Color::White);
        g.board = Board::from_str(fen).expect("valid FEN");
        let mv = g.pick_legal(Square::A7, Square::A8).unwrap();
        assert_eq!(mv.get_promotion(), Some(Piece::Queen));
        g.try_move("a7a8q").unwrap();
    }

    #[test]
    fn promotion_move_is_detected_for_picker() {
        // The UI promotion picker triggers on get_promotion().is_some().
        let fen = "7k/P7/8/8/8/8/8/7K w - - 0 1";
        let mut g = Game::new(Difficulty::Expert, Color::White);
        g.board = Board::from_str(fen).expect("valid FEN");
        let mv = g.pick_legal(Square::A7, Square::A8).unwrap();
        assert!(mv.get_promotion().is_some());
    }

    #[test]
    fn castling_is_pickable() {
        // King + rooks with open middle: both sides can castle.
        let mut g = Game::new(Difficulty::Expert, Color::White);
        g.board = Board::from_str("r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R w KQkq - 0 1").unwrap();
        assert_eq!(
            g.pick_legal(Square::E1, Square::G1).unwrap().to_string(),
            "e1g1"
        );
        assert_eq!(
            g.pick_legal(Square::E1, Square::C1).unwrap().to_string(),
            "e1c1"
        );
        assert_eq!(
            g.pick_human_move(Square::E1, Square::H1)
                .unwrap()
                .to_string(),
            "e1g1"
        );
        assert_eq!(
            g.pick_human_move(Square::E1, Square::A1)
                .unwrap()
                .to_string(),
            "e1c1"
        );

        g.board = Board::from_str("r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R b KQkq - 0 1").unwrap();
        assert_eq!(
            g.pick_legal(Square::E8, Square::G8).unwrap().to_string(),
            "e8g8"
        );
        assert_eq!(
            g.pick_human_move(Square::E8, Square::H8)
                .unwrap()
                .to_string(),
            "e8g8"
        );
        assert_eq!(
            g.pick_human_move(Square::E8, Square::A8)
                .unwrap()
                .to_string(),
            "e8c8"
        );
    }

    #[test]
    fn rook_target_does_not_bypass_castling_legality() {
        let mut g = Game::new(Difficulty::Expert, Color::White);
        g.board = Board::from_str("r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R w - - 0 1").unwrap();

        assert!(g.pick_human_move(Square::E1, Square::H1).is_none());
        assert!(g.pick_human_move(Square::E1, Square::A1).is_none());
    }
}
