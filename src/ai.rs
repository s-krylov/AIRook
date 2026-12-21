use crate::config::NetworkConfig;
use crate::game::Difficulty;
use chess::Color;
use rust_i18n::t;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub enum HttpErrorKind {
    Timeout,
    Connect,
    Body,
    Other,
}

#[derive(Clone, Debug)]
pub enum AiError {
    Http {
        kind: HttpErrorKind,
        detail: Option<String>,
        retryable: bool,
    },
    Api(String),
    ClientBuild {
        detail: String,
    },
    ModelsList {
        url: String,
        status: String,
        text: String,
    },
    ModelsNotJson {
        detail: String,
    },
    ModelsEmpty {
        url: String,
    },
    NotJson {
        detail: String,
    },
    NoContent,
    NoJson,
    JsonParse {
        detail: String,
    },
    BadMove {
        move_uci: String,
    },
    NotLegal {
        move_uci: String,
    },
    WorkerStopped,
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            AiError::Http { kind, detail, .. } => {
                let message = match kind {
                    HttpErrorKind::Timeout => t!("errors.net_timeout").to_string(),
                    HttpErrorKind::Connect => t!("errors.net_connect").to_string(),
                    HttpErrorKind::Body => t!("errors.net_body").to_string(),
                    HttpErrorKind::Other => detail.clone().unwrap_or_default(),
                };
                t!("errors.ai_http", message = message).to_string()
            }
            AiError::Api(message) => t!("errors.ai_api", message = message.clone()).to_string(),
            AiError::ClientBuild { detail } => {
                t!("errors.ai_client_build", detail = detail.clone()).to_string()
            }
            AiError::ModelsList { url, status, text } => t!(
                "errors.models_list",
                url = url.clone(),
                status = status.clone(),
                text = text.clone()
            )
            .to_string(),
            AiError::ModelsNotJson { detail } => {
                t!("errors.models_not_json", detail = detail.clone()).to_string()
            }
            AiError::ModelsEmpty { url } => {
                t!("errors.models_empty", url = url.clone()).to_string()
            }
            AiError::NotJson { detail } => {
                t!("errors.not_json", detail = detail.clone()).to_string()
            }
            AiError::NoContent => t!("errors.no_content").to_string(),
            AiError::NoJson => t!("errors.no_json").to_string(),
            AiError::JsonParse { detail } => {
                t!("errors.json_parse", detail = detail.clone()).to_string()
            }
            AiError::BadMove { move_uci } => {
                t!("errors.bad_move", move_uci = move_uci.clone()).to_string()
            }
            AiError::NotLegal { move_uci } => {
                t!("errors.not_legal", move_uci = move_uci.clone()).to_string()
            }
            AiError::WorkerStopped => t!("errors.ai_worker_stopped").to_string(),
        };
        write!(f, "{msg}")
    }
}

impl std::error::Error for AiError {}

impl From<reqwest::Error> for AiError {
    fn from(error: reqwest::Error) -> Self {
        let retryable =
            error.is_connect() || error.is_timeout() || error.is_body() || error.is_decode();
        let (kind, detail) = if error.is_timeout() {
            (HttpErrorKind::Timeout, None)
        } else if error.is_connect() {
            (HttpErrorKind::Connect, None)
        } else if error.is_body() || error.is_decode() {
            (HttpErrorKind::Body, None)
        } else {
            (HttpErrorKind::Other, Some(error.to_string()))
        };
        AiError::Http {
            kind,
            detail,
            retryable,
        }
    }
}

#[derive(Debug, Deserialize)]
struct AiMoveResponse {
    #[serde(rename = "move")]
    move_uci: String,
    recommendation: Option<String>,
}

/// In-memory conversation context for one game: system prompt + append-only
/// user/assistant turns. Passed to the server on every call so the stable
/// prefix (system + previous turns) hits the server's prompt cache.
#[derive(Clone, Debug)]
pub struct Session {
    messages: Vec<Value>,
}

impl Session {
    pub fn new() -> Self {
        Session {
            messages: vec![json!({
                "role": "system",
                "content": "You are a chess assistant. You always reply with a valid JSON object only.",
            })],
        }
    }

