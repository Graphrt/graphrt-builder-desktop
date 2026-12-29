//! "Put it online": running an agent with an online provider (Fly.io, Google Cloud Run) or on a
//! server an IT team runs, from the desktop.
//!
//! - [`cli_release`]: the pinned graphrt CLI, downloaded on demand with the user's OK
//! - [`providers`]: online accounts and checking their credentials (stored in the keychain)
//! - [`google_cloud`]: signing in with Google, projects and regions, Cloud Run's refusals
//! - [`aws`]: AWS access keys (pasted or from `~/.aws`), regions, Lambda's refusals
//! - [`compatibility`]: what must change before an agent can run online, with one-click fixes
//! - [`plan`]: the keys an online copy needs, by friendly name
//! - [`cli`]: `graphrt deploy` with secrets passed only as environment variables
//! - [`contract`]: the `status` / `list-versions` results, checked against graphrt's JSON schema
//! - [`http`]: health checks, online runs and the Fly.io key check
//! - [`online`]: the chat page and the phone page of an online agent, as deploy flags
//! - [`phone`]: what an online agent offers right now, and the phones paired with it
//! - [`runtime_update`]: the graphrt each online agent runs, and updating it to this app's tools
//!
//! [`DeployService`] ties them to the database (`storage::deployments`) and the keychain.
//! Keychain names (`CredentialStore::set_deploy_secret`): `account:<provider>` (the provider
//! credential JSON), `key:<agent id>` (a deployment's API key, shown once), `server:<id>`,
//! `device:agent:<agent id>:<device id>` / `device:server:<id>:<device id>` (a paired phone's
//! pairing link).

pub mod agent_file;
pub mod aws;
pub mod cli;
pub mod cli_release;
pub mod compatibility;
pub mod contract;
pub mod environments;
pub mod fixes;
pub mod google_cloud;
pub mod google_service_account;
pub mod http;
#[cfg(test)]
mod live_check;
pub mod online;
pub mod phone;
pub mod plan;
pub mod providers;
pub mod runtime_update;
pub mod schedule;
pub mod secrets_manager;
pub mod server;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::host::EventHandle;
use serde::{Deserialize, Serialize};

use self::cli::{CliEvent, CliLine, DeployRequest, DeployStep, ManageAction, ManagePlace, StepStatus};
use self::compatibility::{
    CompatibilityFacts, CompatibilityFix, CompatibilityLevel, CompatibilityReport, KeyFacts, OnlineSupport, PluginFacts,
};
use self::google_cloud::{CloudPlace, GoogleProject, GoogleSignIn};
use self::http::{CloudRun, DeployHttp, HealthCheck};
use self::online::{OnlineFeatures, OwnServerInstructions, DEV_FEATURES_KEY, ONLINE_FEATURES_KEY};
use self::phone::OnlineTarget;
use self::plan::{KeyToCopy, KeyToCopyView, PluginSettings};
use self::providers::{DeployAccountInput, DeployProvider, ALL_DEPLOY_PROVIDERS};
use crate::credentials::CredentialStore;
use crate::engine::spending::SpendingLimit;
use crate::error::{AppError, AppResult};
use crate::plugins::download::Downloader;
use crate::plugins::requirements::PluginRequirement;
use crate::storage::deployments::{DeployEnvironment, DeployMode, DeploymentRecord, DeploymentStatus, OwnServer};
use crate::storage::models::Agent;
use crate::storage::quality::{Release, SwitchReason};
use crate::storage::{now_rfc3339, Database};

/// Tauri event carrying deploy progress ([`DeployEvent`]).
pub const DEPLOY_EVENT: &str = "deploy-event";
/// `agent_settings` key of the deployed versions ([`DeployedVersion`]).
const DEPLOY_HISTORY_KEY: &str = "deploy_history";
/// `agent_settings` key of the `--image` an agent was deployed with (Advanced; absent: default).
const DEPLOY_IMAGE_KEY: &str = "deploy_image";
/// `agent_settings` key of the Secrets Manager secrets the agent's online copy reads (names).
const DEPLOY_SECRET_REFS_KEY: &str = "deploy_secret_refs";
/// `agent_settings` key of the names of the API keys this app keeps for the agent.
const DEPLOY_NAMED_KEYS_KEY: &str = "deploy_named_keys";
/// `agent_settings` key of the Google Cloud project an agent is online in (its region is the
/// deployment's `region`).
const DEPLOY_PROJECT_KEY: &str = "deploy_project";
/// The first graphrt release whose tools put agents on Google Cloud Run and AWS Lambda directly. Until the
/// tools are installed, whether Google Cloud can be picked is told from the pinned release;
/// once they are, from the tools themselves (`graphrt deploy --help`).
const FIRST_CLOUD_RUN_RELEASE: (u64, u64, u64) = (0, 6, 4);
/// First graphrt release whose servers fill a bundle's OpenAI embedder with their own
/// provider (`agent_file.knowledge.host_embedders`); from 0.6.5 on, servers refuse a bundle
/// embedder that names an endpoint or key variable other than theirs.
const FIRST_HOST_EMBEDDERS_RELEASE: (u64, u64, u64) = (0, 6, 5);

/// Which abilities of the agent an online server has to support.
/// The abilities of the agent's online copy, whose workflow is `online_flow` and which
/// remembers people when `remembers` (memory and helpers as they go online; the rest are the
/// agent's settings).
fn abilities_in_use(
    db: &Database,
    agent_id: &str,
    online_flow: &str,
    remembers: bool,
) -> AppResult<compatibility::AbilitiesInUse> {
    let abilities = crate::agent_graph::abilities::agent_abilities(db, agent_id)?;
    Ok(compatibility::AbilitiesInUse {
        memory: remembers,
        helpers: !crate::agent_graph::abilities::listed_helpers(online_flow)?.is_empty(),
        custom_long_conversations: abilities.context.mode != crate::agent_graph::abilities::ContextMode::Auto
            || abilities.context.max_tokens.is_some(),
        // A limit that cannot be read is still a limit the owner set.
        spending_limit: abilities.spending_unreadable
            || abilities.spending != crate::engine::spending::SpendingLimit::default(),
        spending_unreadable: abilities.spending_unreadable,
        money_limit: abilities.spending.max_cost_micros.is_some(),
        token_limit: abilities.spending.max_total_tokens.is_some(),
    })
}
/// Creates `path` and its missing parents, readable by this user only on Unix (kept agent
/// files hold workflows and knowledge passages).
fn create_private_dir_all(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// What the installed graphrt tools say the online copy carries and runs.
/// The lookup tables (`config/*.csv`) the online copy and the helpers it takes along read as
/// files, sorted, each once: the one thing of an imported or built project that cannot go online
/// (SQL and rules are in the saved workflow).
fn config_files_of(online: &Agent, helpers: &[Agent]) -> Vec<String> {
    let mut files = std::collections::BTreeSet::new();
    for agent in std::iter::once(online).chain(helpers) {
        // A workflow that does not parse has no tables: the checks that read it say so.
        if let Ok(document) = serde_saphyr::from_str::<serde_json::Value>(&agent.flow_yaml) {
            files.extend(crate::projects::workflows::static_config_tables(&document));
        }
    }
    files.into_iter().collect()
}

fn online_support(abilities: &cli::CliAbilities) -> OnlineSupport {
    let builds = |provider: crate::credentials::ModelProvider| {
        abilities.env_model_providers.iter().any(|name| name == provider.registry_name())
    };
    OnlineSupport {
        azure_openai: builds(crate::credentials::ModelProvider::AzureOpenai),
        deepseek: builds(crate::credentials::ModelProvider::Deepseek),
        bedrock: builds(crate::credentials::ModelProvider::Bedrock),
        azure_openai_embedder: abilities.host_azure_openai_embedder,
        model_fallbacks: abilities.model_fallbacks,
        graphrt_credit: builds(crate::credentials::ModelProvider::Graphrt),
        helpers: abilities.helpers_in_bundle,
        limits: abilities.limits_in_bundle,
        prices: abilities.prices_only,
        memory: abilities.memory,
        unread: abilities.capabilities_unread,
        newer: abilities.capabilities_newer,
        tools_missing: abilities.not_installed,
    }
}

/// Why an agent that writes with Azure OpenAI cannot go online with the installed tools.
pub(crate) const AZURE_OPENAI_NEEDS_NEWER_TOOLS: &str =
    "The installed graphrt tools can't use Azure OpenAI online yet: keep this agent on this computer, or switch its \
     AI steps to another connected AI service";

/// Why an agent that writes with DeepSeek cannot go online with the installed tools.
pub(crate) const DEEPSEEK_NEEDS_NEWER_TOOLS: &str =
    "The installed graphrt tools can't use DeepSeek online yet: keep this agent on this computer, or switch its AI \
     steps to another connected AI service";

/// Why an agent that writes with Amazon Bedrock cannot go online with the installed tools.
pub(crate) const BEDROCK_NEEDS_NEWER_TOOLS: &str =
    "The installed graphrt tools can't use Amazon Bedrock online yet: keep this agent on this computer, or switch its \
     AI steps to another connected AI service";

/// Why an agent that writes with Amazon Bedrock (or keeps a backup there) cannot go on AWS Lambda.
pub(crate) const BEDROCK_NOT_ON_LAMBDA: &str =
    "AWS Lambda can't take your AWS access key for Amazon Bedrock: put this agent online on Fly.io or Google Cloud, \
     or switch its AI steps to another connected AI service";

/// Why an agent whose knowledge is searched with Azure OpenAI cannot go online with the installed tools.
pub(crate) const AZURE_OPENAI_EMBEDDINGS_NEED_NEWER_TOOLS: &str =
    "The installed graphrt tools can't search knowledge with Azure OpenAI online yet: keep this agent on this \
     computer, or switch the knowledge base to OpenAI or local search";

/// The place a provider runs agents, in people's words (AWS runs them on Lambda).
fn place_name(provider: DeployProvider) -> &'static str {
    match provider {
        DeployProvider::Aws => "AWS Lambda",
        other => other.display_name(),
    }
}

/// Whether the online copy of `online` with `helpers` remembers people.
fn remembers_with(online: &Agent, helpers: &[Agent]) -> bool {
    std::iter::once(online).chain(helpers).any(|agent| crate::agent_graph::abilities::flow_remembers(&agent.flow_yaml))
}

/// How long an answer of the graphrt tools that could not be read stands before it is asked again.
const UNREAD_ABILITIES_TTL: std::time::Duration = std::time::Duration::from_secs(30);
/// Folder (in the app data folder) of the agent files that went online.
const SHIPPED_FILES_DIR: &str = "online-agent-files";
/// Versions whose agent file is kept per agent (the online version and the ones a roll back
/// most likely returns to).
const SHIPPED_FILES_KEPT: usize = 5;

/// Longest `--image` reference accepted.
const MAX_IMAGE_REFERENCE_CHARS: usize = 255;
/// Why online deploy cannot be used in this app build (no graphrt release is pinned).
pub const NOT_AVAILABLE_MESSAGE: &str = "Online deploy is not available yet. It needs a graphrt release that can put \
     agents online (graphrt deploy --direct) and the matching graphrt server image published with it, and neither \
     exists yet. It comes with an app update.";
/// Why the chat page and the phone page cannot be turned on with the installed graphrt tools.
pub const ONLINE_FEATURES_NEED_NEWER_TOOLS: &str = "The chat page and following an agent from your phone need newer \
     graphrt tools than this version of the app can download. They come with an app update. Turn them off to put \
     the agent online now.";
/// Why the phone page, notifications and channels cannot go to AWS Lambda yet.
pub const LAMBDA_NEEDS_STORE: &str = "Following the agent from your phone, notifications, WhatsApp Business and \
     Microsoft Teams keep things on a storage space, which agents on AWS do not have yet. Turn them off, or put the \
     agent online with Fly.io or Google Cloud.";
/// Why WhatsApp Business cannot be put online with the installed graphrt tools.
pub const WHATSAPP_NEEDS_NEWER_TOOLS: &str = "Answering customers on WhatsApp Business online needs newer graphrt \
     tools than this version of the app can download. It comes with an app update. Turn WhatsApp Business off to put \
     the agent online now.";
/// Why Telegram cannot go to AWS Lambda with the installed graphrt tools: only a newer one tells Telegram where the
/// function is (Telegram by webhook; the long polling of the always-on copy cannot wait for a request).
pub const LAMBDA_TELEGRAM_NEEDS_NEWER_TOOLS: &str = "Answering on Telegram from AWS needs newer graphrt tools than \
     this version of the app can download. It comes with an app update. Turn Telegram off to publish the agent now, \
     or put it online on Fly.io.";
/// Settings key of the Fly.io organization agents are put online in (absent: the personal one).
const FLY_ORG_SETTING_KEY: &str = "deploy_fly_org";
/// Why an agent cannot be put on a schedule with this provider.
pub const SCHEDULES_NEED_AWS: &str = "Running by itself at set times works for agents published to AWS. Remove the \
     schedules to put the agent online here.";
/// Why an agent cannot be put on a schedule with the installed graphrt tools.
pub const SCHEDULES_NEED_NEWER_TOOLS: &str = "Running by itself at set times needs newer graphrt tools than this \
     version of the app can download. It comes with an app update. Remove the schedules to publish now.";
/// Why this Studio cannot publish with a schedule.
pub const SCHEDULES_NOT_SET_UP: &str = "Schedules are not set up on this Studio yet. Ask the person who runs Studio \
     to turn them on, or remove the schedules to publish now.";
/// Settings key prefix of an account's non-secret summary.
const ACCOUNT_SUMMARY_SETTING_PREFIX: &str = "deploy_account_summary:";
const CLI_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Debug builds only: use this graphrt binary instead of the downloaded one (development).
const DEV_CLI_PATH_ENV: &str = "GRAPHRT_DEPLOY_CLI";

/// What happened online when another release was put in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OnlineSwitch {
    /// The agent is not online.
    NotOnline,
    /// The online copy already runs this release.
    AlreadyOnline,
    /// The online copy went back to it (`label`: the online version).
    Switched { label: String },
    /// The provider no longer has it: put it online again to switch.
    NeedsUpdate,
}

/// Server locations people pick ("Closest to Asia") and Fly.io's region for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerArea {
    Asia,
    Europe,
    Us,
}

impl ServerArea {
    /// The Fly.io region code: Singapore, Frankfurt, Ashburn (Virginia).
    pub fn fly_region(self) -> &'static str {
        match self {
            Self::Asia => "sin",
            Self::Europe => "fra",
            Self::Us => "iad",
        }
    }

    pub fn from_fly_region(region: &str) -> Option<Self> {
        [Self::Asia, Self::Europe, Self::Us].into_iter().find(|area| area.fly_region() == region)
    }
}

/// The first graphrt release whose `llm` steps check their answer against the facts
/// (`grounding`, graphrt#204 and #215): 0.6.5 ignores the setting and would send the reply unchecked.
const FIRST_GROUNDING_RELEASE: (u64, u64, u64) = (0, 7, 0);

/// Whether the graphrt tools this app puts agents online with check a chatbot's replies
/// against the facts, so the online copy gets the check (`chatbot_setup::flow_for_online`).
pub fn online_tools_check_replies() -> bool {
    cli_release::GRAPHRT_CLI_VERSION.is_some_and(|version| release_at_least(version, FIRST_GROUNDING_RELEASE))
}

/// Whether `version` (`0.6.4`, `v0.7.0-rc.1`) is `minimum` or later.
fn release_at_least(version: &str, minimum: (u64, u64, u64)) -> bool {
    let mut numbers = version.trim_start_matches('v').split(['.', '-', '+']).map(|part| part.parse::<u64>().ok());
    let (Some(Some(major)), Some(Some(minor)), Some(Some(patch))) = (numbers.next(), numbers.next(), numbers.next())
    else {
        return false;
    };
    (major, minor, patch) >= minimum
}

/// Whether the graphrt tools can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CliStatus {
    /// No release is pinned in this app build (or none for this computer).
    NotAvailable,
    NotInstalled,
    Installing,
    Installed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliInfo {
    pub status: CliStatus,
    pub version: Option<String>,
    pub download_size_bytes: Option<u64>,
    /// The installed tools can turn on the chat page and the phone page of an online agent.
    /// `false` until they are installed, and for tools older than these features.
    pub online_features: bool,
}

/// One row of "Online accounts".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployAccount {
    pub provider: DeployProvider,
    pub display_name: String,
    pub connected: bool,
    pub summary: Option<String>,
    /// Whether agents can be put online with it in this release.
    pub can_deploy: bool,
    /// Names of the agents online with it.
    pub used_by_agents: Vec<String>,
}

/// Progress of a deploy, sent as [`DEPLOY_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum DeployEvent {
    Step { agent_id: String, step: DeployStep, status: StepStatus, message: Option<String> },
    Log { agent_id: String, line: String },
}

/// Delivers [`DeployEvent`]s: Tauri in the app, a recorder in tests.
pub trait DeployEventSink: Send + Sync + std::fmt::Debug {
    fn send(&self, event: DeployEvent);
}

#[derive(Debug)]
pub struct TauriDeployEventSink {
    app_handle: EventHandle,
}

impl TauriDeployEventSink {
    pub fn new(app_handle: EventHandle) -> Self {
        Self { app_handle }
    }
}

impl DeployEventSink for TauriDeployEventSink {
    fn send(&self, event: DeployEvent) {
        if let Err(error) = self.app_handle.emit(DEPLOY_EVENT, event) {
            log::warn!("could not emit deploy event: {error}");
        }
    }
}

/// What the Review screen shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployReview {
    pub provider: DeployProvider,
    pub provider_connected: bool,
    pub can_deploy: bool,
    pub deployment_name: String,
    /// e.g. `menu-chatbot-1a2b.fly.dev` (the provider may give another one).
    pub expected_address: String,
    pub keys: Vec<KeyToCopyView>,
    pub cli: CliInfo,
    pub mode: DeployMode,
    pub area: ServerArea,
    /// The `--image` of the last deploy (Advanced); `None`: graphrt's own image.
    pub image: Option<String>,
    /// The chat page and phone page choices of the online copy (all off before the first deploy).
    pub features: OnlineFeatures,
    /// Google Cloud: the project and region it is (or was last) online in.
    pub cloud_place: Option<CloudPlace>,
    /// AWS: the region it is (or was last) online in.
    pub region: Option<String>,
    /// The phone page, notifications and channels can go online with this provider (they need
    /// a store, which AWS Lambda gets with newer graphrt tools).
    pub store_features: bool,
    /// What goes online with the agent beyond its own steps (its abilities).
    pub goes_with: GoesWith,
    /// What of the agent a server image must be able to run (Advanced: Server image).
    pub image_needs: ImageNeeds,
}

/// An ability of the agent that only servers from a graphrt version on run, so a custom
/// server image older than that cannot run it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFeature {
    Helpers,
    SpendingLimit,
    Memory,
    /// Knowledge searched with the server's own OpenAI embeddings.
    Knowledge,
}

/// What the agent file of an agent needs from the server image it runs on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageNeeds {
    /// The abilities that go with the agent file and need a recent server.
    pub features: Vec<ImageFeature>,
    /// The graphrt version the agent file is written for (the downloaded tools'); `None` when
    /// no release is pinned.
    pub version: Option<String>,
}

/// Whether a chosen server image can run what the agent file needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSupport {
    /// graphrt's own image, an image new enough, or an agent that needs nothing recent.
    Fine,
    /// The image's tag names an older graphrt (`version`).
    TooOld { version: String },
    /// Its tag names no graphrt version: what it runs cannot be told.
    Unknown,
}

/// graphrt's own server image.
const GRAPHRT_OWN_IMAGE: &str = "ghcr.io/graphrt/graphrt";

/// A graphrt version as a tag or a pin writes it: an optional `v`, three numbers, then any
/// suffix (`0.6.4_custom`, `0.6.5-rc.1`). `pre_release`: the suffix is a pre-release of that
/// version (`-rc`, `-alpha`, `-beta`, `-pre`), which comes before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TaggedVersion {
    numbers: (u64, u64, u64),
    pre_release: bool,
}

fn tagged_version(text: &str) -> Option<TaggedVersion> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let mut rest = text;
    let mut take_number = |separator: Option<char>| -> Option<u64> {
        if let Some(separator) = separator {
            rest = rest.strip_prefix(separator)?;
        }
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        let (number, after) = rest.split_at(digits);
        rest = after;
        number.parse().ok()
    };
    let numbers = (take_number(None)?, take_number(Some('.'))?, take_number(Some('.'))?);
    let suffix = rest.to_ascii_lowercase();
    let pre_release = ["-rc", "-alpha", "-beta", "-pre"].iter().any(|word| suffix.starts_with(word));
    Some(TaggedVersion { numbers, pre_release })
}

/// The tag of a server image (`ghcr.io/graphrt/graphrt:0.6.5` → `0.6.5`): what follows the last
/// `:` of its name when no `/` follows it (a registry port is no tag), without a digest.
fn image_tag(image: &str) -> Option<&str> {
    let without_digest = image.split('@').next().unwrap_or(image);
    without_digest.rsplit_once(':').filter(|(name, tag)| !tag.contains('/') && !name.is_empty()).map(|(_, tag)| tag)
}

