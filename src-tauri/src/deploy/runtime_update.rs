//! The graphrt that serves an online agent, and moving it to the graphrt this app's tools put
//! online ("Update" on the online agent's page).
//!
//! - Every deploy keeps the server image it put online and the graphrt version that image runs
//!   ([`runtime_of_deploy`]). Deployments made before that are filled in from `graphrt deploy
//!   status` when the tools name the image there (graphrt#229); otherwise they stay unknown:
//!   a version is never guessed.
//! - [`runtime_state`] compares it with the graphrt tools this app pins.
//! - Before an update, [`upgrade_notices`] says what changes for this agent between the two
//!   versions (graphrt `docs/upgrading.md`), so the page can say it in plain words first.
//! - The update ([`DeployService::update_runtime`]) puts the agent file that is online
//!   ([`DeployService::online_file`]) online again under a new version label with the pinned
//!   tools and graphrt's own image of their version. The provider starts the new version on the
//!   new image, waits until it is ready and only then retires the old one, which it keeps for a
//!   roll back: a new version that never gets ready leaves the old one serving
//!   ([`RuntimeUpdateOutcome::KeptOld`]). When the new version took over but does not answer
//!   afterwards, the old one is put back ([`RuntimeUpdateOutcome::RolledBack`]).
//! - A server image chosen under Advanced is the owner's: it is shown, never moved
//!   ([`RuntimeState::OwnImage`]). "My own server" shows the image to run instead
//!   ([`own_server_image`]).

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::cli::{self, CliEvent, DeployRequest, ManageAction};
use super::http;
use super::{
    agent_file, image_tag, tagged_version, DeployService, DeployedVersion, DeploymentView, OnlineFile,
    GRAPHRT_OWN_IMAGE,
};
use crate::agent_graph::auto_approve::{can_stop_for_a_person, tools_that_start_asking, SendingTools};
use crate::error::{AppError, AppResult};
use crate::storage::deployments::{DeployEnvironment, DeploymentRecord, DeploymentStatus};
use crate::storage::now_rfc3339;

/// The graphrt release whose breaking changes [`upgrade_notices`] knows (graphrt
/// `docs/upgrading.md`: tools that send or pay wait for approval, signed client snapshots).
const RELEASE_0_7: (u64, u64, u64) = (0, 7, 0);
/// How often the new version is asked whether it answers after an update, and the wait between.
const ANSWER_CHECKS: u32 = 3;
const ANSWER_CHECK_WAIT: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(5) };

/// The graphrt an online version runs. Either part is `None` when it is not known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runtime {
    /// The server image (`ghcr.io/graphrt/graphrt:0.7.0`).
    pub image: Option<String>,
    /// The graphrt version it runs (`0.7.0`).
    pub version: Option<String>,
}

/// graphrt's own server image of `version` (what `graphrt deploy` runs without `--image`).
pub fn default_image(version: &str) -> String {
    format!("{GRAPHRT_OWN_IMAGE}:{version}")
}

/// `0.7.0` for `0.7.0`, `v0.7.0` or `0.7.0-rc.1` (kept as written, without the `v`); `None` for
/// text that names no graphrt version.
fn version_text(text: &str) -> Option<String> {
    let text = text.trim();
    tagged_version(text)?;
    Some(text.strip_prefix('v').unwrap_or(text).to_owned())
}

/// The graphrt an image runs, told by its tag (`…/graphrt:0.7.0`, also through Cloud Run's
/// mirror of ghcr.io). An image whose tag names no version (`:latest`, a digest) runs a version
/// that is not known.
pub fn runtime_from_image(image: &str) -> Runtime {
    Runtime { image: Some(image.to_owned()), version: image_tag(image).and_then(version_text) }
}

/// The graphrt a deploy put online: the image the tools reported, else the one chosen under
/// Advanced, else graphrt's own image of the tools' version (`cli_version`). Nothing known when
/// none of them is.
pub fn runtime_of_deploy(reported: Option<&str>, chosen: Option<&str>, cli_version: Option<&str>) -> Runtime {
    match (reported.or(chosen), cli_version.and_then(version_text)) {
        (Some(image), _) => runtime_from_image(image),
        (None, Some(version)) => Runtime { image: Some(default_image(&version)), version: Some(version) },
        (None, None) => Runtime::default(),
    }
}

