//! The notification center for the window: the bell's list and unread number, reading them,
//! and Settings > Notifications. Logic lives in `crate::notifications`.

use crate::error::AppResult;
use crate::host::State;
use crate::notifications::{ChannelChoice, Notification, NotificationKind, NotificationPreferences};
use crate::state::AppState;

/// The newest notifications, newest first (`only_unread` leaves out what was read).
#[crate::host::command]
pub fn list_notifications(
    state: State<'_, AppState>,
    only_unread: Option<bool>,
    limit: Option<u32>,
) -> AppResult<Vec<Notification>> {
    let limit = limit.map_or(50, |limit| usize::try_from(limit).unwrap_or(50));
    state.notifications.list(only_unread.unwrap_or(false), limit)
}

/// How many notifications are unread (the number on the bell).
#[crate::host::command]
pub fn get_unread_notification_count(state: State<'_, AppState>) -> AppResult<u32> {
    state.notifications.unread_count()
}

/// Marks these notifications as read; returns the unread number that is left.
#[crate::host::command]
pub fn mark_notifications_read(state: State<'_, AppState>, ids: Vec<String>) -> AppResult<u32> {
    state.notifications.mark_read(&ids)
}

/// Marks every notification as read; returns the unread number (0).
#[crate::host::command]
pub fn mark_all_notifications_read(state: State<'_, AppState>) -> AppResult<u32> {
    state.notifications.mark_all_read()
}

/// Removes the notifications that were read; returns the unread number that is left.
#[crate::host::command]
pub fn clear_read_notifications(state: State<'_, AppState>) -> AppResult<u32> {
    state.notifications.clear_read()
}

/// What each kind of notification does: in the bell, and outside the app.
#[crate::host::command]
pub fn get_notification_preferences(state: State<'_, AppState>) -> AppResult<NotificationPreferences> {
    NotificationPreferences::load(&state.db)
}

/// Changes one kind; returns all choices.
#[crate::host::command]
pub fn set_notification_preference(
    state: State<'_, AppState>,
    kind: NotificationKind,
    inbox: bool,
    system: bool,
) -> AppResult<NotificationPreferences> {
    NotificationPreferences::save_choice(&state.db, kind, ChannelChoice { inbox, system })
}

/// "Send a test": a notification outside the app, whatever the choices are. Returns how many
/// ways outside the app this computer (or Studio) has; 0 means nothing could show it.
#[crate::host::command]
pub fn send_test_notification(state: State<'_, AppState>) -> AppResult<u32> {
    let strings = crate::desktop::app_settings::AppSettings::load_or_default(&state.db).ui_strings();
    let reached = state.notifications.send_test(strings.test_notification_title(), strings.test_notification_body());
    Ok(u32::try_from(reached).unwrap_or(u32::MAX))
}
