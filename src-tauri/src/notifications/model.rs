//! What a notification is: its kind, how serious it is, what a click opens, and the
//! stored row the bell shows.

use serde::{Deserialize, Serialize};

/// What happened. One kind is one row in Settings > Notifications, so a person switches
/// "a run failed" on or off without knowing about events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    /// A run finished well (not the builder's own "Test").
    RunFinished,
    /// A run ended with an error.
    RunFailed,
    /// A run waits for a person to approve something.
    ApprovalNeeded,
    /// A chatbot handed a customer conversation over.
    ChatHandoff,
    /// The 18:00 count of the day's runs.
    DailySummary,
    /// An agent, project or knowledge base changed (by a teammate, or finished indexing).
    Change,
    /// The Graphrt Credit balance is low or empty.
    Credit,
    /// A newer version of the app is available or ready.
    AppUpdate,
    /// An agent put online (or taken offline) succeeded or failed.
    Deploy,
    /// A plugin was installed, updated or broke.
    Plugin,
    /// Another important problem the person would otherwise only see in a log.
    Problem,
}

impl NotificationKind {
    /// Every kind, in the order Settings lists them.
    pub const ALL: [Self; 11] = [
        Self::ApprovalNeeded,
        Self::RunFailed,
        Self::RunFinished,
        Self::ChatHandoff,
        Self::Change,
        Self::Credit,
        Self::Deploy,
        Self::Plugin,
        Self::AppUpdate,
        Self::DailySummary,
        Self::Problem,
    ];
}

/// How serious it is: the colour of the bell row, never what is delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Success,
    Warning,
    Error,
}

/// What a click on a notification opens. The window turns it into a screen
/// (`src/lib/notificationTarget.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum NotificationTarget {
    /// A run on its agent's test-run screen.
    Run { agent_id: String, run_id: String },
    /// An agent's builder.
    Agent { agent_id: String },
    /// A knowledge base.
    Knowledge { knowledge_base_id: String },
    /// The Inbox of customer chats.
    Inbox,
    /// The Put it online screen of an agent.
    Deploy { agent_id: String },
    /// The Plugins screen.
    Plugins,
    /// A Settings section (`updates`, `notifications`...).
    Settings { section: String },
    /// Connections > AI models (where the credit is topped up or another model chosen).
    Models,
    /// Nothing to open; the click only brings the app forward.
    None,
}

/// What a producer asks the center to tell people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationDraft {
    pub kind: NotificationKind,
    pub severity: Severity,
    pub title: String,
    pub body: String,
    pub target: NotificationTarget,
    /// One thing, said once: while an unread notification with this key exists a new one
    /// replaces its words instead of piling up (and is not delivered outside the app again).
    pub dedupe_key: Option<String>,
}

impl NotificationDraft {
    pub fn new(kind: NotificationKind, severity: Severity, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            kind,
            severity,
            title: title.into(),
            body: body.into(),
            target: NotificationTarget::None,
            dedupe_key: None,
        }
    }

    pub fn with_target(mut self, target: NotificationTarget) -> Self {
        self.target = target;
        self
    }

    pub fn with_dedupe_key(mut self, key: impl Into<String>) -> Self {
        self.dedupe_key = Some(key.into());
        self
    }
}

/// One row of the bell, as the window receives it (camelCase JSON, `src/api/notificationTypes.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: String,
    pub kind: NotificationKind,
    pub severity: Severity,
    pub title: String,
    pub body: String,
    pub target: NotificationTarget,
    /// RFC 3339 time it was made (or last repeated, for a deduplicated one).
    pub created_at: String,
    pub is_read: bool,
}