/// Whether graphrt `online` is older than `available`: lower numbers, or a pre-release of the
/// same version. `None` when either names no version.
fn is_older(online: &str, available: &str) -> Option<bool> {
    let online = tagged_version(online)?;
    let available = tagged_version(available)?;
    Some(
        online.numbers < available.numbers
            || (online.numbers == available.numbers && online.pre_release && !available.pre_release),
    )
}

/// Whether going from `online` (`None`: not known, which may be older) to `available` crosses
/// `release`.
fn crosses(online: Option<&str>, available: &str, release: (u64, u64, u64)) -> bool {
    let reaches = tagged_version(available).is_some_and(|version| version.numbers >= release);
    let before = online.and_then(tagged_version).is_none_or(|version| version.numbers < release);
    reaches && before
}

/// How the graphrt of an online agent compares with this app's tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum RuntimeState {
    /// It runs the graphrt of this app's tools (or a newer one).
    Current { version: String },
    /// It runs an older graphrt: an update is offered.
    Older { online: String, available: String },
    /// Which graphrt it runs is not known (put online before this app kept it): an update is
    /// offered, which makes sure.
    Unknown { available: String },
    /// It runs a server image chosen under Advanced, which this app does not move.
    OwnImage { image: String, version: Option<String> },
    /// This app pins no graphrt tools: there is nothing to compare with.
    NoTools,
}

impl RuntimeState {
    /// Whether "Update" is offered.
    pub fn can_update(&self) -> bool {
        matches!(self, Self::Older { .. } | Self::Unknown { .. })
    }
}

/// How an online version that runs graphrt `runtime_version` (`None`: not known) compares with
/// the `pinned` tools, when the owner chose server image `chosen` (`None`: graphrt's own).
pub fn runtime_state(runtime_version: Option<&str>, chosen: Option<&str>, pinned: Option<&str>) -> RuntimeState {
    if let Some(image) = chosen {
        return RuntimeState::OwnImage { image: image.to_owned(), version: runtime_version.map(str::to_owned) };
    }
    let Some(available) = pinned.and_then(version_text) else { return RuntimeState::NoTools };
    let Some(online) = runtime_version else { return RuntimeState::Unknown { available } };
    match is_older(online, &available) {
        Some(true) => RuntimeState::Older { online: online.to_owned(), available },
        Some(false) => RuntimeState::Current { version: online.to_owned() },
        None => RuntimeState::Unknown { available },
    }
}

/// What the agent's online copy does that a newer graphrt changes ([`upgrade_notices`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentFacts {
    /// `plugin/tool` of the tools that send or pay without `auto_approve`
    /// ([`tools_that_start_asking`]).
    pub tools_that_start_asking: Vec<String>,
    /// Some run of it can stop and wait for a person (an approval step, or a tool it asks about).
    pub can_pause: bool,
}

/// One change of a newer graphrt that matters to the agent, said on the page before the update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum UpgradeNotice {
    /// From `since`, these tools wait for a person's OK before each call: online runs that use
    /// them stop until someone answers (graphrt 0.7.0, tools that declare `send` or `pay`).
    ToolsWillAsk { since: String, tools: Vec<String> },
    /// From `since`, another app that continues the agent's paused runs with its own saved copy
    /// must send back the signature the server gives with it (graphrt 0.7.0). This app and the
    /// chat page need nothing.
    SignedPausedRuns { since: String },
}

/// The changes between graphrt `online` (`None`: not known, so maybe any older one) and
/// `available` that matter to an agent with `facts`, most important first.
pub fn upgrade_notices(online: Option<&str>, available: &str, facts: &AgentFacts) -> Vec<UpgradeNotice> {
    let mut notices = Vec::new();
    if crosses(online, available, RELEASE_0_7) {
        let since = "0.7.0".to_owned();
        if !facts.tools_that_start_asking.is_empty() {
            notices.push(UpgradeNotice::ToolsWillAsk {
                since: since.clone(),
                tools: facts.tools_that_start_asking.clone(),
            });
        }
        if facts.can_pause || !facts.tools_that_start_asking.is_empty() {
            notices.push(UpgradeNotice::SignedPausedRuns { since });
        }
    }
    notices
}

/// What "Update" would do, for the page to show before it is pressed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeUpdatePlan {
    pub state: RuntimeState,
    /// The version label the update goes online as (`v4`).
    pub version_label: String,
    /// What changes for this agent, most important first; empty when nothing does.
    pub notices: Vec<UpgradeNotice>,
    /// The agent file that is online was not kept, so it is made again from the agent version
    /// online (it then goes the way a deploy goes today).
    pub made_again: bool,
}

