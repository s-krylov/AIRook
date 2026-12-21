# AIRook Architecture

This document describes how AIRook is structured internally: state ownership, worker threads, request lifecycles, persistence, cancellation, and shutdown. For installation and gameplay, see [README.md](README.md).

## Design principles

AIRook is a native `eframe`/`egui` application with deliberately simple concurrency primitives:

- **The UI thread owns interaction and game state.** It renders the board, handles input, applies accepted results, and decides which asynchronous responses are still relevant.
- **Blocking work stays off the UI thread.** AI HTTP requests run on request-specific threads; SQLite runs on one long-lived worker thread.
- **The chess rules layer is authoritative.** A model can propose a move, but `Game` and the `chess` crate decide whether it can be applied.
- **Game state is independent of infrastructure.** `GameSession` does not depend on `egui`, threads, HTTP, or SQLite.
- **Asynchronous operations are explicit messages.** Workers communicate through `std::sync::mpsc` channels and typed command/event enums; there is no async runtime.
- **Results are correlated before use.** Request IDs, game generations, and state revisions prevent obsolete responses from being treated as current UI events.

## System overview

```mermaid
flowchart LR
    subgraph UI["UI thread"]
        App["ChessApp"]
        Session["GameSession"]
        AIHandle["AiWorker handle"]
        DBHandle["DbWorker handle"]
        App --- Session
        App --- AIHandle
        App --- DBHandle
    end

    subgraph Request["One thread per active AI request"]
        Client["AiClient"]
    end

    subgraph Database["Long-lived airook-db thread"]
        Stores["ConfigStore + GameStore"]
        SQLite[("SQLite")]
        Stores --- SQLite
    end

    API["OpenAI-compatible API"]

    AIHandle -- "spawn with cloned inputs" --> Client
    Client -- "AiOutcome through mpsc" --> AIHandle
    Client <-- "HTTP" --> API
    DBHandle -- "DbCommand through mpsc" --> Stores
    Stores -- "DbEvent through mpsc" --> DBHandle
```

`AiWorker` and `DbWorker` are UI-side handles, not event loops running on the UI thread. The AI handle spawns and monitors request threads. The database handle sends commands to, and receives events from, its dedicated thread.

## Startup and ownership

Startup follows this sequence:

1. `main.rs` applies the system locale and creates `AppServices`.
2. `DbWorker::start()` launches the `airook-db` thread.
3. That thread opens or creates `airook.db`, runs migrations, initializes `ConfigStore`, and loads the settings snapshot.
4. A bounded startup channel returns the loaded configuration, or the initialization error, to the caller. The application waits for this handshake before creating the normal chess UI.
5. `AppServices::new()` builds an `AiClient` from the loaded network configuration.
6. `main.rs` starts `eframe`, loads the embedded icon and system font provider, and creates either `ChessApp` or a separate startup-error application.

`ChessApp` owns the long-lived services, the current optional `GameSession`, UI state, pending-operation identifiers, and the AI worker handle. The database connection itself is never stored in `ChessApp`: it is created, used, and dropped on the database thread.

## Threading model

| Execution context | What it does | What it must not do |
|---|---|---|
| UI thread | Handles input, renders `egui`, owns `GameSession`, starts operations, polls channels, and applies accepted events | Blocking HTTP requests or SQL queries |
| AI request thread | Calls the blocking `reqwest` client, builds prompts, parses responses, and returns an updated cloned AI session | Directly mutate the UI or the live `GameSession` |
| `airook-db` thread | Owns SQLite, executes commands sequentially, and returns typed success or error events | Render UI or mutate `ChessApp` directly |

### Non-blocking UI polling

During `eframe` logic updates, `ChessApp` calls `poll()` on both worker handles. Polling uses `try_recv()`, so it drains currently available messages without waiting.

The UI requests another repaint when it consumes a result. It also schedules periodic repaints while AI or database work is in flight, which allows progress and results to appear without a background thread touching `egui` directly.

This means worker threads produce plain data; all visible state transitions remain centralized in `ChessApp`.

## Request identity: IDs, generations, and revisions