/// The graphrt version a server image's tag names (`ghcr.io/graphrt/graphrt:0.6.5` → `0.6.5`,
/// `you/graphrt:v0.6.4_custom` → `0.6.4`); `None` for a tag that names none (or no tag).
pub fn image_graphrt_version(image: &str) -> Option<String> {
    let (major, minor, patch) = tagged_version(image_tag(image)?)?.numbers;
    Some(format!("{major}.{minor}.{patch}"))
}

/// Whether `image` (`None`: graphrt's own) runs what `needs` asks. A pre-release of the version
/// the agent file needs may lack some of it: that cannot be told.
pub fn image_support(image: Option<&str>, needs: &ImageNeeds) -> ImageSupport {
    let Some(image) = image else { return ImageSupport::Fine };
    let name = image.split('@').next().unwrap_or(image);
    // graphrt's own image named without a version is graphrt's own.
    let graphrts_own_latest = name == GRAPHRT_OWN_IMAGE || name == format!("{GRAPHRT_OWN_IMAGE}:latest");
    if needs.features.is_empty() || graphrts_own_latest {
        return ImageSupport::Fine;
    }
    let Some(required) = needs.version.as_deref().and_then(tagged_version) else { return ImageSupport::Fine };
    let Some(found) = image_tag(image).and_then(tagged_version) else { return ImageSupport::Unknown };
    let (major, minor, patch) = found.numbers;
    if found.numbers < required.numbers {
        ImageSupport::TooOld { version: format!("{major}.{minor}.{patch}") }
    } else if found.numbers == required.numbers && found.pre_release && !required.pre_release {
        ImageSupport::Unknown
    } else {
        ImageSupport::Fine
    }
}

/// The abilities in people's words, for the refusal of an image too old.
fn image_feature_words(features: &[ImageFeature]) -> String {
    let words: Vec<&str> = features
        .iter()
        .map(|feature| match feature {
            ImageFeature::Helpers => "its helper agents",
            ImageFeature::SpendingLimit => "its spending limit",
            ImageFeature::Memory => "its memory",
            ImageFeature::Knowledge => "its knowledge",
        })
        .collect();
    match words.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The agent's abilities that go online with it, for the Review screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoesWith {
    /// Names of the helper agents the agent file carries (helpers of helpers included).
    pub helpers: Vec<String>,
    /// The spending limit the online copy keeps; `None` without one, or with tools that
    /// cannot carry it.
    pub spending: Option<crate::engine::spending::SpendingLimit>,
    /// The money part of the agent's limit stays on this computer (the tools take no prices
    /// alone, or a model has no price); its token part (`spending`) goes.
    pub money_limit_stays: bool,
    /// The agent has a spending limit and none of it goes: online runs have no limit.
    pub limit_stays_here: bool,
    /// The agent (or a helper) remembers people.
    pub remembers: bool,
    /// Whether this provider keeps what it remembers; `None` when the tools do not say.
    pub memory_kept: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployOptions {
    pub provider: DeployProvider,
    pub mode: DeployMode,
    pub area: ServerArea,
    /// Advanced: another image running `graphrt serve` (`--image`). `None`: graphrt's own image.
    #[serde(default)]
    pub image: Option<String>,
    /// The chat page, the phone page and what goes with them. Absent: all off.
    #[serde(default)]
    pub features: OnlineFeatures,
    /// Google Cloud: the project and region (required there, ignored elsewhere).
    #[serde(default)]
    pub cloud_place: Option<CloudPlace>,
    /// AWS: the region (required there, ignored elsewhere).
    #[serde(default)]
    pub region: Option<String>,
    /// Where it goes: `Dev` to try it, `Prod` for the people who use it (the default).
    #[serde(default)]
    pub environment: DeployEnvironment,
}

/// The agent's online state for the builder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentView {
    pub deployment: DeploymentRecord,
    pub provider_name: String,
    pub area: Option<ServerArea>,
    /// The agent changed since the online version was deployed.
    pub has_changes: bool,
    pub agent_version: i64,
    /// A deployment API key is saved (for Runs).
    pub has_api_key: bool,
    /// What the online copy was last put online with: chat page, phone page...
    pub features: OnlineFeatures,
    /// Google Cloud: the project and region it is online in.
    pub place: Option<CloudPlace>,
    /// How the graphrt it runs compares with this app's tools ("Update").
    pub runtime: runtime_update::RuntimeState,
}

/// A finished deploy. `api_key` is the only time the key leaves the backend: set on the first
/// deploy, `None` on later ones (the saved key stays valid).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployOutcome {
    pub view: DeploymentView,
    pub api_key: Option<String>,
    /// The name to call: `POST {url}/v1/workflows/{workflow}/runs`.
    pub workflow: Option<String>,
    /// For an agent that remembers people: whether its online copy keeps what it remembers
    /// (`serve.memory` of the result). `None` when it does not remember, or the tools are too
    /// old to say.
    pub memory_kept: Option<bool>,
    /// It remembers people and the tools say where memory is kept, but the result did not say
    /// whether this online copy keeps it.
    pub memory_unconfirmed: bool,
    /// Telegram is on, but the deploy could not tell Telegram where the agent is (the reason): the agent is
    /// online and the bot stays silent until a deploy succeeds in telling it. `None` when it was told, or
    /// Telegram is off, or the tools do not say.
    pub telegram_webhook_error: Option<String>,
}

/// "Make a new key": the new key, shown once. The old one stops working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotatedApiKey {
    pub view: DeploymentView,
    pub api_key: String,
    /// The key is live and saved, but the online copy did not restart cleanly (plain sentence).
    pub problem: Option<String>,
}

/// One API key of an online agent, as listed: its name, never the key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedApiKey {
    pub name: String,
    /// The key of a deployment made before keys had names: it is called `default`.
    pub legacy: bool,
    /// This app still has the key (made here, kept encrypted), so Runs can use it.
    pub saved: bool,
}

/// The API keys of an online agent (several, each with a name, on AWS Lambda).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedApiKeys {
    /// The online copy and these tools can have more than one key. `false`: only "Make a new key".
    pub supported: bool,
    pub keys: Vec<NamedApiKey>,
}

/// "Add a key": the new key, shown once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewNamedApiKey {
    pub name: String,
    pub api_key: String,
    pub keys: Vec<NamedApiKey>,
}

/// One deployed version of an agent ("History").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployedVersion {
    pub label: String,
    pub agent_version: i64,
    pub change_summary: String,
    pub deployed_at: String,
    #[serde(default)]
    pub is_current: bool,
    /// The server image this version runs; `None` when not known (deployed before it was kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_image: Option<String>,
    /// The graphrt version that image runs; `None` when not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_version: Option<String>,
}

/// A run of an online agent or a connected server, for Runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineRun {
    pub agent_id: Option<String>,
    /// The agent's name, or the server's.
    pub source_name: String,
    /// "Fly.io", or the server's name.
    pub place: String,
    pub run: CloudRun,
}

/// Online runs from every source, and the sources that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineRuns {
    pub runs: Vec<OnlineRun>,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnServerView {
    pub server: OwnServer,
    pub health: Option<HealthCheck>,
    /// The server image of the graphrt this app's tools put online (`ghcr.io/graphrt/graphrt:0.7.0`),
    /// for the IT team to move the server to; `None` when this app pins no tools.
    pub newest_image: Option<String>,
}

/// The agent file of the version online, ready to go online again ([`DeployService::online_file`]).
struct OnlineFile {
    /// The agent at the version online.
    agent: Agent,
    path: PathBuf,
    remembers: bool,
    /// Made again (not kept): what of its spending limit stays on this computer, if any.
    rebuilt_note: Option<String>,
}

pub struct DeployServiceConfig {
    pub app_data_dir: PathBuf,
    pub db: Arc<Database>,
    pub credentials: Arc<CredentialStore>,
    pub downloader: Option<Arc<dyn Downloader>>,
    pub http: Arc<dyn DeployHttp>,
    pub events: Arc<dyn DeployEventSink>,
    /// Graphrt Studio: publish to Lambda with the server's role ([`server::ServerDeploy`]).
    pub server: Option<server::ServerDeploy>,
}

/// See the module docs. Cheap to share (`Arc<DeployService>`).
pub struct DeployService {
    runtime_dir: PathBuf,
    /// The agent files that went online, per agent and version label, so "Make a new key"
    /// redeploys exactly what is online ([`Self::shipped_file`]).
    shipped_dir: PathBuf,
    db: Arc<Database>,
    credentials: Arc<CredentialStore>,
    downloader: Option<Arc<dyn Downloader>>,
    http: Arc<dyn DeployHttp>,
    events: Arc<dyn DeployEventSink>,
    /// Tests and development: this executable instead of the downloaded one.
    cli_override: Option<PathBuf>,
    /// Tests: this address instead of Secrets Manager's (graphrt's deploy reads `GRAPHRT_AWS_ENDPOINT_URL`).
    secrets_endpoint: Option<String>,
    install_lock: tokio::sync::Mutex<()>,
    installing: std::sync::atomic::AtomicBool,
    /// One cancel signal per agent with a deploy running.
    running_deploys: Mutex<HashMap<String, Arc<tokio::sync::Notify>>>,
    /// Whether each graphrt executable asked so far knows the chat and phone flags.
    cli_features: Mutex<HashMap<PathBuf, (cli::CliAbilities, std::time::Instant)>>,
    /// The Google Cloud access token, refreshed before it runs out.
    google_token: google_cloud::TokenCache,
    /// "Cancel" while Google sign in waits for the browser.
    google_sign_in_cancel: google_cloud::SignInCancel,
    /// The agents whose unknown graphrt was asked about while the app runs
    /// ([`DeployService::learn_runtime`]).
    runtime_asked: Mutex<HashSet<String>>,
    /// Graphrt Studio: how the server publishes (`None` in the desktop app).
    server: Option<server::ServerDeploy>,
}

impl std::fmt::Debug for DeployService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("DeployService").field("runtime_dir", &self.runtime_dir).finish_non_exhaustive()
    }
}

/// A Fly.io organization slug: lowercase letters, digits and dashes, at most 63 characters.
///
/// # Errors
/// `InvalidInput` with a plain sentence for anything else.
pub(crate) fn checked_fly_org(org: Option<&str>) -> AppResult<Option<String>> {
    let Some(org) = org.map(str::trim).filter(|org| !org.is_empty()) else { return Ok(None) };
    let valid = org.len() <= 63
        && !org.starts_with('-')
        && org.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if valid {
        Ok(Some(org.to_owned()))
    } else {
        Err(AppError::InvalidInput(
            "The organization name looks wrong. Use the short name from your Fly.io address, like acme-team".into(),
        ))
    }
}

/// `menu-questions-chatbot-1a2b3c`: lowercase letters, digits and dashes, at most 48 characters.
/// Largest agent file graphrt tools that predate large agents ship: the file travels
/// inside the Machine's configuration. Newer tools upload larger agents onto a Fly volume
/// ([`cli::help_lists_large_agents`]).
pub const MAX_DEPLOY_FILE_BYTES: usize = 1024 * 1024;

/// Why an agent whose knowledge is too large cannot go online directly, and what to do.
fn knowledge_too_large_message(bytes: usize) -> String {
    let megabytes = bytes as f64 / 1_048_576.0;
    format!(
        "This agent's knowledge is {megabytes:.1} MB with its passages, and the installed graphrt tools put at \
         most 1 MB online. Update the graphrt tools to put knowledge of any size online, or use My own server: \
         its agent file carries knowledge of any size"
    )
}

pub fn deployment_name_for(agent: &Agent) -> String {
    let mut slug = String::new();
    for character in agent.name.to_lowercase().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_matches('-').chars().take(40).collect();
    let suffix: String =
        agent.id.chars().filter(char::is_ascii_alphanumeric).take(6).collect::<String>().to_lowercase();
    let base = if slug.is_empty() { "agent".to_owned() } else { slug.trim_end_matches('-').to_owned() };
    format!("{base}-{suffix}")
}

/// The `vN` label with the highest number among `labels` (others are ignored).
pub fn highest_version_label<'a>(labels: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    labels
        .filter(|label| label.strip_prefix('v').is_some_and(|number| number.parse::<u64>().is_ok()))
        .max_by_key(|label| label.strip_prefix('v').and_then(|number| number.parse::<u64>().ok()).unwrap_or(0))
}

/// Whether `name` may name an API key (graphrt's rule: 1 to 32 of `a-z 0-9 _ -`, starting with a
/// letter or digit).
fn valid_key_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 32
        && bytes.next().is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-')
}

/// `v1` after nothing, `v4` after `v3`.
pub fn next_version_label(current: Option<&str>) -> String {
    let number = current.and_then(|label| label.strip_prefix('v')?.parse::<u64>().ok()).unwrap_or(0);
    format!("v{}", number + 1)
}

/// The `--image` reference as given, or `InvalidInput` for one that cannot be an image name
/// (empty, spaces, a leading `-` that would read as a flag, or very long).
pub fn checked_image_reference(image: Option<&str>) -> AppResult<Option<String>> {
    let Some(image) = image.map(str::trim).filter(|image| !image.is_empty()) else { return Ok(None) };
    let is_usable = !image.starts_with('-')
        && image.chars().count() <= MAX_IMAGE_REFERENCE_CHARS
        && image.chars().all(|character| character.is_ascii_alphanumeric() || "./:-_@".contains(character));
    if !is_usable {
        return Err(AppError::InvalidInput(format!(
            "`{image}` is not an image name such as ghcr.io/you/graphrt:0.6.0 (leave it empty for graphrt's own image)"
        )));
    }
    Ok(Some(image.to_owned()))
}

impl DeployService {
    pub fn new(config: DeployServiceConfig) -> Self {
        crate::scratch::set_app_data_dir(&config.app_data_dir);
        let cli_override = cfg!(debug_assertions)
            .then(|| std::env::var_os(DEV_CLI_PATH_ENV).map(PathBuf::from))
            .flatten()
            .filter(|path| path.is_file())
            .or_else(|| config.server.as_ref().map(|server| server.cli.clone()));
        Self {
            runtime_dir: config.app_data_dir.join(crate::node_runtime::release::RUNTIME_DIR_NAME),
            shipped_dir: config.app_data_dir.join(SHIPPED_FILES_DIR),
            db: config.db,
            credentials: config.credentials,
            downloader: config.downloader,
            http: config.http,
            events: config.events,
            cli_override,
            secrets_endpoint: None,
            install_lock: tokio::sync::Mutex::new(()),
            installing: std::sync::atomic::AtomicBool::new(false),
            running_deploys: Mutex::new(HashMap::new()),
            cli_features: Mutex::new(HashMap::new()),
            google_token: google_cloud::TokenCache::default(),
            google_sign_in_cancel: google_cloud::SignInCancel::default(),
            runtime_asked: Mutex::new(HashSet::new()),
            server: config.server,
        }
    }

    /// How this server publishes (Graphrt Studio), `None` in the desktop app.
    pub fn server(&self) -> Option<&server::ServerDeploy> {
        self.server.as_ref()
    }

    /// The deployment name of a new deployment of `agent` (with the team prefix in Studio).
    fn new_deployment_name(&self, agent: &Agent, environment: DeployEnvironment) -> String {
        let base = deployment_name_for(agent);
        match &self.server {
            Some(server) => server.deployment_name_ending(&base, environment.name_suffix()),
            None => format!("{base}{}", environment.name_suffix()),
        }
    }

    /// Tests: a signed-in Google account with a fresh access token (no network; used by the
    /// Unix-only fake-CLI tests).
    #[cfg(all(test, unix))]
    pub(crate) async fn sign_in_google_for_test(&self, email: &str, access_token: &str) {
        let sign_in = GoogleSignIn::new("1//test-refresh".into(), Some(email.into()));
        self.save_google_sign_in(&sign_in).unwrap();
        self.google_token.set(Some(google_cloud::CachedToken::for_test(access_token, Duration::from_secs(3000)))).await;
    }

    /// Tests: publish as a Graphrt Studio server does.
    #[cfg(all(test, unix))]
    pub(crate) fn with_server_deploy(mut self, server: server::ServerDeploy) -> Self {
        self.server = Some(server);
        self
    }

    /// Tests: run this executable as `graphrt` (the fake CLIs are shell scripts, so Unix only).
    #[cfg(all(test, unix))]
    pub(crate) fn with_cli_executable(mut self, executable: PathBuf) -> Self {
        self.cli_override = Some(executable);
        self
    }

    /// Tests: Secrets Manager answers at this address.
    #[cfg(all(test, unix, feature = "phone-access"))]
    pub(crate) fn with_secrets_endpoint(mut self, endpoint: String) -> Self {
        self.secrets_endpoint = Some(endpoint);
        self
    }

    fn secrets_endpoint(&self) -> Option<String> {
        self.secrets_endpoint
            .clone()
            .or_else(|| std::env::var(secrets_manager::ENDPOINT_ENV).ok())
            .filter(|value| !value.is_empty())
    }

    // ---- graphrt tools ----

    fn installed_cli(&self) -> Option<PathBuf> {
        if let Some(path) = &self.cli_override {
            return Some(path.clone());
        }
        let version = cli_release::GRAPHRT_CLI_VERSION?;
        let path = cli_release::installed_executable(&self.runtime_dir, version);
        path.is_file().then_some(path)
    }

    /// Whether the installed graphrt tools know the flags of the chat page and the phone page
    /// (asked once per executable with `graphrt deploy --help`).
    fn cli_knows_online_features(&self) -> bool {
        self.cli_abilities().online_features
    }

    /// What the installed graphrt tools can put online (asked once per executable; an answer
    /// that could not be read is asked again after [`UNREAD_ABILITIES_TTL`], so one hiccup is
    /// neither taken as older tools for good nor asked on every call of one check).
    fn cli_abilities(&self) -> cli::CliAbilities {
        let Some(executable) = self.installed_cli() else {
            return cli::CliAbilities { not_installed: true, ..cli::CliAbilities::default() };
        };
        let cached = self.cli_features.lock().ok().and_then(|cache| cache.get(&executable).cloned());
        if let Some((known, asked)) = cached {
            if !known.capabilities_unread || asked.elapsed() < UNREAD_ABILITIES_TTL {
                return known;
            }
        }
        let abilities = cli::abilities(&executable);
        if let Ok(mut cache) = self.cli_features.lock() {
            cache.insert(executable, (abilities.clone(), std::time::Instant::now()));
        }
        abilities
    }

    /// What the graphrt tools can put online, for choosing a provider and for the form of an
    /// agent file: asked from the installed tools, or (before they are downloaded) told from the
    /// pinned release, which is also the server the own server instructions name.
    fn provider_abilities(&self) -> cli::CliAbilities {
        if self.installed_cli().is_some() {
            return self.cli_abilities();
        }
        let pinned_is_newer =
            cli_release::GRAPHRT_CLI_VERSION.is_some_and(|version| release_at_least(version, FIRST_CLOUD_RUN_RELEASE));
        cli::CliAbilities {
            // graphrt 0.6.4 brings both Cloud Run and Lambda direct deploys.
            cloud_run: pinned_is_newer,
            lambda: pinned_is_newer,
            // 0.6.4 gives Lambda deployments a store (an S3 bucket).
            lambda_store: pinned_is_newer,
            host_openai_embedder: cli_release::GRAPHRT_CLI_VERSION
                .is_some_and(|version| release_at_least(version, FIRST_HOST_EMBEDDERS_RELEASE)),
            ..cli::CliAbilities::default()
        }
    }

    /// Whether agents can be put online with `provider` with these graphrt tools.
    pub fn can_deploy_with(&self, provider: DeployProvider) -> bool {
        provider.can_deploy(self.provider_abilities())
    }

    /// Whether the installed graphrt tools can put a chatbot online with WhatsApp Business.
    pub fn cli_knows_channels(&self) -> bool {
        self.cli_abilities().channels
    }

    /// The chatbots whose online copy answers on WhatsApp Business: put online with it on,
    /// and not failed.
    pub fn whatsapp_online_agents(&self) -> Vec<String> {
        let agents = self.db.agents_with_setting(ONLINE_FEATURES_KEY).unwrap_or_default();
        agents
            .into_iter()
            .filter(|agent_id| self.online_features(agent_id).is_ok_and(|features| features.whatsapp))
            .filter(|agent_id| {
                self.db.get_deployment(agent_id).ok().flatten().is_some_and(|record| {
                    record.url.is_some()
                        && !matches!(record.status, DeploymentStatus::Failed | DeploymentStatus::Deploying)
                })
            })
            .collect()
    }

    /// The chatbots whose online copy answers in Slack: put online with it on, and not failed.
    pub fn slack_online_agents(&self) -> Vec<String> {
        let agents = self.db.agents_with_setting(ONLINE_FEATURES_KEY).unwrap_or_default();
        agents
            .into_iter()
            .filter(|agent_id| self.online_features(agent_id).is_ok_and(|features| features.slack))
            .filter(|agent_id| {
                self.db.get_deployment(agent_id).ok().flatten().is_some_and(|record| {
                    record.url.is_some()
                        && !matches!(record.status, DeploymentStatus::Failed | DeploymentStatus::Deploying)
                })
            })
            .collect()
    }