/// How an update ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum RuntimeUpdateOutcome {
    /// The online copy runs graphrt `to` now (`from`: what it ran, when known).
    Updated { from: Option<String>, to: String },
    /// The new version did not get ready, so the provider kept the old one serving; nothing
    /// changed online. `message` says why.
    KeptOld { message: String },
    /// The new version took over but did not answer, so the old one serves again.
    RolledBack { message: String },
    /// The new version does not answer and going back failed too: the online copy needs a look.
    RollBackFailed { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeUpdateResult {
    pub outcome: RuntimeUpdateOutcome,
    pub view: DeploymentView,
}

/// What comes after the provider put the new version online, from whether it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterUpdate {
    /// It answers: the update is done.
    Keep,
    /// It does not answer: put the old version back.
    RollBack,
}

/// [`AfterUpdate`] from the answers of the new version (one per check, `true`: it answered).
/// One answer is enough: a version that starts slowly (scale to zero) may miss the first check.
pub fn after_update(answers: &[bool]) -> AfterUpdate {
    if answers.iter().any(|answered| *answered) {
        AfterUpdate::Keep
    } else {
        AfterUpdate::RollBack
    }
}

/// The image a server an IT team runs ("My own server") should run for this app's tools, when
/// it pins some.
pub fn own_server_image(pinned: Option<&str>) -> Option<String> {
    pinned.and_then(version_text).map(|version| default_image(&version))
}

impl DeployService {
    /// The version of the graphrt tools that deploy: the pinned release, or what a development
    /// executable says it is in `deploy capabilities` (`None` when it does not say).
    pub(super) fn deploying_cli_version(&self) -> Option<String> {
        if self.cli_override.is_none() {
            return super::cli_release::GRAPHRT_CLI_VERSION.and_then(version_text);
        }
        self.cli_abilities().graphrt_version.as_deref().and_then(version_text)
    }

    /// How the graphrt of `record` compares with this app's tools.
    pub(super) fn runtime_state_of(&self, record: &DeploymentRecord) -> AppResult<RuntimeState> {
        let chosen = self.deploy_image(&record.agent_id)?;
        Ok(runtime_state(record.runtime_version.as_deref(), chosen.as_deref(), super::cli_release::GRAPHRT_CLI_VERSION))
    }

    /// Fills in the graphrt of a deployment that does not know it, from `graphrt deploy status`
    /// (`image`, graphrt#229). Asked once per deployment while the app runs; tools that do not
    /// name the image leave it unknown.
    pub(super) async fn learn_runtime(&self, record: &DeploymentRecord) {
        if record.runtime_version.is_some() || record.deployed_version_label.is_none() {
            return;
        }
        let first_time = self.runtime_asked.lock().is_ok_and(|mut asked| asked.insert(record.agent_id.clone()));
        if !first_time || self.installed_cli().is_none() {
            return;
        }
        let image = match self.run_manage(record, &ManageAction::Status).await {
            Ok(output) => super::contract::status_result(&output.json).and_then(|status| status.image),
            Err(error) => {
                log::info!("could not ask which graphrt serves agent {}: {error}", record.agent_id);
                None
            }
        };
        let Some(image) = image else { return };
        let runtime = runtime_from_image(&image);
        log::info!("agent {} is online with {image}", record.agent_id);
        if let Err(error) =
            self.db.set_deployment_runtime(&record.agent_id, runtime.image.as_deref(), runtime.version.as_deref())
        {
            log::warn!("could not keep the graphrt of agent {}: {error}", record.agent_id);
        }
    }

    /// The online agent that can be updated, and its version label; a plain refusal otherwise.
    fn updatable(&self, agent_id: &str) -> AppResult<(DeploymentRecord, String, RuntimeState)> {
        let record = self.require_deployment(agent_id)?;
        let label = record
            .deployed_version_label
            .clone()
            .filter(|_| !matches!(record.status, DeploymentStatus::Failed | DeploymentStatus::Deploying))
            .ok_or_else(|| AppError::InvalidInput("Put the agent online first".into()))?;
        if record.status == DeploymentStatus::Paused {
            return Err(AppError::InvalidInput("Turn the online copy back on first, then update it".into()));
        }
        let state = self.runtime_state_of(&record)?;
        if !state.can_update() {
            return Err(AppError::InvalidInput(match &state {
                RuntimeState::OwnImage { image, .. } => {
                    format!("It runs your own server image {image}: change it under Advanced when you put it online")
                }
                RuntimeState::NoTools => "This version of the app has no newer graphrt to update to".into(),
                _ => "It already runs the newest graphrt this app has".into(),
            }));
        }
        Ok((record, label, state))
    }

