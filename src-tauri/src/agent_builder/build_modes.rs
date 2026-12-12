//! The mode a new agent is built in on Graphrt Credit (item 374): `good` (the router picks, Claude drafts and repairs,
//! as before) or `economy` (named cheap models per role). The person picks one on the New agent page, which shows
//! what a build of each mode costs. The modes, their models and their estimates are in `build_modes.yaml`.
//!
//! A mode whose models the router does not list (`GET /v1/models`) is not offered, so the app can ship before the
//! router serves them: the economy mode appears once the router names both models.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::BuildStage;
use crate::credentials::{ModelChoice, ModelProvider};

const CONFIG: &str = include_str!("build_modes.yaml");

/// What a build of one mode costs, in rupiah: the low and the high end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
// snake_case in `build_modes.yaml`, camelCase for the screen.
#[serde(rename_all(serialize = "camelCase"))]
pub struct Estimate {
    pub with_example_files: [u64; 2],
    pub without_example_files: [u64; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Mode {
    pub id: String,
    /// The model of the first draft; empty: the call is left as it was (`graphrt-auto`).
    #[serde(default)]
    pub draft: String,
    /// The model of the repair rounds; empty: left as it was.
    #[serde(default)]
    pub repair: String,
    /// The model that drafts a chat change after the build (its repairs use `repair`); empty: left as it was.
    #[serde(default)]
    pub change: String,
    /// After this many repair rounds on `repair` in one build or change, the rest use `repair_then` (0: never).
    #[serde(default)]
    pub repair_after: u32,
    /// The model of the repair rounds after `repair_after`; empty: `repair` to the end.
    #[serde(default)]
    pub repair_then: String,
    /// The model the answers of a chatbot built in this mode are written by (its steps asked for `graphrt-auto`, where
    /// the router picked Opus or Sonnet for a FAQ answer); empty: left to the router.
    #[serde(default)]
    pub chatbot: String,
    /// Most fixes the check after a chat change asks for (none: the check's own `max_repairs`).
    #[serde(default)]
    pub change_check_rounds: Option<usize>,
    /// Most repair rounds of each of those fixes (none: as any change).
    #[serde(default)]
    pub change_check_repairs: Option<usize>,
    pub estimate_idr: Estimate,
}

impl Mode {
    /// The models this mode names (none for a mode that leaves every call to the router).
    fn named_models(&self) -> Vec<&str> {
        [self.draft.trim(), self.repair.trim(), self.change.trim(), self.repair_then.trim(), self.chatbot.trim()]
            .into_iter()
            .filter(|model| !model.is_empty())
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModesConfig {
    pub default: String,
    pub modes: Vec<Mode>,
}

impl ModesConfig {
    fn mode(&self, id: &str) -> Option<&Mode> {
        self.modes.iter().find(|mode| mode.id == id.trim())
    }
}

/// The config; with no mode at all (and a logged error) when the file does not read.
pub fn config() -> &'static ModesConfig {
    static PARSED: OnceLock<ModesConfig> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<ModesConfig>(CONFIG).unwrap_or_else(|error| {
            log::error!("build_modes.yaml is not valid: {error}");
            ModesConfig { default: String::new(), modes: Vec::new() }
        })
    })
}

/// The models of a build in one mode: the model a call of a stage names instead of the builder's own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StageModels {
    draft: Option<String>,
    repair: Option<String>,
    /// The repair model after `repair_after` rounds, and that count.
    repair_then: Option<String>,
    repair_after: u32,
    /// The model of a chatbot's answers ([`Mode::chatbot`]).
    chatbot: Option<String>,
}

