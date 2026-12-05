//! Application state shared by the Tauri commands. Kept free of Tauri types
//! so it can be unit tested.

use crate::llm::LlmClient;
use crate::session::{GameSession, GameView, TurnResponse};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AppError {
    #[error("ゲームが開始されていません")]
    NoGame,
    #[error("内部エラー: {0}")]
    Internal(String),
}

#[derive(Clone)]
pub struct AppState {
    session: Arc<Mutex<Option<GameSession>>>,
    llm: Arc<dyn LlmClient>,
}

impl AppState {
    pub fn new(llm: Arc<dyn LlmClient>) -> Self {
        Self { session: Arc::new(Mutex::new(None)), llm }
    }

    /// Starts a new run (random seed when `seed` is `None`).
    pub fn new_game(&self, seed: Option<u64>) -> Result<TurnResponse, AppError> {
        let mut session = GameSession::new(seed.unwrap_or_else(random_seed), self.llm.clone());
        let response = session.start();
        *self.lock()? = Some(session);
        Ok(response)
    }

    pub fn submit(&self, input: &str) -> Result<TurnResponse, AppError> {
        let mut guard = self.lock()?;
        let session = guard.as_mut().ok_or(AppError::NoGame)?;
        Ok(session.submit(input))
    }

    pub fn view(&self) -> Result<Option<GameView>, AppError> {
        Ok(self.lock()?.as_ref().map(GameSession::view))
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<GameSession>>, AppError> {
        self.session.lock().map_err(|e| AppError::Internal(e.to_string()))
    }
}

/// Largest seed the GUI can show exactly (`Number.MAX_SAFE_INTEGER`).
pub const MAX_SAFE_SEED: u64 = (1 << 53) - 1;

pub fn random_seed() -> u64 {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    let mixed = nanos as u64 ^ u64::from(std::process::id()).rotate_left(32);
    mixed & MAX_SAFE_SEED
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::mock::MockLlmClient;
    use crate::llm::LlmError;

    fn offline_state() -> AppState {
        let mock = MockLlmClient::new();
        mock.push_error(LlmError::Unavailable("test".into()));
        AppState::new(Arc::new(mock))
    }

    #[test]
    fn submit_before_new_game_fails() {
        let state = offline_state();
        assert_eq!(state.submit("北").unwrap_err(), AppError::NoGame);
        assert_eq!(state.view().unwrap(), None);
    }

    #[test]
    fn new_game_with_seed_is_reproducible() {
        let a = offline_state().new_game(Some(7)).unwrap();
        let b = offline_state().new_game(Some(7)).unwrap();
        assert_eq!(a.state.seed, 7);
        assert_eq!(a.state, b.state);
        assert!(!a.messages.is_empty());
    }

    #[test]
    fn submit_updates_shared_session() {
        let state = offline_state();
        state.new_game(Some(1)).unwrap();
        let r = state.submit("持ち物").unwrap();
        assert!(r.messages.iter().any(|m| m.text.contains("何も持っていない")));
        assert_eq!(state.view().unwrap().unwrap().seed, 1);
    }

    #[test]
    fn new_game_replaces_previous_run() {
        let state = offline_state();
        state.new_game(Some(1)).unwrap();
        state.new_game(Some(2)).unwrap();
        assert_eq!(state.view().unwrap().unwrap().seed, 2);
    }

    #[test]
    fn random_seeds_fit_in_a_javascript_safe_integer() {
        // The GUI shows the seed as a JS number; above 2^53 it loses digits.
        for _ in 0..1000 {
            assert!(random_seed() <= MAX_SAFE_SEED);
        }
        assert_eq!(MAX_SAFE_SEED, (1u64 << 53) - 1);
    }

    #[test]
    fn random_seeds_differ() {
        let a = random_seed();
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert_ne!(a, random_seed());
    }
}