    /// The label after the highest one ever deployed (a version that was rolled back from
    /// still exists on the provider).
    fn label_after_all(&self, record: &DeploymentRecord) -> AppResult<String> {
        let history = self.history(&record.agent_id)?;
        Ok(super::next_version_label(super::highest_version_label(
            history.iter().map(|entry| entry.label.as_str()).chain(record.deployed_version_label.as_deref()),
        )))
    }

    /// What the agent file that is online does that a newer graphrt changes. `sending`: the
    /// plugin tools that declare `send` or `pay`.
    fn agent_facts(&self, record: &DeploymentRecord, label: &str, sending: &SendingTools) -> AppResult<AgentFacts> {
        let workflows = match self.shipped_file(&record.agent_id, record.environment, label) {
            Some(path) => agent_file::workflows_of(&path)?,
            None => {
                let mut agent = self.db.get_agent(&record.agent_id)?;
                if let Some(version) = record.deployed_agent_version {
                    agent.flow_yaml = self.db.get_agent_version(&record.agent_id, version)?.flow_yaml;
                }
                vec![crate::agent_graph::auto_approve::with_auto_approved(&agent.flow_yaml)?]
            }
        };
        let mut facts = AgentFacts::default();
        for workflow in &workflows {
            for tool in tools_that_start_asking(workflow, sending)? {
                if !facts.tools_that_start_asking.contains(&tool) {
                    facts.tools_that_start_asking.push(tool);
                }
            }
            facts.can_pause |= can_stop_for_a_person(workflow);
        }
        Ok(facts)
    }

    /// What "Update" would do for the agent: which graphrt, under which label, and what changes
    /// for it. `sending`: the plugin tools that declare `send` or `pay`.
    ///
    /// # Errors
    /// `NotFound` when it is not online; `InvalidInput` when it cannot be updated (paused, its
    /// own server image, already current).
    pub fn plan_runtime_update(&self, agent_id: &str, sending: &SendingTools) -> AppResult<RuntimeUpdatePlan> {
        let (record, label, state) = self.updatable(agent_id)?;
        let available = match &state {
            RuntimeState::Older { available, .. } | RuntimeState::Unknown { available } => available.clone(),
            _ => return Err(AppError::Internal("an update was planned for an agent that cannot be updated".into())),
        };
        let facts = self.agent_facts(&record, &label, sending)?;
        Ok(RuntimeUpdatePlan {
            notices: upgrade_notices(record.runtime_version.as_deref(), &available, &facts),
            version_label: self.label_after_all(&record)?,
            made_again: self.shipped_file(agent_id, DeployEnvironment::Prod, &label).is_none(),
            state,
        })
    }

