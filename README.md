# AIRook

A Rust desktop application where a human plays against an AI through an OpenAI-compatible API.
The difficulty is selected for each game and included in the prompt. Hints for the human player
are requested on demand with a button.

## Running the Application

```bash
cargo run
```

The icon is embedded in the executable and passed to `eframe` at startup. To build a macOS
application with the correct icon in the Dock and Finder:

```bash
./scripts/build_macos_app.sh
open "target/macos/AIRook.app"
```

The application opens a window. Click **⚙ Settings**, enter the API key, base URL, and model
(optional), then click **Save**. Settings are stored in the user data directory; on macOS, this is
`~/Library/Application Support/AIRook/airook.db`. On first launch, an existing `airook.db` in the
project root is automatically copied there. The API key is encrypted with AES-256-GCM. The
encryption key is generated on first launch and stored in the same database (the `meta` table, as
hex). This is obfuscation, not protection: anyone with the file can read both the encryption key
and the API key.

- **OpenAI Cloud**: enter an API key and, if needed, a custom URL and model.
- **Local LLM** (Ollama and similar): leave the key empty. The application connects to
  `http://localhost:11434/v1` without an authorization header and automatically selects a model
  from `/v1/models`.

Select a difficulty and color (White or Black), then click **New Game**. Click a piece and then its
destination square. **Hint** asks the AI for a recommendation; **Retry AI** requests another AI move
after an error.

## Saving and Resuming

**Save** in the side panel creates a manual save. Saving a previously loaded manual game again
updates the same slot. **Saved Games** lets you resume any game or delete an unnecessary slot after
confirmation.

Autosave is enabled by default and maintains one dedicated slot when a game is created and after
every move. While the database is busy, intermediate snapshots are coalesced: only the latest
position remains queued, and it is also written when the application closes. Autosave can be
disabled with the toggle in the side panel or in the Saved Games window; disabling it does not
delete the existing autosave slot. If the application is closed after your move but before the AI
responds, the AI move is requested again when the game is resumed.

Saves are stored in the same SQLite database as the settings. Each record contains the FEN
position, move history in UCI and SAN, difficulty, player color, last move, exact captured-piece
lists, and AI session context. Older saves with SAN-only history remain supported.

## Configuration

| Field | Required | Default | Description |
|---|---|---|---|
| API key | No* | — | OpenAI API key. When set, OpenAI Cloud is used |
| Base URL | No | `https://api.openai.com/v1` (with a key) or `http://localhost:11434/v1` (without a key) | OpenAI-compatible endpoint: Ollama, LM Studio, vLLM, etc. |
| Model | No | `gpt-4o-mini` (with a key) or the first model from `/v1/models` (local) | Model name |

\* A key is **not required**: without one, the application connects to a **local LLM** (Ollama at
`http://localhost:11434/v1` by default), without an authorization header, and automatically selects
a model from `/v1/models`. For a local server that requires authentication, enter its key and base
URL.

All fields are configured in the application's **⚙ Settings** window. `.env` files are no longer
read.

## Architecture

- `src/main.rs` — entry point, eframe/egui setup, and system font provider for chess glyphs; if
  initialization fails, a separate diagnostics screen is shown instead of the chess UI.
- `src/app.rs` — long-lived services: shared settings, the database channel, and the HTTP client.
- `src/db_worker.rs` — dedicated SQLite thread: accepts commands from the UI, executes operations
  sequentially, and returns events with request IDs; drains its queue and closes the connection on
  shutdown.
- `src/game.rs` — chess rules and move application using the `chess` crate (castling, en passant,
  promotion, check, and stalemate), SAN, and game results.
- `src/game_session.rs` — unified game state: position, UCI/SAN history, exact captures, AI session,
  and persistence snapshot; independent of the UI and SQLite.
- `src/ai.rs` — OpenAI-compatible client: prompts containing FEN, difficulty, and legal moves, with
  JSON responses such as `{"move": "<uci>"}`. Each game has a session with message history;
  automatically discovered local models and HTTP connections are reused. Responses use robust
  parsing, network retries, and a repair request.
- `src/ai_worker.rs` — background move and hint requests, a shared result channel, stale-response
  protection, and cancellation when the game changes.
- `src/database.rs` — SQLite connection and versioned schema migrations through
  `PRAGMA user_version`; the database thread exclusively owns the connection, and the UI does not
  execute blocking SQL queries.
- `src/config.rs` — settings: the API key is encrypted with AES-256-GCM, while the encryption key is
  stored in the same database (`meta` table, as hex); this is obfuscation, not protection.
- `src/storage.rs` — manual saves and the single autosave slot, including backward compatibility
  with SAN-only history; a corrupted record does not hide the rest of the list and can still be
  deleted.
- `src/error.rs` — typed database, configuration, and storage errors; localized text is generated
  when rendered and therefore follows the current UI language.
- `src/ui.rs` — UI coordination and game flow; `src/ui/board.rs`, `panels.rs`, `modals.rs`, and
  `theme.rs` contain the board, panels, dialogs, and shared visual components;
  `src/ui/startup_error.rs` provides the initialization-error screen with diagnostics copying.

Repeated SQL operations use SQLite's built-in prepared-statement cache. Migrations remain one-time
operations and run in an immediate transaction.

The `chess` crate validates every AI move before it is applied. API errors are displayed in the UI
without corrupting the game. There is deliberately no random-move fallback: an explicit error is
preferable to an invalid or misleading move.

## Tests

```bash
cargo test
```

Coverage includes chess rules (initial position, legal and illegal moves, checkmate, pawn
promotion, and SAN disambiguation), the overall game flow, position and AI-session restoration,
exact captures, settings, corrupted-configuration errors, manual saves, slot overwrites, autosave,
coalescing intermediate snapshots, writing the final snapshot on shutdown, corrupted saves,
migration versions, legacy history formats, cancellation, accepting and rejecting AI results,
asynchronous database communication, and continued worker operation after operation errors.

Network and API behavior are not tested because they require a key.

## Out of Scope

Elo ratings, tournaments, self-play, an evaluation-based engine, and a web version.

## License

This project is licensed under the MIT License. See `LICENSE` for the full text.

Third-party license and attribution notices are collected in `THIRD_PARTY_NOTICES.md`.
The macOS application build includes both files in `Contents/Resources`.

After changing dependencies, regenerate the notices with:

```bash
python3 scripts/generate_third_party_notices.py
```
