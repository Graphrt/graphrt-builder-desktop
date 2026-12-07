//! The `notifications` table: what the bell lists, newest first, and which of it is unread.

use rusqlite::{params, params_from_iter, OptionalExtension, Row};

use super::model::{Notification, NotificationDraft, NotificationKind, NotificationTarget, Severity};
use crate::error::{AppError, AppResult};
use crate::storage::Database;

/// The bell keeps this many notifications; older ones go when a new one arrives.
pub const KEPT_NOTIFICATIONS: usize = 200;
/// Most rows one list call returns.
pub const MAX_PAGE: usize = 100;

const COLUMNS: &str = "id, kind, severity, title, body, target_json, created_at, read_at";

fn enum_text<T: serde::Serialize>(value: &T) -> AppResult<String> {
    match serde_json::to_value(value)? {
        serde_json::Value::String(text) => Ok(text),
        other => Err(AppError::Internal(format!("not a plain enum value: {other}"))),
    }
}

fn parse_enum<T: serde::de::DeserializeOwned>(text: String) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(text))
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error)))
}

fn map_row(row: &Row<'_>) -> rusqlite::Result<Notification> {
    let target_json: String = row.get(5)?;
    let target = serde_json::from_str(&target_json).unwrap_or(NotificationTarget::None);
    let read_at: Option<String> = row.get(7)?;
    Ok(Notification {
        id: row.get(0)?,
        kind: parse_enum::<NotificationKind>(row.get(1)?)?,
        severity: parse_enum::<Severity>(row.get(2)?)?,
        title: row.get(3)?,
        body: row.get(4)?,
        target,
        created_at: row.get(6)?,
        is_read: read_at.is_some(),
    })
}

