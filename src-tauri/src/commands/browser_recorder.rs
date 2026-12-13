//! Commands of New agent > Record a browser task (see `crate::browser_recorder`).

use crate::browser_recorder::{BeginRequest, Draft, LoginCheck, RecorderView, SaveRequest, WatchSupport};
use crate::error::AppResult;
use crate::host::State;
use crate::state::AppState;
use crate::storage::models::Agent;

/// Opens the browser window: the login page when the person asked to log in first, else the page to
/// record on. Fails when the plugin is missing, not trusted, has no screen, or refuses the site.
#[crate::host::command]
pub async fn begin_browser_recording(state: State<'_, AppState>, request: BeginRequest) -> AppResult<RecorderView> {
    state.browser_recorder.begin(request).await
}

/// Whether a test run can be watched (a visible window with each step framed) with the installed plugin.
#[crate::host::command]
pub fn browser_watch_support(state: State<'_, AppState>) -> AppResult<WatchSupport> {
    Ok(state.browser_recorder.watch_support())
}

/// "I'm logged in": checks the saved login and starts recording.
#[crate::host::command]
pub async fn finish_browser_login(state: State<'_, AppState>) -> AppResult<LoginCheck> {
    state.browser_recorder.finish_login().await
}

/// The recording so far (polled about once a second); `idle` when nothing is going on.
#[crate::host::command]
pub async fn get_browser_recording(state: State<'_, AppState>) -> AppResult<RecorderView> {
    state.browser_recorder.status().await
}

#[crate::host::command]
pub async fn pause_browser_recording(state: State<'_, AppState>) -> AppResult<RecorderView> {
    state.browser_recorder.pause().await
}

#[crate::host::command]
pub async fn resume_browser_recording(state: State<'_, AppState>) -> AppResult<RecorderView> {
    state.browser_recorder.resume().await
}

/// Marks a typing step as sensitive (or clears the mark): its value is dropped when recording stops.
#[crate::host::command]
pub async fn mark_browser_step_sensitive(
    state: State<'_, AppState>,
    n: u32,
    sensitive: bool,
) -> AppResult<RecorderView> {
    state.browser_recorder.mark_sensitive(n, sensitive).await
}

/// Stops recording, closes the window and returns the workflow to review.
#[crate::host::command]
pub async fn stop_browser_recording(state: State<'_, AppState>) -> AppResult<Draft> {
    state.browser_recorder.stop().await
}

/// Throws the recording away and closes the window.
#[crate::host::command]
pub async fn cancel_browser_recording(state: State<'_, AppState>) -> AppResult<()> {
    state.browser_recorder.cancel().await;
    Ok(())
}

/// Saves the reviewed workflow as an agent.
#[crate::host::command]
pub async fn save_browser_recording(state: State<'_, AppState>, request: SaveRequest) -> AppResult<Agent> {
    state.browser_recorder.save(request).await
}
