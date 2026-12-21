<p align="center">
  <img src="assets/icon.png" alt="AIRook icon" width="120">
</p>

<h1 align="center">AIRook</h1>

<p align="center">
  <strong>Chess against an LLM. Your board, your model, standard rules.</strong>
</p>

<p align="center">
  Play a quick match, ask the model for a hint, then look under the hood and turn AIRook into your own AI chess lab.
</p>

<p align="center">
  <a href="https://github.com/s-krylov/AIRook/releases/latest">Download</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="#make-it-yours">Make it yours</a> ·
  <a href="Architecture.md">Architecture</a>
</p>

<p align="center">
  <a href="https://github.com/s-krylov/AIRook/releases/latest"><img src="https://img.shields.io/github/v/release/s-krylov/AIRook?display_name=tag" alt="Latest release"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-edition%202024-orange?logo=rust" alt="Rust edition 2024"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT license"></a>
</p>

---

AIRook is a desktop chess application written in Rust. The opponent is a large language model, not a traditional chess engine: the model chooses a move, while the `chess` crate makes sure that only legal moves reach the board.

Use OpenAI, point the app at a local Ollama server, or connect another OpenAI-compatible API. The board, move history, hints, saves, and asynchronous plumbing are already taken care of — you get to experiment with the interesting part: **how the model plays**.

## Why AIRook?

- **Play, don't configure all day.** Choose White or Black, pick a difficulty style, and start a game.
- **Bring your own model.** Use OpenAI Cloud or a local model through Ollama, LM Studio, vLLM, and other compatible servers.
- **Get a coach on demand.** A hint includes a recommended move and a short explanation in the interface language.
- **Stop whenever you want.** Automatic and manual saves preserve the position, move history, captures, and AI conversation.
- **Keep the UI responsive.** Network requests and SQLite operations run in dedicated workers, outside the UI thread.
- **Read and change the code.** Prompt construction, response repair, chess rules, persistence, and UI are separated into focused Rust modules.
- **Use your language.** English, Русский, Deutsch, Français, and Español are built in, with automatic system-locale detection.

> **What kind of opponent is this?** AIRook is an LLM chess playground, not a Stockfish frontend. Playing strength depends on the selected model. Difficulty levels are prompt instructions, not calibrated Elo ratings.

## Get playing

### Download a release

