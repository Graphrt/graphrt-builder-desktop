//! Record a task in a browser window and turn it into an agent (New agent > Record a browser task).
//!
//! The `browser-automation` plugin does the recording (`record_start`, `record_status`,
//! `record_stop`, see its spec section 5); this module is what the app adds around it:
//!
//! - **One process per recording.** The recording lives in the memory of the plugin process, and the
//!   sites it may act on are the ones the person confirmed for this recording, so the plugin runs on
//!   a process of its own with `BROWSER_AUTOMATION_ALLOWED_DOMAINS` set (see `plugins::isolated`). The
//!   stored plugin settings are not changed. The process, and with it the window, ends when the
//!   recording is stopped or cancelled, or the app closes.
//! - **Pause is the plugin's** (`record_pause`, `record_resume`, from `0.1.0-experimental.4`, see
//!   `version`): while paused nothing the person does becomes a step, a warning or a value the plugin
//!   reads, so the app keeps no bookkeeping of its own for it. **"Mark as sensitive" is the app's**: the
//!   plugin takes the sensitive steps when it stops, so the app notes the marked step numbers and hands
//!   them to `record_stop`.
//! - **Review and save** (`workflow`): drop steps, make a typed value a secret, rename, then save the
//!   workflow as an agent. Saving can also add the sites to the plugin's own list of sites it may act on,
//!   because the saved agent runs on the plugin's stored settings.
//!
//! Values the plugin never reads (passwords, one-time codes, card numbers) never reach this module:
//! it only handles what the plugin returns, and logs no step text.

mod domains;
pub mod version;
pub mod watch;
pub mod workflow;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::plugins::isolated::IsolatedPlugin;
use crate::plugins::PluginService;
use crate::storage::models::{Agent, AgentKind, NewAgent};
use crate::storage::Database;

pub use domains::{normalize_domains, suggested_domain};

/// The plugin the recorder drives.
pub const PLUGIN: &str = "browser-automation";
const ALLOWED_DOMAINS: &str = "BROWSER_AUTOMATION_ALLOWED_DOMAINS";
/// The login window may stay open this long (the plugin's own cap is 900 seconds).
const LOGIN_WINDOW_SECONDS: u32 = 600;
const MAX_NAME_CHARS: usize = 60;
const DEFAULT_NAME: &str = "Browser task";

/// What the person asked for in the first step.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginRequest {
    pub name: String,
    pub url: String,
    /// The sites the recording may act on, as the person confirmed them (empty: the URL's host).
    #[serde(default)]
    pub domains: Vec<String>,
    /// A saved login to start with, or to make first.
    #[serde(default)]
    pub profile: Option<String>,
    /// Make the saved login `profile` first: a window opens for the person to log in.
    #[serde(default)]
    pub log_in_first: bool,
}

/// Where the recording is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// A window is open for the person to log in; nothing is recorded.
    LoggingIn,
    Recording,
    /// The plugin is not keeping what is done now (a pause the person asked for).
    Paused,
    /// The window was closed or a limit was reached; the workflow can be collected.
    Ended,
    /// No recording.
    Idle,
}

/// One step as the live panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStep {
    pub n: u32,
    pub op: String,
    /// The plugin's description; a typed value shows only as its length and first three characters.
    pub description: String,
    /// Marked as sensitive: its value is dropped when the recording stops.
    pub sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveInput {
    pub name: String,
    pub label: String,
    pub sensitive: bool,
}

/// What the live panel shows (polled about once a second).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecorderView {
    pub phase: Phase,
    pub steps: Vec<LiveStep>,
    pub inputs: Vec<LiveInput>,
    pub warnings: Vec<String>,
    pub elapsed_seconds: u64,
    /// Why the recording ended by itself (window closed, time or step limit), when it did.
    pub stop_reason: Option<String>,
    /// The sites the recording may act on.
    pub domains: Vec<String>,
}

impl RecorderView {
    fn idle() -> Self {
        Self {
            phase: Phase::Idle,
            steps: Vec::new(),
            inputs: Vec::new(),
            warnings: Vec::new(),
            elapsed_seconds: 0,
            stop_reason: None,
            domains: Vec::new(),
        }
    }
}