impl StageModels {
    /// The models of mode `id` (the default mode for `None`): none for an unknown mode and for a mode that names no
    /// model. A builder that is not on Graphrt Credit never uses them ([`named_model`]).
    pub fn of(config: &ModesConfig, id: Option<&str>) -> Self {
        let Some(mode) = config.mode(id.unwrap_or(&config.default)) else { return Self::default() };
        let named = |model: &str| Some(model.trim().to_owned()).filter(|model| !model.is_empty());
        Self {
            draft: named(&mode.draft),
            repair: named(&mode.repair),
            repair_then: named(&mode.repair_then),
            repair_after: mode.repair_after,
            chatbot: named(&mode.chatbot),
        }
    }

    /// The models of a chat change of an agent built in mode `id`: its first draft names the mode's `change` model,
    /// its repairs the `repair` model.
    pub fn for_changes(config: &ModesConfig, id: Option<&str>) -> Self {
        let Some(mode) = config.mode(id.unwrap_or(&config.default)) else { return Self::default() };
        let named = |model: &str| Some(model.trim().to_owned()).filter(|model| !model.is_empty());
        Self {
            draft: named(&mode.change),
            repair: named(&mode.repair),
            repair_then: named(&mode.repair_then),
            repair_after: mode.repair_after,
            chatbot: named(&mode.chatbot),
        }
    }

    /// The model a call of `stage` names, when this mode names one for it. A draft names the draft model, a repair
    /// round the repair model; the checks and questions keep the builder's own.
    pub(crate) fn for_stage(&self, stage: BuildStage) -> Option<&str> {
        match stage {
            BuildStage::Drafting => self.draft.as_deref(),
            BuildStage::Repairing => self.repair.as_deref(),
            _ => None,
        }
    }

    /// The model of repair round `round` (0 for the first): the repair model, then `repair_then` from round
    /// `repair_after` on. Item 374's round 2: an economy build sent eight repair rounds to Flash-Lite, each patch
    /// breaking something the last one had right, and ended with no agent; the draft model writes the rest.
    fn for_repair(&self, round: u32) -> Option<&str> {
        match (&self.repair_then, self.repair_after) {
            (Some(then), after) if after > 0 && round >= after => Some(then.as_str()),
            _ => self.repair.as_deref(),
        }
    }
}

/// The limits of the check after a chat change of an agent built in mode `id` (the default mode for `None`).
pub(crate) fn change_check_limits(
    config: &ModesConfig,
    id: Option<&str>,
) -> crate::agent_builder::brief_check::after_change::Limits {
    let mode = config.mode(id.unwrap_or(&config.default));
    crate::agent_builder::brief_check::after_change::Limits {
        rounds: mode.and_then(|mode| mode.change_check_rounds),
        repairs: mode.and_then(|mode| mode.change_check_repairs),
    }
}

/// Agent setting of the build mode an agent was built in.
pub const SETTING_KEY: &str = "build_mode";

/// Keeps the mode `id` an agent was built in (the default mode for `None`, an unknown id is not kept), so its chat
/// changes after the build are made in it, also after the app is opened again. A failure is logged: the changes then
/// use the default mode.
pub fn save_mode(db: &crate::storage::Database, agent_id: &str, id: Option<&str>) {
    let config = config();
    let Some(mode) = config.mode(id.unwrap_or(&config.default)) else {
        log::info!("agent {agent_id}: the build mode {id:?} is not in build_modes.yaml and is not kept");
        return;
    };
    if let Err(error) = db.set_agent_setting(agent_id, SETTING_KEY, &serde_json::Value::String(mode.id.clone())) {
        log::warn!("could not keep the build mode of agent {agent_id}: {error}");
    }
}

/// The mode agent `agent_id` was built in; `None` for an agent built before modes (its changes use the default).
pub fn saved_mode(db: &crate::storage::Database, agent_id: &str) -> Option<String> {
    match db.get_agent_setting(agent_id, SETTING_KEY) {
        Ok(value) => value.and_then(|value| value.as_str().map(str::to_owned)),
        Err(error) => {
            log::warn!("could not read the build mode of agent {agent_id}: {error}");
            None
        }
    }
}

