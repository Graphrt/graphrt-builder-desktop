//! Error type shared by every module and returned to the frontend by Tauri commands.

use serde::Serialize;

/// Errors the desktop backend can report. Each variant maps to a stable `code`
/// the frontend can branch on; `message` is safe to show to the user and never
/// contains secrets.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0} not found")]
    NotFound(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("credential store error: {0}")]
    Credentials(String),
    /// The OS credential store cannot keep or hand out secrets right now (Linux keyring
    /// missing, not set up, or locked). The message says how to fix it.
    #[error("{}", .0.message())]
    CredentialStoreUnavailable(CredentialStoreProblem),
    #[error("not set up yet: {0}")]
    MissingCredentials(String),
    #[error("workflow error: {0}")]
    Workflow(String),
    /// The builder's model did not produce a working agent after every repair round.
    /// `problem` is the last technical problem (for a "details" line, not the headline);
    /// `explanation` is the builder's own plain-words account of it in the person's language,
    /// with a question or suggestion, which becomes the message when there is one.
    #[error("{}", draft_not_valid_message(explanation.as_deref()))]
    DraftNotValid { problem: String, explanation: Option<String> },
    #[error("model error: {0}")]
    Model(String),
    #[error("schedule error: {0}")]
    Schedule(String),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("{0}")]
    Internal(String),
    /// The action would replace something the user has not agreed to replace (e.g. a
    /// sideloaded plugin over one installed from the catalog); ask, then retry.
    #[error("{0}")]
    Conflict(String),
    /// The agent uses plugins that are not installed (technical names, sorted; the
    /// message shows them humanized).
    #[error("this agent needs plugins that are not installed: {}", humanized_plugin_names(.0))]
    MissingPlugins(Vec<String>),
    /// A paused run cannot resume: the installed version of a plugin no longer has steps the
    /// run uses (see `plugins::gone_steps`). Unlike [`Self::MissingPlugins`] the plugin is
    /// installed; the screens say it in the UI language from `details.plugins`.
    #[error("{}", plugin_steps_gone_message(.0))]
    PluginStepsGone(Vec<GoneSteps>),
    /// An edit was made on `base_version`, but the agent moved on to `latest_version`
    /// (the builder or another window saved meanwhile).
    #[error("this agent changed while you were editing (you edited version {base_version}, the latest is version {latest_version})")]
    VersionConflict { base_version: i64, latest_version: i64 },
    /// The builder (a chat change) is changing this agent; edits wait until it is done.
    #[error("the builder is changing this agent; try again when it is done")]
    BuilderBusy,
    /// An edited graph does not pass validation; nothing was saved.
    #[error("the edited steps have {} problem(s): {}", .0.len(), first_problem_message(.0))]
    InvalidGraph(Vec<crate::agent_graph::GraphProblem>),
    /// The user stopped a running builder change ("Stop the builder"); nothing was saved.
    #[error("Stopped by you")]
    Stopped,
    /// A plugin needs a newer version of this app (see `plugins::app_requirement`); nothing
    /// was installed. `min_version` is the version it needs when known; `unknown_feature` is
    /// what its manifest uses that this version does not know (plugins from a folder or archive).
    #[error("{}", newer_app_message(.min_version.as_deref(), .unknown_feature.as_deref()))]
    NeedsNewerApp { min_version: Option<String>, unknown_feature: Option<String> },
    /// A plugin's own step failed (a one-off action from the UI). `kind` is the plugin's
    /// stable error kind (`setup_required`, `auth_error`...), which the screens explain in
    /// the UI language; `message` is the plugin's own English text, shown under it.
    #[error("{message}")]
    PluginStepFailed { kind: String, message: String },
    /// The verified plugin package asks for more than was approved; nothing was installed.
    /// `details` holds everything it asks for, so the screen shows the full list and asks again.
    #[error("{}", .0.message())]
    PluginAsksForMore(Box<crate::plugins::models::PermissionRefusal>),
    /// Only a released version goes online, and this agent has no release yet.
    #[error("release a checked version of this agent first (Versions > Release); only a release goes online")]
    NeedsRelease,
    /// The online copy could not go back to another release, so nothing changed: the release
    /// in use stays the same here and online. The cause is in the log.
    #[error("{}", online_switch_failed_message(*release_number, *in_use_number))]
    OnlineSwitchFailed { release_number: i64, in_use_number: Option<i64> },
    /// The online provider refused a deploy or a change, explained: plain words, the CLI's own
    /// message and what to do (a console page, or signing in again). The screens word the
    /// known kinds themselves from `details`.
    #[error("{}", credit_refused_message(.0))]
    CreditRefused(crate::graphrt_credit::CreditRefusal),
    #[error("{}", .0.message)]
    DeployFailed(Box<crate::deploy::google_cloud::DeployProblem>),
}