Three different counters solve three different problems:

| Value | Scope | Purpose |
|---|---|---|
| `request_id` | One AI or database operation | Matches a result with the pending operation that should consume it |
| `generation` | One installed game instance | Distinguishes the current game from a new or previously loaded game |
| `revision` | State within one game generation | Deduplicates autosaves and identifies the newest snapshot |

A new or loaded game receives a new generation. AI outcomes carry both a request ID and the generation captured when the request started. `AiWorker` accepts only the currently active request, and `ChessApp` checks the generation again before applying the result.

Database events use request IDs in a similar way. Save operations also carry a generation where stale success or error events must not change the current game's UI state.

These checks govern **acceptance by the UI**; they do not undo a database command that has already executed. Database commands still complete in queue order, while obsolete events can be ignored safely.

## AI worker lifecycle

`AiWorker` tracks at most one active move or hint request. A request for another operation is rejected while one is already tracked, and `GameSession` separately checks whether a move or hint makes sense for the current turn.

Starting a request performs the following steps:

1. Capture the current generation, FEN, legal UCI moves, difficulty, player color, and hint language as needed.
2. Clone the `AiClient` and the current AI conversation `Session`.
3. Create a `RequestControl`, which holds the shared cancellation flag and operation deadline.
4. Spawn a named OS thread and an `mpsc` result channel.
5. Run `AiClient::get_move()` or `AiClient::get_hint()` on that thread.
6. Return an `AiOutcome` containing the request ID, generation, result, and updated cloned session.

The worker never receives a mutable reference to the live game. This avoids shared mutable chess state and removes the need for a lock around `GameSession`.

Cloning `AiClient` is cheap: the HTTP client and the resolved local-model cache are shared. The conversation session is cloned per request so its updated history travels back with the result.

### Accepting a result

When the UI polls an AI outcome, it first verifies that the outcome still belongs to the installed game generation.

For a move, the UI then passes the returned UCI string through `GameSession::apply_ai_uci()`. Only after the chess rules layer accepts the move does it install the returned AI session, update the board, and schedule autosave. A rejected move produces a visible error and does not advance the game.

For a hint, a successful result updates the hint card and the cloned AI conversation without changing the board.

If a request thread exits or panics without returning an outcome, the disconnected channel becomes an `AiOutcome::Stopped` event instead of leaving the UI waiting forever.

## AI cancellation and deadlines

Cancellation is cooperative and has two parts:

- An `Arc<AtomicBool>` tells the request to stop before another attempt, after an attempt, during retry backoff, and before sending its result.
- A 120-second operation deadline bounds the complete request flow. Individual HTTP calls receive the remaining time rather than restarting a full timeout for every retry.

Cancelling a request does **not** block the UI while joining a thread stuck in blocking network I/O. If the thread is already finished, it is joined immediately; otherwise it is deliberately detached. Its cancellation flag prevents further attempts, its deadline bounds the current request, and its eventual result has no active receiver to update the game.

Creating a new game, loading a save, changing game preferences, and dropping the AI worker all cancel the tracked request. A cancelled thread can therefore finish in the background without being allowed to modify the current game.

## AI request and response pipeline

For an opponent move, the model receives the current FEN, legal UCI moves, difficulty instruction, and the per-game conversation prefix. A hint additionally receives the human color and requested explanation language.

```text
GameSession snapshot
        │
        ▼
FEN + legal moves + difficulty + AI session
        │
        ▼
POST {base_url}/chat/completions
        │
        ▼
Extract JSON and validate the returned UCI move
        │
        ├── invalid or malformed ──► one repair request ──► validate again
        │
        └── valid ──► GameSession::apply_ai_uci()
                              │
                              ▼
                    chess rules validation and apply
                              │
                    success ──┴── error
                       │           │
                       ▼           ▼
               Update game     Show explicit error
               and autosave    without a fallback move
```

The client also has two transport-level compatibility behaviors:

- If a server rejects JSON `response_format`, it retries without that field.
- A transient transport failure or retryable server error gets one retry after a short, cancellation-aware backoff.