    pub fn messages(&self) -> &[Value] {
        &self.messages
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.messages)
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        Ok(Self {
            messages: serde_json::from_str(json)?,
        })
    }

    /// Append one successful exchange (user prompt + assistant raw reply).
    pub fn add_turn(&mut self, user: &str, assistant: &str) {
        self.messages.push(json!({"role": "user", "content": user}));
        self.messages
            .push(json!({"role": "assistant", "content": assistant}));
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct AiClient {
    api_key: Option<String>,
    base_url: String,
    model: Option<String>,
    resolved_model: Arc<OnceLock<String>>,
    client: reqwest::blocking::Client,
}

impl AiClient {
    /// Human-readable backend for the UI ("OpenAI (gpt-4o-mini)" / "local LLM (…)"),
    /// localized into the current UI language.
    pub fn describe(&self) -> String {
        match (&self.api_key, &self.model) {
            (Some(_), Some(m)) => t!("backend.openai_model", model = m.clone()).to_string(),
            (Some(_), None) => t!("backend.openai").to_string(),
            (None, Some(m)) => t!("backend.local_model", model = m.clone()).to_string(),
            (None, None) => t!("backend.local").to_string(),
        }
    }

    /// Builds a client from the saved configuration (SQLite).
    ///
    /// - `api_key` set  → OpenAI cloud (or any compatible endpoint).
    /// - `api_key` unset → local LLM at `base_url` (default
    ///   `http://localhost:11434/v1`, the Ollama convention), no auth header,
    ///   model auto-discovered from `/v1/models`.
    pub fn from_network_config(cfg: &NetworkConfig) -> Result<Self, AiError> {
        let api_key = cfg.api_key.clone().filter(|k| !k.trim().is_empty());
        let base_url = cfg
            .base_url
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| match &api_key {
                Some(_) => "https://api.openai.com/v1".to_string(),
                None => "http://localhost:11434/v1".to_string(),
            });
        let model = cfg
            .model
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                if api_key.is_some() {
                    Some("gpt-4o-mini".to_string())
                } else {
                    None // discover from the local server
                }
            });
        // Default client timeout is 30s, which is too short for
        // cached-prefix requests (omlx spends ~15-20s on MTP re-entry
        // probes before generating). Allow up to 120s.
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|error| AiError::ClientBuild {
                detail: error.to_string(),
            })?;
        Ok(AiClient {
            api_key,
            base_url,
            model,
            resolved_model: Arc::new(OnceLock::new()),
            client,
        })
    }

    /// Resolve the model name: explicit env/default wins, otherwise ask the
    /// local server for the first available model.
    fn resolve_model(&self) -> Result<String, AiError> {
        if let Some(m) = &self.model {
            return Ok(m.clone());
        }
        if let Some(model) = self.resolved_model.get() {
            return Ok(model.clone());
        }
        let url = format!("{}/models", self.base_url);
        let resp = self.client.get(&url).send()?;
        let status = resp.status();
        let text = resp.text()?;
        if !status.is_success() {
            return Err(AiError::ModelsList {
                url,
                status: status.to_string(),
                text,
            });
        }
        let v: Value = serde_json::from_str(&text).map_err(|error| AiError::ModelsNotJson {
            detail: error.to_string(),
        })?;
        let id = v["data"][0]["id"]
            .as_str()
            .ok_or_else(|| AiError::ModelsEmpty { url: url.clone() })?
            .to_string();
        let _ = self.resolved_model.set(id.clone());
        Ok(id)
    }

    /// Ask the model for the AI's move in the current position.
    pub fn get_move(
        &self,
        session: &mut Session,
        fen: &str,
        difficulty: Difficulty,
        legal_moves: &[String],
    ) -> Result<String, AiError> {
        let prompt = format!(
            "You are a chess player.\nFEN: {fen}\nLegal moves (UCI format, e.g. e2e4 or e7e8q): {}\n\
             Play at this level: {desc}\n\
             Reply with ONLY a JSON object: {{\"move\": \"<uci>\"}}\n\
             Do not include any other text.",
            legal_moves.join(" "),
            desc = difficulty.prompt_description(),
        );
        let parsed = self.complete(session, &prompt, |raw| {
            validate_move_reply(raw, legal_moves)
        })?;
        let mv = parsed.move_uci.trim().to_lowercase();
        // Store only the compact JSON reply in the history — the model's
        // verbose thinking would bloat the prefix and slow every later turn.
        session.add_turn(&prompt, &json!({"move": mv}).to_string());
        Ok(mv)
    }

    /// Ask the model for a recommendation for the human player.
    pub fn get_hint(
        &self,
        session: &mut Session,
        fen: &str,
        difficulty: Difficulty,
        human_color: Color,
        legal_moves: &[String],
        language_name: &str,
    ) -> Result<String, AiError> {
        let color_word = if human_color == Color::White {
            "white"
        } else {
            "black"
        };
        let prompt = format!(
            "You are a chess coach. The human player (playing as {color_word}) is at this level: {desc}.\n\
             FEN: {fen}\nLegal moves for the human (UCI format, e.g. e2e4 or e7e8q): {}\n\
             Reply with ONLY a JSON object: {{\"move\": \"<uci>\", \"recommendation\": \"<1-3 sentences in {language_name}: which move and why>\"}}\n\
             Do not include any other text.",
            legal_moves.join(" "),
            desc = difficulty.prompt_description(),
        );
        let parsed = self.complete(session, &prompt, |raw| {
            validate_move_reply(raw, legal_moves)
        })?;
        let mv = parsed.move_uci.trim().to_lowercase();
        let rec = parsed
            .recommendation
            .unwrap_or_else(|| t!("ai_hint.no_recommendation").to_string());
        session.add_turn(
            &prompt,
            &json!({"move": mv, "recommendation": rec}).to_string(),
        );
        Ok(format!(
            "{}\n\n{}",
            rec,
            t!("ai_hint.recommended_move", move_uci = mv)
        ))
    }

    /// One HTTP attempt. `with_format` adds `response_format: json_object`;
    /// local servers without support for it reject it, so callers may retry
    /// without it.
    fn chat_once(&self, messages: &[Value], with_format: bool) -> Result<String, AiError> {
        let model = self.resolve_model()?;
        // Hard cap: reasoning models spend hundreds of tokens on thinking
        // before the JSON answer, but occasionally run away into thousands
        // (observed: 9045 tokens / 105s). 2048 lets reasoning finish while
        // still bounding a runaway to ~30s instead of the 120s timeout.
        let mut body = json!({
            "model": model,
            "messages": messages,
            "temperature": 0.3,
            "max_tokens": 2048,
        });
        if with_format {
            body["response_format"] = json!({"type": "json_object"});
        }

        let url = format!("{}/chat/completions", self.base_url);
        let mut req = self.client.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        let resp = req.send()?;

        let status = resp.status();
        let text = resp.text()?;
        if !status.is_success() {
            let msg = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(|s| s.to_string()))
                .unwrap_or_else(|| text.clone());
            return Err(AiError::Api(format!("{status}: {msg}")));
        }

        let v: Value = serde_json::from_str(&text).map_err(|error| AiError::NotJson {
            detail: error.to_string(),
        })?;
        extract_content(&v)
    }

    /// Full chat flow: send the current session prefix + a new user message,
    /// validate the reply, and retry once on transport failures or on a
    /// server that rejects `response_format`. If the reply parses but does
    /// not pass validation, one repair round-trip is issued with the model's
    /// own failed reply as context.
    fn complete<T>(
        &self,
        session: &Session,
        user_message: &str,
        parse: impl Fn(&str) -> Result<T, AiError>,
    ) -> Result<T, AiError> {
        let mut messages = session.messages().to_vec();
        messages.push(json!({"role": "user", "content": user_message}));

        let raw = self.chat_with_fallback(&messages)?;
        if let Ok(parsed) = parse(&raw) {
            return Ok(parsed);
        }

        // Repair: hand the model its failed reply and ask again.
        let mut repair = messages.clone();
        repair.push(json!({"role": "assistant", "content": raw}));
        repair.push(json!({
            "role": "user",
            "content": "Your previous reply was rejected — it was not valid JSON or its move was not among the legal moves. Reply with ONLY the JSON object, choosing a move from the legal moves list.",
        }));
        let raw = self.chat_with_fallback(&repair)?;
        parse(&raw)
    }

    /// One attempt with response_format, falling back to no format when the
    /// server rejects it, and retrying once after a short backoff on
    /// transient transport errors (e.g. a cancelled/truncated body).
    fn chat_with_fallback(&self, messages: &[Value]) -> Result<String, AiError> {
        match self.chat_once(messages, true) {
            Ok(raw) => Ok(raw),
            Err(AiError::Api(m)) if m.contains("response_format") || m.contains("json_object") => {
                self.chat_once(messages, false)
            }
            Err(e) if is_retryable(&e) => {
                std::thread::sleep(Duration::from_millis(400));
                self.chat_once(messages, true)
            }
            Err(e) => Err(e),
        }
    }
}