/// Whether a test run can be watched (a visible window, each step framed) with the installed plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchSupport {
    Ready,
    /// The plugin is installed and trusted but older than [`version::MIN_VERSION`].
    NeedsUpdate,
    /// No plugin to watch with: not installed, not trusted or not loaded.
    Unavailable,
}

/// How the login step went when the person says they are done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginCheck {
    /// The window is still open: the login is saved when it is closed.
    WindowOpen,
    /// The window is closed but no login was saved.
    NotSaved,
    /// The login is saved and the recording has started.
    Recording,
}

/// The recording as the review step starts from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// The workflow text the plugin returned; send it back with the edits to save it.
    pub yaml: String,
    pub review: workflow::Review,
    pub warnings: Vec<String>,
    pub stop_reason: Option<String>,
    pub name: String,
    pub domains: Vec<String>,
    pub profile: Option<String>,
}

/// What the person chose in the review.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRequest {
    pub yaml: String,
    pub name: String,
    #[serde(default)]
    pub remove_steps: Vec<String>,
    #[serde(default)]
    pub secret_inputs: Vec<String>,
    /// Sites to add to the plugin's list of sites it may act on, so the saved agent can run.
    #[serde(default)]
    pub allow_domains: Vec<String>,
}

/// What the app noted besides the plugin's own record.
#[derive(Debug, Default)]
struct Marks {
    /// Typing steps marked as sensitive.
    sensitive: BTreeSet<u32>,
}

struct Session {
    plugin: IsolatedPlugin,
    name: String,
    url: String,
    domains: Vec<String>,
    profile: Option<String>,
    /// The plugin's id of the recording; `None` while the person logs in.
    recording: Option<String>,
    marks: Marks,
}

/// The recorder of the app: at most one recording at a time.
pub struct BrowserRecorder {
    plugins: Arc<PluginService>,
    db: Arc<Database>,
    session: Mutex<Option<Session>>,
}

impl std::fmt::Debug for BrowserRecorder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("BrowserRecorder").finish_non_exhaustive()
    }
}

/// How many bytes of `text` a typed value takes when `text` starts right after the opening
/// parenthesis of one: the plugin writes `(10 characters: "Lap…")`.
fn typed_value_len(text: &str) -> Option<usize> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let after = text[digits..].strip_prefix(" character")?;
    let after = after.strip_prefix('s').unwrap_or(after);
    let after = after.strip_prefix(": \"")?;
    let close = after.find("\")")?;
    Some(text.len() - after.len() + close + 2)
}

/// `description` without the first characters of the typed value: for a step marked as sensitive, whose
/// value is dropped from the workflow and must not stay on the screen either.
pub(crate) fn hide_typed_value(description: &str) -> String {
    let mut hidden = String::with_capacity(description.len());
    let mut rest = description;
    while let Some(open) = rest.find('(') {
        let inside = &rest[open + 1..];
        match typed_value_len(inside) {
            Some(length) => {
                hidden.push_str(&rest[..open]);
                hidden.push_str("(value hidden)");
                rest = &inside[length..];
            }
            None => {
                hidden.push_str(&rest[..=open]);
                rest = inside;
            }
        }
    }
    hidden.push_str(rest);
    hidden
}

fn no_recording() -> AppError {
    AppError::InvalidInput("no recording is going on".into())
}

/// `data` of a plugin step's outputs.
fn data_of(outputs: &serde_json::Map<String, Json>) -> AppResult<&Json> {
    outputs.get("data").ok_or_else(|| AppError::Internal("the plugin step returned no data".into()))
}

fn text_list(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn profile_name(profile: Option<&str>) -> AppResult<Option<String>> {
    let Some(profile) = profile.map(str::trim).filter(|profile| !profile.is_empty()) else { return Ok(None) };
    let valid = profile.len() <= 40
        && profile.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if valid {
        Ok(Some(profile.to_owned()))
    } else {
        Err(AppError::InvalidInput("a saved login is named with 1 to 40 lower-case letters, digits or -".into()))
    }
}

fn clean_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::InvalidInput(format!("the name may have at most {MAX_NAME_CHARS} characters")));
    }
    Ok(if name.is_empty() { DEFAULT_NAME.to_owned() } else { name.to_owned() })
}