Malformed JSON, a move outside the supplied legal-move list, and an invalid final repair are errors. AIRook deliberately does not invent a random legal move to hide a model failure.

Each `Session` starts with a system message and appends compact successful user/assistant exchanges. The full stable prefix is sent on later turns, which also allows compatible providers to reuse their prompt cache. Only the compact JSON answer is added to history, not verbose model reasoning.

## Database worker lifecycle

`DbWorker` uses two unbounded `mpsc` channels:

- `DbCommand` travels from the UI handle to the `airook-db` thread.
- `DbEvent` travels back from that thread to the UI handle.

Each public handle method assigns a request ID, sends a command, increments the in-flight count, and returns immediately. Commands cover manual saves, autosave, listing/loading/deleting games, settings, preferences, autosave configuration, and clearing the API key.

The database thread blocks on `command_receiver.recv()`, not the UI thread. It handles one command at a time and sends exactly one success or error event for each normal operation. An operation error does not terminate the worker; subsequent commands can still run. If the event channel disconnects, UI polling produces `DbEvent::Stopped` and clears pending operation tracking.

### SQLite ownership and migrations

`Database`, `ConfigStore`, and the connection used by `GameStore` are created on the worker thread. Keeping the connection in one thread gives SQLite a single owner and makes operation ordering explicit.

Repeated SQL statements use `prepare_cached()`. The connection has a busy timeout, and schema migrations run in an immediate transaction. `PRAGMA user_version` records the schema version; a database created by a newer, unsupported schema is rejected without being modified.

## Autosave pipeline

Autosave is coordinated by `ChessApp`, while persistence is performed by the database worker.

1. Creating a game, applying a move, or changing game preferences produces a `GameSnapshot`.
2. `(generation, revision)` prevents the same state from being queued repeatedly.
3. If no autosave is active, the snapshot is sent immediately.
4. If one is active, only one pending snapshot is retained. A newer snapshot replaces the previous pending value, so intermediate positions are coalesced rather than accumulated.
5. When the active operation finishes, the newest pending snapshot is sent.

At the storage layer, a partial unique index permits one autosave row. An upsert updates that row instead of creating a new slot for every move. Manual saves use separate rows and are not overwritten by autosave.

### Orderly shutdown

Shutdown is intentionally different for the two worker types:

- `ChessApp::drop()` pushes a coalesced final autosave into the database command queue if one exists.
- `DbWorker::drop()` sends `Shutdown` behind the already queued commands and joins the database thread. The FIFO queue is drained up to that command, so the final snapshot is written before SQLite is dropped.
- `AiWorker::drop()` cooperatively cancels its active request. It does not freeze shutdown by waiting indefinitely for network I/O.

## Game state and persistence

`GameSession` is the UI-independent owner of a single game's logical state:

- current `Game` and board position;
- AI conversation session;
- UCI/SAN move history and the last move;
- exact captured-piece lists;
- active manual save ID, if any;
- generation and revision counters.

`GameSnapshot` is the serializable boundary between this state and storage. It contains the FEN position, player color, difficulty, history, last move, serialized AI session, and capture lists.

Loading is transactional at the UI level: `GameSession::restore()` validates and reconstructs the complete session before `ChessApp` installs it. The loaded session receives a fresh generation, any tracked AI request is cancelled, and a new AI move is requested if the restored position is waiting for one. This also covers quitting after the human move but before the AI response arrived.

The storage decoder accepts both current structured move records and legacy SAN-only history. Saves without exact capture lists can fall back to material-based inference for compatibility, although that fallback is approximate when promotions are involved.

## Error handling

Errors remain typed across module boundaries:

- `AiError` distinguishes HTTP, API, parsing, move validation, cancellation, deadline, and worker failures.
- `ConfigError`, `StorageError`, and `DbError` preserve configuration, persistence, migration, and worker context.
- Database operation failures are returned as events associated with their request IDs.
- `ChessApp` matches events to the appropriate pending operation, so one failed operation does not clear or overwrite unrelated status.
- Error text is localized when rendered, allowing it to follow the current interface language.
- Startup initialization failures use a separate diagnostics screen with error copying instead of opening a partially initialized chess UI.

