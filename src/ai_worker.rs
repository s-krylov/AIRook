use crate::ai::{AiClient, AiError, Session};
use crate::game_session::GameSession;
use crate::i18n::Language;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestKind {
    Move,
    Hint,
}

pub enum AiOutcome {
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
    Stopped {
        request_id: u64,
        generation: u64,
        hint: bool,
    },
}

impl AiOutcome {
    fn request_id(&self) -> u64 {
        match self {
            AiOutcome::Move { request_id, .. }
            | AiOutcome::Hint { request_id, .. }
            | AiOutcome::Stopped { request_id, .. } => *request_id,
        }
    }

    fn generation(&self) -> u64 {
        match self {
            AiOutcome::Move { generation, .. }
            | AiOutcome::Hint { generation, .. }
            | AiOutcome::Stopped { generation, .. } => *generation,
        }
    }
}

struct ActiveRequest {
    id: u64,
    generation: u64,
    kind: RequestKind,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct AiWorker {
    receiver: Option<mpsc::Receiver<AiOutcome>>,
    active: Option<ActiveRequest>,
    next_request_id: u64,
}

impl AiWorker {
    pub fn request_move(&mut self, client: &AiClient, session: &GameSession) -> bool {
        if self.active.is_some() || !session.can_request_ai_move() {
            return false;
        }
        self.start(RequestKind::Move, client, session, Language::System);
        true
    }

    pub fn request_hint(
        &mut self,
        client: &AiClient,
        session: &GameSession,
        language: Language,
    ) -> bool {
        if self.active.is_some() || !session.can_request_hint() {
            return false;
        }
        self.start(RequestKind::Hint, client, session, language);
        true
    }

    fn start(
        &mut self,
        kind: RequestKind,
        client: &AiClient,
        session: &GameSession,
        language: Language,
    ) {
        self.cancel();
        self.next_request_id = self.next_request_id.wrapping_add(1);
        let request_id = self.next_request_id;
        let generation = session.generation;
        let client = client.clone();
        let mut ai_session = session.ai_session.clone();
        let fen = session.game.fen();
        let legal_moves = session.game.legal_moves_uci();
        let difficulty = session.game.difficulty;
        let human_color = session.game.human_color;
        let cancelled = Arc::new(AtomicBool::new(false));
        let thread_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.active = Some(ActiveRequest {
            id: request_id,
            generation,
            kind,
            cancelled,
        });

        std::thread::spawn(move || {
            if thread_cancelled.load(Ordering::Relaxed) {
                return;
            }
            let result = match kind {
                RequestKind::Move => {
                    client.get_move(&mut ai_session, &fen, difficulty, &legal_moves)
                }
                RequestKind::Hint => client.get_hint(
                    &mut ai_session,
                    &fen,
                    difficulty,
                    human_color,
                    &legal_moves,
                    language.prompt_name(),
                ),
            };
            if thread_cancelled.load(Ordering::Relaxed) {
                return;
            }
            let outcome = match kind {
                RequestKind::Move => AiOutcome::Move {
                    request_id,
                    generation,
                    result,
                    session: ai_session,
                },
                RequestKind::Hint => AiOutcome::Hint {
                    request_id,
                    generation,
                    result,
                    session: ai_session,
                },
            };
            let _ = sender.send(outcome);
        });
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
                        self.active = None;
                        outcomes.push(outcome);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(active) = self.active.take() {
                        outcomes.push(AiOutcome::Stopped {
                            request_id: active.id,
                            generation: active.generation,
                            hint: active.kind == RequestKind::Hint,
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
            active.cancelled.store(true, Ordering::Relaxed);
        }
        self.receiver = None;
    }

    pub fn is_in_flight(&self) -> bool {
        self.active.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poll_accepts_only_the_active_request_and_clears_it() {
        let mut worker = AiWorker::default();
        let (sender, receiver) = mpsc::channel();
        worker.receiver = Some(receiver);
        worker.active = Some(ActiveRequest {
            id: 2,
            generation: 7,
            kind: RequestKind::Hint,
            cancelled: Arc::new(AtomicBool::new(false)),
        });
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
    fn disconnected_worker_reports_stopped_active_request() {
        let mut worker = AiWorker::default();
        let (sender, receiver) = mpsc::channel::<AiOutcome>();
        worker.receiver = Some(receiver);
        worker.active = Some(ActiveRequest {
            id: 9,
            generation: 4,
            kind: RequestKind::Hint,
            cancelled: Arc::new(AtomicBool::new(false)),
        });
        drop(sender);

        let outcomes = worker.poll();
        assert_eq!(outcomes.len(), 1);
        assert!(matches!(
            outcomes[0],
            AiOutcome::Stopped {
                request_id: 9,
                generation: 4,
                hint: true,
            }
        ));
        assert!(!worker.is_in_flight());
        assert!(worker.receiver.is_none());
    }
}
