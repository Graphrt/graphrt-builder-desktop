//! App updates (Settings > Updates and the update toast): what the webview's updater
//! plugin cannot do by itself. See [`crate::desktop::updater`].

// Only the desktop app updates itself; Graphrt Studio answers these commands `desktop_only`.
#![cfg_attr(not(feature = "desktop"), allow(unused_imports, dead_code))]

#[cfg(feature = "desktop")]
use crate::desktop::updater::{self, UpdateInstallBlocker, UpdateNoticeStage};
use crate::error::{AppError, AppResult};
use crate::host::State;
use crate::state::AppState;

/// Tells the notification center that `version` is available or ready ("New updates" in
/// Settings > Notifications decides whether it lands in the bell and as a system notification).
/// Returns whether it was published.
#[crate::host::command(desktop_only)]
pub fn notify_app_update(state: State<'_, AppState>, version: String, stage: UpdateNoticeStage) -> AppResult<bool> {
    let is_ready = stage == UpdateNoticeStage::Ready;
    let published = crate::notifications::producers::publish_update_notice(
        &state.notifications,
        &state.db,
        version.trim(),
        is_ready,
    );
    Ok(published.is_some())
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