/// `flow_yaml` of a chatbot (it has an `answer` step) with the model of the build mode running now on the steps that asked
/// the router to pick (`graphrt-auto`): in a mode that names none, outside a build or for any other agent it is as it was.
pub(crate) fn name_the_chatbot_model(flow_yaml: String) -> String {
    let Some(model) = STAGE_MODELS.try_with(|models| models.chatbot.clone()).ok().flatten() else { return flow_yaml };
    let Ok(mut document) = serde_saphyr::from_str::<serde_json::Value>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(|nodes| nodes.as_array_mut()) else {
        return flow_yaml;
    };
    if !nodes.iter().any(|node| node.get("type").and_then(|kind| kind.as_str()) == Some("answer")) {
        return flow_yaml;
    }
    let mut changed = false;
    for node in nodes {
        if node.pointer("/model/name").and_then(|name| name.as_str()) == Some("graphrt-auto") {
            node["model"]["name"] = serde_json::Value::String(model.clone());
            changed = true;
        }
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&document).unwrap_or(flow_yaml)
}

tokio::task_local! {
    static STAGE_MODELS: StageModels;
    /// The repair rounds of the build or change running now.
    static REPAIR_ROUNDS: std::sync::Arc<std::sync::atomic::AtomicU32>;
}

/// Runs `future` (one build) with the models of its mode. A task spawned inside does not inherit them.
pub async fn in_mode<F: std::future::Future>(models: StageModels, future: F) -> F::Output {
    let rounds = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    STAGE_MODELS.scope(models, REPAIR_ROUNDS.scope(rounds, future)).await
}

/// The model a builder call of `stage` names in the mode of the build running now; `None` outside a build, in a mode
/// that leaves the call to the router, and for a builder that is not on Graphrt Credit.
pub(crate) fn named_model(stage: BuildStage, choice: &ModelChoice) -> Option<String> {
    if choice.provider != ModelProvider::Graphrt {
        return None;
    }
    STAGE_MODELS
        .try_with(|models| {
            if stage == BuildStage::Repairing {
                let round = REPAIR_ROUNDS
                    .try_with(|rounds| rounds.fetch_add(1, std::sync::atomic::Ordering::SeqCst))
                    .unwrap_or(0);
                return models.for_repair(round).map(str::to_owned);
            }
            models.for_stage(stage).map(str::to_owned)
        })
        .ok()
        .flatten()
}

/// One mode as the New agent page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildModeOption {
    pub id: String,
    pub estimate_idr: Estimate,
}

/// The modes the New agent page offers, and the one picked when the person picks none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildModes {
    pub default: String,
    /// Empty when there is nothing to choose (a builder on the person's own key, or only one mode the router serves).
    pub modes: Vec<BuildModeOption>,
}

/// The modes of `config` whose models are all in `served` (what the router lists); the default always, when it names
/// no model. Fewer than two: nothing to choose, and the list is empty.
pub fn offered(config: &ModesConfig, served: &[String]) -> BuildModes {
    let modes: Vec<BuildModeOption> = config
        .modes
        .iter()
        .filter(|mode| mode.named_models().iter().all(|model| served.iter().any(|name| name == model)))
        .map(|mode| BuildModeOption { id: mode.id.clone(), estimate_idr: mode.estimate_idr })
        .collect();
    let modes = if modes.len() < 2 { Vec::new() } else { modes };
    BuildModes { default: config.default.clone(), modes }
}

/// How long the router's list of models is reused.
const SERVED_TTL: Duration = Duration::from_secs(10 * 60);

/// The router at a base URL and the models it listed, with when.
static SERVED: Mutex<Option<(String, Instant, Vec<String>)>> = Mutex::new(None);

/// The models the router at `base_url` listed less than [`SERVED_TTL`] ago.
pub fn remembered_served(base_url: &str) -> Option<Vec<String>> {
    let cache = SERVED.lock().ok()?;
    let (url, at, models) = cache.as_ref()?;
    (url == base_url && at.elapsed() < SERVED_TTL).then(|| models.clone())
}

