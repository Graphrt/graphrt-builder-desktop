//! One place every "you should know" goes through: the notification center.
//!
//! Producers (runs, chats, teammates' changes, credit, updates, deploys, plugins, problems)
//! hand a [`NotificationDraft`] to [`NotificationCenter::publish`]. The center applies what
//! the person chose in Settings > Notifications ([`NotificationPreferences`]):
//!
//! - **In the app**: the notification is stored ([`store`]) and announced to every window with
//!   the [`NOTIFICATION_EVENT`] event, so the bell's badge and list update at once. The same
//!   code serves the desktop app and Graphrt Studio's browsers.
//! - **Outside the app**: every [`NotificationChannel`] gets it. The desktop app adds the
//!   operating system's notification ([`crate::desktop::notify::TauriRunNotifier`]); Graphrt
//!   Studio adds browser push. A channel never blocks: it hands slow work to a task.
//!
//! A thing told twice while unread (a low balance, a teammate saving ten times) keeps one
//! row: see [`NotificationDraft::dedupe_key`].

pub mod daily_summary;
pub mod model;
pub mod preferences;
pub mod producers;
pub mod sinks;
pub mod store;

use std::fmt;
use std::sync::{Arc, Mutex};

use serde::Serialize;

pub use model::{Notification, NotificationDraft, NotificationKind, NotificationTarget, Severity};
pub use preferences::{ChannelChoice, NotificationPreferences};

use crate::error::AppResult;
use crate::host::EventHandle;
use crate::storage::{now_rfc3339, Database};

/// The event every window listens to; payload [`NotificationEvent`].
pub const NOTIFICATION_EVENT: &str = "notification";

/// What the bell needs to stay current: the unread number, and the notification that just came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationEvent {
    pub unread_count: u32,
    /// The notification that was just added or repeated; `None` after reading or clearing.
    pub added: Option<Notification>,
}

/// One way to reach a person outside the app.
pub trait NotificationChannel: Send + Sync + fmt::Debug {
    /// A short name for logs.
    fn name(&self) -> &'static str;

    /// Shows `notification`. Called once per new notification whose kind has "outside the app"
    /// on. Must return quickly and say what goes wrong in the log, never fail a producer.
    fn deliver(&self, notification: &Notification);
}

/// Stores, announces and delivers notifications. Cheap to share (`Arc`).
#[derive(Debug)]
pub struct NotificationCenter {
    db: Arc<Database>,
    events: EventHandle,
    channels: Mutex<Vec<Arc<dyn NotificationChannel>>>,
}

impl NotificationCenter {
    pub fn new(db: Arc<Database>, events: EventHandle) -> Self {
        Self { db, events, channels: Mutex::new(Vec::new()) }
    }

    /// Adds a way to reach people outside the app (the host does this once at start).
    pub fn add_channel(&self, channel: Arc<dyn NotificationChannel>) {
        match self.channels.lock() {
            Ok(mut channels) => channels.push(channel),
            Err(_) => log::warn!("notification channels are unavailable: {} was not added", channel.name()),
        }
    }

    /// Tells people, as far as their settings allow. Returns the notification as the bell shows
    /// it, or `None` when this kind is off everywhere or it could not be stored.
    pub fn publish(&self, draft: NotificationDraft) -> Option<Notification> {
        let choice = NotificationPreferences::load_or_default(&self.db).choice(draft.kind);
        if !choice.inbox && !choice.system {
            return None;
        }
        let (notification, is_new) = if choice.inbox {
            match self.store(&draft) {
                Ok(stored) => stored,
                Err(error) => {
                    log::warn!("could not store a notification ({}): {error}", draft.title);
                    return None;
                }
            }
        } else {
            (Self::unstored(&draft), true)
        };
        if choice.inbox {
            self.announce(Some(notification.clone()));
        }
        if choice.system && is_new {
            self.deliver(&notification);
        }
        Some(notification)
    }

    /// Delivers a made-up notification to the outside channels whatever the settings say
    /// ("Send a test" in Settings), without storing it.
    pub fn send_test(&self, title: &str, body: &str) -> usize {
        let draft = NotificationDraft::new(NotificationKind::Problem, Severity::Info, title, body)
            .with_target(NotificationTarget::Settings { section: "notifications".into() });
        let notification = Self::unstored(&draft);
        self.deliver(&notification)
    }

    /// The newest notifications.
    pub fn list(&self, only_unread: bool, limit: usize) -> AppResult<Vec<Notification>> {
        self.db.list_notifications(only_unread, limit)
    }

    pub fn unread_count(&self) -> AppResult<u32> {
        self.db.count_unread_notifications()
    }

    /// Marks these as read and updates every window.
    pub fn mark_read(&self, ids: &[String]) -> AppResult<u32> {
        self.db.mark_notifications_read(ids, &now_rfc3339())?;
        self.announce_count()
    }

    /// Marks everything as read and updates every window.
    pub fn mark_all_read(&self) -> AppResult<u32> {
        self.db.mark_all_notifications_read(&now_rfc3339())?;
        self.announce_count()
    }

    /// Removes what was read and updates every window.
    pub fn clear_read(&self) -> AppResult<u32> {
        self.db.clear_read_notifications()?;
        self.announce_count()
    }

    fn store(&self, draft: &NotificationDraft) -> AppResult<(Notification, bool)> {
        let now = now_rfc3339();
        if let Some(key) = &draft.dedupe_key {
            if let Some(existing) = self.db.find_unread_notification_by_key(key)? {
                return Ok((self.db.refresh_notification(&existing, draft, &now)?, false));
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        Ok((self.db.insert_notification(&id, draft, &now)?, true))
    }

    fn unstored(draft: &NotificationDraft) -> Notification {
        Notification {
            id: uuid::Uuid::new_v4().to_string(),
            kind: draft.kind,
            severity: draft.severity,
            title: draft.title.clone(),
            body: draft.body.clone(),
            target: draft.target.clone(),
            created_at: now_rfc3339(),
            is_read: false,
        }
    }

    fn deliver(&self, notification: &Notification) -> usize {
        let channels = match self.channels.lock() {
            Ok(channels) => channels.clone(),
            Err(_) => return 0,
        };
        for channel in &channels {
            channel.deliver(notification);
        }
        channels.len()
    }

    fn announce_count(&self) -> AppResult<u32> {
        let unread_count = self.db.count_unread_notifications()?;
        self.send_event(NotificationEvent { unread_count, added: None });
        Ok(unread_count)
    }

    fn announce(&self, added: Option<Notification>) {
        match self.db.count_unread_notifications() {
            Ok(unread_count) => self.send_event(NotificationEvent { unread_count, added }),
            Err(error) => log::warn!("could not count unread notifications: {error}"),
        }
    }

    fn send_event(&self, event: NotificationEvent) {
        if let Err(error) = self.events.emit(NOTIFICATION_EVENT, event) {
            log::warn!("could not tell the window about a notification: {error}");
        }
    }
}

#[cfg(test)]
mod tests;
