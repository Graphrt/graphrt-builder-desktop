//! Auto-update from GitHub Releases.
//!
//! The frontend drives the whole flow through the plugins' JavaScript APIs
//! (`src/api/updates.ts`): check, download, install, relaunch. This module
//! registers the two plugins and adds what the webview cannot do on its own:
//!
//! - `tauri-plugin-updater` reads `plugins.updater` in `tauri.conf.json`: the
//!   `latest.json` endpoint on the latest GitHub release and the minisign
//!   public key every downloaded bundle must be signed with. The release
//!   workflow signs with `TAURI_SIGNING_PRIVATE_KEY` (CONTRIBUTING.md >
//!   Releasing). An update whose signature does not verify is rejected.
//! - `tauri-plugin-process` relaunches graphrt after the install (macOS and
//!   Linux; on Windows the installer restarts the app itself).
//! - [`spawn_check_ticks`]: a wake-up for the frontend's background check. The
//!   window is usually hidden (closing it only hides it), and a hidden webview's
//!   timers are throttled and stand still while the computer sleeps, so the
//!   frontend's own six-hour timer alone could go days without firing.
//! - [`update_notice`]: the system notification about a new version ("is
//!   available" / "is ready"), behind "New graphrt versions" in Settings >
//!   Notifications.
//! - [`current_install_blocker`]: on macOS an app started from the mounted disk
//!   image (`/Volumes/…`, read-only) or from a folder it cannot write to cannot
//!   be replaced; the updater fails with "Read-only file system (os error 30)"
//!   while making its backup next to the bundle. The frontend asks first and
//!   says to move graphrt to Applications instead.
//! - [`is_release_notes_link`]: the links of the release notes that may open in
//!   the browser.
//!
//! Permissions are in `capabilities/updater.json` (desktop platforms only).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use super::app_settings::AppSettings;

/// Tauri event (no payload) asking the frontend to check for an update if one is due.
pub const UPDATE_CHECK_TICK_EVENT: &str = "app-update-check-tick";
/// How often [`spawn_check_ticks`] wakes the frontend. The frontend decides from the wall
/// clock whether a check is due, so most ticks cost nothing.
const CHECK_TICK_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// Adds the updater and process plugins (desktop builds only).
pub fn register_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build()).plugin(tauri_plugin_process::init());
    builder
}

/// Emits [`UPDATE_CHECK_TICK_EVENT`] every [`CHECK_TICK_INTERVAL`] while the app runs.
pub fn spawn_check_ticks(app_handle: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(CHECK_TICK_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The first tick fires at once; the frontend checks on launch by itself.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            if let Err(error) = app_handle.emit(UPDATE_CHECK_TICK_EVENT, ()) {
                log::warn!("could not wake the update check: {error}");
            }
        }
    });
}

/// Which moment of an update a notification is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateNoticeStage {
    /// Found, not downloaded (automatic download is off or not possible).
    Available,
    /// Downloaded and verified: installs on restart.
    Ready,
}

/// Title and body of the notification about `version`, or `None` when "New graphrt
/// versions" is off in Settings > Notifications.
pub fn update_notice(settings: &AppSettings, version: &str, stage: UpdateNoticeStage) -> Option<(String, String)> {
    if !settings.notify_on_update {
        return None;
    }
    let strings = settings.ui_strings();
    Some(match stage {
        UpdateNoticeStage::Available => {
            (strings.update_available_title(version), strings.update_available_body().to_owned())
        }
        UpdateNoticeStage::Ready => (strings.update_ready_title(version), strings.update_ready_body().to_owned()),
    })
}

/// Why this copy of graphrt cannot replace itself with an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateInstallBlocker {
    /// Started from the mounted disk image (`/Volumes/…`).
    RunningFromDiskImage,
    /// The folder holding the app cannot be written to (a read-only disk, App Translocation).
    FolderNotWritable,
}

