use crate::database::Database;
pub use crate::error::StorageError;
use crate::game::{Difficulty, MoveRecord, PlayerColor, piece_code};
use crate::game_session::GameSnapshot;
use chess::{Color, Piece, Square};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Clone, Debug)]
pub struct SaveSummary {
    pub id: i64,
    pub name: String,
    pub updated_at: String,
    pub move_count: usize,
    pub human_color: Color,
    pub difficulty: Difficulty,
    pub is_autosave: bool,
}

#[derive(Debug)]
pub struct SavedGame {
    pub id: i64,
    pub is_autosave: bool,
    pub snapshot: GameSnapshot,
}

pub struct GameStore;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredMove {
    Legacy(String),
    Current {
        uci: String,
        san: String,
        mover: String,
        captured: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
struct StoredCaptures {
    white: Vec<String>,
    black: Vec<String>,
}

struct DecodedCaptures {
    white: Option<Vec<Piece>>,
    black: Option<Vec<Piece>>,
}

struct EncodedSnapshot {
    history_json: String,
    last_move: Option<String>,
    human_color: &'static str,
    difficulty: &'static str,
    move_count: i64,
    captures_json: String,
}

fn db_error(error: impl std::fmt::Display) -> StorageError {
    crate::error::DatabaseError::sql(crate::error::DatabaseContext::Saves, error).into()
}

fn parse_piece(code: &str) -> Result<Piece, StorageError> {
    match code {
        "Q" => Ok(Piece::Queen),
        "R" => Ok(Piece::Rook),
        "B" => Ok(Piece::Bishop),
        "N" => Ok(Piece::Knight),
        "P" => Ok(Piece::Pawn),
        "K" => Ok(Piece::King),
        _ => Err(StorageError::InvalidPiece {
            value: code.to_string(),
        }),
    }
}

fn encode_last_move(last_move: Option<(Square, Square)>) -> Option<String> {
    last_move.map(|(from, to)| format!("{from}{to}"))
}

fn decode_last_move(value: Option<String>) -> Result<Option<(Square, Square)>, StorageError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let from = value
        .get(0..2)
        .and_then(|square| Square::from_str(square).ok());
    let to = value
        .get(2..4)
        .and_then(|square| Square::from_str(square).ok());
    match (from, to, value.len()) {
        (Some(from), Some(to), 4) => Ok(Some((from, to))),
        _ => Err(StorageError::InvalidLastMove { value }),
    }
}

fn encode_history(history: &[MoveRecord]) -> Result<String, StorageError> {
    let stored: Vec<StoredMove> = history
        .iter()
        .map(|record| StoredMove::Current {
            uci: record.uci.clone(),
            san: record.san.clone(),
            mover: PlayerColor::from(record.mover).as_str().to_string(),
            captured: record.captured.map(piece_code),
        })
        .collect();
    serde_json::to_string(&stored).map_err(|error| StorageError::EncodeHistory {
        detail: error.to_string(),
    })
}

fn decode_history(json: &str) -> Result<Vec<MoveRecord>, StorageError> {
    let stored: Vec<StoredMove> =
        serde_json::from_str(json).map_err(|error| StorageError::InvalidHistory {
            detail: error.to_string(),
        })?;
    stored
        .into_iter()
        .enumerate()
        .map(|(index, stored)| match stored {
            StoredMove::Legacy(san) => Ok(MoveRecord {
                uci: String::new(),
                san,
                mover: if index % 2 == 0 {
                    Color::White
                } else {
                    Color::Black
                },
                captured: None,
            }),
            StoredMove::Current {
                uci,
                san,
                mover,
                captured,
            } => Ok(MoveRecord {
                uci,
                san,
                mover: *PlayerColor::try_from(mover.as_str())?,
                captured: captured.as_deref().map(parse_piece).transpose()?,
            }),
        })
        .collect()
}

fn encode_captures(snapshot: &GameSnapshot) -> Result<String, StorageError> {
    let captures = StoredCaptures {
        white: snapshot
            .captured_white
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|piece| piece_code(*piece))
            .collect(),
        black: snapshot
            .captured_black
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|piece| piece_code(*piece))
            .collect(),
    };
    serde_json::to_string(&captures).map_err(|error| StorageError::EncodeCaptures {
        detail: error.to_string(),
    })
}

