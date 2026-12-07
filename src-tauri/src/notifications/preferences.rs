//! Which notifications go where: per kind, "in the app" (the bell) and "outside the app"
//! (a system notification on the desktop, a browser push in Graphrt Studio).
//!
//! Stored as one JSON setting. Kinds nobody changed use [`ChannelChoice::default_for`]. A
//! computer that had the older "notify me about..." switches in Settings keeps them: until
//! the new setting is saved the outside-the-app choice of those kinds is read from them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::model::NotificationKind;
use crate::error::AppResult;
use crate::storage::Database;

const KEY_PREFERENCES: &str = "notifications.preferences";

/// Where one kind of notification is delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelChoice {
    /// Listed in the bell.
    pub inbox: bool,
    /// Shown outside the app too (the operating system, or a browser push).
    pub system: bool,
}

impl ChannelChoice {
    /// What a kind does until the person changes it: everything is in the bell; what needs
    /// action or costs money also reaches the person outside the app; routine good news,
    /// chat hand-overs, teammates' changes, plugin news and the daily count stay in the bell.
    pub fn default_for(kind: NotificationKind) -> Self {
        let system = matches!(
            kind,
            NotificationKind::ApprovalNeeded
                | NotificationKind::RunFailed
                | NotificationKind::Credit
                | NotificationKind::AppUpdate
                | NotificationKind::Deploy
                | NotificationKind::Problem
        );
        Self { inbox: true, system }
    }
}

/// One row of Settings > Notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KindPreference {
    pub kind: NotificationKind,
    #[serde(flatten)]
    pub choice: ChannelChoice,
}

/// The choice for every kind (the Settings list, in order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPreferences {
    pub kinds: Vec<KindPreference>,
}

/// Older switches (`app.notify_on_*`) that map to one kind.
const LEGACY_KEYS: [(NotificationKind, &str); 5] = [
    (NotificationKind::ApprovalNeeded, "app.notify_on_approval"),
    (NotificationKind::RunFailed, "app.notify_on_failure"),
    (NotificationKind::ChatHandoff, "app.notify_on_chat_handoff"),
    (NotificationKind::DailySummary, "app.notify_daily_summary"),
    (NotificationKind::AppUpdate, "app.notify_on_update"),
];

impl NotificationPreferences {
    /// The stored choices, with the default (or the older switch) for kinds not stored.
    ///
    /// @throws AppError::Database - when the settings cannot be read
    pub fn load(db: &Database) -> AppResult<Self> {
        let stored: Option<BTreeMap<NotificationKind, ChannelChoice>> = match db.get_setting(KEY_PREFERENCES)? {
            Some(json) => serde_json::from_str(&json)
                .map_err(|error| log::warn!("unreadable notification preferences, using the defaults: {error}"))
                .ok(),
            None => None,
        };
        let mut kinds = Vec::with_capacity(NotificationKind::ALL.len());
        for kind in NotificationKind::ALL {
            let choice = match stored.as_ref().and_then(|stored| stored.get(&kind)) {
                Some(choice) => *choice,
                None => Self::unsaved_choice(db, kind, stored.is_none())?,
            };
            kinds.push(KindPreference { kind, choice });
        }
        Ok(Self { kinds })
    }

    /// Like [`Self::load`] but a read that fails gives the defaults, so a broken settings row
    /// never silences or floods a person.
    pub fn load_or_default(db: &Database) -> Self {
        Self::load(db).unwrap_or_else(|error| {
            log::warn!("could not read the notification preferences, using the defaults: {error}");
            Self {
                kinds: NotificationKind::ALL
                    .iter()
                    .map(|&kind| KindPreference { kind, choice: ChannelChoice::default_for(kind) })
                    .collect(),
            }
        })
    }

