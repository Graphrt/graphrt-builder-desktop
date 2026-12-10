//! The tools of the check-and-fix phase (item 370, stage 2), and the fixed order they are used in.
//!
//! | Tool | What it does | Where |
//! | --- | --- | --- |
//! | `run_cheap` | the agent once on the example files, model steps on the cheap model, nothing sent | [`super::run`] |
//! | `check_brief` | the checklist: the app's checks, then the judge | [`super::program`], [`super::judge`] |
//! | `read_output` | what the agent made, masked and short, for the builder | [`read_output`] |
//! | `search_plugins` | the marketplace's retrieval on the failed items (the change's own plugin search) | `plugins::plugin_prompt` |
//! | `patch_steps` | the builder sends only the steps it changes; the app puts them in by id | `step_patch` |
//! | `validate` | the draft checks of the app on the patched document | the builder's draft loop |
//! | `dry_run` | the steps that need no model, on the example files | `dry_run` |
//! | `ask_user` | the builder asks the person instead of changing the agent; the rounds stop | the builder's reply |
//!
//! Stage 2 uses them in the order of [`FIX_ROUND`]: the app decides, not the model. Letting the builder pick the order
//! (stage 3) would replace that constant with the model's choice; the tools stay as they are.

use std::sync::Mutex;

use super::checklist::Item;
use super::evidence::Evidence;
use super::program::Verdict;
use super::rounds;

/// One tool of the phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    RunCheap,
    CheckBrief,
    ReadOutput,
    SearchPlugins,
    PatchSteps,
    Validate,
    DryRun,
    AskUser,
}

impl Tool {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::RunCheap => "run_cheap",
            Self::CheckBrief => "check_brief",
            Self::ReadOutput => "read_output",
            Self::SearchPlugins => "search_plugins",
            Self::PatchSteps => "patch_steps",
            Self::Validate => "validate",
            Self::DryRun => "dry_run",
            Self::AskUser => "ask_user",
        }
    }
}

/// A check of the agent: with example files it runs first.
pub(crate) const CHECK_ROUND: [Tool; 2] = [Tool::RunCheap, Tool::CheckBrief];

/// A fix: what the agent made goes to the builder with the failed items, the change's plugin search runs on them, the
/// builder patches the steps, and the patched document is validated and tried like any draft.
pub(crate) const FIX_ROUND: [Tool; 5] =
    [Tool::ReadOutput, Tool::SearchPlugins, Tool::PatchSteps, Tool::Validate, Tool::DryRun];

/// The tools used, in order (for the log and the tests).
#[derive(Debug, Default)]
pub(crate) struct ToolLog(Mutex<Vec<Tool>>);

impl ToolLog {
    pub(crate) fn used(&self, tools: &[Tool]) {
        log::info!(
            "check against the request: {}",
            tools.iter().map(|tool| tool.name()).collect::<Vec<_>>().join(", ")
        );
        if let Ok(mut log) = self.0.lock() {
            log.extend_from_slice(tools);
        }
    }

    pub(crate) fn names(&self) -> Vec<&'static str> {
        self.0.lock().map(|log| log.iter().map(|tool| tool.name()).collect()).unwrap_or_default()
    }
}

/// What the agent made, for the builder: masked as for the judge, cut to `max_chars`. `None` without a run.
pub(crate) fn read_output(evidence: Option<&Evidence>, max_chars: usize) -> Option<String> {
    let evidence = evidence?;
    if evidence.texts.is_empty() && evidence.decks.is_empty() {
        return None;
    }
    Some(evidence.for_judge(max_chars))
}

/// The request of a fix: `header`, the failed items, what the agent made (when there was a run), and the offer to
/// send only the steps that change.
pub(crate) fn fix_request(header: &str, items: &[Item], verdicts: &[Verdict], output: Option<&str>) -> String {
    let mut request = rounds::fix_request(header, items, verdicts);
    if let Some(output) = output {
        request.push_str("\n\nWhat the agent made on the example files (personal data masked):\n");
        request.push_str(output);
    }
    crate::agent_builder::step_patch::with_patch_offer(request, true)
}