    /// Whether the installed graphrt tools can run an agent on a schedule on AWS Lambda.
    pub fn cli_knows_schedules(&self) -> bool {
        self.cli_abilities().schedules
    }

    /// The chatbots whose online copy answers in Microsoft Teams: put online with it on,
    /// and not failed.
    pub fn teams_online_agents(&self) -> Vec<String> {
        let agents = self.db.agents_with_setting(ONLINE_FEATURES_KEY).unwrap_or_default();
        agents
            .into_iter()
            .filter(|agent_id| self.online_features(agent_id).is_ok_and(|features| features.teams))
            .filter(|agent_id| {
                self.db.get_deployment(agent_id).ok().flatten().is_some_and(|record| {
                    record.url.is_some()
                        && !matches!(record.status, DeploymentStatus::Failed | DeploymentStatus::Deploying)
                })
            })
            .collect()
    }

    /// The address and access key of the online copy of `agent_id`, for the Inbox to show
    /// its WhatsApp Business chats.
    ///
    /// # Errors
    /// `NotFound` / `InvalidInput` when the agent is not online; `MissingCredentials`
    /// without its access key.
    pub fn online_access(&self, agent_id: &str) -> AppResult<(String, String)> {
        self.target_access(&OnlineTarget::Agent { agent_id: agent_id.to_owned() })
    }

    pub fn cli_info(&self) -> CliInfo {
        let archive = cli_release::archive_for_this_computer();
        let status = if self.installed_cli().is_some() {
            CliStatus::Installed
        } else if archive.is_none() {
            CliStatus::NotAvailable
        } else if self.installing.load(std::sync::atomic::Ordering::SeqCst) {
            CliStatus::Installing
        } else {
            CliStatus::NotInstalled
        };
        CliInfo {
            status,
            version: cli_release::GRAPHRT_CLI_VERSION.map(str::to_owned),
            download_size_bytes: archive.map(|archive| archive.size_bytes),
            online_features: self.cli_knows_online_features(),
        }
    }

    /// Downloads, verifies and installs the pinned graphrt tools. Only for an explicit OK.
    ///
    /// # Errors
    /// `InvalidInput` when no release is pinned ("not available yet") or the download is not
    /// the pinned one; `Internal` when offline.
    pub async fn install_cli(&self) -> AppResult<CliInfo> {
        let _exclusive = self.install_lock.lock().await;
        if self.installed_cli().is_some() {
            return Ok(self.cli_info());
        }
        let (Some(version), Some(archive)) =
            (cli_release::GRAPHRT_CLI_VERSION, cli_release::archive_for_this_computer())
        else {
            return Err(AppError::InvalidInput(NOT_AVAILABLE_MESSAGE.into()));
        };
        let url = cli_release::download_url(version, archive);
        if !cli_release::is_allowed_download_url(&url) {
            return Err(AppError::InvalidInput(format!("refused to download the graphrt tools from {url}")));
        }
        let downloader = self
            .downloader
            .clone()
            .ok_or_else(|| AppError::Internal("the graphrt tools cannot be downloaded here".into()))?;
        self.installing.store(true, std::sync::atomic::Ordering::SeqCst);
        let result = async {
            let bytes = downloader.fetch(&url, cli_release::MAX_ARCHIVE_BYTES, CLI_DOWNLOAD_TIMEOUT, None).await?;
            let runtime_dir = self.runtime_dir.clone();
            let archive = *archive;
            tokio::task::spawn_blocking(move || {
                cli_release::install_from_archive(&runtime_dir, &bytes, version, &archive, &check_cli_runs)
            })
            .await
            .map_err(|error| AppError::Internal(format!("the install task stopped: {error}")))?
        }
        .await;
        self.installing.store(false, std::sync::atomic::Ordering::SeqCst);
        let executable = result?;
        log::info!("installed the graphrt tools {version} at {}", executable.display());
        Ok(self.cli_info())
    }

    fn require_cli(&self) -> AppResult<PathBuf> {
        self.installed_cli().ok_or_else(|| {
            if cli_release::archive_for_this_computer().is_none() {
                AppError::InvalidInput(NOT_AVAILABLE_MESSAGE.into())
            } else {
                AppError::InvalidInput("Download the graphrt tools first (Review › Allow download)".into())
            }
        })
    }

    // ---- online accounts ----

    fn account_secret_name(provider: DeployProvider) -> String {
        format!("account:{}", provider.key())
    }

    fn account_summary(&self, provider: DeployProvider) -> AppResult<Option<String>> {
        self.db.get_setting(&format!("{ACCOUNT_SUMMARY_SETTING_PREFIX}{}", provider.key()))
    }

    pub fn list_accounts(&self) -> AppResult<Vec<DeployAccount>> {
        let deployments = self.db.list_deployments()?;
        let agent_names: HashMap<String, String> =
            self.db.list_agents()?.into_iter().map(|agent| (agent.id, agent.name)).collect();
        ALL_DEPLOY_PROVIDERS
            .into_iter()
            .map(|provider| {
                let summary = self.account_summary(provider)?;
                Ok(DeployAccount {
                    provider,
                    display_name: provider.display_name().to_owned(),
                    connected: summary.is_some(),
                    summary,
                    can_deploy: self.can_deploy_with(provider),
                    used_by_agents: deployments
                        .iter()
                        .filter(|deployment| deployment.provider == provider)
                        .filter_map(|deployment| agent_names.get(&deployment.agent_id).cloned())
                        .collect(),
                })
            })
            .collect()
    }

    /// Checks and saves an account; Fly.io keys are also checked with Fly.io (read-only).
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence when the details are not usable.
    pub async fn connect_account(&self, input: &DeployAccountInput) -> AppResult<DeployAccount> {
        let mut checked = providers::check_account(input)?;
        if let DeployAccountInput::Fly { access_token } = input {
            http::check_fly_token_online(self.http.as_ref(), access_token.trim()).await?;
        }
        if checked.provider == DeployProvider::Aws {
            let keys: aws::AwsKeys = serde_json::from_str(&checked.secret_json)?;
            let caller = aws::check_keys_online(&keys).await?;
            checked.summary = format!("{} · account {} · {}", checked.summary, caller.account, caller.identity());
        }
        self.save_account(&checked)?;
        log::info!("connected the {} online account", checked.provider.display_name());
        self.list_accounts()?
            .into_iter()
            .find(|account| account.provider == checked.provider)
            .ok_or_else(|| AppError::Internal("the account was not saved".into()))
    }

    /// Connects Google Cloud with a service account key (Graphrt Studio, where nobody can sign in
    /// with a browser on the server): the file is checked, a token is asked for once to prove Google
    /// accepts it, and the key is kept sealed.
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence when the file or Google refuses it.
    pub async fn connect_google_service_account(&self, key_file: &str) -> AppResult<DeployAccount> {
        let key = google_service_account::ServiceAccountKey::from_key_file(key_file)?;
        self.google_token.set(None).await;
        self.google_token.service_account_token(self.http.as_ref(), &key).await?;
        let checked = providers::CheckedAccount {
            provider: DeployProvider::GoogleCloud,
            secret_json: serde_json::to_string(&key)?,
            summary: key.summary(),
        };
        self.save_account(&checked)?;
        log::info!("connected the Google Cloud service account");
        self.list_accounts()?
            .into_iter()
            .find(|account| account.provider == DeployProvider::GoogleCloud)
            .ok_or_else(|| AppError::Internal("the account was not saved".into()))
    }

    /// Connects the team's Fly.io account for agents that stay running (Graphrt Studio): the
    /// access key is checked with Fly.io and kept in the credential store, and `org` is the
    /// organization the apps are made in (empty: the personal one).
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence when the key or the organization cannot be used.
    pub async fn connect_fly(&self, access_token: &str, org: Option<&str>) -> AppResult<DeployAccount> {
        let org = checked_fly_org(org)?;
        let account = self.connect_account(&DeployAccountInput::Fly { access_token: access_token.to_owned() }).await?;
        match &org {
            Some(org) => self.db.set_setting(FLY_ORG_SETTING_KEY, org)?,
            None => {
                self.db.lock()?.execute("DELETE FROM settings WHERE key = ?1", [FLY_ORG_SETTING_KEY]).map(|_| ())?
            }
        }
        Ok(account)
    }

    /// The Fly.io organization new apps are made in; `None` is graphrt's default, the personal one.
    ///
    /// # Errors
    /// Storage errors.
    pub fn fly_org(&self) -> AppResult<Option<String>> {
        self.db.get_setting(FLY_ORG_SETTING_KEY)
    }

    /// The Fly.io account as people see it: whether a key is saved, and its organization.
    ///
    /// # Errors
    /// Storage errors.
    pub fn fly_account(&self) -> AppResult<Option<(String, Option<String>)>> {
        Ok(self.account_summary(DeployProvider::Fly)?.map(|summary| (summary, self.fly_org().ok().flatten())))
    }

    fn save_account(&self, checked: &providers::CheckedAccount) -> AppResult<()> {
        self.credentials.set_deploy_secret(&Self::account_secret_name(checked.provider), &checked.secret_json)?;
        self.db.set_setting(&format!("{ACCOUNT_SUMMARY_SETTING_PREFIX}{}", checked.provider.key()), &checked.summary)
    }

    /// The AWS profiles of this computer (`~/.aws`), never their keys.
    pub fn aws_profiles(&self) -> Vec<aws::AwsProfile> {
        aws::local_profiles()
    }

    /// Connects AWS with the access key of a profile of this computer: checked with AWS, then
    /// copied into the keychain (later changes of `~/.aws` do not touch it).
    ///
    /// # Errors
    /// `InvalidInput` when the profile has no access key or AWS refuses it.
    pub async fn connect_aws_profile(&self, profile: &str) -> AppResult<DeployAccount> {
        let keys = aws::local_profile_keys(profile.trim())?;
        let caller = aws::check_keys_online(&keys).await?;
        let checked = providers::CheckedAccount {
            provider: DeployProvider::Aws,
            secret_json: serde_json::to_string(&keys)?,
            summary: format!("Profile {} · account {} · {}", profile.trim(), caller.account, caller.identity()),
        };
        self.save_account(&checked)?;
        log::info!("connected AWS with a profile of this computer");
        self.list_accounts()?
            .into_iter()
            .find(|account| account.provider == DeployProvider::Aws)
            .ok_or_else(|| AppError::Internal("the account was not saved".into()))
    }