fn decode_captures(json: Option<String>) -> Result<DecodedCaptures, StorageError> {
    let Some(json) = json else {
        return Ok(DecodedCaptures {
            white: None,
            black: None,
        });
    };
    let captures: StoredCaptures =
        serde_json::from_str(&json).map_err(|error| StorageError::InvalidCaptures {
            detail: error.to_string(),
        })?;
    let decode = |codes: Vec<String>| {
        codes
            .into_iter()
            .map(|code| parse_piece(&code))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(DecodedCaptures {
        white: Some(decode(captures.white)?),
        black: Some(decode(captures.black)?),
    })
}

fn encode_snapshot(snapshot: &GameSnapshot) -> Result<EncodedSnapshot, StorageError> {
    Ok(EncodedSnapshot {
        history_json: encode_history(&snapshot.history)?,
        last_move: encode_last_move(snapshot.last_move),
        human_color: PlayerColor::from(snapshot.human_color).as_str(),
        difficulty: snapshot.difficulty.as_str(),
        move_count: snapshot.history.len() as i64,
        captures_json: encode_captures(snapshot)?,
    })
}

fn bind_snapshot(
    stmt: &mut rusqlite::Statement<'_>,
    start: usize,
    snapshot: &GameSnapshot,
    encoded: &EncodedSnapshot,
) -> rusqlite::Result<()> {
    stmt.raw_bind_parameter(start, &snapshot.fen)?;
    stmt.raw_bind_parameter(start + 1, encoded.human_color)?;
    stmt.raw_bind_parameter(start + 2, encoded.difficulty)?;
    stmt.raw_bind_parameter(start + 3, &encoded.history_json)?;
    stmt.raw_bind_parameter(start + 4, &encoded.last_move)?;
    stmt.raw_bind_parameter(start + 5, &snapshot.session_json)?;
    stmt.raw_bind_parameter(start + 6, encoded.move_count)?;
    stmt.raw_bind_parameter(start + 7, &encoded.captures_json)
}

impl GameStore {
    pub fn list(database: &Database) -> Result<Vec<SaveSummary>, StorageError> {
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, name, updated_at, move_count, human_color, difficulty, is_autosave
                 FROM saved_games
                 ORDER BY is_autosave DESC, updated_at DESC, id DESC",
            )
            .map_err(db_error)?;
        let mut rows = stmt.query([]).map_err(db_error)?;
        let mut saves = Vec::new();
        while let Some(row) = rows.next().map_err(db_error)? {
            let id = row.get::<_, i64>(0).map_err(db_error)?;
            let name = row.get::<_, String>(1).map_err(db_error)?;
            let updated_at = row.get::<_, String>(2).map_err(db_error)?;
            let raw_move_count = row.get::<_, i64>(3).map_err(db_error)?;
            let raw_human_color = row.get::<_, String>(4).map_err(db_error)?;
            let raw_difficulty = row.get::<_, String>(5).map_err(db_error)?;
            let is_autosave = row.get::<_, bool>(6).map_err(db_error)?;
            let move_count =
                usize::try_from(raw_move_count).map_err(|_| StorageError::InvalidMoveCount {
                    value: raw_move_count,
                })?;
            saves.push(SaveSummary {
                id,
                name,
                updated_at,
                move_count,
                human_color: *PlayerColor::try_from(raw_human_color.as_str())?,
                difficulty: Difficulty::try_from(raw_difficulty.as_str())?,
                is_autosave,
            });
        }
        Ok(saves)
    }

    pub fn load(database: &Database, id: i64) -> Result<SavedGame, StorageError> {
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, is_autosave, fen, human_color, difficulty,
                        history_json, last_move, session_json, captures_json
                 FROM saved_games WHERE id = ?1",
            )
            .map_err(db_error)?;
        let row = stmt
            .query_row(params![id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                ))
            })
            .optional()
            .map_err(db_error)?
            .ok_or(StorageError::NotFound { id })?;

        let (
            id,
            is_autosave,
            fen,
            human_color,
            difficulty,
            history,
            last_move,
            session_json,
            captures,
        ) = row;
        let captures = decode_captures(captures)?;
        Ok(SavedGame {
            id,
            is_autosave,
            snapshot: GameSnapshot {
                fen,
                human_color: *PlayerColor::try_from(human_color.as_str())?,
                difficulty: Difficulty::try_from(difficulty.as_str())?,
                history: decode_history(&history)?,
                last_move: decode_last_move(last_move)?,
                session_json,
                captured_white: captures.white,
                captured_black: captures.black,
            },
        })
    }

    pub fn save_manual(
        database: &mut Database,
        snapshot: &GameSnapshot,
        existing_id: Option<i64>,
        base_name: &str,
    ) -> Result<i64, StorageError> {
        let encoded = encode_snapshot(snapshot)?;
        let conn = database.connection_mut();
        let tx = conn.transaction().map_err(db_error)?;

        if let Some(id) = existing_id {
            let updated = {
                let mut stmt = tx
                    .prepare_cached(
                        "UPDATE saved_games SET
                            fen = ?2, human_color = ?3, difficulty = ?4, history_json = ?5,
                            last_move = ?6, session_json = ?7, move_count = ?8, captures_json = ?9,
                            updated_at = datetime('now', 'localtime')
                         WHERE id = ?1 AND is_autosave = 0",
                    )
                    .map_err(db_error)?;
                stmt.raw_bind_parameter(1, id).map_err(db_error)?;
                bind_snapshot(&mut stmt, 2, snapshot, &encoded).map_err(db_error)?;
                stmt.raw_execute().map_err(db_error)?
            };
            if updated == 1 {
                tx.commit().map_err(db_error)?;
                return Ok(id);
            }
        }

        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO saved_games (
                        name, is_autosave, fen, human_color, difficulty, history_json,
                        last_move, session_json, move_count, captures_json
                     ) VALUES ('', 0, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .map_err(db_error)?;
            bind_snapshot(&mut stmt, 1, snapshot, &encoded).map_err(db_error)?;
            stmt.raw_execute().map_err(db_error)?;
        }
        let id = tx.last_insert_rowid();
        let base_name = if base_name.trim().is_empty() {
            "Game"
        } else {
            base_name.trim()
        };
        {
            let mut stmt = tx
                .prepare_cached("UPDATE saved_games SET name = ?2 WHERE id = ?1")
                .map_err(db_error)?;
            stmt.execute(params![id, format!("{base_name} #{id}")])
                .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok(id)
    }

    pub fn autosave(database: &Database, snapshot: &GameSnapshot) -> Result<(), StorageError> {
        let encoded = encode_snapshot(snapshot)?;
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached(
                "INSERT INTO saved_games (
                name, is_autosave, fen, human_color, difficulty, history_json,
                last_move, session_json, move_count, captures_json
             ) VALUES ('Autosave', 1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(is_autosave) WHERE is_autosave = 1 DO UPDATE SET
                fen = excluded.fen,
                human_color = excluded.human_color,
                difficulty = excluded.difficulty,
                history_json = excluded.history_json,
                last_move = excluded.last_move,
                session_json = excluded.session_json,
                move_count = excluded.move_count,
                captures_json = excluded.captures_json,
                updated_at = datetime('now', 'localtime')",
            )
            .map_err(db_error)?;
        bind_snapshot(&mut stmt, 1, snapshot, &encoded).map_err(db_error)?;
        stmt.raw_execute().map_err(db_error)?;
        Ok(())
    }

    pub fn delete(database: &Database, id: i64) -> Result<(), StorageError> {
        let conn = database.connection();
        let mut stmt = conn
            .prepare_cached("DELETE FROM saved_games WHERE id = ?1")
            .map_err(db_error)?;
        stmt.execute(params![id]).map_err(db_error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::TestDatabase;

    fn test_store(name: &str) -> (Database, TestDatabase) {
        let test_db = TestDatabase::new(name);
        let database = test_db.open().unwrap();
        (database, test_db)
    }

    fn snapshot() -> GameSnapshot {
        GameSnapshot {
            fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".to_string(),
            human_color: Color::White,
            difficulty: Difficulty::Intermediate,
            history: vec![
                MoveRecord {
                    uci: "e2e4".to_string(),
                    san: "e4".to_string(),
                    mover: Color::White,
                    captured: None,
                },
                MoveRecord {
                    uci: "e7e5".to_string(),
                    san: "e5".to_string(),
                    mover: Color::Black,
                    captured: None,
                },
            ],
            last_move: Some((Square::E7, Square::E5)),
            session_json: Some("[]".to_string()),
            captured_white: Some(Vec::new()),
            captured_black: Some(Vec::new()),
        }
    }

    #[test]
    fn manual_save_roundtrip_and_overwrite() {
        let (mut database, _test_db) = test_store("manual-roundtrip");
        let id = GameStore::save_manual(&mut database, &snapshot(), None, "Game").unwrap();
        let loaded = GameStore::load(&database, id).unwrap();
        assert!(!loaded.is_autosave);
        assert_eq!(loaded.snapshot, snapshot());
        assert_eq!(
            GameStore::list(&database).unwrap()[0].name,
            format!("Game #{id}")
        );

        let mut changed = snapshot();
        changed.history.push(MoveRecord {
            uci: "g1f3".to_string(),
            san: "Nf3".to_string(),
            mover: Color::White,
            captured: None,
        });
        changed.last_move = Some((Square::G1, Square::F3));
        assert_eq!(
            GameStore::save_manual(&mut database, &changed, Some(id), "Game").unwrap(),
            id
        );
        assert_eq!(GameStore::list(&database).unwrap().len(), 1);
        assert_eq!(GameStore::load(&database, id).unwrap().snapshot, changed);
    }

    #[test]
    fn uppercase_piece_codes_roundtrip() {
        let (mut database, _test_db) = test_store("captures");
        let mut snapshot = snapshot();
        snapshot.history[1].captured = Some(Piece::Pawn);
        snapshot.captured_black = Some(vec![Piece::Pawn]);

        let encoded = encode_snapshot(&snapshot).unwrap();
        assert!(encoded.history_json.contains("\"captured\":\"P\""));
        assert_eq!(encoded.captures_json, "{\"white\":[],\"black\":[\"P\"]}");

        let id = GameStore::save_manual(&mut database, &snapshot, None, "Game").unwrap();
        assert_eq!(GameStore::load(&database, id).unwrap().snapshot, snapshot);
    }

    #[test]
    fn legacy_san_history_remains_loadable() {
        let (mut database, _test_db) = test_store("legacy-history");
        let id = GameStore::save_manual(&mut database, &snapshot(), None, "Game").unwrap();
        let conn = database.connection();
        conn.execute(
            "UPDATE saved_games SET history_json = '[\"e4\",\"e5\"]', captures_json = NULL WHERE id = ?1",
            params![id],
        )
        .unwrap();
        let loaded = GameStore::load(&database, id).unwrap();
        assert_eq!(loaded.snapshot.history.len(), 2);
        assert_eq!(loaded.snapshot.history[0].san, "e4");
        assert_eq!(loaded.snapshot.history[1].mover, Color::Black);
        assert_eq!(loaded.snapshot.captured_white, None);
    }

    #[test]
    fn autosave_reuses_one_slot() {
        let (database, _test_db) = test_store("autosave-slot");
        GameStore::autosave(&database, &snapshot()).unwrap();
        let mut changed = snapshot();
        changed.history.push(MoveRecord {
            uci: "g1f3".to_string(),
            san: "Nf3".to_string(),
            mover: Color::White,
            captured: None,
        });
        GameStore::autosave(&database, &changed).unwrap();
        let saves = GameStore::list(&database).unwrap();
        assert_eq!(saves.len(), 1);
        assert!(saves[0].is_autosave);
        assert_eq!(saves[0].move_count, 3);
        assert_eq!(
            GameStore::load(&database, saves[0].id).unwrap().snapshot,
            changed
        );
    }

    #[test]
    fn manual_and_autosave_are_independent() {
        let (mut database, _test_db) = test_store("independent");
        let manual_id = GameStore::save_manual(&mut database, &snapshot(), None, "Game").unwrap();
        GameStore::autosave(&database, &snapshot()).unwrap();
        let saves = GameStore::list(&database).unwrap();
        assert_eq!(saves.len(), 2);
        assert!(saves[0].is_autosave);
        assert_eq!(saves[1].id, manual_id);
    }

    #[test]
    fn corrupted_summary_is_rejected() {
        let (mut database, _test_db) = test_store("corrupted-summary");
        GameStore::save_manual(&mut database, &snapshot(), None, "Valid").unwrap();
        let corrupt_id =
            GameStore::save_manual(&mut database, &snapshot(), None, "Broken").unwrap();
        database
            .connection()
            .execute(
                "UPDATE saved_games SET human_color = 'green' WHERE id = ?1",
                params![corrupt_id],
            )
            .unwrap();

        assert!(matches!(
            GameStore::list(&database),
            Err(StorageError::InvalidPlayerColor { .. })
        ));
    }

    #[test]
    fn wrong_sqlite_field_type_is_rejected() {
        let (mut database, _test_db) = test_store("wrong-summary-type");
        GameStore::save_manual(&mut database, &snapshot(), None, "Valid").unwrap();
        let corrupt_id =
            GameStore::save_manual(&mut database, &snapshot(), None, "Broken").unwrap();
        database
            .connection()
            .execute(
                "UPDATE saved_games SET move_count = 'broken' WHERE id = ?1",
                params![corrupt_id],
            )
            .unwrap();

        assert!(matches!(
            GameStore::list(&database),
            Err(StorageError::Database(_))
        ));
    }

    #[test]
    fn negative_move_count_is_rejected() {
        let (mut database, _test_db) = test_store("negative-move-count");
        let id = GameStore::save_manual(&mut database, &snapshot(), None, "Broken").unwrap();
        database
            .connection()
            .execute(
                "UPDATE saved_games SET move_count = -1 WHERE id = ?1",
                params![id],
            )
            .unwrap();
        assert!(matches!(
            GameStore::list(&database),
            Err(StorageError::InvalidMoveCount { value: -1 })
        ));
    }

    #[test]
    fn deleted_save_cannot_be_loaded() {
        let (mut database, _test_db) = test_store("delete");
        let id = GameStore::save_manual(&mut database, &snapshot(), None, "Game").unwrap();
        GameStore::delete(&database, id).unwrap();
        assert!(GameStore::list(&database).unwrap().is_empty());
        assert!(GameStore::load(&database, id).is_err());
    }
}