impl Database {
    /// Stores a new notification (unread) and drops the oldest beyond [`KEPT_NOTIFICATIONS`].
    ///
    /// @throws AppError::Database - when the row cannot be written
    pub fn insert_notification(&self, id: &str, draft: &NotificationDraft, now: &str) -> AppResult<Notification> {
        let target_json = serde_json::to_string(&draft.target)?;
        let connection = self.lock()?;
        connection.execute(
            "INSERT INTO notifications (id, kind, severity, title, body, target_json, dedupe_key, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                enum_text(&draft.kind)?,
                enum_text(&draft.severity)?,
                draft.title,
                draft.body,
                target_json,
                draft.dedupe_key,
                now
            ],
        )?;
        connection.execute(
            "DELETE FROM notifications WHERE id NOT IN
               (SELECT id FROM notifications ORDER BY created_at DESC, rowid DESC LIMIT ?1)",
            [i64::try_from(KEPT_NOTIFICATIONS).unwrap_or(i64::MAX)],
        )?;
        Ok(Notification {
            id: id.to_owned(),
            kind: draft.kind,
            severity: draft.severity,
            title: draft.title.clone(),
            body: draft.body.clone(),
            target: draft.target.clone(),
            created_at: now.to_owned(),
            is_read: false,
        })
    }

    /// The unread notification that already tells the thing `key` names, if any.
    pub fn find_unread_notification_by_key(&self, key: &str) -> AppResult<Option<String>> {
        let connection = self.lock()?;
        Ok(connection
            .query_row(
                "SELECT id FROM notifications WHERE dedupe_key = ?1 AND read_at IS NULL
                 ORDER BY created_at DESC LIMIT 1",
                [key],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Puts a repeated thing's new words and time on its existing unread notification.
    pub fn refresh_notification(&self, id: &str, draft: &NotificationDraft, now: &str) -> AppResult<Notification> {
        let target_json = serde_json::to_string(&draft.target)?;
        let connection = self.lock()?;
        connection.execute(
            "UPDATE notifications SET severity = ?2, title = ?3, body = ?4, target_json = ?5, created_at = ?6
             WHERE id = ?1",
            params![id, enum_text(&draft.severity)?, draft.title, draft.body, target_json, now],
        )?;
        let sql = format!("SELECT {COLUMNS} FROM notifications WHERE id = ?1");
        connection.query_row(&sql, [id], map_row).optional()?.ok_or_else(|| AppError::NotFound("notification".into()))
    }

    /// Newest first. `only_unread` leaves out what was read.
    pub fn list_notifications(&self, only_unread: bool, limit: usize) -> AppResult<Vec<Notification>> {
        let limit = i64::try_from(limit.clamp(1, MAX_PAGE)).unwrap_or(1);
        let filter = if only_unread { "WHERE read_at IS NULL" } else { "" };
        let sql = format!("SELECT {COLUMNS} FROM notifications {filter} ORDER BY created_at DESC, rowid DESC LIMIT ?1");
        let connection = self.lock()?;
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map([limit], map_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// One notification by id.
    pub fn get_notification(&self, id: &str) -> AppResult<Notification> {
        let sql = format!("SELECT {COLUMNS} FROM notifications WHERE id = ?1");
        let connection = self.lock()?;
        connection.query_row(&sql, [id], map_row).optional()?.ok_or_else(|| AppError::NotFound("notification".into()))
    }

    /// How many notifications are unread.
    pub fn count_unread_notifications(&self) -> AppResult<u32> {
        let connection = self.lock()?;
        let count: i64 =
            connection.query_row("SELECT COUNT(*) FROM notifications WHERE read_at IS NULL", [], |row| row.get(0))?;
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    /// Marks these as read; returns how many were unread before.
    pub fn mark_notifications_read(&self, ids: &[String], now: &str) -> AppResult<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let marks = vec!["?"; ids.len()].join(", ");
        let sql = format!("UPDATE notifications SET read_at = ?1 WHERE read_at IS NULL AND id IN ({marks})");
        let connection = self.lock()?;
        let values = std::iter::once(now).chain(ids.iter().map(String::as_str));
        Ok(connection.execute(&sql, params_from_iter(values))?)
    }

    /// Marks everything as read; returns how many were unread.
    pub fn mark_all_notifications_read(&self, now: &str) -> AppResult<usize> {
        let connection = self.lock()?;
        Ok(connection.execute("UPDATE notifications SET read_at = ?1 WHERE read_at IS NULL", [now])?)
    }

    /// Removes every notification that was read; returns how many.
    pub fn clear_read_notifications(&self) -> AppResult<usize> {
        let connection = self.lock()?;
        Ok(connection.execute("DELETE FROM notifications WHERE read_at IS NOT NULL", [])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_support::test_database;

    fn draft(title: &str) -> NotificationDraft {
        NotificationDraft::new(NotificationKind::RunFailed, Severity::Error, title, "body")
    }

    #[test]
    fn lists_newest_first_and_counts_unread() {
        let database = test_database();
        database.insert_notification("a", &draft("first"), "2026-01-01T10:00:00Z").unwrap();
        database.insert_notification("b", &draft("second"), "2026-01-01T11:00:00Z").unwrap();
        let titles: Vec<_> = database.list_notifications(false, 10).unwrap().into_iter().map(|n| n.title).collect();
        assert_eq!(titles, ["second", "first"]);
        assert_eq!(database.count_unread_notifications().unwrap(), 2);
    }

    #[test]
    fn marking_read_is_counted_once_and_can_be_filtered() {
        let database = test_database();
        database.insert_notification("a", &draft("first"), "2026-01-01T10:00:00Z").unwrap();
        database.insert_notification("b", &draft("second"), "2026-01-01T11:00:00Z").unwrap();
        assert_eq!(database.mark_notifications_read(&["a".into(), "missing".into()], "t").unwrap(), 1);
        assert_eq!(database.mark_notifications_read(&["a".into()], "t").unwrap(), 0);
        assert_eq!(database.count_unread_notifications().unwrap(), 1);
        let unread = database.list_notifications(true, 10).unwrap();
        assert_eq!(unread.len(), 1);
        assert_eq!(unread[0].id, "b");
        assert!(database.get_notification("a").unwrap().is_read);
        assert_eq!(database.mark_all_notifications_read("t").unwrap(), 1);
        assert_eq!(database.count_unread_notifications().unwrap(), 0);
        assert_eq!(database.clear_read_notifications().unwrap(), 2);
        assert!(database.list_notifications(false, 10).unwrap().is_empty());
    }

    #[test]
    fn only_the_latest_are_kept() {
        let database = test_database();
        for index in 0..(KEPT_NOTIFICATIONS + 5) {
            let at = format!("2026-01-01T10:{:02}:{:02}Z", index / 60, index % 60);
            database.insert_notification(&format!("n{index}"), &draft("x"), &at).unwrap();
        }
        let kept = database.list_notifications(false, MAX_PAGE).unwrap();
        assert_eq!(kept.len(), MAX_PAGE);
        let connection = database.lock().unwrap();
        let total: i64 = connection.query_row("SELECT COUNT(*) FROM notifications", [], |row| row.get(0)).unwrap();
        assert_eq!(usize::try_from(total).unwrap(), KEPT_NOTIFICATIONS);
    }

    #[test]
    fn the_target_round_trips_and_a_dedupe_key_finds_the_unread_one() {
        let database = test_database();
        let with_target = draft("t")
            .with_target(NotificationTarget::Run { agent_id: "agent".into(), run_id: "run".into() })
            .with_dedupe_key("credit:low");
        database.insert_notification("a", &with_target, "t1").unwrap();
        assert_eq!(database.get_notification("a").unwrap().target, with_target.target);
        assert_eq!(database.find_unread_notification_by_key("credit:low").unwrap().as_deref(), Some("a"));
        database.mark_all_notifications_read("t2").unwrap();
        assert_eq!(database.find_unread_notification_by_key("credit:low").unwrap(), None);
    }

    #[test]
    fn refreshing_replaces_the_words_and_keeps_it_unread() {
        let database = test_database();
        database.insert_notification("a", &draft("old"), "t1").unwrap();
        let refreshed = database.refresh_notification("a", &draft("new"), "t2").unwrap();
        assert_eq!((refreshed.title.as_str(), refreshed.created_at.as_str(), refreshed.is_read), ("new", "t2", false));
    }
}