/// What a refused Graphrt Credit request says in plain words, for people who are not technical;
/// the screens show their own translated text from `details.reason`.
fn credit_refused_message(refusal: &crate::graphrt_credit::CreditRefusal) -> String {
    match refusal.kind {
        crate::graphrt_credit::RefusalKind::InsufficientCredit => {
            "Your Graphrt credit is not enough for this. Top up, or use your own AI key in Connections > AI models."
        }
        crate::graphrt_credit::RefusalKind::MemberCapExceeded => {
            "Your monthly limit for the team's Graphrt credit is reached. Ask a team owner, or use your own AI key in Connections > AI models."
        }
        crate::graphrt_credit::RefusalKind::ConfirmRequired => {
            "This step will use a lot of your Graphrt credit. Confirm to go on, or cancel."
        }
    }
    .to_owned()
}

/// "The online copy could not go back to release 1, so nothing changed: ..." in plain words; the
/// screens show their own translated text from the error's `details`.
fn online_switch_failed_message(release_number: i64, in_use_number: Option<i64>) -> String {
    let stays = match in_use_number {
        Some(number) => format!("release {number} stays in use here and online"),
        None => "the release in use stays the same here and online".to_owned(),
    };
    format!(
        "The online copy could not go back to release {release_number}, so nothing changed: {stays}. \
         Try again in a few minutes."
    )
}

/// "This plugin needs Graphrt Desktop 0.3.0 or newer. ..." in plain words; the screens show
/// their own translated text from the error's `details`.
fn newer_app_message(min_version: Option<&str>, unknown_feature: Option<&str>) -> String {
    let app_version = crate::plugins::app_requirement::APP_VERSION;
    let needs = match min_version {
        Some(min_version) => format!("This plugin needs Graphrt Desktop {min_version} or newer"),
        None => "This plugin was made for a newer version of Graphrt Desktop".to_owned(),
    };
    let detail = unknown_feature
        .map(|feature| format!(" It uses `{feature}`, which this version does not know."))
        .unwrap_or_default();
    format!("{needs}. You have {app_version}. Update Graphrt Desktop, then try again.{detail}")
}

/// Why the OS credential store cannot be used. Only the Secret Service on Linux reports
/// these; macOS Keychain and Windows Credential Manager are always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialStoreProblem {
    /// A keyring service runs but has no default keyring (a fresh install where nobody
    /// created one): there is nowhere to save, and nothing saved to read.
    NoDefaultKeyring,
    /// No keyring service answers (none installed or started, or no session bus).
    NotRunning,
    /// The keyring is locked and was not unlocked when asked.
    Locked,
}

impl CredentialStoreProblem {
    /// Stable name sent to the frontend as `details.reason`, which shows its own
    /// translated wording for it.
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoDefaultKeyring => "no_default_keyring",
            Self::NotRunning => "not_running",
            Self::Locked => "locked",
        }
    }

    /// Whether the store cannot hold any secret in this state, so a key that is looked
    /// up is simply not set. A locked keyring may hold keys, so it is not one of these.
    pub fn holds_no_secrets(self) -> bool {
        match self {
            Self::NoDefaultKeyring | Self::NotRunning => true,
            Self::Locked => false,
        }
    }

    /// What is wrong and how to fix it, in words a non-technical user can follow.
    pub fn message(self) -> &'static str {
        match self {
            Self::NoDefaultKeyring => {
                "This computer has no default password keyring yet, so there is no safe place to save this. \
                 Open the \"Passwords and Keys\" app, add a password keyring, right-click it and choose \
                 \"Set as default\", then try again."
            }
            Self::NotRunning => {
                "This computer has no password keyring running, so there is no safe place to save this. \
                 Install GNOME Keyring (or turn on KDE Wallet), sign out and back in, then try again."
            }
            Self::Locked => {
                "Your password keyring is locked. Unlock it with your computer password when asked, then try again."
            }
        }
    }
}

fn first_problem_message(problems: &[crate::agent_graph::GraphProblem]) -> String {
    problems.first().map(|problem| problem.message.clone()).unwrap_or_default()
}

fn humanized_plugin_names(names: &[String]) -> String {
    let labels: Vec<String> =
        names.iter().map(|name| crate::plugins::display_name::humanize_plugin_name(name)).collect();
    labels.join(", ")
}

/// The steps a paused run uses that the installed version of one plugin no longer has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoneSteps {
    /// The plugin's name as people see it.
    pub plugin: String,
    /// The installed version.
    pub version: String,
    /// The titles of the steps (the step kind when a step has no title).
    pub steps: Vec<String>,
}