impl BrowserRecorder {
    pub fn new(plugins: Arc<PluginService>, db: Arc<Database>) -> Self {
        Self { plugins, db, session: Mutex::new(None) }
    }

    /// Opens the window: the login page when `log_in_first`, else the recording itself.
    ///
    /// # Errors
    /// `InvalidInput` for a bad name, address, site or saved-login name, a recording already going
    /// on, or a plugin that is missing, not trusted or older than [`version::MIN_VERSION`]; the plugin's own errors (`PluginStepFailed`)
    /// such as a missing screen, a refused site or a missing browser.
    pub async fn begin(&self, request: BeginRequest) -> AppResult<RecorderView> {
        let mut slot = self.session.lock().await;
        if slot.is_some() {
            return Err(AppError::InvalidInput("a recording is already going on; stop or cancel it first".into()));
        }
        let name = clean_name(&request.name)?;
        self.require_current_plugin()?;
        let domains = normalize_domains(&request.url, &request.domains)?;
        let profile = profile_name(request.profile.as_deref())?;
        if request.log_in_first && profile.is_none() {
            return Err(AppError::InvalidInput("give the saved login a name".into()));
        }
        let values = BTreeMap::from([(ALLOWED_DOMAINS.to_owned(), domains.join(","))]);
        let plugin = self.plugins.isolated(PLUGIN, values)?;
        let mut session = Session {
            plugin,
            name,
            url: request.url.trim().to_owned(),
            domains,
            profile,
            recording: None,
            marks: Marks::default(),
        };
        if request.log_in_first {
            let login = json!({ "profile": session.profile, "url": session.url, "timeout_seconds": LOGIN_WINDOW_SECONDS, "wait_seconds": 0 });
            session.plugin.run("browser-automation.login", login).await?;
        } else {
            Self::start_recording(&mut session).await?;
        }
        let view = Self::view_without_steps(&session);
        *slot = Some(session);
        Ok(view)
    }

    /// A plugin older than `0.1.0-experimental.4` has no pause and no watchable run: it answers `Unknown
    /// operation` or ignores the options.
    ///
    /// # Errors
    /// `NotFound` when the plugin is not installed; `InvalidInput` when it is too old.
    pub fn require_current_plugin(&self) -> AppResult<()> {
        let installed = self.plugins.installed(PLUGIN)?;
        if version::is_supported(&installed.version) {
            return Ok(());
        }
        Err(AppError::InvalidInput(version::update_message(&installed.version)))
    }

    /// Whether a test run can be watched with the plugin as it is installed now.
    pub fn watch_support(&self) -> WatchSupport {
        match self.plugins.installed(PLUGIN) {
            Ok(installed) if installed.trusted && installed.load_error.is_none() => {
                if version::is_supported(&installed.version) {
                    WatchSupport::Ready
                } else {
                    WatchSupport::NeedsUpdate
                }
            }
            _ => WatchSupport::Unavailable,
        }
    }

    async fn start_recording(session: &mut Session) -> AppResult<()> {
        let mut config = json!({ "name": session.name, "url": session.url });
        if let (Some(profile), Some(object)) = (&session.profile, config.as_object_mut()) {
            object.insert("profile".into(), json!(profile));
        }
        let outputs = session.plugin.run("browser-automation.record_start", config).await?;
        let id = data_of(&outputs)?.get("recording").and_then(Json::as_str).map(str::to_owned);
        session.recording =
            Some(id.ok_or_else(|| AppError::Internal("the plugin did not return a recording id".into()))?);
        Ok(())
    }

    fn view_without_steps(session: &Session) -> RecorderView {
        RecorderView {
            phase: if session.recording.is_some() { Phase::Recording } else { Phase::LoggingIn },
            domains: session.domains.clone(),
            ..RecorderView::idle()
        }
    }

