use crate::ai::{AiClient, AiError, HintRequest, RequestControl, Session};
use crate::game::Difficulty;
use crate::game_session::GameSession;
use crate::i18n::Language;
use std::sync::mpsc;
use std::thread::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RequestKind {
    Move,
    Hint,
    Capabilities,
}

pub(crate) enum AiOutcome {
    Move {
        request_id: u64,
        generation: u64,
        result: Result<String, AiError>,
        session: Session,
    },
    Hint {
        request_id: u64,
        generation: u64,
        result: Result<String, AiError>,
        session: Session,
    },
    Capabilities {
        request_id: u64,
        generation: u64,
        result: Result<(), AiError>,
    },
    Stopped {
        request_id: u64,
        generation: u64,
        kind: RequestKind,
    },
}

impl AiOutcome {
    fn request_id(&self) -> u64 {
        match self {
            AiOutcome::Move { request_id, .. }
            | AiOutcome::Hint { request_id, .. }
            | AiOutcome::Capabilities { request_id, .. }
            | AiOutcome::Stopped { request_id, .. } => *request_id,
        }
    }

    fn generation(&self) -> u64 {
        match self {
            AiOutcome::Move { generation, .. }
            | AiOutcome::Hint { generation, .. }
            | AiOutcome::Capabilities { generation, .. }
            | AiOutcome::Stopped { generation, .. } => *generation,
        }
    }
}

struct ActiveRequest {
    id: u64,
    generation: u64,
    kind: RequestKind,
    control: RequestControl,
    join: JoinHandle<AiClient>,
}

fn prepare_client(
    client: &mut AiClient,
    difficulty: Difficulty,
    context: &RequestControl,
) -> Result<(), AiError> {
    if !client.model_capabilities_initialized() {
        client.ensure_model_capabilities(difficulty, context)?;
    }
    Ok(())
}

fn completed_outcome(
    kind: RequestKind,
    request_id: u64,
    generation: u64,
    result: Result<String, AiError>,
    session: Session,
) -> AiOutcome {
    match kind {
        RequestKind::Move => AiOutcome::Move {
            request_id,
            generation,
            result,
            session,
        },
        RequestKind::Hint => AiOutcome::Hint {
            request_id,
            generation,
            result,
            session,
        },
        RequestKind::Capabilities => unreachable!("capabilities have their own outcome"),
    }
}

pub struct AiWorker {
    client: AiClient,
    receiver: Option<mpsc::Receiver<AiOutcome>>,
    active: Option<ActiveRequest>,
    next_request_id: u64,
}

impl AiWorker {
    pub fn new(client: AiClient) -> Self {
        Self {
            client,
            receiver: None,
            active: None,
            next_request_id: 0,
        }
    }

    pub fn update_client(&mut self, client: AiClient) {
        self.cancel();
        self.client = client;
    }

    pub fn invalidate_model_capabilities(&mut self) {
        self.client.invalidate_model_capabilities();
    }

    pub fn request_move(&mut self, session: &GameSession) -> Result<bool, AiError> {
        if self.active.is_some() || !session.can_request_ai_move() {
            return Ok(false);
        }
        self.start(RequestKind::Move, session, Language::System)?;
        Ok(true)
    }

    pub fn request_hint(
        &mut self,
        session: &GameSession,
        language: Language,
    ) -> Result<bool, AiError> {
        if self.active.is_some() || !session.can_request_hint() {
            return Ok(false);
        }
        self.start(RequestKind::Hint, session, language)?;
        Ok(true)
    }

    pub fn request_capabilities(
        &mut self,
        difficulty: Difficulty,
        generation: u64,
    ) -> Result<bool, AiError> {
        if self.active.is_some() {
            return Ok(false);
        }
        self.cancel();
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let request_id = self.next_request_id;
        let mut client = self.client.clone();
        let control = RequestControl::new();
        let thread_control = control.clone();
        let (sender, receiver) = mpsc::channel();
        let join = std::thread::Builder::new()
            .name(format!("airook-ai-capabilities-{request_id}"))
            .spawn(move || {
                if thread_control.is_cancelled() {
                    return client;
                }
                let result = client.ensure_model_capabilities(difficulty, &thread_control);
                if thread_control.is_cancelled() {
                    return client;
                }
                let _ = sender.send(AiOutcome::Capabilities {
                    request_id,
                    generation,
                    result,
                });
                client
            })
            .map_err(|error| AiError::WorkerStartFailed {
                detail: error.to_string(),
            })?;
        self.receiver = Some(receiver);
        self.active = Some(ActiveRequest {
            id: request_id,
            generation,
            kind: RequestKind::Capabilities,
            control,
            join,
        });
        Ok(true)
    }