    /// "Update": puts the agent file that is online (same agent version, mode, place, chat page
    /// and phone page) online again under a new label with the pinned tools and graphrt's own
    /// image of their version, then checks the new version answers and goes back to the old one
    /// when it does not. The API key and the provider's secrets stay.
    ///
    /// # Errors
    /// As [`Self::plan_runtime_update`]; `Conflict` while a deploy runs; the CLI's plain message
    /// when the provider refused before anything changed.
    pub async fn update_runtime(&self, agent_id: &str) -> AppResult<RuntimeUpdateResult> {
        let (record, label, _) = self.updatable(agent_id)?;
        let executable = self.require_cli()?;
        let environment = cli::compose_environment(
            |name| std::env::var(name).ok(),
            &self.provider_environment(record.provider).await?,
        );
        let place = self.cloud_place(&record);
        let work_dir = crate::scratch::work_folder("graphrt-deploy-")?;
        let OnlineFile { agent, path: agent_file, remembers, rebuilt_note } =
            self.online_file(&record, &label, work_dir.path())?;
        if let Some(note) = &rebuilt_note {
            log::info!("updating agent {agent_id}: {note}");
        }
        let new_label = self.label_after_all(&record)?;
        let request = DeployRequest {
            target: record.provider,
            deployment: record.deployment_name.clone(),
            version_label: new_label.clone(),
            region: record.region.clone(),
            project: place.as_ref().map(|place| place.project.clone()),
            mode: record.mode,
            org: None,
            // The provider keeps the secrets of earlier deploys.
            secret_names: Vec::new(),
            // graphrt's own image of the tools' version.
            image: None,
            rotate_api_key: false,
            // A deploy turns off what it does not name: keep what is on.
            feature_arguments: self.feature_arguments(
                &agent,
                record.provider,
                record.environment,
                &self.online_features(agent_id)?,
                remembers,
            )?,
            agent_file: agent_file.clone(),
        };
        let cancel = self.start_tracking_deploy(agent_id)?;
        log::info!("updating the graphrt of agent {agent_id} ({}) as {new_label}", record.deployment_name);
        let output = cli::run_cli(
            &executable,
            &cli::deploy_arguments(&request),
            &environment,
            cli::DEPLOY_TIMEOUT,
            cancel,
            self.progress_callback(agent_id),
        )
        .await;
        self.stop_tracking_deploy(agent_id);
        let output = output?;
        let Some(CliEvent::Result { url, version, image, .. }) = output.result().cloned() else {
            // The new version never took over: the old one keeps serving, nothing changes here.
            let error = self
                .cli_problem(record.provider, &output, place.as_ref(), record.region.as_deref())
                .unwrap_or_else(|| AppError::Internal("The graphrt tools stopped without saying why".into()));
            self.forget_refused_token(&error).await;
            log::warn!("the update of agent {agent_id} did not get ready: {error}");
            return Ok(RuntimeUpdateResult {
                outcome: RuntimeUpdateOutcome::KeptOld { message: error.to_string() },
                view: self.require_view(agent_id)?,
            });
        };
        let runtime = runtime_of_deploy(image.as_deref(), None, self.deploying_cli_version().as_deref());
        // The new version exists on the provider whatever comes next: its label is never reused.
        self.push_history(&record, &version, &runtime)?;
        self.keep_shipped_file(agent_id, DeployEnvironment::Prod, &version, &agent_file);
        let mut answers = Vec::new();
        for attempt in 0..ANSWER_CHECKS {
            if attempt > 0 {
                tokio::time::sleep(ANSWER_CHECK_WAIT).await;
            }
            let health = http::check_health_at(self.http.as_ref(), &url, "readyz").await;
            answers.push(health.healthy);
            if health.healthy {
                break;
            }
            log::warn!("the updated agent {agent_id} does not answer yet: {}", health.message);
        }
        match after_update(&answers) {
            AfterUpdate::Keep => {
                let mut updated = record.clone();
                updated.url = Some(url);
                updated.deployed_version_label = Some(version);
                updated.runtime_image = runtime.image.clone();
                updated.runtime_version = runtime.version.clone();
                updated.status = DeploymentStatus::Working;
                updated.status_message = None;
                updated.status_checked_at = Some(now_rfc3339());
                self.db.save_deployment(&updated)?;
                let to = runtime.version.clone().unwrap_or_else(|| "the newest graphrt".into());
                Ok(RuntimeUpdateResult {
                    outcome: RuntimeUpdateOutcome::Updated { from: record.runtime_version.clone(), to },
                    view: self.require_view(agent_id)?,
                })
            }
            AfterUpdate::RollBack => {
                log::warn!("the updated agent {agent_id} does not answer: going back to {label}");
                let back = self.run_manage(&record, &ManageAction::Rollback { version: label.clone() }).await;
                let back_problem = match &back {
                    Ok(output) => self
                        .cli_problem(record.provider, output, place.as_ref(), record.region.as_deref())
                        .map(|error| error.to_string())
                        .or_else(|| output.ensure_success("Going back").err().map(|error| error.to_string())),
                    Err(error) => Some(error.to_string()),
                };
                match back_problem {
                    None => {
                        self.note_unused_update(agent_id, &version, &runtime)?;
                        Ok(RuntimeUpdateResult {
                            outcome: RuntimeUpdateOutcome::RolledBack {
                                message: format!("The new version did not answer, so {label} serves again"),
                            },
                            view: self.require_view(agent_id)?,
                        })
                    }
                    Some(problem) => {
                        // The new version serves (or nothing does): say so, and keep what is online.
                        let mut stuck = record.clone();
                        stuck.url = Some(url);
                        stuck.deployed_version_label = Some(version);
                        stuck.runtime_image = runtime.image.clone();
                        stuck.runtime_version = runtime.version.clone();
                        stuck.status = DeploymentStatus::NeedsAttention;
                        let message = format!("The new version does not answer, and going back failed: {problem}");
                        stuck.status_message = Some(message.clone());
                        stuck.status_checked_at = Some(now_rfc3339());
                        self.db.save_deployment(&stuck)?;
                        Ok(RuntimeUpdateResult {
                            outcome: RuntimeUpdateOutcome::RollBackFailed { message },
                            view: self.require_view(agent_id)?,
                        })
                    }
                }
            }
        }
    }