/// Why the running app cannot install an update, or `None` when it can. Only macOS
/// replaces the `.app` bundle in place; elsewhere the installer does the work.
pub fn current_install_blocker() -> Option<UpdateInstallBlocker> {
    #[cfg(target_os = "macos")]
    {
        let executable = match std::env::current_exe() {
            Ok(executable) => executable,
            Err(error) => {
                log::warn!("could not find the running app to check it can be updated: {error}");
                return None;
            }
        };
        let bundle = app_bundle_of(&executable)?;
        install_blocker(&bundle, can_create_folder_in)
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// The `.app` bundle holding `executable` (`/Applications/graphrt.app` for
/// `/Applications/graphrt.app/Contents/MacOS/graphrt`), or `None` outside a bundle (a dev build).
pub fn app_bundle_of(executable: &Path) -> Option<PathBuf> {
    executable
        .ancestors()
        .find(|ancestor| ancestor.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("app")))
        .map(Path::to_path_buf)
}

/// Why `bundle` cannot be replaced by an update, or `None` when it can.
/// `can_write_in` tells whether a folder can be created in a directory (the updater
/// moves the old bundle into one next to it).
pub fn install_blocker(bundle: &Path, can_write_in: impl Fn(&Path) -> bool) -> Option<UpdateInstallBlocker> {
    if bundle.starts_with("/Volumes") {
        return Some(UpdateInstallBlocker::RunningFromDiskImage);
    }
    let parent = bundle.parent()?;
    if can_write_in(parent) {
        None
    } else {
        Some(UpdateInstallBlocker::FolderNotWritable)
    }
}

/// True when a folder can be created (and is removed again) in `directory`. Permission
/// bits do not show a read-only disk, so this tries what the updater will do.
pub fn can_create_folder_in(directory: &Path) -> bool {
    match tempfile::Builder::new().prefix(".graphrt-update-check").tempdir_in(directory) {
        Ok(probe) => {
            if let Err(error) = probe.close() {
                log::warn!("could not remove the update check folder in {}: {error}", directory.display());
            }
            true
        }
        Err(_) => false,
    }
}

/// Whether a link in the release notes may open in the browser: `http` / `https` with a
/// host, no user name or password, at most 2048 characters.
pub fn is_release_notes_link(link: &str) -> bool {
    if link.len() > 2048 || link.chars().any(|character| character.is_whitespace() || character.is_control()) {
        return false;
    }
    let Ok(parsed) = url::Url::parse(link) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some_and(|host| !host.is_empty())
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::ui_language::UiLanguage;

    #[test]
    fn finds_the_app_bundle_of_the_executable() {
        assert_eq!(
            app_bundle_of(Path::new("/Applications/graphrt.app/Contents/MacOS/graphrt")),
            Some(PathBuf::from("/Applications/graphrt.app"))
        );
        assert_eq!(app_bundle_of(Path::new("/home/me/graphrt/target/debug/graphrt")), None);
    }

    #[test]
    fn an_app_on_the_mounted_disk_image_cannot_update() {
        let bundle = app_bundle_of(Path::new("/Volumes/graphrt/graphrt.app/Contents/MacOS/graphrt")).unwrap();
        assert_eq!(install_blocker(&bundle, |_| true), Some(UpdateInstallBlocker::RunningFromDiskImage));
    }

    #[test]
    fn an_app_in_a_folder_it_cannot_write_cannot_update() {
        let bundle = Path::new("/private/var/folders/x/AppTranslocation/ABC/d/graphrt.app");
        assert_eq!(install_blocker(bundle, |_| false), Some(UpdateInstallBlocker::FolderNotWritable));
    }

    #[test]
    fn an_app_in_applications_can_update() {
        let asked = std::cell::RefCell::new(Vec::new());
        let blocker = install_blocker(Path::new("/Applications/graphrt.app"), |directory| {
            asked.borrow_mut().push(directory.to_path_buf());
            true
        });
        assert_eq!(blocker, None);
        assert_eq!(asked.into_inner(), vec![PathBuf::from("/Applications")]);
    }

    #[test]
    fn the_write_probe_creates_and_removes_a_folder() {
        let directory = tempfile::tempdir().unwrap();
        assert!(can_create_folder_in(directory.path()));
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        assert!(!can_create_folder_in(&directory.path().join("missing")));
    }

    #[test]
    fn the_disk_image_blocker_serializes_for_the_frontend() {
        assert_eq!(
            serde_json::to_string(&UpdateInstallBlocker::RunningFromDiskImage).unwrap(),
            "\"runningFromDiskImage\""
        );
        assert_eq!(serde_json::to_string(&UpdateInstallBlocker::FolderNotWritable).unwrap(), "\"folderNotWritable\"");
        assert_eq!(serde_json::from_str::<UpdateNoticeStage>("\"ready\"").unwrap(), UpdateNoticeStage::Ready);
    }

    #[test]
    fn notices_follow_the_setting_and_the_language() {
        let english = AppSettings::default();
        let (title, body) = update_notice(&english, "0.3.1", UpdateNoticeStage::Ready).unwrap();
        assert_eq!(title, "graphrt 0.3.1 is ready");
        assert!(body.contains("Restart"));
        let (title, _) = update_notice(&english, "0.3.1", UpdateNoticeStage::Available).unwrap();
        assert_eq!(title, "graphrt 0.3.1 is available");
        let indonesian = AppSettings { language: Some(UiLanguage::Id), ..AppSettings::default() };
        let (title, _) = update_notice(&indonesian, "0.3.1", UpdateNoticeStage::Ready).unwrap();
        assert_eq!(title, "Graphrt 0.3.1 siap dipasang");
        let off = AppSettings { notify_on_update: false, ..AppSettings::default() };
        assert_eq!(update_notice(&off, "0.3.1", UpdateNoticeStage::Ready), None);
    }

    #[test]
    fn release_notes_open_only_web_links() {
        assert!(is_release_notes_link("https://github.com/Graphrt/graphrt-builder-desktop/pull/248"));
        assert!(is_release_notes_link("http://keepachangelog.com/en/1.1.0/"));
        for refused in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///etc/passwd",
            "vbscript:msgbox",
            "mailto:someone@example.com",
            "https://user:secret@example.com/",
            "https://example.com/a b",
            "docs/teams.md",
            "",
        ] {
            assert!(!is_release_notes_link(refused), "{refused} must not open");
        }
    }
}