    fn start(
        &mut self,
        kind: RequestKind,
        session: &GameSession,
        language: Language,
    ) -> Result<(), AiError> {
        self.cancel();
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let request_id = self.next_request_id;
        let generation = session.generation;
        let difficulty = session.game.difficulty;
        let control = RequestControl::new();
        let mut client = self.client.clone();
        let mut ai_session = session.ai_session.clone();
        let fen = session.game.fen();
        let legal_moves = session.game.legal_moves_uci();
        let human_color = session.game.human_color;
        let thread_control = control.clone();
        let (sender, receiver) = mpsc::channel();

        let join = std::thread::Builder::new()
            .name(format!("airook-ai-{request_id}"))
            .spawn(move || {
                if thread_control.is_cancelled() {
                    return client;
                }
                let result =
                    prepare_client(&mut client, difficulty, &thread_control).and_then(|_| {
                        match kind {
                            RequestKind::Move => client.get_move(
                                &mut ai_session,
                                &fen,
                                difficulty,
                                &legal_moves,
                                &thread_control,
                            ),
                            RequestKind::Hint => client.get_hint(
                                &mut ai_session,
                                HintRequest {
                                    fen: &fen,
                                    difficulty,
                                    human_color,
                                    legal_moves: &legal_moves,
                                    language_name: language.prompt_name(),
                                    context: &thread_control,
                                },
                            ),
                            RequestKind::Capabilities => {
                                unreachable!("capabilities use request_capabilities")
                            }
                        }
                    });
                if thread_control.is_cancelled() {
                    return client;
                }
                let _ = sender.send(completed_outcome(
                    kind, request_id, generation, result, ai_session,
                ));
                client
            })
            .map_err(|error| AiError::WorkerStartFailed {
                detail: error.to_string(),
            })?;

        self.receiver = Some(receiver);
        self.active = Some(ActiveRequest {
            id: request_id,
            generation,
            kind,
            control,
            join,
        });
        Ok(())
    }

    pub fn poll(&mut self) -> Vec<AiOutcome> {
        let Some(receiver) = self.receiver.take() else {
            return Vec::new();
        };
        let mut outcomes = Vec::new();
        loop {
            match receiver.try_recv() {
                Ok(outcome) => {
                    let matches = self.active.as_ref().is_some_and(|active| {
                        active.id == outcome.request_id()
                            && active.generation == outcome.generation()
                    });
                    if matches {
                        if let Some(active) = self.active.take() {
                            // The outcome has already been sent, so this join only
                            // waits for the final few instructions in the thread.
                            if let Ok(client) = active.join.join() {
                                self.client = client;
                            }
                        }
                        outcomes.push(outcome);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(active) = self.active.take() {
                        // A disconnected channel means the worker has exited or
                        // panicked, so joining cannot wait for network I/O.
                        if let Ok(client) = active.join.join() {
                            self.client = client;
                        }
                        outcomes.push(AiOutcome::Stopped {
                            request_id: active.id,
                            generation: active.generation,
                            kind: active.kind,
                        });
                    }
                    return outcomes;
                }
            }
        }
        if self.active.is_some() {
            self.receiver = Some(receiver);
        }
        outcomes
    }

    pub fn cancel(&mut self) {
        if let Some(active) = self.active.take() {
            active.control.cancel();
            if active.join.is_finished()
                && let Ok(client) = active.join.join()
            {
                self.client = client;
            }
            // A running blocking HTTP request is deliberately detached here:
            // joining it would freeze the UI. RequestControl prevents further
            // attempts and bounds the current request by the operation deadline.
        }
        self.receiver = None;
    }

    pub fn is_in_flight(&self) -> bool {
        self.active.is_some()
    }
}

impl Drop for AiWorker {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::test_support::mock_chat_response;
    use crate::config::NetworkConfig;
    use std::time::{Duration, Instant};