    /// The person says they logged in: checks the saved login and starts recording.
    ///
    /// # Errors
    /// `InvalidInput` when no login window is open; the plugin's errors (a missing key to lock the
    /// login with is `setup_required`).
    pub async fn finish_login(&self) -> AppResult<LoginCheck> {
        let mut slot = self.session.lock().await;
        let session = slot.as_mut().filter(|session| session.recording.is_none()).ok_or_else(no_recording)?;
        let outputs =
            session.plugin.run("browser-automation.session_status", json!({ "profile": session.profile })).await?;
        let status = data_of(&outputs)?;
        if status.get("login_in_progress").and_then(Json::as_bool) == Some(true) {
            return Ok(LoginCheck::WindowOpen);
        }
        if status.get("exists").and_then(Json::as_bool) != Some(true) {
            return Ok(LoginCheck::NotSaved);
        }
        Self::start_recording(session).await?;
        Ok(LoginCheck::Recording)
    }

    /// The recording so far.
    ///
    /// # Errors
    /// The plugin's errors; `Idle` (not an error) when nothing is going on.
    pub async fn status(&self) -> AppResult<RecorderView> {
        let slot = self.session.lock().await;
        let Some(session) = slot.as_ref() else { return Ok(RecorderView::idle()) };
        if session.recording.is_none() {
            return Ok(Self::view_without_steps(session));
        }
        Self::read_status(session).await
    }