/// Keeps `models`, what the router at `base_url` lists, and gives them back. An empty list is not kept: the router
/// may list them a moment later.
pub fn remember_served(base_url: &str, models: Vec<String>) -> Vec<String> {
    if !models.is_empty() {
        if let Ok(mut cache) = SERVED.lock() {
            *cache = Some((base_url.to_owned(), Instant::now(), models.clone()));
        }
    }
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    fn served(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_file_has_a_good_default_and_an_economy_mode_of_gemini_models() {
        let parsed = serde_saphyr::from_str::<ModesConfig>(CONFIG);
        assert!(parsed.is_ok(), "build_modes.yaml does not read: {parsed:?}");
        let config = config();
        assert_eq!(config.default, "good", "owner decision: the good mode is the default, report agents included");
        let good = config.mode("good").expect("a good mode");
        assert!(good.named_models().is_empty(), "the good mode leaves every call to the router");
        let economy = config.mode("economy").expect("an economy mode");
        assert_eq!((economy.draft.as_str(), economy.repair.as_str()), ("gemini-3.8-flash", "gemini-3.5-flash-lite"));
        assert_eq!(economy.change, "gemini-3.5-flash-lite", "a chat change drafts on the repair model (item 373)");
        // Each estimate is a range, and the economy mode costs less than the good one.
        for mode in &config.modes {
            for [low, high] in [mode.estimate_idr.with_example_files, mode.estimate_idr.without_example_files] {
                assert!(low > 0 && low <= high, "{}: {low}..{high}", mode.id);
            }
        }
        assert!(economy.estimate_idr.with_example_files[1] < good.estimate_idr.with_example_files[1]);
        // Both models are priced for the build's meter.
        let spend = include_str!("build_spend.yaml");
        for model in economy.named_models() {
            assert!(spend.contains(&format!("  {model}: ")), "{model} has no price in build_spend.yaml");
        }
    }

    #[test]
    fn a_mode_is_offered_only_when_the_router_lists_its_models() {
        let config = config();
        let ids = |modes: &BuildModes| modes.modes.iter().map(|mode| mode.id.clone()).collect::<Vec<_>>();
        let both = offered(config, &served(&["graphrt-auto", "gemini-3.5-flash-lite", "gemini-3.8-flash"]));
        assert_eq!(ids(&both), ["good", "economy"]);
        assert_eq!(both.default, "good");
        // One model missing, or a router that could not be read: nothing to choose.
        for served_now in [served(&["graphrt-auto", "gemini-3.5-flash-lite"]), Vec::new()] {
            let offered_now = offered(config, &served_now);
            assert!(offered_now.modes.is_empty(), "{served_now:?}");
            assert_eq!(offered_now.default, "good");
        }
    }

    #[test]
    fn the_models_of_a_mode_are_named_by_stage_inside_a_build_on_graphrt_credit_only() {
        let config = config();
        let economy = StageModels::of(config, Some("economy"));
        assert_eq!(economy.for_stage(BuildStage::Drafting), Some("gemini-3.8-flash"));
        assert_eq!(economy.for_stage(BuildStage::Repairing), Some("gemini-3.5-flash-lite"));
        assert_eq!(economy.for_stage(BuildStage::Checking), None);
        assert_eq!(StageModels::of(config, None), StageModels::default());
        let changes = StageModels::for_changes(config, Some("economy"));
        assert_eq!(changes.for_stage(BuildStage::Drafting), Some("gemini-3.5-flash-lite"));
        assert_eq!(changes.for_stage(BuildStage::Repairing), Some("gemini-3.5-flash-lite"));
        assert_eq!(StageModels::for_changes(config, Some("good")), StageModels::default());
        assert_eq!(StageModels::for_changes(config, None), StageModels::default());
        assert_eq!(StageModels::of(config, Some("unknown")), StageModels::default());

        let credit = ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() };
        let own = ModelChoice { provider: ModelProvider::Openai, name: "gpt-4o-mini".into() };
        assert_eq!(named_model(BuildStage::Drafting, &credit), None, "outside a build");
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let (on_credit, on_own) = runtime.block_on(in_mode(economy, async {
            (named_model(BuildStage::Repairing, &credit), named_model(BuildStage::Repairing, &own))
        }));
        assert_eq!(on_credit.as_deref(), Some("gemini-3.5-flash-lite"));
        assert_eq!(on_own, None);
    }

    /// Item 374's round 2: eight Flash-Lite repair rounds ended an economy build with no agent. The first three
    /// rounds of a build or a change stay on Flash-Lite, the rest go to the draft model; each change counts anew.
    #[test]
    fn repairs_after_three_rounds_go_to_the_draft_model() {
        let config = config();
        let credit = ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() };
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let rounds = |models: StageModels| {
            runtime.block_on(in_mode(models, async {
                (0..5).map(|_| named_model(BuildStage::Repairing, &credit).unwrap_or_default()).collect::<Vec<_>>()
            }))
        };
        let lite = "gemini-3.5-flash-lite";
        let flash = "gemini-3.8-flash";
        assert_eq!(rounds(StageModels::of(config, Some("economy"))), [lite, lite, lite, flash, flash]);
        assert_eq!(rounds(StageModels::for_changes(config, Some("economy"))), [lite, lite, lite, flash, flash]);
        // The draft and the good mode are as they were.
        assert_eq!(rounds(StageModels::of(config, Some("good"))), ["", "", "", "", ""]);
        let drafts = runtime.block_on(in_mode(StageModels::of(config, Some("economy")), async {
            (named_model(BuildStage::Drafting, &credit), named_model(BuildStage::Drafting, &credit))
        }));
        assert_eq!(drafts, (Some(flash.to_owned()), Some(flash.to_owned())));
    }

    #[test]
    fn the_routers_list_is_remembered_per_router_and_never_empty() {
        let url = "https://router.test/v1-remember";
        assert_eq!(remember_served(url, Vec::new()), Vec::<String>::new());
        assert_eq!(remembered_served(url), None);
        remember_served(url, served(&["gemini-3.8-flash"]));
        assert_eq!(remembered_served(url), Some(served(&["gemini-3.8-flash"])));
        assert_eq!(remembered_served("https://other.test/v1"), None);
    }

    /// Item 375's uc02: the FAQ answers of a chatbot went through the model the router picked (Opus, Sonnet).
    #[test]
    fn a_chatbot_built_in_economy_answers_with_the_economy_model_and_no_other_agent_does() {
        let config = config();
        let chatbot = "graph:\n  nodes:\n    - { id: a, type: llm, model: { provider: graphrt, name: graphrt-auto } }\n    - { id: r, type: answer, answer: x }\n  edges: []\n";
        let task = chatbot.replace("type: answer", "type: end");
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let (economy, good, outside) = runtime.block_on(async {
            let economy = in_mode(StageModels::of(config, Some("economy")), async {
                (name_the_chatbot_model(chatbot.to_owned()), name_the_chatbot_model(task.clone()))
            })
            .await;
            let good =
                in_mode(StageModels::of(config, Some("good")), async { name_the_chatbot_model(chatbot.to_owned()) })
                    .await;
            (economy, good, name_the_chatbot_model(chatbot.to_owned()))
        });
        assert!(economy.0.contains("gemini-3.5-flash-lite") && !economy.0.contains("graphrt-auto"), "{}", economy.0);
        assert_eq!(economy.1, task, "an agent that is not a chatbot is left to the router");
        assert_eq!(good, chatbot);
        assert_eq!(outside, chatbot);
    }
}