/// `"Echo"`, `"Echo" and "Send"`, `"A", "B" and "C"`.
fn quoted_list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("\"{item}\"")).collect();
    match quoted.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// The message of [`AppError::PluginStepsGone`]: "Fixture Echo 1.1.0 no longer has the step
/// "Echo" this run uses. The run stays paused: stop it, or install a version of Fixture Echo
/// that has this step."
fn plugin_steps_gone_message(gone: &[GoneSteps]) -> String {
    let what: Vec<String> = gone
        .iter()
        .map(|plugin| {
            let noun = if plugin.steps.len() == 1 { "the step" } else { "the steps" };
            format!(
                "{} {} no longer has {noun} {} this run uses",
                plugin.plugin,
                plugin.version,
                quoted_list(&plugin.steps)
            )
        })
        .collect();
    let plugins: Vec<String> = gone.iter().map(|plugin| plugin.plugin.clone()).collect();
    let one_step = gone.iter().map(|plugin| plugin.steps.len()).sum::<usize>() == 1;
    let steps = if one_step { "this step" } else { "these steps" };
    let (version, has) = if plugins.len() == 1 { ("a version", "has") } else { ("versions", "have") };
    format!(
        "{}. The run stays paused: stop it, or install {version} of {} that {has} {steps}.",
        what.join(". "),
        plugins.join(" and ")
    )
}

/// The message of [`AppError::DraftNotValid`]: the builder's explanation, else what to try.
fn draft_not_valid_message(explanation: Option<&str>) -> String {
    match explanation.map(str::trim).filter(|explanation| !explanation.is_empty()) {
        Some(explanation) => explanation.to_owned(),
        None => "the AI model could not write a working agent for this request. Try again, describe the job in \
                 fewer steps, or choose a stronger model in Connections > AI models"
            .to_owned(),
    }
}

impl AppError {
    /// Stable machine-readable code sent to the frontend.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "not_found",
            Self::InvalidInput(_) => "invalid_input",
            Self::Database(_) => "database",
            Self::Credentials(_) => "credentials",
            Self::CredentialStoreUnavailable(_) => "credential_store_unavailable",
            Self::MissingCredentials(_) => "missing_credentials",
            Self::Workflow(_) => "workflow",
            Self::DraftNotValid { .. } => "draft_not_valid",
            Self::Model(_) => "model",
            Self::Schedule(_) => "schedule",
            Self::Serialization(_) => "serialization",
            Self::Internal(_) => "internal",
            Self::Conflict(_) => "conflict",
            Self::MissingPlugins(_) => "missing_plugins",
            Self::PluginStepsGone(_) => "plugin_steps_gone",
            Self::VersionConflict { .. } => "version_conflict",
            Self::BuilderBusy => "builder_busy",
            Self::InvalidGraph(_) => "invalid_graph",
            Self::Stopped => "stopped",
            Self::NeedsNewerApp { .. } => "needs_newer_app",
            Self::PluginStepFailed { .. } => "plugin_step_failed",
            Self::PluginAsksForMore(_) => "plugin_asks_for_more",
            Self::NeedsRelease => "needs_release",
            Self::OnlineSwitchFailed { .. } => "online_switch_failed",
            Self::CreditRefused(_) => "credit_required",
            Self::DeployFailed(_) => "deploy_failed",
        }
    }

    /// Structured data for the variants the UI acts on (`None` for the others).
    pub fn details(&self) -> Option<serde_json::Value> {
        match self {
            Self::VersionConflict { base_version, latest_version } => {
                Some(serde_json::json!({ "baseVersion": base_version, "latestVersion": latest_version }))
            }
            Self::CredentialStoreUnavailable(problem) => Some(serde_json::json!({ "reason": problem.reason() })),
            Self::DraftNotValid { problem, .. } => Some(serde_json::json!({ "problem": problem })),
            Self::InvalidGraph(problems) => {
                serde_json::to_value(problems).ok().map(|problems| serde_json::json!({ "problems": problems }))
            }
            Self::NeedsNewerApp { min_version, unknown_feature } => Some(serde_json::json!({
                "minVersion": min_version,
                "appVersion": crate::plugins::app_requirement::APP_VERSION,
                "unknownFeature": unknown_feature,
            })),
            Self::PluginStepFailed { kind, .. } => Some(serde_json::json!({ "kind": kind })),
            Self::PluginAsksForMore(refusal) => Some(serde_json::json!({
                "plugin": refusal.plugin,
                "version": refusal.version,
                "requested": refusal.requested,
            })),
            Self::PluginStepsGone(gone) => Some(serde_json::json!({ "plugins": gone })),
            Self::OnlineSwitchFailed { release_number, in_use_number } => {
                Some(serde_json::json!({ "releaseNumber": release_number, "inUseNumber": in_use_number }))
            }
            Self::CreditRefused(refusal) => Some(serde_json::json!({
                "reason": refusal.kind.code(),
                "detail": refusal.detail,
                "confirmToken": refusal.confirm_token,
            })),
            Self::DeployFailed(problem) => serde_json::to_value(problem).ok(),
            _ => None,
        }
    }
}