    async fn read_status(session: &Session) -> AppResult<RecorderView> {
        let id = session.recording.as_deref().ok_or_else(no_recording)?;
        let outputs = session.plugin.run("browser-automation.record_status", json!({ "recording": id })).await?;
        let data = data_of(&outputs)?;
        let steps = data
            .get("steps")
            .and_then(Json::as_array)
            .map(|steps| {
                steps
                    .iter()
                    .filter_map(|step| {
                        let n = u32::try_from(step.get("n")?.as_u64()?).ok()?;
                        let sensitive = session.marks.sensitive.contains(&n);
                        let description = step.get("description").and_then(Json::as_str).unwrap_or_default();
                        Some(LiveStep {
                            n,
                            op: step.get("op")?.as_str()?.to_owned(),
                            description: if sensitive { hide_typed_value(description) } else { description.to_owned() },
                            sensitive,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let inputs = data
            .get("inputs")
            .and_then(Json::as_array)
            .map(|inputs| {
                inputs
                    .iter()
                    .filter_map(|input| {
                        Some(LiveInput {
                            name: input.get("name")?.as_str()?.to_owned(),
                            label: input.get("label").and_then(Json::as_str).unwrap_or_default().to_owned(),
                            sensitive: input.get("sensitive").and_then(Json::as_bool).unwrap_or(false),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let phase = match data.get("state").and_then(Json::as_str) {
            Some("stopped") => Phase::Ended,
            Some("paused") => Phase::Paused,
            _ => Phase::Recording,
        };
        Ok(RecorderView {
            phase,
            steps,
            inputs,
            warnings: text_list(data.get("warnings")),
            elapsed_seconds: data.get("elapsed_seconds").and_then(Json::as_u64).unwrap_or(0),
            stop_reason: data.get("stop_reason").and_then(Json::as_str).map(str::to_owned),
            domains: session.domains.clone(),
        })
    }

    /// Asks the plugin to stop keeping what the person does until [`Self::resume`]. A second pause
    /// changes nothing.
    ///
    /// # Errors
    /// `InvalidInput` when there is no recording; the plugin's errors (also when the recording
    /// already ended).
    pub async fn pause(&self) -> AppResult<RecorderView> {
        self.switch("browser-automation.record_pause").await
    }

    /// Keeps what the person does again. When the page is not the one paused on, the plugin adds an
    /// `open` step and a warning, which the live list and the review show.
    ///
    /// # Errors
    /// As [`Self::pause`].
    pub async fn resume(&self) -> AppResult<RecorderView> {
        self.switch("browser-automation.record_resume").await
    }

    async fn switch(&self, kind: &str) -> AppResult<RecorderView> {
        let mut slot = self.session.lock().await;
        let session = slot.as_mut().filter(|session| session.recording.is_some()).ok_or_else(no_recording)?;
        let id = session.recording.clone().ok_or_else(no_recording)?;
        session.plugin.run(kind, json!({ "recording": id })).await?;
        Self::read_status(session).await
    }

    /// Marks a typing step as sensitive (or clears the mark): its value is dropped at the end.
    ///
    /// # Errors
    /// `InvalidInput` when there is no recording or step `n` is not a typing step.
    pub async fn mark_sensitive(&self, n: u32, sensitive: bool) -> AppResult<RecorderView> {
        let mut slot = self.session.lock().await;
        let session = slot.as_mut().filter(|session| session.recording.is_some()).ok_or_else(no_recording)?;
        if sensitive {
            let view = Self::read_status(session).await?;
            if !view.steps.iter().any(|step| step.n == n && step.op == "type") {
                return Err(AppError::InvalidInput(format!("step {n} is not a typing step")));
            }
            session.marks.sensitive.insert(n);
        } else {
            session.marks.sensitive.remove(&n);
        }
        Self::read_status(session).await
    }

    /// Ends the recording, closes the window and returns the workflow for the review.
    ///
    /// # Errors
    /// `InvalidInput` when there is no recording; the plugin's errors (the recording stays, so the
    /// person can try again).
    pub async fn stop(&self) -> AppResult<Draft> {
        let mut slot = self.session.lock().await;
        let session = slot.as_mut().filter(|session| session.recording.is_some()).ok_or_else(no_recording)?;
        let id = session.recording.clone().ok_or_else(no_recording)?;
        let sensitive: Vec<u32> = session.marks.sensitive.iter().copied().collect();
        let outputs = session
            .plugin
            .run("browser-automation.record_stop", json!({ "recording": id, "sensitive_steps": sensitive }))
            .await?;
        let data = data_of(&outputs)?;
        let yaml = data
            .get("workflow")
            .and_then(Json::as_str)
            .ok_or_else(|| AppError::Internal("the plugin returned no workflow".into()))?
            .to_owned();
        let review = workflow::review(&yaml)?;
        let draft = Draft {
            yaml,
            review,
            warnings: text_list(data.get("warnings")),
            stop_reason: data
                .get("stop_reason")
                .and_then(Json::as_str)
                .filter(|reason| !reason.is_empty())
                .map(str::to_owned),
            name: session.name.clone(),
            domains: session.domains.clone(),
            profile: session.profile.clone(),
        };
        *slot = None;
        Ok(draft)
    }

    /// Throws the recording away and closes the window.
    pub async fn cancel(&self) {
        let session = self.session.lock().await.take();
        let Some(session) = session else { return };
        if let Some(id) = &session.recording {
            if let Err(error) = session.plugin.run("browser-automation.record_stop", json!({ "recording": id })).await {
                log::info!("the recording was cancelled; closing it said: {error}");
            }
        }
        // Dropping the session ends the plugin process, and with it any window still open.
    }

    /// Saves the reviewed workflow as an agent.
    ///
    /// # Errors
    /// `InvalidInput` for a bad edit or name; `Workflow` when the result does not compile (the plugin
    /// is not installed, or the edit broke it); storage errors.
    pub async fn save(&self, request: SaveRequest) -> AppResult<Agent> {
        let name = clean_name(&request.name)?;
        let edits = workflow::Edits {
            remove_steps: request.remove_steps,
            secret_inputs: request.secret_inputs,
            name: Some(name.clone()),
        };
        let yaml = workflow::apply(&request.yaml, &edits)?;
        crate::flow::compile_flow(&yaml)?;
        let host = workflow::review(&yaml)?.hosts.first().cloned().unwrap_or_default();
        if !request.allow_domains.is_empty() {
            self.allow_domains(&request.allow_domains).await?;
        }
        self.db.create_agent(NewAgent {
            name,
            kind: AgentKind::Task,
            description: format!("Recorded in a browser on {host}"),
            flow_yaml: yaml,
        })
    }

    /// Adds `domains` to the plugin's stored list of sites it may act on (the ones there stay).
    async fn allow_domains(&self, domains: &[String]) -> AppResult<()> {
        let domains = normalize_domains("", domains)?;
        let stored = self
            .plugins
            .installed(PLUGIN)?
            .config
            .into_iter()
            .find(|setting| setting.name == ALLOWED_DOMAINS)
            .and_then(|setting| setting.value)
            .unwrap_or_default();
        let mut all: Vec<String> =
            stored.split(',').map(str::trim).filter(|entry| !entry.is_empty()).map(str::to_owned).collect();
        for domain in domains {
            if !all.contains(&domain) {
                all.push(domain);
            }
        }
        self.plugins.set_config(PLUGIN, ALLOWED_DOMAINS, &all.join(",")).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