    /// Adds `label` (same agent version as `record`, runtime `runtime`) to the history.
    fn push_history(&self, record: &DeploymentRecord, label: &str, runtime: &Runtime) -> AppResult<()> {
        let mut history = self.history(&record.agent_id)?;
        let agent_version = record.deployed_agent_version.unwrap_or_default();
        let change_summary = match &runtime.version {
            Some(version) => format!("Server updated to graphrt {version}"),
            None => "Server updated".to_owned(),
        };
        history.retain(|entry| entry.label != label);
        history.push(DeployedVersion {
            label: label.to_owned(),
            agent_version,
            change_summary,
            deployed_at: now_rfc3339(),
            is_current: false,
            runtime_image: runtime.image.clone(),
            runtime_version: runtime.version.clone(),
        });
        self.db.set_agent_setting(&record.agent_id, super::DEPLOY_HISTORY_KEY, &serde_json::to_value(history)?)
    }

    /// History says that the update `label` was gone back from, so it is not taken for one
    /// that served.
    fn note_unused_update(&self, agent_id: &str, label: &str, runtime: &Runtime) -> AppResult<()> {
        let mut history = self.history(agent_id)?;
        let Some(entry) = history.iter_mut().find(|entry| entry.label == label) else { return Ok(()) };
        entry.change_summary = match &runtime.version {
            Some(version) => format!("Server update to graphrt {version} did not answer (gone back)"),
            None => "Server update did not answer (gone back)".to_owned(),
        };
        self.db.set_agent_setting(agent_id, super::DEPLOY_HISTORY_KEY, &serde_json::to_value(history)?)
    }

