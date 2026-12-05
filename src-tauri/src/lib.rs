//! 南青山ループ (Minami-Aoyama Loop) core library.

pub mod app_state;
pub mod game;
pub mod llm;
pub mod session;

use app_state::AppState;
use llm::fm::FmClient;
use session::{GameView, TurnResponse};
use std::sync::Arc;

type CommandResult<T> = Result<T, String>;

/// Runs blocking game work (which may call `fm`) off the async runtime.
async fn blocking<T, F>(state: &AppState, f: F) -> CommandResult<T>
where
    T: Send + 'static,
    F: FnOnce(AppState) -> Result<T, app_state::AppError> + Send + 'static,
{
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || f(state))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn new_game(state: tauri::State<'_, AppState>, seed: Option<u64>) -> CommandResult<TurnResponse> {
    blocking(&state, move |s| s.new_game(seed)).await
}

#[tauri::command]
async fn submit_command(state: tauri::State<'_, AppState>, input: String) -> CommandResult<TurnResponse> {
    blocking(&state, move |s| s.submit(&input)).await
}

#[tauri::command]
async fn get_state(state: tauri::State<'_, AppState>) -> CommandResult<Option<GameView>> {
    blocking(&state, |s| s.view()).await
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new(Arc::new(FmClient::system())))
        .invoke_handler(tauri::generate_handler![new_game, submit_command, get_state])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
