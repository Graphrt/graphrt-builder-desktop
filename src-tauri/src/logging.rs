//! The debug-build logger. It writes to the log file and the webview console only:
//! `tauri-plugin-log`'s default stdout target panics on a closed pipe (`EPIPE`), and
//! a panic inside a webkit2gtk C callback aborts the whole app.

use tauri_plugin_log::{Target, TargetKind};

/// Where log lines go: the app log directory and the webview console, never stdout/stderr.
fn target_kinds() -> [TargetKind; 2] {
    [TargetKind::LogDir { file_name: None }, TargetKind::Webview]
}

/// The logging plugin for debug builds.
pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_log::Builder::default().targets(target_kinds().map(Target::new)).level(log::LevelFilter::Info).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_to_file_and_webview_without_stdout_or_stderr() {
        let kinds = target_kinds();
        assert!(kinds.iter().any(|kind| matches!(kind, TargetKind::LogDir { .. })));
        assert!(kinds.iter().all(|kind| !matches!(kind, TargetKind::Stdout | TargetKind::Stderr)));
    }
}