    fn require_view(&self, agent_id: &str) -> AppResult<DeploymentView> {
        self.view(agent_id)?.ok_or_else(|| AppError::Internal("deployment lost".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_from_tags_and_the_tools() {
        assert_eq!(version_text("0.7.0").as_deref(), Some("0.7.0"));
        assert_eq!(version_text("v0.6.4").as_deref(), Some("0.6.4"));
        assert_eq!(version_text("0.7.1-rc.1").as_deref(), Some("0.7.1-rc.1"));
        assert_eq!(version_text("nightly"), None);

        let own = runtime_from_image("ghcr.io/graphrt/graphrt:0.6.4");
        assert_eq!(own.version.as_deref(), Some("0.6.4"));
        let mirrored = runtime_from_image("asia-southeast2-docker.pkg.dev/p/graphrt-ghcr/graphrt/graphrt:0.7.0");
        assert_eq!(mirrored.version.as_deref(), Some("0.7.0"), "Cloud Run's mirror of ghcr.io");
        let latest = runtime_from_image("ghcr.io/graphrt/graphrt:latest");
        assert_eq!((latest.image.as_deref(), latest.version), (Some("ghcr.io/graphrt/graphrt:latest"), None));
        assert_eq!(runtime_from_image("registry.example:5000/graphrt").version, None, "a port is no tag");
    }

    #[test]
    fn a_deploy_keeps_what_the_tools_said_else_what_was_chosen_else_the_tools_own_image() {
        let reported = runtime_of_deploy(Some("ghcr.io/graphrt/graphrt:0.7.0"), None, Some("0.6.4"));
        assert_eq!(reported.version.as_deref(), Some("0.7.0"), "the tools' report wins");
        let chosen = runtime_of_deploy(None, Some("ghcr.io/acme/graphrt:0.6.5_custom"), Some("0.7.0"));
        assert_eq!(chosen.version.as_deref(), Some("0.6.5_custom"));
        let default = runtime_of_deploy(None, None, Some("0.7.0"));
        assert_eq!(default.image.as_deref(), Some("ghcr.io/graphrt/graphrt:0.7.0"));
        assert_eq!(default.version.as_deref(), Some("0.7.0"));
        assert_eq!(runtime_of_deploy(None, None, None), Runtime::default(), "never guessed");
    }

    #[test]
    fn online_versions_compare_with_the_pinned_tools() {
        let pinned = Some("0.7.0");
        assert_eq!(
            runtime_state(Some("0.6.4"), None, pinned),
            RuntimeState::Older { online: "0.6.4".into(), available: "0.7.0".into() }
        );
        assert_eq!(runtime_state(Some("0.7.0"), None, pinned), RuntimeState::Current { version: "0.7.0".into() });
        assert_eq!(runtime_state(Some("0.7.1"), None, pinned), RuntimeState::Current { version: "0.7.1".into() });
        assert_eq!(
            runtime_state(Some("0.7.0-rc.2"), None, pinned),
            RuntimeState::Older { online: "0.7.0-rc.2".into(), available: "0.7.0".into() },
            "a pre-release comes before its release"
        );
        assert_eq!(
            runtime_state(Some("0.10.0"), None, pinned),
            RuntimeState::Current { version: "0.10.0".into() },
            "numbers, not text"
        );
        assert_eq!(runtime_state(None, None, pinned), RuntimeState::Unknown { available: "0.7.0".into() });
        assert_eq!(runtime_state(Some("nightly"), None, pinned), RuntimeState::Unknown { available: "0.7.0".into() });
        assert_eq!(
            runtime_state(Some("0.6.0"), Some("ghcr.io/acme/graphrt:0.6.0"), pinned),
            RuntimeState::OwnImage { image: "ghcr.io/acme/graphrt:0.6.0".into(), version: Some("0.6.0".into()) },
            "an image chosen under Advanced is never moved"
        );
        assert_eq!(runtime_state(Some("0.6.4"), None, None), RuntimeState::NoTools);
        assert!(RuntimeState::Older { online: "0.6.4".into(), available: "0.7.0".into() }.can_update());
        assert!(RuntimeState::Unknown { available: "0.7.0".into() }.can_update());
        assert!(!RuntimeState::Current { version: "0.7.0".into() }.can_update());
        assert!(!RuntimeState::NoTools.can_update());
    }

    #[test]
    fn notices_are_the_breaking_changes_crossed_that_matter_to_the_agent() {
        let sends = AgentFacts { tools_that_start_asking: vec!["telegram-bot/send_message".into()], can_pause: false };
        assert_eq!(
            upgrade_notices(Some("0.6.4"), "0.7.0", &sends),
            [
                UpgradeNotice::ToolsWillAsk { since: "0.7.0".into(), tools: vec!["telegram-bot/send_message".into()] },
                UpgradeNotice::SignedPausedRuns { since: "0.7.0".into() },
            ]
        );
        assert_eq!(upgrade_notices(None, "0.7.0", &sends).len(), 2, "not known may be older");
        assert!(upgrade_notices(Some("0.7.0-rc.1"), "0.7.0", &sends).is_empty(), "already has 0.7 behaviour");
        assert!(upgrade_notices(Some("0.7.0"), "0.7.2", &sends).is_empty());
        assert!(upgrade_notices(Some("0.6.0"), "0.6.5", &sends).is_empty(), "0.7 not reached");

        let waits = AgentFacts { tools_that_start_asking: Vec::new(), can_pause: true };
        assert_eq!(
            upgrade_notices(Some("0.6.4"), "0.7.0", &waits),
            [UpgradeNotice::SignedPausedRuns { since: "0.7.0".into() }]
        );
        assert!(upgrade_notices(Some("0.6.4"), "0.7.0", &AgentFacts::default()).is_empty(), "nothing changes");
    }

    #[test]
    fn an_update_is_kept_once_the_new_version_answers() {
        assert_eq!(after_update(&[true]), AfterUpdate::Keep);
        assert_eq!(after_update(&[false, false, true]), AfterUpdate::Keep, "a slow start is no failure");
        assert_eq!(after_update(&[false, false, false]), AfterUpdate::RollBack);
        assert_eq!(after_update(&[]), AfterUpdate::RollBack, "never asked is no answer");
    }

    #[test]
    fn own_servers_are_told_the_image_of_the_tools() {
        assert_eq!(own_server_image(Some("0.7.0")).as_deref(), Some("ghcr.io/graphrt/graphrt:0.7.0"));
        assert_eq!(own_server_image(None), None);
    }
}