Open the [latest release](https://github.com/s-krylov/AIRook/releases/latest) and download the build for your system:

| Platform | Release file | Run |
|---|---|---|
| macOS | `AIRook-macos.tar.gz` | Unpack and open `AIRook.app` |
| Linux x86_64 | `AIRook-linux-x86_64.tar.gz` | Unpack and run `airook` |
| Windows x86_64 | `AIRook-windows-x86_64.zip` | Unpack and run `airook.exe` |

Then jump to [Connect a model](#connect-a-model).

### Build from source

You need a current stable [Rust toolchain](https://rustup.rs/). On Ubuntu or Debian, install the native desktop dependencies first:

```bash
sudo apt-get update
sudo apt-get install --no-install-recommends -y \
  libxcb-render0-dev \
  libxcb-shape0-dev \
  libxcb-xfixes0-dev \
  libxkbcommon-dev \
  libwayland-dev \
  pkg-config
```

Clone and run:

```bash
git clone https://github.com/s-krylov/AIRook.git
cd AIRook
cargo run --release --locked
```

For a faster development build, use `cargo run` instead.

To create a macOS application bundle with the Dock and Finder icon:

```bash
./scripts/build_macos_app.sh
open "target/macos/AIRook.app"
```

## Connect a model

Open **⚙ Settings** in the application. Settings are stored locally; `.env` files are not used.

**Play-tested opponents:** AIRook has been tested in actual games against **Qwen4** and **Inkling-2-Mini**. Other OpenAI-compatible chat models can be connected through the same settings.

### Option A: local model, no API key

AIRook defaults to Ollama's OpenAI-compatible endpoint when the API key is empty.

1. Install and start [Ollama](https://ollama.com/).
2. Pull a chat model using the exact identifier supplied by your model provider:

   ```bash
   ollama pull <model-id>
   ```

   If Ollama is not already running, start it with `ollama serve`.
3. In AIRook, open **⚙ Settings** and leave **API key** empty.
4. Set **Base URL** to `http://localhost:11434/v1`, or leave it empty to use that default.
5. Leave **Model** empty to select the first model returned by `/models`, or enter the exact model identifier explicitly.
6. Click **Save**.

### Option B: OpenAI Cloud

Enter your API key and click **Save**. The defaults are:

- **Base URL:** `https://api.openai.com/v1`
- **Model:** `gpt-4o-mini`

Both fields can be changed in Settings.

### Option C: another compatible server

Enter the server's base URL and model. Add an API key only if the server requires bearer authentication.

The server must support:

```text
POST {base_url}/chat/completions
GET  {base_url}/models        # only needed when Model is empty
```

| Setting | Required | Behavior when empty |
|---|---|---|
| API key | No | Uses local mode without an `Authorization` header |
| Base URL | No | OpenAI URL with a key; Ollama URL without one |
| Model | No | `gpt-4o-mini` with a key; first local `/models` result without one |

## Play

1. Choose **Beginner**, **Amateur**, or **Expert**.
2. Choose **White** or **Black**, then click **New Game**.
3. Click a piece and then its destination square. Castling, en passant, promotion, checkmate, and stalemate are handled by the chess rules layer.
4. Click **💡 Hint** when you want a recommendation and a short explanation.
5. If a model or network request fails, click **↻ Retry AI** to request the move again. Errors stay visible instead of being hidden by a random fallback move.

The three difficulty styles are written into the prompt:

| Style | Instruction given to the model |
|---|---|
| Beginner | Simple, safe moves; approximately beginner-amateur style |
| Amateur | Balanced tactics and position; approximately club-player style |
| Expert | Deeper tactics and precise calculation; approximately strong-player style |

These descriptions guide behavior; they do not measure or guarantee playing strength.

### Saving and resuming

- **Autosave** is enabled by default and updates one dedicated slot after every move. If writes pile up, only the latest intermediate snapshot remains queued; the final snapshot is also written on shutdown.
- **Save** creates a manual slot. Saving a previously loaded manual game updates that slot instead of creating duplicates.
- **Saved games** resumes or deletes slots. Disabling autosave keeps the existing autosave.
- If you quit after your move but before the AI responds, AIRook requests the AI move again when you resume.

Each save includes the FEN position, UCI and SAN history, difficulty, player color, last move, exact captured-piece lists, and AI session context. Older SAN-only saves remain supported.

## Make it yours

AIRook is small enough to explore and complete enough to experiment with immediately. Here are useful entry points:

| Experiment | Start here |
|---|---|
| Invent a new playing personality | `Difficulty::prompt_description()` in `src/game.rs` |
| Change how the opponent or coach is prompted | `get_move()` and `get_hint()` in `src/ai.rs` |
| Adjust temperature, token budget, or JSON mode | `chat_once()` in `src/ai.rs` |
| Change response parsing and repair behavior | `complete()`, `extract_json()`, and `validate_move_reply()` in `src/ai.rs` |
| Restyle the board and panels | `src/ui/theme.rs`, `src/ui/board.rs`, and `src/ui/panels.rs` |
| Add an interface language | `locales/*.yml` and `Language` in `src/i18n.rs` |
| Extend the save format | `src/storage.rs` and the versioned migrations in `src/database.rs` |

A good first hack is to create an aggressive, defensive, or deliberately unconventional prompt personality and compare how different models interpret it. Another is to turn the hint into a short tactical lesson. Run `cargo test --locked` after the change — no API key is needed for the test suite.

For a closer look at the worker threads, request lifecycle, cancellation, autosave queue, persistence, and security model, see [Architecture.md](Architecture.md).

## Tests

```bash
cargo test --locked
```

The suite covers chess rules and SAN, game flow, save restoration, exact captures, settings and corrupted configuration, manual saves and autosave, snapshot coalescing, shutdown writes, migrations, legacy formats, worker communication, cancellation, and stale or rejected AI results.

Live network and provider behavior are not part of the test suite, so no API key or running model server is required.

## Build and release artifacts

The GitHub Actions release workflow runs tests and builds macOS, Linux x86_64, and Windows x86_64 packages for tags matching `v*`.

For a local macOS or Linux release archive:

```bash
./scripts/package_release.sh 0.1.0
```

Replace `0.1.0` with the desired semantic version. The script runs tests and writes the archive under `target/release-artifacts/`.

## License

AIRook is available under the [MIT License](LICENSE). Third-party license and attribution notices are collected in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md); the macOS application bundle includes both files in `Contents/Resources`.