    /// Forgets the account's key (a Google sign in is also revoked at Google). Agents already
    /// online stay online.
    pub async fn disconnect_account(&self, provider: DeployProvider) -> AppResult<()> {
        if provider == DeployProvider::GoogleCloud {
            let stored = self.credentials.read_deploy_secret(&Self::account_secret_name(provider))?;
            if let Some(sign_in) = stored.as_deref().and_then(GoogleSignIn::from_stored) {
                google_cloud::revoke(self.http.as_ref(), &sign_in.refresh_token).await;
            }
            self.google_token.set(None).await;
        }
        self.credentials.delete_deploy_secret(&Self::account_secret_name(provider))?;
        let key = format!("{ACCOUNT_SUMMARY_SETTING_PREFIX}{}", provider.key());
        self.db.lock()?.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    /// "Sign in with Google": the browser sign in, then the refresh token goes to the keychain.
    ///
    /// # Errors
    /// `InvalidInput` when this build cannot sign in to Google, or the person cancelled.
    pub async fn sign_in_google_cloud(
        &self,
        open_browser: &(dyn Fn(&str) -> Result<(), String> + Send + Sync),
    ) -> AppResult<DeployAccount> {
        let (sign_in, token) = google_cloud::sign_in(
            self.http.as_ref(),
            open_browser,
            google_cloud::SIGN_IN_TIMEOUT,
            &self.google_sign_in_cancel,
        )
        .await?;
        self.save_google_sign_in(&sign_in)?;
        self.google_token.set(Some(token)).await;
        log::info!("signed in to Google Cloud");
        self.list_accounts()?
            .into_iter()
            .find(|account| account.provider == DeployProvider::GoogleCloud)
            .ok_or_else(|| AppError::Internal("the account was not saved".into()))
    }

    /// "Cancel" in the sign-in dialog: stops waiting for the browser and closes the callback port.
    pub fn cancel_google_cloud_sign_in(&self) {
        self.google_sign_in_cancel.cancel();
        log::info!("Google Cloud sign in cancelled");
    }

    fn save_google_sign_in(&self, sign_in: &GoogleSignIn) -> AppResult<()> {
        let provider = DeployProvider::GoogleCloud;
        self.credentials.set_deploy_secret(&Self::account_secret_name(provider), &serde_json::to_string(sign_in)?)?;
        self.db.set_setting(&format!("{ACCOUNT_SUMMARY_SETTING_PREFIX}{}", provider.key()), &sign_in.summary())
    }

    /// The saved Google sign in; "sign in again" when there is none (or an old key file).
    fn google_sign_in(&self) -> AppResult<GoogleSignIn> {
        let stored = self.credentials.read_deploy_secret(&Self::account_secret_name(DeployProvider::GoogleCloud))?;
        stored
            .as_deref()
            .and_then(GoogleSignIn::from_stored)
            .ok_or_else(|| google_cloud::sign_in_again_error("no Google sign in is saved"))
    }

    /// A fresh access token of the signed-in Google account.
    async fn google_access_token(&self) -> AppResult<String> {
        let stored = self.credentials.read_deploy_secret(&Self::account_secret_name(DeployProvider::GoogleCloud))?;
        if let Some(key) = stored.as_deref().and_then(google_service_account::ServiceAccountKey::from_stored) {
            return self.google_token.service_account_token(self.http.as_ref(), &key).await;
        }
        let sign_in = self.google_sign_in()?;
        self.google_token.access_token(self.http.as_ref(), &sign_in).await
    }

    /// The signed-in account's active projects, billing on first.
    ///
    /// # Errors
    /// "Sign in again" when the sign in is gone; `Internal` when Google cannot be read.
    pub async fn google_cloud_projects(&self) -> AppResult<Vec<GoogleProject>> {
        let token = self.google_access_token().await?;
        google_cloud::list_projects(self.http.as_ref(), &token).await
    }

    /// The environment variables carrying a provider's credential to the graphrt process.
    async fn provider_environment(&self, provider: DeployProvider) -> AppResult<Vec<(String, String)>> {
        if provider == DeployProvider::GoogleCloud {
            // Always a token of the person who signed in here, never another gcloud account.
            let token = self.google_access_token().await?;
            return Ok(vec![(google_cloud::ACCESS_TOKEN_ENV.to_owned(), token)]);
        }
        if let (DeployProvider::Aws, Some(server)) = (provider, &self.server) {
            // The server's own role (ECS task role), found by the CLI; no key is stored.
            return Ok(server.environment(|name| std::env::var(name).ok()));
        }
        if provider == DeployProvider::Aws {
            let stored = self.credentials.read_deploy_secret(&Self::account_secret_name(provider))?;
            let keys = stored.as_deref().and_then(|stored| serde_json::from_str::<aws::AwsKeys>(stored).ok());
            return keys.map(|keys| keys.environment()).ok_or_else(|| {
                AppError::DeployFailed(Box::new(aws::problem_for(
                    Some("missing_credentials"),
                    "no AWS key is saved",
                    None,
                )))
            });
        }
        let stored = self.credentials.read_deploy_secret(&Self::account_secret_name(provider))?.ok_or_else(|| {
            AppError::MissingCredentials(format!(
                "your {} account (connect it in Online accounts)",
                provider.display_name()
            ))
        })?;
        let credential: serde_json::Value = serde_json::from_str(&stored)?;
        match provider {
            DeployProvider::Fly => {
                let token = credential.get("token").and_then(serde_json::Value::as_str).unwrap_or_default();
                Ok(vec![(cli::FLY_TOKEN_ENV.to_owned(), token.to_owned())])
            }
            other => Err(AppError::InvalidInput(format!(
                "Putting agents online with {} is coming soon",
                other.display_name()
            ))),
        }
    }

    // ---- compatibility, review ----

    fn plugin_settings(requirements: &[PluginRequirement]) -> Vec<PluginSettings> {
        requirements
            .iter()
            .filter(|requirement| !requirement.needs_browser && !requirement.needs_session)
            .map(|requirement| PluginSettings {
                name: requirement.name.clone(),
                display_name: requirement.display_name.clone(),
                variables: requirement.permissions.env.clone(),
            })
            .collect()
    }

    /// The keys the online copy needs: the agent's and its helper agents' (they run in the
    /// same online copy and read the same secrets).
    /// The credential name of the value `env_name` has of its own in `environment`.
    fn environment_secret_name(agent_id: &str, environment: DeployEnvironment, env_name: &str) -> String {
        format!("secret:{agent_id}:{}:{}", environment.key(), env_name.to_ascii_lowercase())
    }

    /// The value `env_name` has of its own in `environment`, if one was set there. Reading
    /// fails soft: a keychain that cannot be read means "not set", and the deploy then uses the
    /// team's saved key (or refuses when there is none).
    fn environment_secret(&self, agent_id: &str, environment: DeployEnvironment, env_name: &str) -> Option<String> {
        match self.credentials.read_deploy_secret(&Self::environment_secret_name(agent_id, environment, env_name)) {
            Ok(value) => value.filter(|value| !value.is_empty()),
            Err(error) => {
                log::warn!(
                    "could not read the {} value of {env_name} for agent {agent_id}: {error}",
                    environment.key()
                );
                None
            }
        }
    }

    fn keys_for(&self, agent: &Agent, requirements: &[PluginRequirement]) -> AppResult<Vec<KeyToCopy>> {
        let online = self.online_agent(agent)?;
        let mut summary = crate::flow::summarize_flow(&online.flow_yaml)?;
        // The backup models that go online answer with their own provider's key.
        for provider in crate::model_fallbacks::fallback_providers(&online.flow_yaml)? {
            if !summary.model_providers.contains(&provider) {
                summary.model_providers.push(provider);
            }
        }
        // Knowledge embedded with Azure OpenAI is searched with the server's Azure OpenAI resource.
        let azure = crate::credentials::ModelProvider::AzureOpenai.registry_name().to_owned();
        if crate::knowledge::bundle::uses_azure_openai_embeddings(&self.db, &online)?
            && !summary.model_providers.contains(&azure)
        {
            summary.model_providers.push(azure);
        }
        // Knowledge embedded with OpenAI is searched with the server's OpenAI key.
        let openai = "openai".to_owned();
        if crate::knowledge::bundle::uses_openai_embeddings(&self.db, &online)?
            && !summary.model_providers.contains(&openai)
        {
            summary.model_providers.push(openai);
        }
        // A helper the agent file cannot carry is named by the check and refused by the deploy;
        // it brings no keys.
        let (helpers, _) = self.helpers_or_problem(&online)?;
        for helper in helpers {
            let helper_summary = crate::flow::summarize_flow(&helper.flow_yaml)?;
            let helper_fallbacks = crate::model_fallbacks::fallback_providers(&helper.flow_yaml)?;
            for provider in helper_summary.model_providers.into_iter().chain(helper_fallbacks) {
                if !summary.model_providers.contains(&provider) {
                    summary.model_providers.push(provider);
                }
            }
            for variable in helper_summary.env {
                if !summary.env.iter().any(|known| known.name == variable.name) {
                    summary.env.push(variable);
                }
            }
        }
        let mut keys = plan::keys_to_copy(
            &self.credentials,
            &summary.model_providers,
            &summary.env,
            &Self::plugin_settings(requirements),
            crate::azure_openai::load(&self.db).as_ref(),
            crate::bedrock::load(&self.db).as_ref(),
        )?;
        // Graphrt Credit goes with the team's router token and the member who publishes, when it can go online.
        let graphrt = crate::credentials::ModelProvider::Graphrt.registry_name();
        if summary.model_providers.iter().any(|provider| provider == graphrt) {
            if let Some(credit) = self.graphrt_credit_online(online_support(&self.cli_abilities()))? {
                keys.extend(plan::credit_keys_to_copy(&credit));
            }
        }
        Ok(keys)
    }

    /// Graphrt Credit for the online copy when the tools build its provider and this host can give it.
    fn graphrt_credit_online(&self, online: OnlineSupport) -> AppResult<Option<crate::graphrt_credit::OnlineCredit>> {
        if !online.graphrt_credit {
            return Ok(None);
        }
        crate::graphrt_credit::online_credit(&self.db, &self.credentials)
    }

    /// Asks the Graphrt router for the prices of the Graphrt Credit models the online copy of `agent` (and its
    /// helpers) use, so a spending limit per run counts them online. Nothing to ask when Graphrt Credit cannot go
    /// online. A router that does not answer leaves them unpriced: the check then says so and blocks the deploy.
    pub async fn refresh_graphrt_credit_prices(&self, agent: &Agent) -> AppResult<()> {
        if self.graphrt_credit_online(online_support(&self.cli_abilities()))?.is_none() {
            return Ok(());
        }
        let online = self.online_agent(agent)?;
        let (helpers, _) = self.helpers_or_problem(&online)?;
        let flows: Vec<String> =
            std::iter::once(online.flow_yaml).chain(helpers.into_iter().map(|helper| helper.flow_yaml)).collect();
        crate::cost::router::remember_router_prices_for(&self.db, &self.credentials, &flows).await
    }

    /// The checklist for the agent. `whatsapp_cloud_available`: the WhatsApp Business plugin is known.
    pub fn check_compatibility(
        &self,
        agent: &Agent,
        requirements: &[PluginRequirement],
        whatsapp_cloud_available: bool,
    ) -> AppResult<CompatibilityReport> {
        let (online_copy, fallbacks_left_here, fitted) = self.online_agent_fitted(agent)?;
        let (settings_fitted_online, steps_failing_online) = self.settings_fitted_online(&online_copy, fitted);
        let summary = crate::flow::summarize_flow(&online_copy.flow_yaml)?;
        let (helpers, helpers_problem) = self.helpers_or_problem(&online_copy)?;
        // Asked once: an unread answer is asked again later, and one check tells one answer.
        let cli_abilities = self.cli_abilities();
        let online = online_support(&cli_abilities);
        let graphrt_credit_online = self.graphrt_credit_online(online)?.is_some();
        // Helpers run in the same online copy: their models must run there too.
        let mut helper_local_models = Vec::new();
        for helper in &helpers {
            for provider in crate::flow::summarize_flow(&helper.flow_yaml)?.model_providers {
                if compatibility::model_stays_here(&provider, graphrt_credit_online) {
                    helper_local_models.push((helper.name.clone(), provider));
                }
            }
        }
        let keys = self.keys_for(agent, requirements)?;
        let mut connected_api_providers = Vec::new();
        if let Ok(choice) = crate::credentials::default_model(&self.credentials, &self.db) {
            // Graphrt Credit stays here: its token cannot go online (see `is_local_model_provider`).
            if choice.provider.uses_api_key() && choice.provider != crate::credentials::ModelProvider::Graphrt {
                connected_api_providers.push(choice.provider);
            }
        }
        for provider in crate::credentials::KEYED_PROVIDERS {
            if !connected_api_providers.contains(&provider)
                && self.credentials.read_provider_key_for_deploy(provider)?.is_some()
            {
                connected_api_providers.push(provider);
            }
        }
        // Azure OpenAI is a switch target only where the online copy can build it.
        let azure = crate::credentials::ModelProvider::AzureOpenai;
        if online.azure_openai
            && !connected_api_providers.contains(&azure)
            && crate::credentials::is_provider_ready(&self.credentials, &self.db, azure)?
        {
            connected_api_providers.push(azure);
        }
        // ... and not at all where it cannot (nor DeepSeek where the tools read no DeepSeek key).
        if !online.azure_openai {
            connected_api_providers.retain(|provider| *provider != azure);
        }
        if !online.deepseek {
            connected_api_providers.retain(|provider| *provider != crate::credentials::ModelProvider::Deepseek);
        }
        // Amazon Bedrock likewise: a switch target only where the online copy builds it.
        let bedrock = crate::credentials::ModelProvider::Bedrock;
        if online.bedrock
            && !connected_api_providers.contains(&bedrock)
            && crate::credentials::is_provider_ready(&self.credentials, &self.db, bedrock)?
        {
            connected_api_providers.push(bedrock);
        }
        if !online.bedrock {
            connected_api_providers.retain(|provider| *provider != bedrock);
        }
        let facts = CompatibilityFacts {
            model_providers: summary.model_providers.clone(),
            plugins: requirements
                .iter()
                .map(|requirement| PluginFacts {
                    name: requirement.name.clone(),
                    display_name: requirement.display_name.clone(),
                    needs_browser: requirement.needs_browser,
                    needs_session: requirement.needs_session,
                })
                .collect(),
            uses_knowledge: summary.steps.iter().any(|step| step.node_type == "knowledge-retrieval"),
            config_files: config_files_of(&online_copy, &helpers),
            keys: keys
                .iter()
                // Keys of providers being switched away from are not needed; local providers have none.
                .map(|key| KeyFacts { friendly_name: key.friendly_name.clone(), is_saved: key.is_saved })
                .collect(),
            connected_api_providers,
            whatsapp_cloud_available,
            abilities: abilities_in_use(
                &self.db,
                &agent.id,
                &online_copy.flow_yaml,
                remembers_with(&online_copy, &helpers),
            )?,
            online,
            helpers_with_knowledge: self.helpers_with_knowledge(&helpers)?,
            helpers_problem,
            helper_local_models,
            unpriced_models: self.unpriced_models(agent, &online_copy, &helpers, online)?,
            uses_azure_openai: self
                .uses_model_provider(&online_copy, crate::credentials::ModelProvider::AzureOpenai)?,
            uses_deepseek: self.uses_model_provider(&online_copy, crate::credentials::ModelProvider::Deepseek)?,
            uses_bedrock: self.uses_model_provider(&online_copy, crate::credentials::ModelProvider::Bedrock)?,
            bedrock_backups_online: self.has_backup_on(&online_copy, crate::credentials::ModelProvider::Bedrock)?,
            uses_azure_openai_embeddings: crate::knowledge::bundle::uses_azure_openai_embeddings(
                &self.db,
                &online_copy,
            )?,
            fallbacks_left_here: fallbacks_left_here.iter().map(crate::model_fallbacks::Fallback::label).collect(),
            settings_fitted_online,
            steps_failing_online,
            graphrt_credit_online,
        };
        Ok(compatibility::check_compatibility(&facts))
    }

    /// The names of the `helpers` that use knowledge.
    fn helpers_with_knowledge(&self, helpers: &[Agent]) -> AppResult<Vec<String>> {
        let mut names = Vec::new();
        for helper in helpers {
            if crate::knowledge::bundle::uses_knowledge(&self.db, helper)? {
                names.push(helper.name.clone());
            }
        }
        Ok(names)
    }

    /// With a money limit that can go online: the paid models of the agent and its helpers that
    /// have no price (the limit cannot count them, so it stays here). Empty otherwise.
    fn unpriced_models(
        &self,
        agent: &Agent,
        online_copy: &Agent,
        helpers: &[Agent],
        online: OnlineSupport,
    ) -> AppResult<Vec<String>> {
        let limit = match crate::engine::spending::load(&self.db, &agent.id) {
            Ok(limit) => limit,
            // An unreadable limit blocks the check on its own (`ability:spending-unreadable`);
            // it has no models to name.
            Err(AppError::Serialization(_)) => return Ok(Vec::new()),
            Err(other) => return Err(other),
        };
        if limit.max_cost_micros.is_none() || !online.money_limit_goes() {
            return Ok(Vec::new());
        }
        let flows: Vec<&str> =
            std::iter::once(online_copy).chain(helpers).map(|agent| agent.flow_yaml.as_str()).collect();
        agent_file::unpriced_models(&flows)
    }

    /// The helpers the agent file of `online` carries, or, when it cannot carry them (one was
    /// deleted or paused, one asks the agent back, too many), none and why: the check names
    /// that and the deploy refuses it. Other errors (the database) are errors.
    fn helpers_or_problem(&self, online: &Agent) -> AppResult<(Vec<Agent>, Option<String>)> {
        match self.bundled_helpers(online) {
            Ok(helpers) => Ok((helpers, None)),
            // The sentence alone: the check shows it to people.
            Err(AppError::NotFound(problem) | AppError::InvalidInput(problem)) => Ok((Vec::new(), Some(problem))),
            Err(other) => Err(other),
        }
    }

    /// The workflows of the helpers `agent`'s online copy carries, for the plugins they need
    /// (none when the helpers cannot go: the check says why).
    ///
    /// # Errors
    /// The agent's workflow cannot be read, or the database fails.
    pub fn helper_flows(&self, agent: &Agent) -> AppResult<Vec<String>> {
        let online = self.online_agent(agent)?;
        let (helpers, _) = self.helpers_or_problem(&online)?;
        Ok(helpers.into_iter().map(|helper| helper.flow_yaml).collect())
    }

    /// Applies a model switch (a new agent version, undoable from History).
    ///
    /// # Errors
    /// `InvalidInput` for fixes that are not applied here (WhatsApp goes through the builder).
    pub fn apply_model_fix(&self, agent_id: &str, fix: &CompatibilityFix) -> AppResult<Agent> {
        let CompatibilityFix::SwitchModel { from_provider, to_provider, to_provider_name } = fix else {
            return Err(AppError::InvalidInput("this fix is made in the builder chat".into()));
        };
        let model_name = crate::credentials::recommended_model(&self.db, *to_provider)
            .or_else(|| {
                crate::credentials::default_model(&self.credentials, &self.db)
                    .ok()
                    .filter(|choice| choice.provider == *to_provider)
                    .map(|choice| choice.name)
            })
            .ok_or_else(|| AppError::InvalidInput(format!("{to_provider_name} has no model to switch to")))?;
        let agent = self.db.get_agent(agent_id)?;
        let (flow_yaml, changed) =
            fixes::switch_model_provider(&agent.flow_yaml, from_provider, to_provider.registry_name(), &model_name)?;
        crate::flow::summarize_flow(&flow_yaml)?;
        let summary = format!("Switched {changed} AI step(s) to {to_provider_name} so it can run online");
        self.db.update_agent_flow(agent_id, &flow_yaml, &summary)
    }

    pub fn review(
        &self,
        agent: &Agent,
        requirements: &[PluginRequirement],
        provider: DeployProvider,
    ) -> AppResult<DeployReview> {
        self.review_in(agent, requirements, provider, DeployEnvironment::Prod)
    }

    /// [`Self::review`] for the deployment in `environment`.
    pub fn review_in(
        &self,
        agent: &Agent,
        requirements: &[PluginRequirement],
        provider: DeployProvider,
        environment: DeployEnvironment,
    ) -> AppResult<DeployReview> {
        let existing = self.db.get_deployment_in(&agent.id, environment)?;
        let deployment_name = existing
            .as_ref()
            .map_or_else(|| self.new_deployment_name(agent, environment), |record| record.deployment_name.clone());
        let expected_address = existing
            .as_ref()
            .filter(|record| record.provider == provider)
            .and_then(|record| record.url.clone())
            .unwrap_or_else(|| expected_address(provider, &deployment_name))
            .trim_start_matches("https://")
            .to_owned();
        Ok(DeployReview {
            provider,
            provider_connected: self.account_summary(provider)?.is_some(),
            can_deploy: self.can_deploy_with(provider),
            deployment_name,
            expected_address,
            keys: self.keys_for(agent, requirements)?.iter().map(KeyToCopy::view).collect(),
            cli: self.cli_info(),
            mode: existing.as_ref().map_or(DeployMode::ScaleToZero, |record| record.mode),
            area: existing
                .as_ref()
                .and_then(|record| record.region.as_deref())
                .and_then(ServerArea::from_fly_region)
                .unwrap_or(ServerArea::Us),
            image: self.deploy_image(&agent.id)?,
            features: self.next_features(&agent.id)?,
            cloud_place: existing
                .as_ref()
                .filter(|record| record.provider == DeployProvider::GoogleCloud)
                .and_then(|record| self.cloud_place(record)),
            region: existing
                .as_ref()
                .filter(|record| record.provider == DeployProvider::Aws)
                .and_then(|record| record.region.clone()),
            store_features: self.has_store(provider),
            goes_with: self.goes_with(agent, provider)?,
            image_needs: self.image_needs(agent, provider)?,
        })
    }

    /// `InvalidInput` in plain words when `image` (`None`: graphrt's own) is too old for what the
    /// agent file of `agent` carries.
    fn refuse_image_too_old(&self, agent: &Agent, provider: DeployProvider, image: Option<&str>) -> AppResult<()> {
        if image.is_none() {
            return Ok(());
        }
        let needs = self.image_needs(agent, provider)?;
        match (image_support(image, &needs), needs.version.as_deref()) {
            (ImageSupport::TooOld { version }, Some(needed)) => Err(AppError::InvalidInput(format!(
                "This server image runs graphrt {version}, which is too old for {}. This agent needs graphrt {needed} \
                 or newer. Leave Server image (Advanced) empty to use graphrt's own image.",
                image_feature_words(&needs.features)
            ))),
            _ => Ok(()),
        }
    }

    /// What of `agent` a server image must run on `provider`: the abilities its agent file
    /// carries that need the graphrt the downloaded tools write it for.
    fn image_needs(&self, agent: &Agent, provider: DeployProvider) -> AppResult<ImageNeeds> {
        let goes_with = self.goes_with(agent, provider)?;
        let abilities = self.cli_abilities();
        let online = self.online_agent(agent)?;
        let mut features = Vec::new();
        if !goes_with.helpers.is_empty() {
            features.push(ImageFeature::Helpers);
        }
        if goes_with.spending.is_some() {
            features.push(ImageFeature::SpendingLimit);
        }
        if goes_with.remembers && goes_with.memory_kept == Some(true) {
            features.push(ImageFeature::Memory);
        }
        let azure_knowledge = abilities.host_azure_openai_embedder
            && crate::knowledge::bundle::uses_azure_openai_embeddings(&self.db, &online)?;
        if azure_knowledge
            || abilities.host_openai_embedder && crate::knowledge::bundle::uses_openai_embeddings(&self.db, &online)?
        {
            features.push(ImageFeature::Knowledge);
        }
        Ok(ImageNeeds { features, version: cli_release::GRAPHRT_CLI_VERSION.map(str::to_owned) })
    }

    /// What of the agent's abilities goes online with it on `provider`.
    fn goes_with(&self, agent: &Agent, provider: DeployProvider) -> AppResult<GoesWith> {
        let abilities = self.cli_abilities();
        let online = self.online_agent(agent)?;
        // A helper that cannot go is named by the check before this screen.
        let (bundled, _) = self.helpers_or_problem(&online)?;
        // Helpers the tools cannot carry do not go, nor does what they remember.
        let bundled = if abilities.helpers_in_bundle { bundled } else { Vec::new() };
        let remembers = remembers_with(&online, &bundled);
        let helpers = bundled.iter().map(|helper| helper.name.clone()).collect();
        let stored = crate::engine::spending::load_for_run(&self.db, &agent.id)?;
        let spending = self.limit_in_agent_file(&online, &bundled, &abilities, abilities.limits_in_bundle)?;
        let money_limit_stays =
            stored.max_cost_micros.is_some() && spending.is_some_and(|limit| limit.max_cost_micros.is_none());
        // Said only once the tools answered: before, the Review is read again after the download.
        let known = !abilities.not_installed && !abilities.capabilities_unread;
        let limit_stays_here = known && stored != SpendingLimit::default() && spending.is_none();
        let memory_kept = abilities.memory.of(provider);
        Ok(GoesWith { helpers, spending, money_limit_stays, limit_stays_here, remembers, memory_kept })
    }

    /// Whether deployments with `provider` have a store (AWS Lambda only with tools that say so).
    fn has_store(&self, provider: DeployProvider) -> bool {
        provider != DeployProvider::Aws || self.provider_abilities().lambda_store
    }

    /// The Google Cloud project and region of a deployment there.
    fn cloud_place(&self, record: &DeploymentRecord) -> Option<CloudPlace> {
        if record.provider != DeployProvider::GoogleCloud {
            return None;
        }
        let project = self
            .db
            .get_agent_setting(&record.agent_id, DEPLOY_PROJECT_KEY)
            .ok()
            .flatten()
            .and_then(|value| value.as_str().map(str::to_owned))?;
        Some(CloudPlace { project, region: record.region.clone()? })
    }

    /// Where the management commands find a deployment.
    fn manage_place(&self, record: &DeploymentRecord) -> ManagePlace {
        match self.cloud_place(record) {
            Some(place) => ManagePlace { project: Some(place.project), region: Some(place.region) },
            None => ManagePlace { project: None, region: record.region.clone() },
        }
    }

    /// The CLI's refusal in `output` as an error: plain words and a fix for Google Cloud, the
    /// plain sentence for the others. `None` when it printed no error.
    fn cli_problem(
        &self,
        provider: DeployProvider,
        output: &cli::CliOutput,
        place: Option<&CloudPlace>,
        region: Option<&str>,
    ) -> Option<AppError> {
        let (code, message) = output.error()?;
        if provider == DeployProvider::Aws {
            return Some(AppError::DeployFailed(Box::new(aws::problem_for(code.as_deref(), message, region))));
        }
        if provider == DeployProvider::GoogleCloud {
            let problem = google_cloud::problem_for(code.as_deref(), message, place);
            return Some(AppError::DeployFailed(Box::new(problem)));
        }
        Some(AppError::Internal(cli::plain_error_message(code.as_deref(), message)))
    }

    /// Forgets the cached Google token after Google refused it, so the next call refreshes.
    async fn forget_refused_token(&self, error: &AppError) {
        if let AppError::DeployFailed(problem) = error {
            if problem.fix == Some(google_cloud::DeployFix::SignInAgain) {
                self.google_token.set(None).await;
            }
        }
    }

    /// The chat page and phone page choices the agent was last put online with.
    pub fn online_features(&self, agent_id: &str) -> AppResult<OnlineFeatures> {
        Ok(self
            .db
            .get_agent_setting(agent_id, ONLINE_FEATURES_KEY)?
            .and_then(|stored| serde_json::from_value(stored).ok())
            .unwrap_or_default())
    }

    /// The choices the next publish starts from: what was chosen at the last publish to dev and is waiting to be
    /// promoted, else the ones prod has.
    pub fn next_features(&self, agent_id: &str) -> AppResult<OnlineFeatures> {
        let waiting = self
            .db
            .get_agent_setting(agent_id, DEV_FEATURES_KEY)?
            .and_then(|stored| serde_json::from_value::<OnlineFeatures>(stored).ok());
        match waiting {
            Some(features) => Ok(features),
            None => self.online_features(agent_id),
        }
    }

    /// The `graphrt deploy` flags for `features`: none for tools that do not know them, which
    /// is only right while nothing is asked for.
    ///
    /// # Errors
    /// `InvalidInput` when something is turned on and the installed tools are too old for it.
    fn feature_arguments(
        &self,
        agent: &Agent,
        provider: DeployProvider,
        environment: DeployEnvironment,
        features: &OnlineFeatures,
        remembers: bool,
    ) -> AppResult<Vec<String>> {
        let Some(server) =
            self.server.as_ref().filter(|_| matches!(provider, DeployProvider::Aws | DeployProvider::Fly))
        else {
            return self.chosen_feature_arguments(agent, provider, environment, features, remembers);
        };
        // Studio: runs made through the API are always kept, so Runs lists them.
        let features = OnlineFeatures { phone: true, ..features.clone() };
        let mut arguments = self.chosen_feature_arguments(agent, provider, environment, &features, remembers)?;
        if provider == DeployProvider::Aws {
            // The role of the team's functions only exists on AWS.
            arguments.extend(server.extra_arguments());
        }
        Ok(arguments)
    }

    /// The flags of the chosen online features.
    fn chosen_feature_arguments(
        &self,
        agent: &Agent,
        provider: DeployProvider,
        environment: DeployEnvironment,
        features: &OnlineFeatures,
        remembers: bool,
    ) -> AppResult<Vec<String>> {
        let has_store = self.has_store(provider);
        if !has_store && features.needs_storage() {
            return Err(AppError::InvalidInput(LAMBDA_NEEDS_STORE.into()));
        }
        if features.telegram && provider == DeployProvider::Aws && !self.cli_abilities().lambda_telegram {
            return Err(AppError::InvalidInput(LAMBDA_TELEGRAM_NEEDS_NEWER_TOOLS.into()));
        }
        if (features.whatsapp || features.teams || features.telegram || features.slack) && !self.cli_knows_channels() {
            return Err(AppError::InvalidInput(WHATSAPP_NEEDS_NEWER_TOOLS.into()));
        }
        let schedules = self.schedule_arguments(provider, environment, features)?;
        if self.cli_knows_online_features() {
            let mut arguments = features.deploy_arguments(self.chat_title(agent)?.as_deref());
            arguments.extend(schedules);
            // An agent that remembers people keeps its notes on the store (graphrt#188): it
            // always needs one, whatever else is turned on.
            if !has_store || remembers {
                // Nothing to drop where there is no store (and Lambda refuses the flag).
                arguments.retain(|argument| argument != "--drop-store");
            }
            return Ok(arguments);
        }
        if features.any() {
            return Err(AppError::InvalidInput(ONLINE_FEATURES_NEED_NEWER_TOOLS.into()));
        }
        Ok(Vec::new())
    }

    /// The flags that leave an agent on AWS Lambda with exactly its schedules; none elsewhere, which
    /// has no schedules (an agent that must run on a time keeps its own `cron` trigger there).
    ///
    /// # Errors
    /// `InvalidInput` when schedules are asked for where they cannot run: another provider, a
    /// server without a role for them, or graphrt tools too old to make them.
    fn schedule_arguments(
        &self,
        provider: DeployProvider,
        environment: DeployEnvironment,
        features: &OnlineFeatures,
    ) -> AppResult<Vec<String>> {
        if provider != DeployProvider::Aws {
            if features.schedules.is_empty() {
                return Ok(Vec::new());
            }
            return Err(AppError::InvalidInput(SCHEDULES_NEED_AWS.into()));
        }
        // Dev is where a change is tried, so it never runs by itself: the times belong to prod, and promoting puts them there.
        let schedules: &[schedule::OnlineSchedule] =
            if environment == DeployEnvironment::Prod { &features.schedules } else { &[] };
        if !self.cli_knows_schedules() {
            if schedules.is_empty() {
                return Ok(Vec::new());
            }
            return Err(AppError::InvalidInput(SCHEDULES_NEED_NEWER_TOOLS.into()));
        }
        if !schedules.is_empty() && self.server.as_ref().is_some_and(|server| server.scheduler_role_arn.is_none()) {
            return Err(AppError::InvalidInput(SCHEDULES_NOT_SET_UP.into()));
        }
        schedule::deploy_arguments(schedules)
    }

    /// The title of the agent's chat page: a chatbot's saved "Name customers see", else the
    /// agent's name.
    ///
    /// # Errors
    /// Storage errors, or `Serialization` for a corrupt stored setup.
    fn chat_title(&self, agent: &Agent) -> AppResult<Option<String>> {
        let customer_name = match agent.kind {
            crate::storage::models::AgentKind::Chatbot => {
                crate::chatbot_setup::load_saved_settings(&self.db, &agent.id)?
                    .map(|settings| settings.persona.display_name)
                    .filter(|name| !name.trim().is_empty())
            }
            _ => None,
        };
        Ok(online::chat_title(customer_name.as_deref().unwrap_or(&agent.name)))
    }

    /// The Docker instructions of "My own server" with these choices.
    ///
    /// # Errors
    /// `InvalidInput` for a website or an email address that cannot be used.
    pub fn own_server_instructions(
        &self,
        agent: &Agent,
        requirements: &[PluginRequirement],
        features: &OnlineFeatures,
    ) -> AppResult<OwnServerInstructions> {
        let key_names: Vec<String> = self.keys_for(agent, requirements)?.into_iter().map(|key| key.env_name).collect();
        let title = self.chat_title(agent)?;
        let bundle_env = self.bundle_env_names(agent)?;
        let rules = self.cli_abilities().credentials;
        let credentials: Vec<String> = bundle_env.iter().filter(|name| rules.covers(name)).cloned().collect();
        Ok(online::own_server_instructions(
            &online::agent_file_stem(&agent.name),
            &features.checked()?,
            &key_names,
            title.as_deref(),
            &bundle_env,
            &credentials,
        ))
    }

    /// The variables the workflows of `agent`'s agent file declare (its own and its helpers'),
    /// each once: what a server names for the agent file (graphrt#194). Model keys are not
    /// among them: the server's own providers read those.
    fn bundle_env_names(&self, agent: &Agent) -> AppResult<Vec<String>> {
        let online = self.online_agent(agent)?;
        let (helpers, _) = self.helpers_or_problem(&online)?;
        let mut names: Vec<String> = Vec::new();
        for flow in std::iter::once(&online).chain(&helpers) {
            for variable in crate::flow::summarize_flow(&flow.flow_yaml)?.env {
                if !names.contains(&variable.name) {
                    names.push(variable.name);
                }
            }
        }
        Ok(names)
    }

    fn deploy_image(&self, agent_id: &str) -> AppResult<Option<String>> {
        Ok(self
            .db
            .get_agent_setting(agent_id, DEPLOY_IMAGE_KEY)?
            .and_then(|value| value.as_str().map(str::to_owned))
            .filter(|image| !image.is_empty()))
    }

    fn save_api_key(&self, agent_id: &str, environment: DeployEnvironment, api_key: &str) -> AppResult<()> {
        self.credentials.set_deploy_secret(&environment.scoped(&format!("key:{agent_id}")), api_key)
    }

    /// Marks a deploy of the agent as running (one at a time); `Conflict` when one already is.
    fn start_tracking_deploy(&self, agent_id: &str) -> AppResult<Arc<tokio::sync::Notify>> {
        let mut running = self.running_deploys.lock().map_err(|_| AppError::Internal("deploy lock poisoned".into()))?;
        if running.contains_key(agent_id) {
            return Err(AppError::Conflict("This agent is already being put online".into()));
        }
        let cancel = Arc::new(tokio::sync::Notify::new());
        running.insert(agent_id.to_owned(), cancel.clone());
        Ok(cancel)
    }

    fn stop_tracking_deploy(&self, agent_id: &str) {
        if let Ok(mut running) = self.running_deploys.lock() {
            running.remove(agent_id);
        }
    }

    /// Steps and log lines of a running deploy, as [`DEPLOY_EVENT`]s (never the API key).
    fn progress_callback(&self, agent_id: &str) -> cli::LineCallback {
        let events = self.events.clone();
        let agent_id = agent_id.to_owned();
        Arc::new(move |line| match line {
            CliLine::Event(CliEvent::Step { step, status, message }) => events.send(DeployEvent::Step {
                agent_id: agent_id.clone(),
                step: *step,
                status: *status,
                message: message.clone(),
            }),
            CliLine::Event(CliEvent::Error { message, .. }) => {
                events.send(DeployEvent::Log { agent_id: agent_id.clone(), line: format!("error: {message}") })
            }
            CliLine::Event(CliEvent::ApiKey { .. }) => events.send(DeployEvent::Log {
                agent_id: agent_id.clone(),
                line: "a new access key was stored on the provider (saved, not shown here)".into(),
            }),
            CliLine::Text(text) if !text.is_empty() => {
                events.send(DeployEvent::Log { agent_id: agent_id.clone(), line: text.clone() })
            }
            CliLine::Json(value) => {
                events.send(DeployEvent::Log { agent_id: agent_id.clone(), line: value.to_string() })
            }
            _ => {}
        })
    }

    // ---- deploying ----

    /// Stops the agent's deploy between steps (the graphrt process is killed).
    pub fn cancel_deploy(&self, agent_id: &str) -> bool {
        let cancel = self.running_deploys.lock().ok().and_then(|running| running.get(agent_id).cloned());
        cancel.map(|notify| notify.notify_one()).is_some()
    }

    /// Puts the agent online (or updates the online copy) with `graphrt deploy`. Progress goes to
    /// [`DEPLOY_EVENT`]. Returns the deployment and, once, its API key.
    ///
    /// # Errors
    /// `InvalidInput` when the provider cannot deploy yet, the tools are missing, keys are not
    /// saved, or the agent is not ready; `Conflict` when a deploy is already running or was
    /// cancelled; otherwise the CLI's plain error message.
    pub async fn deploy(
        &self,
        agent_id: &str,
        options: DeployOptions,
        requirements: &[PluginRequirement],
        report: &CompatibilityReport,
    ) -> AppResult<DeployOutcome> {
        self.deploy_from(agent_id, options, requirements, Some(report), None).await
    }

    /// [`Self::deploy`], or (with `prebuilt`) puts that agent file online as it is: what is
    /// promoted from dev to prod is the file that was tried, not one made again. `report` is
    /// `None` for a promotion: the checklist was passed when the file went to dev.
    async fn deploy_from(
        &self,
        agent_id: &str,
        options: DeployOptions,
        requirements: &[PluginRequirement],
        report: Option<&CompatibilityReport>,
        prebuilt: Option<OnlineFile>,
    ) -> AppResult<DeployOutcome> {
        let environment = options.environment;
        if !self.can_deploy_with(options.provider) {
            return Err(AppError::InvalidInput(format!(
                "Putting agents online with {} is coming soon",
                options.provider.display_name()
            )));
        }
        if let Some(report) = report.filter(|report| !report.ready) {
            let blockers: Vec<&str> = report
                .items
                .iter()
                .filter(|item| item.level == CompatibilityLevel::Blocker)
                .map(|item| item.title.as_str())
                .collect();
            // A step that fails online says what to do about it (also for an update, which shows no checklist).
            let failing: Vec<&str> = report
                .items
                .iter()
                .filter(|item| item.level == CompatibilityLevel::Blocker && item.id == "model:fails-online")
                .map(|item| item.detail.as_str())
                .collect();
            return Err(AppError::InvalidInput(match blockers.as_slice() {
                [] => "Fix the items in the checklist before putting it online".to_owned(),
                titles if failing.is_empty() => format!("Fix these first, then put it online: {}.", titles.join(". ")),
                titles => format!("Fix these first, then put it online: {}. {}", titles.join(". "), failing.join(" ")),
            }));
        }
        let mut features = options.features.checked()?;
        if environment == DeployEnvironment::Dev {
            // A trial never answers customers on their own channels.
            features.whatsapp = false;
            features.teams = false;
        }
        let options = DeployOptions { image: checked_image_reference(options.image.as_deref())?, features, ..options };
        let agent = match &prebuilt {
            Some(file) => file.agent.clone(),
            // Only the release in use goes online, never an unreleased draft.
            None => self.db.released_agent(agent_id)?,
        };
        // A server image too old for what the agent file carries is refused before anything
        // goes online (it would fail its start and be rolled back).
        self.refuse_image_too_old(&agent, options.provider, options.image.as_deref())?;
        // Telegram answers on Lambda by webhook, which only newer tools set up: said before any token is looked for.
        if options.features.telegram && options.provider == DeployProvider::Aws && !self.cli_abilities().lambda_telegram
        {
            return Err(AppError::InvalidInput(LAMBDA_TELEGRAM_NEEDS_NEWER_TOOLS.into()));
        }
        // Before AWS is asked anything: Lambda cannot take the key of an agent's Bedrock models.
        if options.provider == DeployProvider::Aws {
            let online = self.online_agent(&agent)?;
            self.refuse_bedrock_on_lambda(&online, options.provider)?;
        }
        let executable = self.require_cli()?;
        let keys = self.keys_for(&agent, requirements)?;
        if let Some(missing) = keys
            .iter()
            .find(|key| !key.is_saved && self.environment_secret(agent_id, environment, &key.env_name).is_none())
        {
            return Err(AppError::MissingCredentials(missing.friendly_name.clone()));
        }
        let place = match options.provider {
            DeployProvider::GoogleCloud => Some(
                options
                    .cloud_place
                    .as_ref()
                    .ok_or_else(|| AppError::InvalidInput("Pick a Google Cloud project and region first".into()))?
                    .checked()?,
            ),
            _ => None,
        };
        let region = match options.provider {
            DeployProvider::Aws => Some(match &self.server {
                Some(server) => server.region.clone(),
                None => aws::checked_region(options.region.as_deref())?,
            }),
            _ => None,
        };
        // Lambda only scales to zero: nothing runs (or is billed) while idle.
        let mode = match options.provider {
            DeployProvider::Aws => DeployMode::ScaleToZero,
            // Telegram asks for messages and Slack keeps a socket open: a copy that sleeps misses them.
            _ if options.features.needs_always_on() => DeployMode::AlwaysOn,
            _ => options.mode,
        };
        let options = DeployOptions { cloud_place: place, region, mode, ..options };
        self.check_same_place(agent_id, &options)?;
        let mut environment_extra = self.provider_environment(options.provider).await?;
        for key in &keys {
            // The value this environment has of its own, else the one the team saved.
            let value = match self.environment_secret(agent_id, environment, &key.env_name) {
                Some(own) => own,
                None => plan::read_key_value(&self.credentials, key)?
                    .ok_or_else(|| AppError::MissingCredentials(key.friendly_name.clone()))?,
            };
            environment_extra.push((key.env_name.clone(), value));
        }
        let mut keys = keys;
        if options.features.whatsapp {
            // The four WhatsApp Business values become Fly secrets, like the model keys.
            let secrets = crate::conversations::channels::whatsapp_online::deploy_secrets(&self.credentials, agent_id)?;
            for (env_name, credential_name, value) in secrets {
                keys.push(KeyToCopy::channel_secret(env_name, &credential_name));
                environment_extra.push((env_name.to_owned(), value));
            }
        }
        if options.features.slack && options.provider == DeployProvider::Aws {
            // The Slack app's bot token and signing secret become secrets of the online copy.
            let secrets = crate::conversations::channels::slack_events::deploy_secrets(&self.credentials, agent_id)?;
            for (env_name, credential_name, value) in secrets {
                keys.push(KeyToCopy::channel_secret(env_name, &credential_name));
                environment_extra.push((env_name.to_owned(), value));
            }
        }
        if options.features.teams {
            // The three values of the Azure Bot become Fly secrets too.
            let secrets = crate::conversations::channels::teams_online::deploy_secrets(&self.credentials, agent_id)?;
            for (env_name, credential_name, value) in secrets {
                keys.push(KeyToCopy::channel_secret(env_name, &credential_name));
                environment_extra.push((env_name.to_owned(), value));
            }
        }
        let slack_by_socket = options.features.slack && options.provider != DeployProvider::Aws;
        if options.features.telegram || slack_by_socket {
            // The bot and app tokens become secrets of the online copy too.
            let secrets = crate::conversations::channels::chat_apps_online::deploy_secrets(
                &self.credentials,
                agent_id,
                options.features.telegram,
                slack_by_socket,
            )?;
            for secret in secrets {
                keys.push(KeyToCopy::named_channel_secret(
                    secret.env_name,
                    &secret.credential_name,
                    secret.friendly_name,
                    secret.purpose,
                ));
                environment_extra.push((secret.env_name.to_owned(), secret.value));
            }
        }
        if options.features.telegram && options.provider == DeployProvider::Aws {
            // On Lambda Telegram posts to the function (a webhook, checked with this secret); the always-on
            // copies poll instead, and a webhook secret there would switch them to the webhook.
            let secret =
                crate::conversations::channels::chat_apps_online::telegram_webhook_secret(&self.credentials, agent_id)?;
            keys.push(KeyToCopy::named_channel_secret(
                secret.env_name,
                &secret.credential_name,
                secret.friendly_name,
                secret.purpose,
            ));
            environment_extra.push((secret.env_name.to_owned(), secret.value));
        }
        let environment = cli::compose_environment(|name| std::env::var(name).ok(), &environment_extra);

        let cancel = self.start_tracking_deploy(agent_id)?;
        let result = self.run_deploy(&agent, options, &keys, &executable, &environment, cancel, prebuilt).await;
        self.stop_tracking_deploy(agent_id);
        if let Err(error) = &result {
            self.forget_refused_token(error).await;
        }
        result
    }

    /// An agent online with one provider (or in one Google Cloud project and region) is updated
    /// there: moving it means taking it offline first, so nothing is left running unseen.
    ///
    /// # Errors
    /// `Conflict` with a plain sentence when the choice is another place.
    fn check_same_place(&self, agent_id: &str, options: &DeployOptions) -> AppResult<()> {
        let Some(record) = self.db.get_deployment_in(agent_id, options.environment)? else { return Ok(()) };
        if record.status == DeploymentStatus::Failed && record.deployed_version_label.is_none() {
            return Ok(());
        }
        if record.provider != options.provider {
            return Err(AppError::Conflict(format!(
                "This agent is online with {}. Take it offline there first to put it online with {}",
                record.provider.display_name(),
                options.provider.display_name()
            )));
        }
        if let (DeployProvider::Aws, Some(online), Some(chosen)) =
            (record.provider, record.region.as_ref(), options.region.as_ref())
        {
            if online != chosen {
                return Err(AppError::Conflict(format!(
                    "This agent is online in {online}. Take it offline first to move it to {chosen}"
                )));
            }
        }
        if let (Some(online), Some(chosen)) = (self.cloud_place(&record), options.cloud_place.as_ref()) {
            if &online != chosen {
                return Err(AppError::Conflict(format!(
                    "This agent is online in project {} ({}). Take it offline first to move it to project {} ({})",
                    online.project, online.region, chosen.project, chosen.region
                )));
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_deploy(
        &self,
        agent: &Agent,
        options: DeployOptions,
        keys: &[KeyToCopy],
        executable: &Path,
        environment: &[(String, String)],
        cancel: Arc<tokio::sync::Notify>,
        prebuilt: Option<OnlineFile>,
    ) -> AppResult<DeployOutcome> {
        let target = options.environment;
        // Before anything is written or sent: what cannot go online refuses here.
        self.refuse_what_cannot_go(agent, options.provider)?;
        let remembers = match &prebuilt {
            Some(file) => file.remembers,
            None => self.remembers_online(agent)?,
        };
        let feature_arguments =
            self.feature_arguments(agent, options.provider, options.environment, &options.features, remembers)?;
        let previous = self.db.get_deployment_in(&agent.id, target)?;
        let is_first = previous.as_ref().is_none_or(|record| record.status == DeploymentStatus::Failed);
        // After the highest label ever deployed, not the one serving: after a roll back to v1, v2
        // still exists on the provider, and Lambda never takes a label twice.
        let history = self.history_in(&agent.id, target)?;
        let version_label = next_version_label(highest_version_label(
            history
                .iter()
                .map(|entry| entry.label.as_str())
                .chain(previous.as_ref().and_then(|record| record.deployed_version_label.as_deref())),
        ));
        let mut record = previous.clone().unwrap_or_else(|| DeploymentRecord {
            agent_id: agent.id.clone(),
            environment: target,
            provider: options.provider,
            deployment_name: self.new_deployment_name(agent, target),
            app: None,
            url: None,
            region: None,
            mode: options.mode,
            deployed_version_label: None,
            deployed_agent_version: None,
            runtime_image: None,
            runtime_version: None,
            status: DeploymentStatus::Deploying,
            status_message: None,
            status_checked_at: None,
            created_at: String::new(),
            updated_at: String::new(),
        });
        record.provider = options.provider;
        record.mode = options.mode;
        record.region = Some(match (&options.cloud_place, &options.region) {
            (Some(place), _) => place.region.clone(),
            (None, Some(region)) => region.clone(),
            (None, None) => options.area.fly_region().to_owned(),
        });
        if is_first {
            record.status = DeploymentStatus::Deploying;
        }
        // The agent file is made before anything is recorded: when it cannot be made, nothing
        // online changed and no deployment waits in "Deploying".
        let work_dir = crate::scratch::work_folder("graphrt-deploy-")?;
        let agent_file = match &prebuilt {
            Some(file) => file.path.clone(),
            None => self.write_deploy_file(agent, work_dir.path())?,
        };
        let agent_file_path = agent_file.clone();
        self.db.save_deployment(&record)?;
        // Saved before the deploy: a half-made deployment can then still be removed. The place
        // is the agent's, whichever environment is put online.
        let project = options.cloud_place.as_ref().map(|place| serde_json::json!(place.project));
        self.db.set_agent_setting(&agent.id, DEPLOY_PROJECT_KEY, &project.unwrap_or(serde_json::Value::Null))?;
        // On Lambda the values go to Secrets Manager and the online copy reads them there.
        let (secret_names, environment, kept_in_secrets_manager) =
            self.secrets_by_reference(&record, keys, environment).await?;
        let environment = environment.as_slice();
        let request = DeployRequest {
            target: options.provider,
            deployment: record.deployment_name.clone(),
            version_label: version_label.clone(),
            region: record.region.clone(),
            project: options.cloud_place.as_ref().map(|place| place.project.clone()),
            mode: options.mode,
            org: if options.provider == DeployProvider::Fly { self.fly_org()? } else { None },
            secret_names,
            image: options.image.clone(),
            rotate_api_key: false,
            feature_arguments,
            agent_file,
        };
        self.remember_secret_references(&agent.id, target, &kept_in_secrets_manager)?;
        log::info!("putting agent {} online as {} {version_label}", agent.id, record.deployment_name);
        let output = cli::run_cli(
            executable,
            &cli::deploy_arguments(&request),
            environment,
            cli::DEPLOY_TIMEOUT,
            cancel,
            self.progress_callback(&agent.id),
        )
        .await;
        let output = match output {
            Ok(output) => output,
            Err(error) => {
                self.record_failure(&record, is_first, &error.to_string())?;
                return Err(error);
            }
        };
        let Some(CliEvent::Result { url, version, app, workflow, api_key, serve, image, telegram_webhook }) =
            output.result().cloned()
        else {
            let mut error = self
                .cli_problem(options.provider, &output, options.cloud_place.as_ref(), record.region.as_deref())
                .unwrap_or_else(|| {
                    AppError::Internal("The graphrt tools stopped without saying why. See Details".into())
                });
            if let Some(live_key) = output.api_key_of_failure() {
                // The key is already live on the provider and cannot be read back: keep it.
                self.save_api_key(&agent.id, target, live_key)?;
                error = match error {
                    AppError::DeployFailed(mut problem) => {
                        problem.message = failure_with_live_key_message(options.provider, is_first, &problem.message);
                        AppError::DeployFailed(problem)
                    }
                    other => AppError::Internal(failure_with_live_key_message(
                        options.provider,
                        is_first,
                        &other.to_string(),
                    )),
                };
            }
            self.record_failure(&record, is_first, &error.to_string())?;
            return Err(error);
        };
        // `api_key` is null on every deploy but the first: the saved key stays valid then.
        if let Some(key) = api_key.as_deref() {
            self.save_api_key(&agent.id, target, key)?;
        }
        // The image and the features are the agent's, set by what goes to prod: a trial in dev
        // never changes what the people who use it get.
        if target == DeployEnvironment::Dev {
            // What was chosen for dev goes to prod when the agent is promoted.
            self.db.set_agent_setting(&agent.id, DEV_FEATURES_KEY, &serde_json::to_value(&options.features)?)?;
        }
        if target == DeployEnvironment::Prod {
            self.db.set_agent_setting(&agent.id, DEV_FEATURES_KEY, &serde_json::Value::Null)?;
            match &options.image {
                Some(image) => self.db.set_agent_setting(&agent.id, DEPLOY_IMAGE_KEY, &serde_json::json!(image))?,
                None => self.db.set_agent_setting(&agent.id, DEPLOY_IMAGE_KEY, &serde_json::Value::Null)?,
            }
            self.db.set_agent_setting(&agent.id, ONLINE_FEATURES_KEY, &serde_json::to_value(&options.features)?)?;
            if !options.features.needs_storage() {
                // The storage with the paired phones is gone: their codes are of no use any more.
                self.forget_device_codes(&OnlineTarget::Agent { agent_id: agent.id.clone() }, None)?;
            }
        }
        let runtime = runtime_update::runtime_of_deploy(
            image.as_deref(),
            options.image.as_deref(),
            self.deploying_cli_version().as_deref(),
        );
        record.url = Some(url);
        record.app = app.or(record.app);
        record.deployed_version_label = Some(version.clone());
        record.deployed_agent_version = Some(agent.current_version);
        record.runtime_image = runtime.image.clone();
        record.runtime_version = runtime.version.clone();
        record.status = DeploymentStatus::Working;
        record.status_message = None;
        record.status_checked_at = Some(now_rfc3339());
        self.db.save_deployment(&record)?;
        self.append_history(agent, target, &version, &runtime)?;
        self.keep_shipped_file(&agent.id, target, &version, &agent_file_path);
        let memory_kept = serve.as_ref().and_then(cli::ServeSummary::memory).filter(|_| remembers);
        let memory_unconfirmed = remembers && memory_kept.is_none() && self.cli_abilities().memory.is_known();
        match memory_kept {
            Some(false) if remembers => {
                log::warn!("the online copy of agent {} does not keep what it remembers", agent.id);
            }
            // Tools that say where memory is kept also say it in the result.
            None if memory_unconfirmed => log::warn!(
                "the deploy result of agent {} does not say whether its online copy keeps what it remembers",
                agent.id
            ),
            _ => {}
        }
        let telegram_webhook_error = telegram_webhook
            .filter(|webhook| !webhook.registered)
            .map(|webhook| webhook.error.unwrap_or_else(|| "Telegram did not answer".to_owned()));
        if let Some(reason) = &telegram_webhook_error {
            log::warn!("the deploy of agent {} did not set Telegram's webhook: {reason}", agent.id);
        }
        Ok(DeployOutcome {
            view: self.view_in(&agent.id, target)?.ok_or_else(|| AppError::Internal("deployment lost".into()))?,
            api_key,
            workflow,
            memory_kept,
            memory_unconfirmed,
            telegram_webhook_error,
        })
    }

    /// "Make a new key": redeploys the online version in place with `--rotate-api-key` (same
    /// agent version, mode, region and image; the provider keeps the other secrets) and saves
    /// the new key. The old key stops working.
    ///
    /// # Errors
    /// `NotFound` when the agent is not online; `Conflict` while a deploy runs; the CLI's plain
    /// message when the provider refused (the old key then still works).
    pub async fn rotate_api_key(&self, agent_id: &str) -> AppResult<RotatedApiKey> {
        self.rotate_api_key_in(agent_id, DeployEnvironment::Prod).await
    }

    /// [`Self::rotate_api_key`] for the deployment in `environment`.
    pub async fn rotate_api_key_in(&self, agent_id: &str, target: DeployEnvironment) -> AppResult<RotatedApiKey> {
        let record = self.require_deployment_in(agent_id, target)?;
        let Some(version_label) =
            record.deployed_version_label.clone().filter(|_| record.status != DeploymentStatus::Failed)
        else {
            return Err(AppError::InvalidInput("Put the agent online first".into()));
        };
        let executable = self.require_cli()?;
        let environment = cli::compose_environment(
            |name| std::env::var(name).ok(),
            &self.provider_environment(record.provider).await?,
        );
        let place = self.cloud_place(&record);
        let work_dir = crate::scratch::work_folder("graphrt-deploy-")?;
        let OnlineFile { agent, path: agent_file, remembers, rebuilt_note } =
            self.online_file(&record, &version_label, work_dir.path())?;
        // Lambda never takes a label twice: the same agent version goes out under the next one.
        let new_label = (record.provider == DeployProvider::Aws).then(|| {
            let history = self.history_in(agent_id, target).unwrap_or_default();
            next_version_label(highest_version_label(
                history.iter().map(|entry| entry.label.as_str()).chain(std::iter::once(version_label.as_str())),
            ))
        });
        let request = DeployRequest {
            target: record.provider,
            deployment: record.deployment_name.clone(),
            version_label: new_label.clone().unwrap_or(version_label),
            region: record.region.clone(),
            project: place.as_ref().map(|place| place.project.clone()),
            mode: record.mode,
            org: if record.provider == DeployProvider::Fly { self.fly_org()? } else { None },
            secret_names: Vec::new(),
            image: self.deploy_image(agent_id)?,
            rotate_api_key: true,
            // A deploy turns off what it does not name: keep what is on.
            feature_arguments: self.feature_arguments(
                &agent,
                record.provider,
                record.environment,
                &self.online_features(agent_id)?,
                remembers,
            )?,
            agent_file,
        };
        let cancel = self.start_tracking_deploy(agent_id)?;
        log::info!("making a new access key for agent {agent_id} ({})", record.deployment_name);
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
        let (api_key, problem) = match (output.result(), output.api_key_of_failure()) {
            (Some(CliEvent::Result { api_key: Some(key), .. }), _) => (key.clone(), None),
            (_, Some(live_key)) => {
                let message = output.plain_error().unwrap_or_else(|| "no details".into());
                (
                    live_key.to_owned(),
                    Some(format!("The new key works, but the online copy didn't restart cleanly: {message}")),
                )
            }
            (Some(_), None) => {
                return Err(AppError::Internal(
                    "The graphrt tools did not hand over a new key; the old one still works".into(),
                ))
            }
            (None, None) => {
                return Err(self
                    .cli_problem(record.provider, &output, place.as_ref(), record.region.as_deref())
                    .unwrap_or_else(|| AppError::Internal("The graphrt tools stopped without saying why".into())))
            }
        };
        self.save_api_key(agent_id, target, &api_key)?;
        // The version went online again with these tools: it runs their graphrt now.
        if let Some(CliEvent::Result { image, .. }) = output.result() {
            let runtime = runtime_update::runtime_of_deploy(
                image.as_deref(),
                request.image.as_deref(),
                self.deploying_cli_version().as_deref(),
            );
            self.db.set_deployment_runtime_in(
                agent_id,
                target,
                runtime.image.as_deref(),
                runtime.version.as_deref(),
            )?;
            if let (Some(label), Some(CliEvent::Result { version, .. })) = (&new_label, output.result()) {
                let mut moved = self.require_deployment_in(agent_id, target)?;
                moved.deployed_version_label = Some(version.clone());
                self.db.save_deployment(&moved)?;
                self.append_history(&agent, target, label, &runtime)?;
                self.keep_shipped_file(agent_id, target, label, &request.agent_file);
            }
        }
        let view = self.view_in(agent_id, target)?.ok_or_else(|| AppError::Internal("deployment lost".into()))?;
        // A file made again goes as a deploy would today: say what of the limit stays here.
        let problem = match (problem, rebuilt_note) {
            (Some(problem), Some(note)) => Some(format!("{problem} {note}")),
            (problem, note) => problem.or(note),
        };
        Ok(RotatedApiKey { view, api_key, problem })
    }

    // ---- API keys with names, secrets in Secrets Manager (AWS Lambda) ----

    /// The deployment of `agent_id` when it is on AWS Lambda and its tools know named keys.
    fn require_named_keys(&self, agent_id: &str, environment: DeployEnvironment) -> AppResult<DeploymentRecord> {
        let record = self.require_deployment_in(agent_id, environment)?;
        if record.provider != DeployProvider::Aws {
            return Err(AppError::InvalidInput("Keys with names are for agents online on AWS".into()));
        }
        if !self.cli_abilities().named_api_keys {
            return Err(AppError::InvalidInput(
                "These graphrt tools can't keep more than one key yet: update the tools, then put the agent online \
                 again"
                    .into(),
            ));
        }
        Ok(record)
    }

    fn named_key_secret(agent_id: &str, environment: DeployEnvironment, name: &str) -> String {
        environment.scoped(&format!("key:{agent_id}:{name}"))
    }

    /// The names of the keys this app keeps for the agent.
    fn saved_key_names(&self, agent_id: &str, environment: DeployEnvironment) -> Vec<String> {
        self.db
            .get_agent_setting(agent_id, &environment.scoped(DEPLOY_NAMED_KEYS_KEY))
            .ok()
            .flatten()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }

    fn set_saved_key_names(&self, agent_id: &str, environment: DeployEnvironment, names: &[String]) -> AppResult<()> {
        self.db.set_agent_setting(agent_id, &environment.scoped(DEPLOY_NAMED_KEYS_KEY), &serde_json::json!(names))
    }

    /// The names the CLI listed, with whether this app still has each key.
    fn named_keys_of(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
        output: &cli::CliOutput,
    ) -> AppResult<Vec<NamedApiKey>> {
        let listed = output
            .json
            .iter()
            .rev()
            .find_map(|value| value.get("api_keys").and_then(serde_json::Value::as_array))
            .ok_or_else(|| AppError::Internal("The graphrt tools did not list the keys".into()))?;
        let default_saved =
            self.credentials.read_deploy_secret(&environment.scoped(&format!("key:{agent_id}")))?.is_some();
        let mut keys = Vec::with_capacity(listed.len());
        for entry in listed {
            let Some(name) = entry.get("name").and_then(serde_json::Value::as_str) else { continue };
            let saved =
                self.credentials.read_deploy_secret(&Self::named_key_secret(agent_id, environment, name))?.is_some()
                    || (name == "default" && default_saved);
            keys.push(NamedApiKey {
                name: name.to_owned(),
                legacy: entry.get("legacy").and_then(serde_json::Value::as_bool).unwrap_or(false),
                saved,
            });
        }
        Ok(keys)
    }

    async fn run_named_key_action(&self, record: &DeploymentRecord, action: ManageAction) -> AppResult<cli::CliOutput> {
        let output = self.run_manage(record, &action).await?;
        if let Some(error) =
            self.cli_problem(record.provider, &output, self.cloud_place(record).as_ref(), record.region.as_deref())
        {
            self.forget_refused_token(&error).await;
            return Err(error);
        }
        output.ensure_success("The change")?;
        Ok(output)
    }

    /// The keys of an agent online on AWS: `supported` is false for other places and for tools
    /// that know one key only.
    ///
    /// # Errors
    /// `NotFound` when the agent is not online; the CLI's plain message when AWS refused.
    pub async fn list_named_api_keys(&self, agent_id: &str) -> AppResult<NamedApiKeys> {
        self.list_named_api_keys_in(agent_id, DeployEnvironment::Prod).await
    }

    /// [`Self::list_named_api_keys`] for the deployment in `environment`.
    pub async fn list_named_api_keys_in(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
    ) -> AppResult<NamedApiKeys> {
        let record = self.require_deployment_in(agent_id, environment)?;
        if record.provider != DeployProvider::Aws || !self.cli_abilities().named_api_keys {
            return Ok(NamedApiKeys { supported: false, keys: Vec::new() });
        }
        let output = self.run_named_key_action(&record, ManageAction::ListApiKeys).await?;
        Ok(NamedApiKeys { supported: true, keys: self.named_keys_of(agent_id, environment, &output)? })
    }

    /// "Add a key": a key with this name, shown once and kept encrypted here. The other keys keep
    /// working.
    ///
    /// # Errors
    /// `InvalidInput` for a name that is taken or not allowed; `Conflict` while a deploy runs.
    pub async fn add_named_api_key(&self, agent_id: &str, name: &str) -> AppResult<NewNamedApiKey> {
        self.add_named_api_key_in(agent_id, DeployEnvironment::Prod, name).await
    }

    /// [`Self::add_named_api_key`] for the deployment in `environment`.
    pub async fn add_named_api_key_in(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
        name: &str,
    ) -> AppResult<NewNamedApiKey> {
        let name = name.trim();
        if !valid_key_name(name) {
            return Err(AppError::InvalidInput(
                "Name the key with 1 to 32 lowercase letters, digits, dashes or underscores, for example web or ci"
                    .into(),
            ));
        }
        let record = self.require_named_keys(agent_id, environment)?;
        let _cancel = self.start_tracking_deploy(agent_id)?;
        let result = self.run_named_key_action(&record, ManageAction::AddApiKey { name: name.to_owned() }).await;
        self.stop_tracking_deploy(agent_id);
        let output = result?;
        let Some(CliEvent::Result { api_key: Some(api_key), .. }) = output.result().cloned() else {
            return Err(AppError::Internal("The graphrt tools did not hand over the new key".into()));
        };
        self.credentials.set_deploy_secret(&Self::named_key_secret(agent_id, environment, name), &api_key)?;
        let mut names = self.saved_key_names(agent_id, environment);
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
            self.set_saved_key_names(agent_id, environment, &names)?;
        }
        // Runs use the key saved for the agent: the first one made here is it.
        if self.credentials.read_deploy_secret(&environment.scoped(&format!("key:{agent_id}")))?.is_none() {
            self.save_api_key(agent_id, environment, &api_key)?;
        }
        let listed = self.run_named_key_action(&record, ManageAction::ListApiKeys).await?;
        Ok(NewNamedApiKey { name: name.to_owned(), api_key, keys: self.named_keys_of(agent_id, environment, &listed)? })
    }

    /// "Revoke": the key with this name stops working. The other keys keep working, and the last
    /// one cannot be revoked.
    ///
    /// # Errors
    /// The CLI's plain sentence (the last key, or no such key).
    pub async fn revoke_named_api_key(&self, agent_id: &str, name: &str) -> AppResult<NamedApiKeys> {
        self.revoke_named_api_key_in(agent_id, DeployEnvironment::Prod, name).await
    }

    /// [`Self::revoke_named_api_key`] for the deployment in `environment`.
    pub async fn revoke_named_api_key_in(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
        name: &str,
    ) -> AppResult<NamedApiKeys> {
        let name = name.trim();
        let record = self.require_named_keys(agent_id, environment)?;
        let _cancel = self.start_tracking_deploy(agent_id)?;
        let result = self.run_named_key_action(&record, ManageAction::RevokeApiKey { name: name.to_owned() }).await;
        self.stop_tracking_deploy(agent_id);
        result?;
        self.credentials.delete_deploy_secret(&Self::named_key_secret(agent_id, environment, name))?;
        let remaining: Vec<String> =
            self.saved_key_names(agent_id, environment).into_iter().filter(|known| known != name).collect();
        self.set_saved_key_names(agent_id, environment, &remaining)?;
        if name == "default" {
            self.credentials.delete_deploy_secret(&environment.scoped(&format!("key:{agent_id}")))?;
        }
        let listed = self.run_named_key_action(&record, ManageAction::ListApiKeys).await?;
        Ok(NamedApiKeys { supported: true, keys: self.named_keys_of(agent_id, environment, &listed)? })
    }

    /// Forgets every saved key with a name (the agent went offline).
    fn forget_named_keys(&self, agent_id: &str, environment: DeployEnvironment) {
        for name in self.saved_key_names(agent_id, environment) {
            let secret = Self::named_key_secret(agent_id, environment, &name);
            if let Err(error) = self.credentials.delete_deploy_secret(&secret) {
                log::warn!("could not forget the saved key {name} of agent {agent_id}: {error}");
            }
        }
        let _ =
            self.db.set_agent_setting(agent_id, &environment.scoped(DEPLOY_NAMED_KEYS_KEY), &serde_json::Value::Null);
    }

    /// On Lambda, with tools that read Secrets Manager: puts each secret's value there and hands
    /// the deploy `NAME=arn` instead of `NAME`, and takes the value out of the process
    /// environment. A value stays in the function (the old way) when this AWS identity may not use
    /// Secrets Manager yet. Returns the `--secret` arguments, the environment, and the names kept.
    ///
    /// # Errors
    /// A plain sentence when Secrets Manager refused for another reason (nothing is sent the
    /// old way silently).
    async fn secrets_by_reference(
        &self,
        record: &DeploymentRecord,
        keys: &[KeyToCopy],
        environment: &[(String, String)],
    ) -> AppResult<(Vec<String>, Vec<(String, String)>, Vec<String>)> {
        let names: Vec<String> = keys.iter().map(|key| key.env_name.clone()).collect();
        let plain = (names.clone(), environment.to_vec(), Vec::new());
        if record.provider != DeployProvider::Aws || names.is_empty() || !self.cli_abilities().secret_refs {
            return Ok(plain);
        }
        let lookup = |name: &str| environment.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone());
        let region = record.region.clone().unwrap_or_default();
        let endpoint = self.secrets_endpoint();
        let manager = match secrets_manager::SecretsManager::new(lookup, &region, endpoint.as_deref()) {
            Ok(manager) => manager,
            Err(error) => {
                log::warn!("secrets stay in the function: {error:?}");
                return Ok(plain);
            }
        };
        let mut arguments = Vec::with_capacity(names.len());
        let mut remaining = environment.to_vec();
        let mut kept = Vec::new();
        for name in &names {
            let Some(value) = environment.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone())
            else {
                arguments.push(name.clone());
                continue;
            };
            let secret = secrets_manager::secret_name(&record.deployment_name, name);
            match manager.put(&secret, &value, &record.deployment_name).await {
                Ok(arn) => {
                    arguments.push(secrets_manager::reference_argument(name, &arn));
                    remaining.retain(|(known, _)| known != name);
                    kept.push(secret);
                }
                Err(secrets_manager::SecretsError::Denied(reason)) => {
                    // The account's policy does not allow it yet: the value goes the old way.
                    log::warn!("secret {name} stays in the function: {reason}");
                    arguments.push(name.clone());
                }
                Err(secrets_manager::SecretsError::Failed(reason)) => {
                    return Err(AppError::Internal(format!("{reason}. Nothing was put online")));
                }
            }
        }
        Ok((arguments, remaining, kept))
    }

    /// Remembers the Secrets Manager secrets of the agent's online copy (to delete with it).
    fn remember_secret_references(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
        names: &[String],
    ) -> AppResult<()> {
        if names.is_empty() {
            return Ok(());
        }
        let mut all: Vec<String> = self
            .db
            .get_agent_setting(agent_id, &environment.scoped(DEPLOY_SECRET_REFS_KEY))?
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        for name in names {
            if !all.contains(name) {
                all.push(name.clone());
            }
        }
        self.db.set_agent_setting(agent_id, &environment.scoped(DEPLOY_SECRET_REFS_KEY), &serde_json::json!(all))
    }

    /// Deletes the Secrets Manager secrets of a deployment taken offline. A failure is logged:
    /// the agent is already offline, and a secret left behind costs US$0.40 a month.
    async fn delete_secret_references(&self, record: &DeploymentRecord, environment: DeployEnvironment) {
        let setting = environment.scoped(DEPLOY_SECRET_REFS_KEY);
        let names: Vec<String> = self
            .db
            .get_agent_setting(&record.agent_id, &setting)
            .ok()
            .flatten()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        if names.is_empty() {
            return;
        }
        let _ = self.db.set_agent_setting(&record.agent_id, &setting, &serde_json::Value::Null);
        let environment = match self.provider_environment(record.provider).await {
            Ok(environment) => environment,
            Err(error) => {
                log::warn!("secrets of {} stay in Secrets Manager: {error}", record.deployment_name);
                return;
            }
        };
        let lookup = |name: &str| environment.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone());
        let endpoint = self.secrets_endpoint();
        let region = record.region.clone().unwrap_or_default();
        let Ok(manager) = secrets_manager::SecretsManager::new(lookup, &region, endpoint.as_deref()) else { return };
        for name in names {
            if let Err(error) = manager.delete(&name).await {
                log::warn!("secret {name} stays in Secrets Manager: {error:?}");
            }
        }
    }

