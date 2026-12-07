//! The desktop app's way outside the app: the operating system's notification.
//!
//! [`SystemNotifier`] is a [`NotificationChannel`] of the notification center
//! ([`crate::notifications`]); the center decides what is shown by what the person chose in
//! Settings > Notifications. Clicking a notification shows the main window and sends
//! [`OPEN_NOTIFICATION_EVENT`] with what it is about, so the window opens that screen.
// Parts of this file only exist in the desktop app; Graphrt Studio builds the rest.
#![cfg_attr(not(feature = "desktop"), allow(unused_imports))]

/// Tauri event asking the window to open what a clicked notification is about; payload
/// [`crate::notifications::NotificationTarget`].
pub const OPEN_NOTIFICATION_EVENT: &str = "open-notification";

#[cfg(feature = "desktop")]
mod system {
    use std::collections::HashMap;
    use std::fmt;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::{Arc, Mutex};

    use tauri::{AppHandle, Emitter};
    use tauri_plugin_notification::NotificationExt;

    use super::OPEN_NOTIFICATION_EVENT;
    use crate::notifications::{Notification, NotificationChannel, NotificationTarget};

    /// Clicks are only remembered for this many recent notifications.
    const REMEMBERED_NOTIFICATIONS: usize = 200;

    /// Shows notifications through `tauri-plugin-notification` and remembers what each one is
    /// about, so a click can open it.
    #[derive(Clone)]
    pub struct SystemNotifier {
        app_handle: AppHandle,
        targets: Arc<Mutex<HashMap<i32, NotificationTarget>>>,
        next_notification_id: Arc<AtomicI32>,
    }

    impl fmt::Debug for SystemNotifier {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.debug_struct("SystemNotifier").finish_non_exhaustive()
        }
    }

    impl SystemNotifier {
        /// Creates the notifier and registers the click handler (once per app).
        pub fn install(app_handle: AppHandle) -> Self {
            let notifier = Self {
                app_handle: app_handle.clone(),
                targets: Arc::new(Mutex::new(HashMap::new())),
                next_notification_id: Arc::new(AtomicI32::new(1)),
            };
            let click_handler = notifier.clone();
            let registered = app_handle.notification().on_action(move |performed| {
                let Some(notification_id) = performed.notification().map(|notification| notification.id()) else {
                    crate::desktop::window::show_main_window(&click_handler.app_handle);
                    return;
                };
                click_handler.open_target(notification_id);
            });
            if let Err(error) = registered {
                log::warn!("notification clicks will not open anything: {error}");
            }
            notifier
        }

        fn open_target(&self, notification_id: i32) {
            crate::desktop::window::show_main_window(&self.app_handle);
            let target = match self.targets.lock() {
                Ok(targets) => targets.get(&notification_id).cloned(),
                Err(_) => None,
            };
            let Some(target) = target else {
                return;
            };
            if let Err(error) = self.app_handle.emit(OPEN_NOTIFICATION_EVENT, target) {
                log::warn!("could not ask the window to open what the notification is about: {error}");
            }
        }

        fn remember(&self, notification_id: i32, target: NotificationTarget) {
            if let Ok(mut targets) = self.targets.lock() {
                if targets.len() >= REMEMBERED_NOTIFICATIONS {
                    let oldest_id = targets.keys().min().copied();
                    if let Some(oldest_id) = oldest_id {
                        targets.remove(&oldest_id);
                    }
                }
                targets.insert(notification_id, target);
            }
        }
    }

    impl NotificationChannel for SystemNotifier {
        fn name(&self) -> &'static str {
            "system"
        }

        fn deliver(&self, notification: &Notification) {
            let notification_id = self.next_notification_id.fetch_add(1, Ordering::Relaxed);
            self.remember(notification_id, notification.target.clone());
            let shown = self
                .app_handle
                .notification()
                .builder()
                .id(notification_id)
                .title(notification.title.clone())
                .body(notification.body.clone())
                .show();
            if let Err(error) = shown {
                log::warn!("could not show a notification: {error}");
            }
        }
    }
}

#[cfg(feature = "desktop")]
pub use system::SystemNotifier;
