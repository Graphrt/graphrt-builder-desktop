//! App updates (Settings > Updates and the update toast): what the webview's updater
//! plugin cannot do by itself. See [`crate::desktop::updater`].

// Only the desktop app updates itself; Graphrt Studio answers these commands `desktop_only`.
#![cfg_attr(not(feature = "desktop"), allow(unused_imports, dead_code))]

#[cfg(feature = "desktop")]
use tauri::{AppHandle, Manager};

#[cfg(feature = "desktop")]
use crate::desktop::relaunch::{self, RelaunchWay};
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

/// Opens graphrt again after an update was installed, and quits this copy (see
/// [`crate::desktop::relaunch`]). Returns an error, and keeps this copy open, when the new
/// version could not be started: the update is installed, and the window says to open
/// graphrt again.
#[crate::host::command(desktop_only)]
pub async fn relaunch_after_update(app_handle: AppHandle) -> AppResult<()> {
    let env = app_handle.env();
    #[cfg(target_os = "linux")]
    let appimage = env.appimage.clone();
    #[cfg(not(target_os = "linux"))]
    let appimage = None;
    let path = match relaunch::relaunch_way(appimage) {
        RelaunchWay::Tauri => {
            app_handle.request_restart();
            return Ok(());
        }
        RelaunchWay::AppImage(path) => path,
    };
    let arguments: Vec<std::ffi::OsString> = env.args_os.iter().skip(1).cloned().collect();
    // No scheduled run may start while this copy watches the new one: it would be cut off
    // when this copy quits. The new copy runs what fell due meanwhile.
    crate::scheduler::hold_for_relaunch().await;
    let started = tauri::async_runtime::spawn_blocking(move || relaunch::start_appimage(&path, &arguments))
        .await
        .map_err(|error| AppError::Internal(format!("could not start the new version: {error}")))
        .and_then(|started| started.map_err(|error| AppError::Internal(error.to_string())));
    match started {
        Ok(()) => {
            log::info!("the new version started; quitting this one");
            app_handle.exit(0);
            Ok(())
        }
        Err(error) => {
            crate::scheduler::release_relaunch_hold();
            log::error!("the update is installed, but the new version did not open: {error}");
            Err(error)
        }
    }
}

/// Quits graphrt, as **Quit graphrt** in the tray menu does: for the window that says the update is
/// installed but the new version did not open, on a desktop that shows no tray icon.
#[crate::host::command(desktop_only)]
pub fn quit_app(app_handle: AppHandle) {
    app_handle.exit(0);
}

/// Opens a link of the release notes in the browser (`http` / `https` only).
#[crate::host::command(desktop_only)]
pub fn open_release_notes_link(url: String) -> AppResult<()> {
    if !updater::is_release_notes_link(&url) {
        return Err(AppError::InvalidInput("release notes can only open http and https links".into()));
    }
    crate::crash_reports::sharing::open_in_browser(&url)
}