    /// The agent file of `version_label`, the version online, to put online again ("Make a new
    /// key", "Update the server"): the file that went online with it, so today's helpers, limit
    /// and checks do not change what goes. Versions put online before files were kept are made
    /// again from the agent version online (`rebuilt_note` then says what of the limit stays
    /// here). Whether it remembers is read from the file itself, not from today's helpers.
    fn online_file(&self, record: &DeploymentRecord, version_label: &str, work_dir: &Path) -> AppResult<OnlineFile> {
        let agent_id = record.agent_id.as_str();
        let mut agent = self.db.get_agent(agent_id)?;
        if let Some(version) = record.deployed_agent_version {
            agent.flow_yaml = self.db.get_agent_version(agent_id, version)?.flow_yaml;
            agent.current_version = version;
        }
        let kept = self.shipped_file(agent_id, record.environment, version_label).and_then(|path| {
            match agent_file::file_remembers(&path) {
                Ok(remembers) => Some((path, remembers)),
                Err(error) => {
                    log::warn!("the kept agent file of {agent_id} {version_label} can't be read ({error}): made again");
                    None
                }
            }
        });
        match kept {
            Some((path, remembers)) => Ok(OnlineFile { agent, path, remembers, rebuilt_note: None }),
            None => {
                log::info!("the agent file of {agent_id} {version_label} was not kept: it is made again");
                let rebuilt_note = self.rebuild_for_new_key(&agent, record.provider)?;
                let path = self.write_deploy_file(&agent, work_dir)?;
                let remembers = self.remembers_online(&agent)?;
                Ok(OnlineFile { agent, path, remembers, rebuilt_note })
            }
        }
    }

