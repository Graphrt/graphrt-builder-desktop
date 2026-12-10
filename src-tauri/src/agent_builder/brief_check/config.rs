//! `brief_check.yaml`: the models, limits, checks and words of the check against the request.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;

const CONFIG: &str = include_str!("../brief_check.yaml");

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
    pub max_items: usize,
    pub max_repairs: usize,
    pub round_estimate_idr: RoundEstimate,
    pub evidence_chars: usize,
    pub read_output_chars: usize,
    pub ask_wait_seconds: u64,
    pub max_reply_tokens: u32,
    pub meta_phrases: Vec<String>,
    pub zero_money_pattern: String,
    /// Kind name to what it checks, for the checklist prompt.
    pub check_kinds: BTreeMap<String, String>,
    pub checklist_prompt: String,
    pub judge_prompt: String,
    pub fix_request: String,
}

impl Default for BriefCheckConfig {
    /// A check that never runs: no provider gets it while the file does not read.
    fn default() -> Self {
        Self {
            providers: Vec::new(),
            checklist_model: String::new(),
            judge_model: String::new(),
            run_model: String::new(),
            max_items: 0,
            max_repairs: 0,
            round_estimate_idr: RoundEstimate { with_example_files: 0, without_example_files: 0 },
            evidence_chars: 0,
            read_output_chars: 0,
            ask_wait_seconds: 0,
            max_reply_tokens: 0,
            meta_phrases: Vec::new(),
            zero_money_pattern: String::new(),
            check_kinds: BTreeMap::new(),
            checklist_prompt: String::new(),
            judge_prompt: String::new(),
            fix_request: String::new(),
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