    fn test_client() -> AiClient {
        AiClient::from_network_config(&NetworkConfig {
            model: Some("test-model".to_string()),
            ..NetworkConfig::default()
        })
        .unwrap()
    }

    fn test_worker() -> AiWorker {
        AiWorker::new(test_client())
    }

    fn active_request(
        id: u64,
        generation: u64,
        kind: RequestKind,
    ) -> (ActiveRequest, RequestControl) {
        let control = RequestControl::new();
        (
            ActiveRequest {
                id,
                generation,
                kind,
                control: control.clone(),
                join: std::thread::spawn(test_client),
            },
            control,
        )
    }

    #[test]
    fn first_request_initializes_model_capabilities() {
        let (base_url, server) = mock_chat_response("200 OK", "{}");
        let mut client = AiClient::from_network_config(&NetworkConfig {
            base_url: Some(base_url),
            model: Some("test-model".to_string()),
            ..NetworkConfig::default()
        })
        .unwrap();
        assert!(!client.model_capabilities_initialized());

        prepare_client(&mut client, Difficulty::Expert, &RequestControl::new()).unwrap();

        assert!(client.model_capabilities_initialized());
        server.join().unwrap();
    }

    #[test]
    fn capabilities_request_runs_in_background_and_returns_initialized_client() {
        let (base_url, server) = mock_chat_response("200 OK", "{}");
        let client = AiClient::from_network_config(&NetworkConfig {
            base_url: Some(base_url),
            model: Some("test-model".to_string()),
            ..NetworkConfig::default()
        })
        .unwrap();
        let mut worker = AiWorker::new(client.clone());

        assert!(worker.request_capabilities(Difficulty::Expert, 7).unwrap());
        assert!(worker.is_in_flight());
        assert!(!client.model_capabilities_initialized());

        let request = server.join().unwrap();
        assert!(request.contains("\"reasoning_effort\":\"high\""));
        let deadline = Instant::now() + Duration::from_secs(5);
        let outcomes = loop {
            let outcomes = worker.poll();
            if !outcomes.is_empty() {
                break outcomes;
            }
            assert!(Instant::now() < deadline, "capabilities request timed out");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(outcomes.len(), 1);
        match outcomes.into_iter().next().unwrap() {
            AiOutcome::Capabilities {
                request_id,
                generation,
                result,
            } => {
                assert_eq!(request_id, 1);
                assert_eq!(generation, 7);
                result.unwrap();
            }
            _ => panic!("expected capabilities outcome"),
        }
        assert!(!worker.is_in_flight());
        assert!(worker.client.model_capabilities_initialized());
    }

    #[test]
    fn poll_accepts_only_the_active_request_and_clears_it() {
        let mut worker = test_worker();
        let (sender, receiver) = mpsc::channel();
        worker.receiver = Some(receiver);
        worker.active = Some(active_request(2, 7, RequestKind::Hint).0);
        sender
            .send(AiOutcome::Hint {
                request_id: 1,
                generation: 7,
                result: Ok("stale".to_string()),
                session: Session::new(),
            })
            .unwrap();
        sender
            .send(AiOutcome::Hint {
                request_id: 2,
                generation: 7,
                result: Ok("current".to_string()),
                session: Session::new(),
            })
            .unwrap();
        let outcomes = worker.poll();
        assert_eq!(outcomes.len(), 1);
        assert!(!worker.is_in_flight());
        assert!(worker.receiver.is_none());
    }

    #[test]
    fn drop_cancels_the_active_request() {
        let mut worker = test_worker();
        let (active, control) = active_request(3, 5, RequestKind::Move);
        worker.active = Some(active);

        drop(worker);

        assert!(control.is_cancelled());
    }

    #[test]
    fn disconnected_worker_reports_stopped_active_request() {
        let mut worker = test_worker();
        let (sender, receiver) = mpsc::channel::<AiOutcome>();
        worker.receiver = Some(receiver);
        worker.active = Some(active_request(9, 4, RequestKind::Hint).0);
        drop(sender);

        let outcomes = worker.poll();
        assert_eq!(outcomes.len(), 1);
        assert!(matches!(
            outcomes[0],
            AiOutcome::Stopped {
                request_id: 9,
                generation: 4,
                kind: RequestKind::Hint,
            }
        ));
        assert!(!worker.is_in_flight());
        assert!(worker.receiver.is_none());
    }
}