    fn record_failure(&self, record: &DeploymentRecord, is_first: bool, message: &str) -> AppResult<()> {
        if is_first {
            let mut failed = record.clone();
            failed.status = DeploymentStatus::Failed;
            failed.status_message = Some(message.to_owned());
            self.db.save_deployment(&failed)?;
        }
        Ok(())
    }

    fn history(&self, agent_id: &str) -> AppResult<Vec<DeployedVersion>> {
        self.history_in(agent_id, DeployEnvironment::Prod)
    }

    fn history_in(&self, agent_id: &str, environment: DeployEnvironment) -> AppResult<Vec<DeployedVersion>> {
        Ok(self
            .db
            .get_agent_setting(agent_id, &environment.scoped(DEPLOY_HISTORY_KEY))?
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default())
    }

    fn append_history(
        &self,
        agent: &Agent,
        environment: DeployEnvironment,
        label: &str,
        runtime: &runtime_update::Runtime,
    ) -> AppResult<()> {
        let mut history = self.history_in(&agent.id, environment)?;
        let change_summary = self
            .db
            .get_agent_version(&agent.id, agent.current_version)
            .map(|version| version.change_summary)
            .unwrap_or_default();
        history.retain(|entry| entry.label != label);
        history.push(DeployedVersion {
            label: label.to_owned(),
            agent_version: agent.current_version,
            change_summary,
            deployed_at: now_rfc3339(),
            is_current: false,
            runtime_image: runtime.image.clone(),
            runtime_version: runtime.version.clone(),
        });
        self.db.set_agent_setting(&agent.id, &environment.scoped(DEPLOY_HISTORY_KEY), &serde_json::to_value(history)?)
    }