fn is_retryable(e: &AiError) -> bool {
    match e {
        AiError::Http { retryable, .. } => *retryable,
        AiError::Api(m) => m.starts_with('5'),
        _ => false,
    }
}

/// Extract the text content of the first choice, tolerating both the plain
/// string form and the newer array-of-parts form ([{"type":"text","text":…}]).
fn extract_content(v: &Value) -> Result<String, AiError> {
    let content = &v["choices"][0]["message"]["content"];
    match content {
        Value::String(s) if !s.trim().is_empty() => Ok(s.clone()),
        Value::Array(parts) => {
            let mut s = String::new();
            for p in parts {
                if let Some(t) = p["text"].as_str() {
                    s.push_str(t);
                }
            }
            if s.trim().is_empty() {
                return Err(AiError::NoContent);
            }
            Ok(s)
        }
        _ => Err(AiError::NoContent),
    }
}

/// Extract a JSON object from the raw content: direct parse first, then the
/// balanced top-level '{…}' blocks (tried from last to first, so a reasoning
/// model's final answer wins over earlier brace-containing prose).
fn extract_json(text: &str) -> Result<Value, AiError> {
    if let Ok(v) = serde_json::from_str::<Value>(text.trim()) {
        return Ok(v);
    }
    let mut blocks = Vec::new();
    for (i, c) in text.char_indices() {
        if c != '{' {
            continue;
        }
        let mut depth = 0usize;
        for (j, c2) in text[i..].char_indices() {
            match c2 {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        blocks.push(text[i..i + j + 1].to_string());
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    for block in blocks.iter().rev() {
        if let Ok(v) = serde_json::from_str::<Value>(block) {
            return Ok(v);
        }
    }
    Err(AiError::NoJson)
}

fn parse_move_response(content: &str) -> Result<AiMoveResponse, AiError> {
    let v = extract_json(content)?;
    serde_json::from_value(v).map_err(|error| AiError::JsonParse {
        detail: error.to_string(),
    })
}

/// Validate a move reply: parses JSON, checks the move is well-formed AND
/// present in the legal move list (small local models hallucinate moves that
/// look plausible but aren't legal — e.g. a bishop move for a side that has
/// no bishop on that square).
fn validate_move_reply(raw: &str, legal_moves: &[String]) -> Result<AiMoveResponse, AiError> {
    let parsed = parse_move_response(raw)?;
    let mv = parsed.move_uci.trim().to_lowercase();
    if mv.len() < 4 {
        return Err(AiError::BadMove { move_uci: mv });
    }
    if !legal_moves.iter().any(|m| m == &mv) {
        return Err(AiError::NotLegal { move_uci: mv });
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_content_string() {
        let v = json!({"choices": [{"message": {"content": "{\"move\":\"e2e4\"}"}}]});
        assert_eq!(extract_content(&v).unwrap(), "{\"move\":\"e2e4\"}");
    }

    #[test]
    fn extract_content_array_parts() {
        let v = json!({"choices": [{"message": {"content": [{"type": "text", "text": "{\"move\":"}, {"type": "text", "text": "\"e2e4\"}"}]}}]});
        assert_eq!(extract_content(&v).unwrap(), "{\"move\":\"e2e4\"}");
    }

    #[test]
    fn extract_content_missing() {
        let v = json!({"choices": [{"message": {}}]});
        assert!(extract_content(&v).is_err());
        let v = json!({"choices": []});
        assert!(extract_content(&v).is_err());
    }

    #[test]
    fn extract_json_direct() {
        let v = extract_json("{\"move\": \"e2e4\"}").unwrap();
        assert_eq!(v["move"], "e2e4");
    }

    #[test]
    fn extract_json_fenced_and_prose() {
        let fenced = "```json\n{\"move\": \"e2e4\"}\n```";
        assert_eq!(extract_json(fenced).unwrap()["move"], "e2e4");
        let prose = "Here is the move:\n{\"move\": \"e2e4\"}\nHope this helps!";
        assert_eq!(extract_json(prose).unwrap()["move"], "e2e4");
    }

    #[test]
    fn extract_json_garbage() {
        assert!(extract_json("no json here").is_err());
    }

    #[test]
    fn extract_json_prefers_last_block() {
        // Reasoning model: earlier brace-containing prose, final JSON at the end.
        let text = "Let me consider {e2e4} carefully.\nThen maybe {d2d4}?\n{\"move\": \"e2e4\"}";
        let v = extract_json(text).unwrap();
        assert_eq!(v["move"], "e2e4");
    }

    #[test]
    fn extract_json_skips_unbalanced_prefix() {
        let text = "{broken\n{\"move\": \"e2e4\"}";
        let v = extract_json(text).unwrap();
        assert_eq!(v["move"], "e2e4");
    }

    #[test]
    fn parse_move_response_ok() {
        let r = parse_move_response("```json\n{\"move\": \"e2e4\"}\n```").unwrap();
        assert_eq!(r.move_uci, "e2e4");
    }

    #[test]
    fn parse_move_response_rejects_garbage() {
        assert!(parse_move_response("I cannot help with that").is_err());
    }

    #[test]
    fn validate_move_reply_accepts_legal_move() {
        let legal = vec!["e2e4".to_string(), "f1b5".to_string()];
        assert!(validate_move_reply("{\"move\":\"e2e4\"}", &legal).is_ok());
    }

    #[test]
    fn validate_move_reply_rejects_hallucinated_move() {
        // Position after 1.e4 e5 2.Bb5 Nf6 3.f3 Nxe4: black hallucinates Bf8-b4.
        let legal = vec!["a2a4".to_string(), "b2b4".to_string()];
        let err = validate_move_reply("{\"move\":\"f8b4\"}", &legal).unwrap_err();
        assert!(err.to_string().contains("f8b4"));
    }

    #[test]
    fn validate_move_reply_rejects_short_move() {
        let legal = vec!["e2e4".to_string()];
        assert!(validate_move_reply("{\"move\":\"bb5\"}", &legal).is_err());
    }

    #[test]
    fn session_add_turn_appends() {
        let mut s = Session::new();
        let before = s.messages().len();
        s.add_turn("user prompt", "assistant reply");
        assert_eq!(s.messages().len(), before + 2);
        assert_eq!(s.messages()[before]["role"], "user");
        assert_eq!(s.messages()[before]["content"], "user prompt");
        assert_eq!(s.messages()[before + 1]["role"], "assistant");
        assert_eq!(s.messages()[before + 1]["content"], "assistant reply");
    }

    #[test]
    fn session_json_roundtrip() {
        let mut session = Session::new();
        session.add_turn("user prompt", "assistant reply");
        let json = session.to_json().unwrap();
        let restored = Session::from_json(&json).unwrap();
        assert_eq!(restored.messages(), session.messages());
        assert!(Session::from_json("broken").is_err());
    }

    #[test]
    fn session_default_is_new() {
        let s = Session::default();
        assert_eq!(s.messages().len(), 1); // system prompt only
        assert_eq!(s.messages()[0]["role"], "system");
    }
}
