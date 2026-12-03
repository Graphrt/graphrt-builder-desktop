//! App updates (Settings > Updates and the update toast): what the webview's updater
//! plugin cannot do by itself. See [`crate::desktop::updater`].

// Only the desktop app updates itself; Graphrt Studio answers these commands `desktop_only`.
#![cfg_attr(not(feature = "desktop"), allow(unused_imports, dead_code))]

#[cfg(feature = "desktop")]
use tauri::AppHandle;
#[cfg(feature = "desktop")]
use tauri_plugin_notification::NotificationExt;

#[cfg(feature = "desktop")]
use crate::desktop::app_settings::AppSettings;
#[cfg(feature = "desktop")]
use crate::desktop::updater::{self, UpdateInstallBlocker, UpdateNoticeStage};
use crate::error::{AppError, AppResult};
use crate::host::State;
use crate::state::AppState;

/// Shows the system notification about `version` when "New graphrt versions" is on in
/// Settings > Notifications; a click shows the main window. Returns whether one was shown.
#[crate::host::command(desktop_only)]
pub fn notify_app_update(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    version: String,
    stage: UpdateNoticeStage,
) -> AppResult<bool> {
    let settings = AppSettings::load_or_default(&state.db);
    let Some((title, body)) = updater::update_notice(&settings, version.trim(), stage) else {
        return Ok(false);
    };
    app_handle
        .notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|error| AppError::Internal(format!("could not show the update notification: {error}")))?;
    Ok(true)
}

/// Why this copy of graphrt cannot install an update (macOS: started from the disk image
/// or a read-only folder), or null when it can.
#[crate::host::command(desktop_only)]
pub fn get_update_install_blocker() -> Option<UpdateInstallBlocker> {
    updater::current_install_blocker()
}

/// Opens a link of the release notes in the browser (`http` / `https` only).
#[crate::host::command(desktop_only)]
pub fn open_release_notes_link(url: String) -> AppResult<()> {
    if !updater::is_release_notes_link(&url) {
        return Err(AppError::InvalidInput("release notes can only open http and https links".into()));
    }
    crate::crash_reports::sharing::open_in_browser(&url)
}