    // ---- the deployed state ----

    pub fn view(&self, agent_id: &str) -> AppResult<Option<DeploymentView>> {
        self.view_in(agent_id, DeployEnvironment::Prod)
    }

    /// The state of the agent's deployment in `environment`.
    pub fn view_in(&self, agent_id: &str, environment: DeployEnvironment) -> AppResult<Option<DeploymentView>> {
        let Some(deployment) = self.db.get_deployment_in(agent_id, environment)? else { return Ok(None) };
        let agent = self.db.get_agent(agent_id)?;
        // "Update the online copy" once another release is in use than the one online.
        let in_use_version = self.db.release_in_use(agent_id)?.map(|release| release.agent_version);
        Ok(Some(DeploymentView {
            has_changes: match (deployment.deployed_agent_version, in_use_version) {
                (Some(deployed), Some(in_use)) => deployed != in_use,
                _ => false,
            },
            agent_version: agent.current_version,
            provider_name: deployment.provider.display_name().to_owned(),
            area: deployment
                .region
                .as_deref()
                .filter(|_| deployment.provider == DeployProvider::Fly)
                .and_then(ServerArea::from_fly_region),
            place: self.cloud_place(&deployment),
            has_api_key: self
                .credentials
                .read_deploy_secret(&environment.scoped(&format!("key:{agent_id}")))?
                .is_some(),
            features: self.online_features(agent_id)?,
            runtime: self.runtime_state_of(&deployment)?,
            deployment,
        }))
    }

    fn require_deployment(&self, agent_id: &str) -> AppResult<DeploymentRecord> {
        self.require_deployment_in(agent_id, DeployEnvironment::Prod)
    }

    fn require_deployment_in(&self, agent_id: &str, environment: DeployEnvironment) -> AppResult<DeploymentRecord> {
        self.db
            .get_deployment_in(agent_id, environment)?
            .ok_or_else(|| AppError::NotFound("this agent's online copy".into()))
    }

    async fn run_manage(&self, record: &DeploymentRecord, action: &ManageAction) -> AppResult<cli::CliOutput> {
        let executable = self.require_cli()?;
        let environment = cli::compose_environment(
            |name| std::env::var(name).ok(),
            &self.provider_environment(record.provider).await?,
        );
        let arguments =
            cli::manage_arguments(action, record.provider, &record.deployment_name, &self.manage_place(record));
        cli::run_cli(
            &executable,
            &arguments,
            &environment,
            cli::MANAGE_TIMEOUT,
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(|_| {}),
        )
        .await
    }

    /// Pause, resume, roll back or take offline. Returns the new state (`None` after removing).
    ///
    /// # Errors
    /// The CLI's plain message when the provider refused.
    pub async fn manage(&self, agent_id: &str, action: ManageAction) -> AppResult<Option<DeploymentView>> {
        self.manage_in(agent_id, DeployEnvironment::Prod, action).await
    }

    /// [`Self::manage`] for the deployment in `environment`.
    pub async fn manage_in(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
        action: ManageAction,
    ) -> AppResult<Option<DeploymentView>> {
        let record = self.require_deployment_in(agent_id, environment)?;
        if action == ManageAction::Status {
            return self.refresh_status_in(agent_id, environment).await;
        }
        if matches!(
            action,
            ManageAction::ListApiKeys | ManageAction::AddApiKey { .. } | ManageAction::RevokeApiKey { .. }
        ) {
            return Err(AppError::InvalidInput("Keys with names are managed under Connection details".into()));
        }
        let output = self.run_manage(&record, &action).await?;
        if let Some(error) =
            self.cli_problem(record.provider, &output, self.cloud_place(&record).as_ref(), record.region.as_deref())
        {
            self.forget_refused_token(&error).await;
            return Err(error);
        }
        output.ensure_success("The change")?;
        match &action {
            ManageAction::Pause => {
                self.db.set_deployment_status_in(
                    agent_id,
                    environment,
                    DeploymentStatus::Paused,
                    Some("Paused by you"),
                )?;
            }
            ManageAction::Resume => {
                self.db.set_deployment_status_in(agent_id, environment, DeploymentStatus::Working, None)?;
            }
            ManageAction::Rollback { version } => {
                let history = self.history_in(agent_id, environment)?;
                let mut updated = record.clone();
                updated.deployed_version_label = Some(version.clone());
                let entry = history.iter().find(|entry| &entry.label == version);
                updated.deployed_agent_version = entry.map(|entry| entry.agent_version);
                // The graphrt that version runs, when it was kept; not known otherwise.
                updated.runtime_image = entry.and_then(|entry| entry.runtime_image.clone());
                updated.runtime_version = entry.and_then(|entry| entry.runtime_version.clone());
                self.db.save_deployment(&updated)?;
                // The release in use follows what prod serves; a trial in dev never moves it.
                if let (DeployEnvironment::Prod, Some(agent_version)) = (environment, updated.deployed_agent_version) {
                    self.follow_online_version(agent_id, agent_version)?;
                }
            }
            ManageAction::Remove => {
                self.db.delete_deployment_in(agent_id, environment)?;
                self.forget_shipped_files_in(agent_id, environment);
                self.credentials.delete_deploy_secret(&environment.scoped(&format!("key:{agent_id}")))?;
                self.forget_named_keys(agent_id, environment);
                self.delete_secret_references(&record, environment).await;
                self.db.set_agent_setting(agent_id, &environment.scoped(DEPLOY_HISTORY_KEY), &serde_json::json!([]))?;
                let other = match environment {
                    DeployEnvironment::Dev => DeployEnvironment::Prod,
                    DeployEnvironment::Prod => DeployEnvironment::Dev,
                };
                // The place, image and features are the agent's: they stay while the other
                // environment is still online.
                if self.db.get_deployment_in(agent_id, other)?.is_none() {
                    self.db.set_agent_setting(agent_id, ONLINE_FEATURES_KEY, &serde_json::Value::Null)?;
                    self.db.set_agent_setting(agent_id, DEPLOY_PROJECT_KEY, &serde_json::Value::Null)?;
                    // A next deploy (maybe with another provider) starts from graphrt's own image.
                    self.db.set_agent_setting(agent_id, DEPLOY_IMAGE_KEY, &serde_json::Value::Null)?;
                }
                if environment == DeployEnvironment::Prod {
                    self.forget_device_codes(&OnlineTarget::Agent { agent_id: agent_id.to_owned() }, None)?;
                }
                log::info!("took agent {agent_id} offline in {}", environment.key());
                return Ok(None);
            }
            ManageAction::Status
            | ManageAction::ListVersions
            | ManageAction::ListApiKeys
            | ManageAction::AddApiKey { .. }
            | ManageAction::RevokeApiKey { .. } => {}
        }
        self.view_in(agent_id, environment)
    }

    /// After the online copy went back to `agent_version`, the release of that version is the
    /// one in use too, so Versions and the online copy say the same.
    fn follow_online_version(&self, agent_id: &str, agent_version: i64) -> AppResult<()> {
        let in_use = self.db.release_in_use(agent_id)?;
        if in_use.as_ref().is_some_and(|release| release.agent_version == agent_version) {
            return Ok(());
        }
        let releases = self.db.list_releases(agent_id)?;
        if let Some(release) = releases.iter().find(|release| release.agent_version == agent_version) {
            self.db.switch_release(agent_id, release.number, SwitchReason::RolledBack)?;
        }
        Ok(())
    }

    /// Puts release `number` in use, online first: the release in use here changes only once the
    /// online copy runs it (or when the agent is not online, or the provider no longer has that
    /// version and it must be put online again). When the online copy cannot switch, nothing
    /// changes, so this app and the online copy never disagree about the release in use.
    ///
    /// # Errors
    /// `InvalidInput` when the release is already in use or does not exist;
    /// `OnlineSwitchFailed` when the provider refused or did not finish the roll back.
    pub async fn put_release_in_use(&self, agent_id: &str, number: i64) -> AppResult<(Release, OnlineSwitch)> {
        let releases = self.db.list_releases(agent_id)?;
        let in_use = self.db.release_in_use(agent_id)?;
        if !crate::quality::release::can_switch_to(&releases, in_use.as_ref(), number) {
            return Err(AppError::InvalidInput(format!("release {number} is already in use or does not exist")));
        }
        let release = self.db.get_release(agent_id, number)?;
        let online = match self.use_release_online(agent_id, &release).await {
            Ok(online) => online,
            Err(error) => {
                log::warn!("agent {agent_id}: the online copy could not go back to release {number}: {error}");
                return Err(AppError::OnlineSwitchFailed {
                    release_number: number,
                    in_use_number: in_use.map(|release| release.number),
                });
            }
        };
        // A roll back online already puts the release of that version in use ([`Self::manage`]).
        let now_in_use = self.db.release_in_use(agent_id)?;
        if now_in_use.as_ref().map(|release| release.number) != Some(number) {
            self.db.switch_release(agent_id, number, SwitchReason::RolledBack)?;
        }
        log::info!("agent {agent_id}: release {number} is in use again");
        Ok((release, online))
    }

    /// Makes the online copy run `release` after it was put in use on the Versions page: goes
    /// back to the online version with that agent version when the provider still has it.
    ///
    /// # Errors
    /// The CLI's plain message when the provider refused the roll back.
    pub async fn use_release_online(&self, agent_id: &str, release: &Release) -> AppResult<OnlineSwitch> {
        let Some(record) = self.db.get_deployment(agent_id)? else { return Ok(OnlineSwitch::NotOnline) };
        if record.deployed_agent_version == Some(release.agent_version) {
            return Ok(OnlineSwitch::AlreadyOnline);
        }
        let versions = self.list_versions(agent_id).await?;
        let Some(online) = versions.iter().find(|entry| entry.agent_version == release.agent_version) else {
            return Ok(OnlineSwitch::NeedsUpdate);
        };
        let label = online.label.clone();
        self.manage(agent_id, ManageAction::Rollback { version: label.clone() }).await?;
        Ok(OnlineSwitch::Switched { label })
    }

    /// Deployed versions, newest first; the CLI's list (when it answers) drops ones it no longer has.
    pub async fn list_versions(&self, agent_id: &str) -> AppResult<Vec<DeployedVersion>> {
        self.list_versions_in(agent_id, DeployEnvironment::Prod).await
    }

    /// [`Self::list_versions`] of the deployment in `environment`.
    pub async fn list_versions_in(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
    ) -> AppResult<Vec<DeployedVersion>> {
        let record = self.require_deployment_in(agent_id, environment)?;
        let mut history = self.history_in(agent_id, environment)?;
        if self.installed_cli().is_some() {
            match self.run_manage(&record, &ManageAction::ListVersions).await {
                Ok(output) if output.exit_success => {
                    // Only the versions the provider still has can be gone back to.
                    if let Some(listed) = contract::list_versions_result(&output.json) {
                        history.retain(|entry| listed.versions.iter().any(|remote| remote.label == entry.label));
                    }
                }
                Ok(_) | Err(_) => {
                    log::info!("could not list the online versions of agent {agent_id}; showing the saved ones")
                }
            }
        }
        for entry in &mut history {
            entry.is_current = record.deployed_version_label.as_deref() == Some(entry.label.as_str());
        }
        history.reverse();
        Ok(history)
    }

    /// Checks the online agent (`GET /healthz`, plus `graphrt deploy status` when the tools are
    /// there) and caches the result. A paused agent stays paused.
    pub async fn refresh_status(&self, agent_id: &str) -> AppResult<Option<DeploymentView>> {
        self.refresh_status_in(agent_id, DeployEnvironment::Prod).await
    }

    /// [`Self::refresh_status`] of the deployment in `environment`.
    pub async fn refresh_status_in(
        &self,
        agent_id: &str,
        environment: DeployEnvironment,
    ) -> AppResult<Option<DeploymentView>> {
        let record = self.require_deployment_in(agent_id, environment)?;
        if matches!(record.status, DeploymentStatus::Paused | DeploymentStatus::Deploying | DeploymentStatus::Failed) {
            return self.view_in(agent_id, environment);
        }
        let Some(url) = record.url.clone() else { return self.view_in(agent_id, environment) };
        self.learn_runtime(&record).await;
        // Cloud Run's front end keeps `/healthz` for itself; `graphrt serve` answers `/readyz` too.
        let health_path = if record.provider == DeployProvider::Fly { "healthz" } else { "readyz" };
        let health = http::check_health_at(self.http.as_ref(), &url, health_path).await;
        let (status, message) = if health.healthy {
            (DeploymentStatus::Working, None)
        } else {
            let remote = match self.installed_cli() {
                Some(_) => self
                    .run_manage(&record, &ManageAction::Status)
                    .await
                    .ok()
                    .and_then(|output| contract::status_result(&output.json)),
                None => None,
            };
            let unreachable = format!("We couldn't reach it: {}", health.message);
            match remote {
                Some(remote) => (
                    remote.status.deployment_status(),
                    Some(remote.status.problem().map_or(unreachable, str::to_owned)),
                ),
                None => (DeploymentStatus::NeedsAttention, Some(unreachable)),
            }
        };
        self.db.set_deployment_status_in(agent_id, environment, status, message.as_deref())?;
        self.view_in(agent_id, environment)
    }

    // ---- online runs ----

    /// Runs from every online agent with a saved key and every connected server.
    pub async fn online_runs(&self, limit: u32) -> AppResult<OnlineRuns> {
        let limit = limit.clamp(1, 200);
        let agent_names: HashMap<String, String> =
            self.db.list_agents()?.into_iter().map(|agent| (agent.id, agent.name)).collect();
        let mut runs = Vec::new();
        let mut problems = Vec::new();
        for deployment in self.db.list_deployments()? {
            let (Some(url), Some(api_key)) =
                (deployment.url.clone(), self.credentials.read_deploy_secret(&format!("key:{}", deployment.agent_id))?)
            else {
                continue;
            };
            let name =
                agent_names.get(&deployment.agent_id).cloned().unwrap_or_else(|| deployment.deployment_name.clone());
            match http::fetch_cloud_runs(self.http.as_ref(), &url, &api_key, limit).await {
                Ok(found) => runs.extend(found.into_iter().map(|run| OnlineRun {
                    agent_id: Some(deployment.agent_id.clone()),
                    source_name: name.clone(),
                    place: deployment.provider.display_name().to_owned(),
                    run,
                })),
                Err(error) => problems.push(format!("{name}: {error}")),
            }
        }
        for server in self.db.list_own_servers()? {
            let Some(api_key) = self.credentials.read_deploy_secret(&format!("server:{}", server.id))? else {
                continue;
            };
            match http::fetch_cloud_runs(self.http.as_ref(), &server.url, &api_key, limit).await {
                Ok(found) => runs.extend(found.into_iter().map(|run| OnlineRun {
                    agent_id: None,
                    source_name: run.workflow.clone().unwrap_or_else(|| server.name.clone()),
                    place: server.name.clone(),
                    run,
                })),
                Err(error) => problems.push(format!("{}: {error}", server.name)),
            }
        }
        runs.sort_by(|left, right| right.run.started_at.cmp(&left.run.started_at));
        Ok(OnlineRuns { runs, problems })
    }

    // ---- my own server ----

    pub async fn list_own_servers(&self) -> AppResult<Vec<OwnServerView>> {
        let mut views = Vec::new();
        for server in self.db.list_own_servers()? {
            let health = Some(http::check_health(self.http.as_ref(), &server.url).await);
            views.push(OwnServerView { server, health, newest_image: Self::own_server_newest_image() });
        }
        Ok(views)
    }