## Module map

| Module | Responsibility |
|---|---|
| `src/main.rs` | Startup, initial locale, `eframe`/`egui`, window configuration, icon, system fonts, and startup-error selection |
| `src/app.rs` | Long-lived services: settings snapshot, database worker handle, and reusable AI client |
| `src/ui.rs` | Game-flow coordination, pending operations, worker polling, result acceptance, autosave coalescing, and shutdown flushing |
| `src/ui/board.rs` | Board rendering and interaction |
| `src/ui/panels.rs` | Status, history, hint, save, and action panels |
| `src/ui/modals.rs` | Settings, saved-game, deletion, and promotion dialogs |
| `src/ui/theme.rs` | Shared visuals and animation timing |
| `src/ui/startup_error.rs` | Initialization diagnostics UI |
| `src/game.rs` | Legal moves, move application, SAN, captures, difficulty styles, and game results using `chess` |
| `src/game_session.rs` | UI-independent game state, generation/revision tracking, and persistence snapshots |
| `src/ai.rs` | OpenAI-compatible HTTP, prompts, session history, model discovery, parsing, validation, retries, repair, and request deadlines |
| `src/ai_worker.rs` | Per-request threads, result channels, active-request tracking, cancellation, and stale-response filtering |
| `src/database.rs` | SQLite connection ownership and transactional schema migrations |
| `src/db_worker.rs` | Long-lived database thread, command/event channels, request IDs, and orderly shutdown |
| `src/storage.rs` | Manual saves, autosave upsert, save decoding, and legacy compatibility |
| `src/config.rs` | Settings, platform data paths, first-run database migration, and API-key encryption |
| `src/error.rs` | Typed database, configuration, and storage errors with localized rendering |
| `src/i18n.rs`, `locales/` | Interface languages, system-locale detection, and prompt-language selection |

## Local data and API-key security

Settings and saves share one `airook.db` SQLite database:

| Platform | Location |
|---|---|
| macOS | `~/Library/Application Support/AIRook/airook.db` |
| Linux | `$XDG_DATA_HOME/airook/airook.db`, or `~/.local/share/airook/airook.db` when `XDG_DATA_HOME` is unset |
| Windows | `%APPDATA%\AIRook\airook.db`, with `%LOCALAPPDATA%\AIRook\airook.db` as a fallback |

On first launch from a source checkout, an existing `airook.db` in the project root is copied to the user data directory if the destination database does not already exist. The source file is preserved, and an existing destination is never replaced by this migration.

The database contains three logical groups:

- `config`: network settings, interface language, autosave preference, difficulty, player color, and encrypted API-key material;
- `meta`: the generated API-key encryption key;
- `saved_games`: manual saves and the single autosave slot.

The API key is encrypted with AES-256-GCM. A random encryption key is generated on first use and stored as hex in `meta`; the nonce and ciphertext are stored in `config`. Other settings and saved-game contents are not encrypted.

**This is obfuscation, not secure secret storage.** The encryption key and encrypted API key live in the same file, so anyone who obtains the database can recover both. There is no operating-system keychain integration. Do not share `airook.db`, and avoid reusing a sensitive API key.

With a cloud backend, positions, legal-move lists, prompts, and conversation history are sent to the configured provider. With a local backend, they are sent to the configured local server instead. The API key is used as bearer authentication when present; keyless local mode sends no authorization header.

## Invariants to preserve when changing the code

- Keep blocking HTTP and SQLite work off the UI thread.
- Keep the SQLite connection on the `airook-db` thread.
- Apply human and AI moves through `Game`/`GameSession`, not by editing the board directly.
- Carry request identity through every new asynchronous operation and check it before updating UI state.
- Do not install an AI session returned for a move that the chess rules layer rejected.
- Preserve the one-active/one-latest-pending autosave model unless deliberately replacing the queueing policy.
- Add a transactional migration and update the schema version when changing persisted structure.
- Keep cancellation non-blocking for the UI, and ensure detached or late requests cannot publish into a newer game.