    fn unsaved_choice(db: &Database, kind: NotificationKind, nothing_saved: bool) -> AppResult<ChannelChoice> {
        let mut choice = ChannelChoice::default_for(kind);
        if nothing_saved {
            if let Some((_, key)) = LEGACY_KEYS.iter().find(|(legacy_kind, _)| *legacy_kind == kind) {
                if let Some(value) = db.get_setting(key)? {
                    choice.system = value == "true";
                }
            }
        }
        Ok(choice)
    }

    /// What `kind` does now.
    pub fn choice(&self, kind: NotificationKind) -> ChannelChoice {
        self.kinds
            .iter()
            .find(|entry| entry.kind == kind)
            .map_or_else(|| ChannelChoice::default_for(kind), |entry| entry.choice)
    }

    /// Changes one kind and stores all choices.
    ///
    /// @throws AppError::Database - when the setting cannot be written
    pub fn save_choice(db: &Database, kind: NotificationKind, choice: ChannelChoice) -> AppResult<Self> {
        let mut preferences = Self::load(db)?;
        if let Some(entry) = preferences.kinds.iter_mut().find(|entry| entry.kind == kind) {
            entry.choice = choice;
        }
        let stored: BTreeMap<NotificationKind, ChannelChoice> =
            preferences.kinds.iter().map(|entry| (entry.kind, entry.choice)).collect();
        db.set_setting(KEY_PREFERENCES, &serde_json::to_string(&stored)?)?;
        Ok(preferences)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_support::test_database;

    #[test]
    fn defaults_keep_routine_news_in_the_bell_and_alerts_outside() {
        let preferences = NotificationPreferences::load(&test_database()).unwrap();
        assert_eq!(preferences.kinds.len(), NotificationKind::ALL.len());
        assert_eq!(preferences.choice(NotificationKind::ApprovalNeeded), ChannelChoice { inbox: true, system: true });
        assert_eq!(preferences.choice(NotificationKind::RunFailed), ChannelChoice { inbox: true, system: true });
        assert_eq!(preferences.choice(NotificationKind::RunFinished), ChannelChoice { inbox: true, system: false });
        assert_eq!(preferences.choice(NotificationKind::Change), ChannelChoice { inbox: true, system: false });
    }

    #[test]
    fn a_saved_choice_wins_and_the_others_stay_default() {
        let database = test_database();
        NotificationPreferences::save_choice(
            &database,
            NotificationKind::RunFailed,
            ChannelChoice { inbox: false, system: false },
        )
        .unwrap();
        let preferences = NotificationPreferences::load(&database).unwrap();
        assert_eq!(preferences.choice(NotificationKind::RunFailed), ChannelChoice { inbox: false, system: false });
        assert!(preferences.choice(NotificationKind::ApprovalNeeded).system);
    }

    #[test]
    fn the_older_switches_still_decide_until_something_is_saved() {
        let database = test_database();
        database.set_setting("app.notify_on_failure", "false").unwrap();
        database.set_setting("app.notify_on_chat_handoff", "true").unwrap();
        let preferences = NotificationPreferences::load(&database).unwrap();
        assert!(!preferences.choice(NotificationKind::RunFailed).system);
        assert!(preferences.choice(NotificationKind::ChatHandoff).system);
        // Saving one row keeps what the person saw for the others.
        NotificationPreferences::save_choice(
            &database,
            NotificationKind::Credit,
            ChannelChoice { inbox: true, system: false },
        )
        .unwrap();
        let saved = NotificationPreferences::load(&database).unwrap();
        assert!(!saved.choice(NotificationKind::Credit).system);
        assert!(!saved.choice(NotificationKind::RunFailed).system, "the older switch was kept as the first save");
    }

    #[test]
    fn unreadable_stored_preferences_give_the_defaults() {
        let database = test_database();
        database.set_setting(KEY_PREFERENCES, "{not json").unwrap();
        let preferences = NotificationPreferences::load_or_default(&database);
        assert!(preferences.choice(NotificationKind::ApprovalNeeded).system);
    }
}