    /// Tests `GET /healthz` and an authenticated `GET /v1/runs`, then saves the server.
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence when the server does not answer or refuses the key.
    pub async fn connect_own_server(&self, name: &str, url: &str, api_key: &str) -> AppResult<OwnServerView> {
        let parsed = http::check_server_url(url)?;
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(AppError::InvalidInput("Paste the server's access key".into()));
        }
        let base = parsed.as_str().trim_end_matches('/').to_owned();
        let health = http::check_health(self.http.as_ref(), &base).await;
        if !health.healthy {
            return Err(AppError::InvalidInput(format!("The server didn't answer. {}", health.message)));
        }
        http::fetch_cloud_runs(self.http.as_ref(), &base, api_key, 1).await.map_err(|error| match error {
            AppError::Credentials(_) => AppError::InvalidInput("The server didn't accept this access key".into()),
            other => AppError::InvalidInput(format!("The server answers but its runs can't be read: {other}")),
        })?;
        let server = self.db.add_own_server(name, &base)?;
        self.credentials.set_deploy_secret(&format!("server:{}", server.id), api_key)?;
        Ok(OwnServerView { server, health: Some(health), newest_image: Self::own_server_newest_image() })
    }

    fn own_server_newest_image() -> Option<String> {
        runtime_update::own_server_image(cli_release::GRAPHRT_CLI_VERSION)
    }

    pub fn remove_own_server(&self, server_id: &str) -> AppResult<()> {
        self.forget_device_codes(&OnlineTarget::Server { server_id: server_id.to_owned() }, None)?;
        self.db.remove_own_server(server_id)?;
        self.credentials.delete_deploy_secret(&format!("server:{server_id}"))
    }

    /// The folder of the agent files of `agent_id` that went online (`None` for an id that is
    /// no plain name, which never comes from the database).
    fn shipped_files_of(&self, agent_id: &str, environment: DeployEnvironment) -> Option<PathBuf> {
        let plain = |name: &str| {
            !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        };
        // Prod keeps the folder it always had; dev has its own next to it.
        plain(agent_id).then(|| self.shipped_dir.join(format!("{agent_id}{}", environment.name_suffix())))
    }

    /// Keeps the agent file that went online as `version`, and the files of the few versions
    /// before it. A file that cannot be kept only means a new key makes it again.
    fn keep_shipped_file(&self, agent_id: &str, environment: DeployEnvironment, version: &str, file: &Path) {
        let (Some(folder), Some(name)) = (self.shipped_files_of(agent_id, environment), file.file_name()) else {
            return;
        };
        if version.is_empty() || !version.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            log::warn!("the agent file of {agent_id} is not kept: `{version}` is no plain version label");
            return;
        }
        let target = folder.join(version);
        let kept = create_private_dir_all(&target).and_then(|()| std::fs::copy(file, target.join(name)));
        if let Err(error) = kept {
            log::warn!("could not keep the agent file of {agent_id} {version}: {error}");
            return;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else { return };
        let mut versions: Vec<(std::time::SystemTime, PathBuf)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
            .collect();
        versions.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
        for (_, old) in versions.into_iter().skip(SHIPPED_FILES_KEPT) {
            if let Err(error) = std::fs::remove_dir_all(&old) {
                log::warn!("could not remove the old agent file {}: {error}", old.display());
            }
        }
    }

    /// The agent file that went online as `version` of `agent_id`, when it was kept.
    fn shipped_file(&self, agent_id: &str, environment: DeployEnvironment, version: &str) -> Option<PathBuf> {
        if version.is_empty() || !version.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            return None;
        }
        let folder = self.shipped_files_of(agent_id, environment)?.join(version);
        ["agent.grt", "agent.yaml"].into_iter().map(|name| folder.join(name)).find(|path| path.is_file())
    }

    /// Forgets the agent files of an agent taken offline or deleted (they hold its workflows
    /// and knowledge passages).
    pub fn forget_shipped_files(&self, agent_id: &str) {
        self.forget_shipped_files_in(agent_id, DeployEnvironment::Prod);
        self.forget_shipped_files_in(agent_id, DeployEnvironment::Dev);
    }

    fn forget_shipped_files_in(&self, agent_id: &str, environment: DeployEnvironment) {
        let Some(folder) = self.shipped_files_of(agent_id, environment) else { return };
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("could not remove the agent files of {agent_id}: {error}"),
        }
    }

    /// Before a new key puts an agent file made again online (the one that went was not kept):
    /// it goes as a deploy would today, refused where a deploy is. The note says what of the
    /// spending limit stays on this computer, if any, so a new key never changes it unsaid.
    fn rebuild_for_new_key(&self, agent: &Agent, provider: DeployProvider) -> AppResult<Option<String>> {
        self.refuse_what_cannot_go(agent, provider)?;
        self.refuse_image_too_old(agent, provider, self.deploy_image(&agent.id)?.as_deref())?;
        let abilities = self.cli_abilities();
        let online = self.online_agent(agent)?;
        let helpers = self.bundled_helpers(&online)?;
        let stored = crate::engine::spending::load_for_run(&self.db, &agent.id)?;
        let carried = self.limit_in_agent_file(&online, &helpers, &abilities, abilities.limits_in_bundle)?;
        if stored == SpendingLimit::default() || carried == Some(stored) {
            return Ok(None);
        }
        Ok(Some(match carried {
            Some(_) => "Online, runs stop at its token limit: its money limit applies on this computer only.".into(),
            None => "Its spending limit applies on this computer only, so online runs have no limit.".into(),
        }))
    }

    /// What the installed tools cannot put online, checked again when it goes (the check ran
    /// before Review downloaded the tools, or an update skipped it): helpers the agent file
    /// cannot carry, and memory where the place refuses it.
    fn refuse_what_cannot_go(&self, agent: &Agent, provider: DeployProvider) -> AppResult<()> {
        let abilities = self.cli_abilities();
        let online = self.online_agent(agent)?;
        let (helpers, _) = self.helpers_or_problem(&online)?;
        let config_files = config_files_of(&online, &helpers);
        if !config_files.is_empty() {
            return Err(AppError::InvalidInput(compatibility::config_files_sentence(&config_files)));
        }
        let asks_helpers = !crate::agent_graph::abilities::listed_helpers(&online.flow_yaml)?.is_empty();
        let uses_abilities = asks_helpers
            || self.remembers_online(agent)?
            || crate::engine::spending::load_for_run(&self.db, &agent.id)? != SpendingLimit::default();
        if abilities.capabilities_unread && uses_abilities {
            return Err(AppError::InvalidInput(if abilities.capabilities_newer {
                "The graphrt tools are newer than this app reads: update the app, then put it online".into()
            } else {
                "The graphrt tools didn't say what they can put online: try again in a moment".into()
            }));
        }
        if asks_helpers && !abilities.helpers_in_bundle {
            return Err(AppError::InvalidInput(
                "The installed graphrt tools can't start helper agents online yet: turn off \"Ask other agents for \
                 help\" in the agent's abilities, or keep it on this computer"
                    .into(),
            ));
        }
        let support = online_support(&abilities);
        if !abilities.not_installed {
            use crate::credentials::ModelProvider;
            if !support.azure_openai && self.uses_model_provider(&online, ModelProvider::AzureOpenai)? {
                return Err(AppError::InvalidInput(AZURE_OPENAI_NEEDS_NEWER_TOOLS.into()));
            }
            if !support.deepseek && self.uses_model_provider(&online, ModelProvider::Deepseek)? {
                return Err(AppError::InvalidInput(DEEPSEEK_NEEDS_NEWER_TOOLS.into()));
            }
            let uses_bedrock = self.uses_model_provider(&online, ModelProvider::Bedrock)?;
            if !support.bedrock && uses_bedrock {
                return Err(AppError::InvalidInput(BEDROCK_NEEDS_NEWER_TOOLS.into()));
            }
            self.refuse_bedrock_on_lambda(&online, provider)?;
            if !support.azure_openai_embedder
                && crate::knowledge::bundle::uses_azure_openai_embeddings(&self.db, &online)?
            {
                return Err(AppError::InvalidInput(AZURE_OPENAI_EMBEDDINGS_NEED_NEWER_TOOLS.into()));
            }
        }
        if abilities.memory.of(provider) == Some(false) && self.remembers_online(agent)? {
            return Err(AppError::InvalidInput(format!(
                "{} can't keep what this agent remembers: choose another place to put it online",
                place_name(provider)
            )));
        }
        Ok(())
    }

    /// Whether the online copy `online` (or a helper its agent file carries) writes with `provider`.
    fn uses_model_provider(&self, online: &Agent, provider: crate::credentials::ModelProvider) -> AppResult<bool> {
        let (helpers, _) = self.helpers_or_problem(online)?;
        let name = provider.registry_name();
        for agent in std::iter::once(online).chain(&helpers) {
            if crate::flow::summarize_flow(&agent.flow_yaml)?.model_providers.iter().any(|known| known == name) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// AWS Lambda refuses `AWS_*` keys, so an online copy that writes with Amazon Bedrock (or keeps
    /// a backup there) cannot go there.
    fn refuse_bedrock_on_lambda(&self, online: &Agent, provider: DeployProvider) -> AppResult<()> {
        use crate::credentials::ModelProvider;
        if provider == DeployProvider::Aws
            && (self.uses_model_provider(online, ModelProvider::Bedrock)?
                || self.has_backup_on(online, ModelProvider::Bedrock)?)
        {
            return Err(AppError::InvalidInput(BEDROCK_NOT_ON_LAMBDA.into()));
        }
        Ok(())
    }

    /// Whether the online copy `online` (or a helper its agent file carries) keeps a backup model
    /// on `provider`.
    fn has_backup_on(&self, online: &Agent, provider: crate::credentials::ModelProvider) -> AppResult<bool> {
        let (helpers, _) = self.helpers_or_problem(online)?;
        let name = provider.registry_name();
        for agent in std::iter::once(online).chain(&helpers) {
            if crate::model_fallbacks::fallback_providers(&agent.flow_yaml)?.iter().any(|known| known == name) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the online copy of `agent` remembers people: its workflow or one of the helpers
    /// its agent file carries, in the versions that go online.
    fn remembers_online(&self, agent: &Agent) -> AppResult<bool> {
        let online = self.online_agent(agent)?;
        let (helpers, _) = self.helpers_or_problem(&online)?;
        Ok(remembers_with(&online, &helpers))
    }

    /// `agent` as it runs outside this app: a chatbot's setup of its version is part of the
    /// workflow ([`crate::chatbot_setup::flow_for_online`]), so the online copy and agent files
    /// answer as the checked and released version did here.
    fn online_agent(&self, agent: &Agent) -> AppResult<Agent> {
        Ok(self.online_agent_fitted(agent)?.0)
    }

    /// [`Self::online_agent`], the backup models it leaves on this computer (only those the installed tools can ask
    /// online go, see [`compatibility::fallback_runs_online`]), and the settings fitted to the models online or that
    /// a model online refuses and nothing could fit (a backup, a prompt that ends with an assistant message).
    fn online_agent_fitted(
        &self,
        agent: &Agent,
    ) -> AppResult<(Agent, Vec<crate::model_fallbacks::Fallback>, Vec<crate::agent_graph::model_fit::FitChange>)> {
        let mut online = agent.clone();
        let flow_yaml = crate::chatbot_setup::flow_for_online(&self.db, agent)?;
        // Asked only when the agent has backups: most agents have none.
        let (flow_yaml, left) = if crate::model_fallbacks::fallback_providers(&flow_yaml)?.is_empty() {
            (flow_yaml, Vec::new())
        } else {
            let support = online_support(&self.cli_abilities());
            crate::model_fallbacks::keep_fallbacks(&flow_yaml, &|fallback| {
                compatibility::fallback_runs_online(&fallback.provider, support)
            })?
        };
        // An online graphrt older than 2.0.0 refuses an agent step's own limits: its copy goes without them.
        let flow_yaml =
            if crate::flow::agent_profile::knows_step_limits(self.cli_abilities().graphrt_version.as_deref()) {
                flow_yaml
            } else {
                crate::flow::agent_profile::without_step_limits(flow_yaml)
            };
        // Online there is no `model_rules::RuleFittedModel`: each step goes with only the settings its model takes.
        let (flow_yaml, changes) = crate::agent_graph::model_fit::fit_document(&flow_yaml);
        online.flow_yaml = flow_yaml;
        Ok((online, left, changes))
    }

    /// What [`Self::online_agent_fitted`] changes or cannot fit, for the agent and the helpers its copy carries,
    /// one line each, and apart from them the steps that fail online whatever is fitted
    /// ([`compatibility::fails_online`]).
    fn settings_fitted_online(
        &self,
        agent: &Agent,
        own: Vec<crate::agent_graph::model_fit::FitChange>,
    ) -> (Vec<String>, Vec<String>) {
        let mut found: Vec<(Option<String>, crate::agent_graph::model_fit::FitChange)> =
            own.into_iter().map(|change| (None, change)).collect();
        let helpers = std::cell::RefCell::new(Vec::new());
        // The helpers' problems are told by their own item of the check.
        let _ = agent_file::bundled_helpers(&self.db, agent, &|helper| {
            let (online, _, changes) = self.online_agent_fitted(helper)?;
            helpers.borrow_mut().extend(changes.into_iter().map(|change| (Some(helper.name.clone()), change)));
            Ok(online)
        });
        found.extend(helpers.into_inner());
        let (failing, fitted): (Vec<_>, Vec<_>) =
            found.into_iter().partition(|(_, change)| compatibility::fails_online(change));
        let mut lines: Vec<String> = fitted
            .iter()
            .map(|(helper, change)| compatibility::describe_fit_change(helper.as_deref(), change))
            .collect();
        lines.dedup();
        let mut failing: Vec<String> = failing
            .iter()
            .map(|(helper, change)| compatibility::failing_online_sentence(helper.as_deref(), change))
            .collect();
        failing.dedup();
        (lines, failing)
    }

    /// The agent as a `.grt` bundle: its workflow plus, when it uses knowledge, the knowledge
    /// bases (passages and chunking settings), so `graphrt serve` searches and indexes the
    /// same way as this app; the helper agents it may ask (see [`agent_file`]); and, with
    /// `limit` (see [`Self::limit_in_agent_file`]), that spending limit and, with a money limit,
    /// the prices it is counted with. Every path that packages an agent goes through here.
    fn agent_bundle(&self, agent: &Agent, limit: Option<SpendingLimit>) -> AppResult<Vec<u8>> {
        // Plugin tools the owner lets run without asking do so online too.
        use crate::agent_graph::auto_approve::with_auto_approved;
        let knowledge = crate::knowledge::bundle::knowledge_for_bundle(
            &self.db,
            agent,
            self.provider_abilities().host_openai_embedder,
        )?;
        let helpers = self.bundled_helpers(agent)?;
        let bundle_error =
            |error: graphrt_bundle::BundleError| AppError::Workflow(format!("could not build the agent file: {error}"));
        let mut builder =
            graphrt_bundle::BundleBuilder::new(deployment_name_for(agent), format!("{}.0.0", agent.current_version))
                .description(agent.description.clone())
                .workflow("workflow.yaml", with_auto_approved(&agent.flow_yaml)?)
                .map_err(bundle_error)?;
        for helper in &helpers {
            builder = builder
                .workflow(&agent_file::helper_path(&helper.id), with_auto_approved(&helper.flow_yaml)?)
                .map_err(bundle_error)?;
        }
        if let Some(knowledge) = &knowledge {
            builder = builder.knowledge(&knowledge.config_json, knowledge.directory.path()).map_err(bundle_error)?;
        }
        if let Some(limit) = limit {
            builder = builder.limits(agent_file::bundle_limits(limit));
            if limit.max_cost_micros.is_some() {
                let flows: Vec<&str> = std::iter::once(agent.flow_yaml.as_str())
                    .chain(helpers.iter().map(|helper| helper.flow_yaml.as_str()))
                    .collect();
                if let Some(prices) = agent_file::prices_file(&flows)? {
                    builder = builder.providers(&prices).map_err(bundle_error)?;
                }
            }
        }
        builder.build().map_err(bundle_error)
    }

    /// The spending limit the agent file of `online` with `helpers` carries: `None` without
    /// one, or when `carried` is false (tools that cannot carry limits). See
    /// [`agent_file::limit_for_agent_file`] for its money part, which goes only with tools that
    /// take prices alone (any providers entry would replace the server's own provider).
    fn limit_in_agent_file(
        &self,
        online: &Agent,
        helpers: &[Agent],
        abilities: &cli::CliAbilities,
        carried: bool,
    ) -> AppResult<Option<SpendingLimit>> {
        if !carried {
            return Ok(None);
        }
        let stored = crate::engine::spending::load_for_run(&self.db, &online.id)?;
        let flows: Vec<&str> = std::iter::once(online).chain(helpers).map(|agent| agent.flow_yaml.as_str()).collect();
        Ok(agent_file::limit_for_agent_file(stored, abilities.prices_only, &agent_file::unpriced_models(&flows)?))
    }

    /// The helper agents the agent file of `agent` carries, as they run online.
    fn bundled_helpers(&self, agent: &Agent) -> AppResult<Vec<Agent>> {
        agent_file::bundled_helpers(&self.db, agent, &|helper| self.online_agent(helper))
    }

    /// Writes the file `graphrt deploy` ships into `work_dir`: a `.grt` bundle when the agent
    /// uses knowledge, asks helper agents, or has a spending limit the online copy can keep
    /// (so the online copy runs as it does here), plain YAML otherwise.
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence when the agent file is larger than the installed
    /// graphrt tools put online (tools that predate large agents).
    fn write_deploy_file(&self, agent: &Agent, work_dir: &Path) -> AppResult<PathBuf> {
        let agent = &self.online_agent(agent)?;
        let abilities = self.cli_abilities();
        let uses_knowledge = crate::knowledge::bundle::uses_knowledge(&self.db, agent)?;
        let has_helpers = !crate::agent_graph::abilities::listed_helpers(&agent.flow_yaml)?.is_empty();
        let helpers = self.bundled_helpers(agent)?;
        let limit = self.limit_in_agent_file(agent, &helpers, &abilities, abilities.limits_in_bundle)?;
        let (file_name, bytes) = if uses_knowledge || has_helpers || limit.is_some() {
            let bytes = self.agent_bundle(agent, limit)?;
            if bytes.len() > MAX_DEPLOY_FILE_BYTES && !abilities.large_agents {
                return Err(AppError::InvalidInput(knowledge_too_large_message(bytes.len())));
            }
            ("agent.grt", bytes)
        } else {
            ("agent.yaml", agent.flow_yaml.clone().into_bytes())
        };
        let agent_file = work_dir.join(file_name);
        std::fs::write(&agent_file, bytes)
            .map_err(|error| AppError::Internal(format!("could not write the agent file: {error}")))?;
        Ok(agent_file)
    }

    /// Writes the agent's release in use as a `.grt` bundle (or plain YAML when `path` ends in `.yaml` / `.yml`).
    /// A bundle carries the knowledge bases the agent uses (passages and chunking settings), its
    /// helper agents and its spending limit (format 2: a server too old to keep the limit
    /// refuses it instead of running without it). Keys are never inside: the IT team adds
    /// them on the server.
    ///
    /// # Errors
    /// `InvalidInput` asking for a bundle when the agent asks helpers and `path` is YAML (one
    /// workflow file cannot carry them).
    pub fn export_agent_file(&self, agent_id: &str, path: &Path) -> AppResult<PathBuf> {
        let released = self.db.released_agent(agent_id)?;
        let (agent, _, changes) = self.online_agent_fitted(&released)?;
        // A step that fails on every run of the file is refused here, as before putting it online.
        let (_, failing) = self.settings_fitted_online(&agent, changes);
        if !failing.is_empty() {
            return Err(AppError::InvalidInput(failing.join(" ")));
        }
        let extension =
            path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase();
        let bytes = if extension == "yaml" || extension == "yml" {
            if !crate::agent_graph::abilities::listed_helpers(&agent.flow_yaml)?.is_empty() {
                return Err(AppError::InvalidInput(
                    "This agent asks other agents for help, which only a .grt agent file carries: save it as .grt"
                        .into(),
                ));
            }
            if crate::engine::spending::load_for_run(&self.db, &agent.id)?
                != crate::engine::spending::SpendingLimit::default()
            {
                return Err(AppError::InvalidInput(
                    "This agent has a spending limit per run, which only a .grt agent file carries: save it as .grt"
                        .into(),
                ));
            }
            agent.flow_yaml.clone().into_bytes()
        } else {
            self.agent_bundle(&agent, self.exported_limit(&agent)?)?
        };
        std::fs::write(path, bytes)
            .map_err(|error| AppError::Internal(format!("could not save {}: {error}", path.display())))?;
        Ok(path.to_path_buf())
    }

    /// The spending limit of an agent file for an own server: all of it, prices alone with a
    /// money limit (the file is format 2, so a server too old to keep limits refuses it).
    ///
    /// # Errors
    /// `InvalidInput` naming the models without a price when there is a money limit: graphrt
    /// would refuse them, and dropping the money part unsaid would let runs spend more.
    fn exported_limit(&self, agent: &Agent) -> AppResult<Option<SpendingLimit>> {
        let stored = crate::engine::spending::load_for_run(&self.db, &agent.id)?;
        let helpers = self.bundled_helpers(agent)?;
        let flows: Vec<&str> = std::iter::once(agent).chain(&helpers).map(|agent| agent.flow_yaml.as_str()).collect();
        let unpriced = agent_file::unpriced_models(&flows)?;
        if stored.max_cost_micros.is_some() && !unpriced.is_empty() {
            return Err(AppError::InvalidInput(format!(
                "The money limit can't count {}, which the app has no price for: choose a model it knows the price \
                 of, or keep only a token limit",
                unpriced.join(", ")
            )));
        }
        Ok(agent_file::limit_for_agent_file(stored, true, &[]))
    }

    /// Delete all data: forgets every deploy credential in the keychain (before the rows go).
    pub fn forget_all_secrets(&self) {
        let forget = |name: String| {
            if let Err(error) = self.credentials.delete_deploy_secret(&name) {
                log::warn!("could not remove a deploy credential: {error}");
            }
        };
        for provider in ALL_DEPLOY_PROVIDERS {
            forget(Self::account_secret_name(provider));
        }
        let forget_codes = |target: OnlineTarget| {
            if let Err(error) = self.forget_device_codes(&target, None) {
                log::warn!("could not remove the pairing codes of a phone: {error}");
            }
        };
        for deployment in self.db.list_deployments().unwrap_or_default() {
            forget(format!("key:{}", deployment.agent_id));
            forget_codes(OnlineTarget::Agent { agent_id: deployment.agent_id });
        }
        for server in self.db.list_own_servers().unwrap_or_default() {
            forget(format!("server:{}", server.id));
            forget_codes(OnlineTarget::Server { server_id: server.id });
        }
    }
}

/// The web address a first deploy is expected to get (the provider may give another one).
fn expected_address(provider: DeployProvider, deployment_name: &str) -> String {
    match provider {
        // `https://<service>-<hash>-<region code>.a.run.app`: the hash is Cloud Run's.
        DeployProvider::GoogleCloud => format!("{deployment_name}-….a.run.app"),
        // A Function URL: `https://<id>.lambda-url.<region>.on.aws`.
        DeployProvider::Aws => "….lambda-url.on.aws".to_owned(),
        _ => format!("{deployment_name}.fly.dev"),
    }
}

/// The plain message of a deploy that failed after the provider already stored its new API key.
fn failure_with_live_key_message(provider: DeployProvider, is_first: bool, message: &str) -> String {
    let provider_name = provider.display_name();
    if is_first {
        format!(
            "Its online copy was created on {provider_name} and its access key is saved, but it didn't start: {message}. \
             Try again, or remove what was created."
        )
    } else {
        format!(
            "A new access key is saved, but this update didn't finish: {message}. The earlier version keeps answering."
        )
    }
}

/// `graphrt --version` must run.
fn check_cli_runs(executable: &Path) -> AppResult<()> {
    let output = std::process::Command::new(executable)
        .arg("--version")
        .output()
        .map_err(|error| AppError::InvalidInput(format!("the graphrt tools do not start on this computer: {error}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(AppError::InvalidInput("the graphrt tools do not start on this computer".into()))
    }
}
