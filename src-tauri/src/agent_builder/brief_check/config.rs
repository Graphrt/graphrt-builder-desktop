//! `brief_check.yaml`: the models, limits, checks and words of the check against the request.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;

use super::checklist::Check;
use super::money_scale::MoneyCurrency;

const CONFIG: &str = include_str!("../brief_check.yaml");

/// When an item of the app is on the checklist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AppWhen {
    /// The agent runs on example files.
    ExampleFiles,
    /// One of the example files is a deck the agent fills.
    Deck,
    /// The agent covers one brand or store (a start input for one, or a request that names one).
    SingleScope,
    /// The example files label figures with a currency `money_currencies` knows ("CRM Sales (USD)").
    MoneyLabels,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct AppText {
    pub en: String,
    pub id: String,
}

/// An item the app puts on every checklist that fits, checked by program.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct AppItem {
    pub id: String,
    pub when: AppWhen,
    #[serde(default)]
    pub required: bool,
    pub check: Check,
    pub text: AppText,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct RoundEstimate {
    pub with_example_files: u64,
    pub without_example_files: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct BriefCheckConfig {
    pub providers: Vec<String>,
    pub checklist_model: String,
    pub judge_model: String,
    pub run_model: String,
    pub run_model_drop_params: Vec<String>,
    /// The note a model step with a structured answer gets on the cheap model (`{schema}` is its schema), and the
    /// output it may write: the router sends no `response_format` to a named model, so only the prompt asks for JSON.
    #[serde(default)]
    pub run_model_json_note: String,
    #[serde(default)]
    pub run_model_max_tokens: u64,
    /// Most `revise` rounds of a step on the cheap model (0: as the step says).
    #[serde(default)]
    pub run_model_revise_rounds: u64,
    pub cheap_model_failures: Vec<String>,
    pub agent_model_run_estimate_idr: u64,
    pub max_items: usize,
    pub max_repairs: usize,
    pub installable_plugins: Vec<String>,
    pub install_seconds: u64,
    pub round_estimate_idr: RoundEstimate,
    pub evidence_chars: usize,
    pub read_output_chars: usize,
    pub ask_wait_seconds: u64,
    pub max_reply_tokens: u32,
    pub meta_phrases: Vec<String>,
    /// Regular expressions of text that leaked into a result (raw JSON, a path of this computer).
    pub leak_patterns: Vec<String>,
    pub zero_money_pattern: String,
    /// Regular expressions of a money amount written as stored, not as a report shows it.
    pub bad_money_patterns: Vec<String>,
    /// Regular expressions of a rate written as a raw ratio (`rate_format`).
    #[serde(default)]
    pub bad_rate_patterns: Vec<String>,
    /// Regular expressions of checklist items the app leaves out: where the figures come from (item 374).
    #[serde(default)]
    pub checklist_drop_patterns: Vec<String>,
    /// The currencies `money_scale` knows: how a text writes them and how the example files label their figures.
    #[serde(default)]
    pub money_currencies: Vec<MoneyCurrency>,
    /// Words after an amount that multiply it (`M`, `juta`), lowercase, for `money_scale`.
    #[serde(default)]
    pub money_multipliers: HashMap<String, f64>,
    /// How many times the sum of the example files' figures in a currency an amount in it may be.
    #[serde(default)]
    pub money_ceiling_factor: f64,
    /// Kind name to what it checks, for the checklist prompt.
    pub check_kinds: BTreeMap<String, String>,
    pub checklist_prompt: String,
    pub judge_prompt: String,
    pub fix_request: String,
    pub app_items: Vec<AppItem>,
}

impl Default for BriefCheckConfig {
    /// A check that never runs: no provider gets it while the file does not read.
    fn default() -> Self {
        Self {
            providers: Vec::new(),
            checklist_model: String::new(),
            judge_model: String::new(),
            run_model: String::new(),
            run_model_drop_params: Vec::new(),
            run_model_json_note: String::new(),
            run_model_max_tokens: 0,
            run_model_revise_rounds: 0,
            cheap_model_failures: Vec::new(),
            agent_model_run_estimate_idr: 0,
            max_items: 0,
            max_repairs: 0,
            installable_plugins: Vec::new(),
            install_seconds: 0,
            round_estimate_idr: RoundEstimate { with_example_files: 0, without_example_files: 0 },
            evidence_chars: 0,
            read_output_chars: 0,
            ask_wait_seconds: 0,
            max_reply_tokens: 0,
            meta_phrases: Vec::new(),
            leak_patterns: Vec::new(),
            zero_money_pattern: String::new(),
            bad_money_patterns: Vec::new(),
            money_currencies: Vec::new(),
            checklist_drop_patterns: Vec::new(),
            bad_rate_patterns: Vec::new(),
            money_multipliers: HashMap::new(),
            money_ceiling_factor: 0.0,
            check_kinds: BTreeMap::new(),
            checklist_prompt: String::new(),
            judge_prompt: String::new(),
            fix_request: String::new(),
            app_items: Vec::new(),
        }
    }
}

impl BriefCheckConfig {
    pub(crate) fn round_estimate(&self, with_example_files: bool) -> u64 {
        if with_example_files {
            self.round_estimate_idr.with_example_files
        } else {
            self.round_estimate_idr.without_example_files
        }
    }

    /// The patterns of leaked text that compile (one that does not is logged and left out).
    pub(crate) fn leaks(&self) -> Vec<Regex> {
        self.leak_patterns
            .iter()
            .filter_map(|pattern| {
                Regex::new(pattern)
                    .map_err(|error| log::error!("brief_check.yaml leak pattern `{pattern}` is not valid: {error}"))
                    .ok()
            })
            .collect()
    }

    /// The pattern of a zero money value; `None` when the file's pattern does not compile.
    pub(crate) fn zero_money(&self) -> Option<Regex> {
        Regex::new(&self.zero_money_pattern)
            .map_err(|error| log::error!("brief_check.yaml zero_money_pattern is not valid: {error}"))
            .ok()
    }
}

/// The config of the check.
pub(crate) fn config() -> &'static BriefCheckConfig {
    static PARSED: OnceLock<BriefCheckConfig> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<BriefCheckConfig>(CONFIG).unwrap_or_else(|error| {
            log::error!("brief_check.yaml is not valid: {error}");
            BriefCheckConfig::default()
        })
    })
}