/// Serialized as `{ "code": "...", "message": "..." }` so the frontend gets a typed error,
/// plus `details` for the variants that carry data (see [`AppError::details`]).
impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let details = self.details();
        let mut state = serializer.serialize_struct("AppError", if details.is_some() { 3 } else { 2 })?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.to_string())?;
        if let Some(details) = details {
            state.serialize_field("details", &details)?;
        } else {
            state.skip_field("details")?;
        }
        state.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gone_steps_name_every_plugin_version_and_step() {
        let gone = |plugin: &str, version: &str, steps: &[&str]| GoneSteps {
            plugin: plugin.into(),
            version: version.into(),
            steps: steps.iter().map(|step| (*step).to_owned()).collect(),
        };
        let two = AppError::PluginStepsGone(vec![gone("Sheets", "2.0.0", &["Read rows", "Write rows"])]);
        assert_eq!(
            two.to_string(),
            "Sheets 2.0.0 no longer has the steps \"Read rows\" and \"Write rows\" this run uses. The run stays paused: \
             stop it, or install a version of Sheets that has these steps."
        );
        let plugins = AppError::PluginStepsGone(vec![
            gone("Mail", "1.2.0", &["Send"]),
            gone("Sheets", "2.0.0", &["A", "B", "C"]),
        ]);
        assert_eq!(
            plugins.to_string(),
            "Mail 1.2.0 no longer has the step \"Send\" this run uses. Sheets 2.0.0 no longer has the steps \"A\", \
             \"B\" and \"C\" this run uses. The run stays paused: stop it, or install versions of Mail and Sheets that \
             have these steps."
        );
        assert_eq!(plugins.code(), "plugin_steps_gone");
    }

    #[test]
    fn a_draft_that_stays_invalid_says_what_to_do_and_keeps_the_technical_problem_apart() {
        let error =
            AppError::DraftNotValid { problem: "invalid YAML workflow document: line 3".into(), explanation: None };
        let serialized = serde_json::to_value(&error).unwrap();

        assert_eq!(serialized["code"], "draft_not_valid");
        assert_eq!(serialized["details"]["problem"], "invalid YAML workflow document: line 3");
        let message = serialized["message"].as_str().unwrap();
        assert!(message.contains("Try again") && message.contains("stronger model"), "{message}");
        assert!(!message.contains("YAML"), "the headline stays in plain words: {message}");
    }

    #[test]
    fn the_builders_own_explanation_is_the_message_and_the_problem_stays_a_detail() {
        let error = AppError::DraftNotValid {
            problem: "these steps send data without asking the user first: Find businesses".into(),
            explanation: Some("Agennya belum bisa dibuat. Mau kirim lewat WhatsApp atau email?".into()),
        };
        let serialized = serde_json::to_value(&error).unwrap();
        assert_eq!(serialized["message"], "Agennya belum bisa dibuat. Mau kirim lewat WhatsApp atau email?");
        assert!(serialized["details"]["problem"].as_str().unwrap().contains("Find businesses"));
    }

    #[test]
    fn a_failed_plugin_step_keeps_the_plugins_kind_and_message() {
        let error = AppError::PluginStepFailed {
            kind: "setup_required".into(),
            message: "DOCUMENT_TEMPLATES_OUTPUT_DIR is not set".into(),
        };
        let serialized = serde_json::to_value(&error).unwrap();

        assert_eq!(serialized["code"], "plugin_step_failed");
        assert_eq!(serialized["details"]["kind"], "setup_required");
        assert_eq!(serialized["message"], "DOCUMENT_TEMPLATES_OUTPUT_DIR is not set");
    }

    #[test]
    fn credential_store_problem_serializes_its_reason_and_fix() {
        let error = AppError::CredentialStoreUnavailable(CredentialStoreProblem::NoDefaultKeyring);
        let serialized = serde_json::to_value(&error).unwrap();

        assert_eq!(serialized["code"], "credential_store_unavailable");
        assert_eq!(serialized["details"]["reason"], "no_default_keyring");
        let message = serialized["message"].as_str().unwrap();
        assert!(message.contains("no default password keyring"), "{message}");
        assert!(message.contains("Passwords and Keys"), "{message}");
    }
}
