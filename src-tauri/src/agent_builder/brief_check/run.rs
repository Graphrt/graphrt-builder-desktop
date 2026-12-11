//! The trial run of the check: the agent once on the example files it was built from, as the person's real run would
//! go, except that every model step on Graphrt Credit asks for the cheap model and nothing is sent (the test run's
//! rewrite previews every step that sends).

use serde_json::Value as Json;

use super::evidence::Evidence;
use super::program::RunEnd;
use crate::agent_builder::build_spend::Tokens;
use crate::agent_builder::language::Language;
use crate::agent_builder::test_run::{rewrite, runner};
use crate::credentials::CredentialStore;
use crate::flow::TrustedHosts;
use crate::storage::Database;

/// The provider whose model steps are moved to the cheap model.
const CREDIT_PROVIDER: &str = "graphrt";

/// Node kinds that call a model.
const MODEL_KINDS: &[&str] = &["llm", "agent", "question-classifier", "parameter-extractor"];

/// What the run gave.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RunOutcome {
    pub end: RunEnd,
    pub evidence: Evidence,
    /// The tokens of the model calls it made.
    pub tokens: Vec<Tokens>,
    /// Why it could not run at all (a plugin or a key is missing).
    pub not_run: Option<String>,
}

impl RunOutcome {
    fn not_run(reason: String) -> Self {
        Self { end: RunEnd::Succeeded, evidence: Evidence::default(), tokens: Vec::new(), not_run: Some(reason) }
    }
}

fn move_models(value: &mut Json, model: &str) {
    match value {
        Json::Object(fields) => {
            let is_model_step =
                fields.get("type").and_then(Json::as_str).is_some_and(|kind| MODEL_KINDS.contains(&kind));
            if is_model_step {
                if let Some(Json::Object(choice)) = fields.get_mut("model") {
                    if choice.get("provider").and_then(Json::as_str) == Some(CREDIT_PROVIDER) {
                        choice.insert("name".to_owned(), Json::String(model.to_owned()));
                    }
                }
            }
            fields.values_mut().for_each(|field| move_models(field, model));
        }
        Json::Array(items) => items.iter_mut().for_each(|item| move_models(item, model)),
        _ => {}
    }
}

/// `flow_yaml` with every model step on Graphrt Credit asking for `model` (steps on the person's own keys are left as
/// they are).
///
/// # Errors
/// A short reason when the document cannot be read or written.
pub(crate) fn on_cheap_model(flow_yaml: &str, model: &str) -> Result<String, String> {
    let mut document: Json =
        serde_saphyr::from_str(flow_yaml).map_err(|error| format!("the agent's steps cannot be read ({error})"))?;
    move_models(&mut document, model);
    serde_saphyr::to_string(&document).map_err(|error| format!("the steps cannot be written ({error})"))
}

/// The plugins of `missing` the check installs (on `installable`), and those whose steps it shows as what they would do.
pub(crate) fn to_install_or_preview(missing: &[String], installable: &[String]) -> (Vec<String>, Vec<String>) {
    missing.iter().cloned().partition(|name| installable.contains(name))
}

/// Runs `flow_yaml` (the agent `agent_id`) on `example_paths` with its model steps on `model`. Plugins it needs that are
/// not installed are installed when `installable` lists them (`install`), and the steps of the others are previewed.
#[allow(clippy::too_many_arguments)]
pub(in crate::agent_builder) async fn on_examples(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    flow_yaml: &str,
    example_paths: &[String],
    model: &str,
    language: Language,
    plugins: &Plugins<'_>,
) -> RunOutcome {
    let trusted = db.trusted_lookup_hosts(agent_id).unwrap_or_else(|_| TrustedHosts::none());
    let mut previewed: Vec<String> = Vec::new();
    let mut tried_install = false;
    let (plan, execution) = loop {
        let mut plan = match rewrite::plan_previewing(flow_yaml, rewrite::Mode::Real, &trusted, None, &previewed) {
            Ok(plan) => plan,
            Err(reason) => return RunOutcome::not_run(reason),
        };
        plan.yaml = match on_cheap_model(&plan.yaml, model) {
            Ok(yaml) => yaml,
            Err(reason) => return RunOutcome::not_run(reason),
        };
        let setup = runner::Setup {
            db,
            credentials,
            mode: rewrite::Mode::Real,
            trusted_hosts: &trusted,
            example_paths,
            agent_id: Some(agent_id),
            language,
        };
        let execution = runner::execute(&plan, &setup).await;
        if execution.missing_plugins.is_empty() || tried_install {
            break (plan, execution);
        }
        tried_install = true;
        let (install, preview) = to_install_or_preview(&execution.missing_plugins, plugins.installable);
        if !install.is_empty() {
            match (plugins.install)(install.clone()).await {
                Ok(()) => log::info!("the check against the request installed {}", install.join(", ")),
                Err(failure) => {
                    log::info!("the check against the request could not install {}: {failure:?}", install.join(", "));
                    break (plan, execution);
                }
            }
        }
        if !preview.is_empty() {
            log::info!("the check against the request previews the steps of {}", preview.join(", "));
        }
        previewed.extend(preview);
    };
    let end = match &execution.ended {
        runner::Ended::Succeeded => RunEnd::Succeeded,
        runner::Ended::Failed { id, error } => RunEnd::Failed { step: id.clone(), error: error.clone() },
        runner::Ended::Paused(reason) | runner::Ended::NotRun(reason) => {
            return RunOutcome { tokens: execution.tokens, ..RunOutcome::not_run(reason.clone()) };
        }
    };
    let end_outputs: Vec<(String, Json)> = plan
        .end_ids
        .iter()
        .filter_map(|id| execution.outputs.get(id).map(|value| (id.clone(), value.clone())))
        .collect();
    let evidence = Evidence::read(&end_outputs, &execution.files).await;
    RunOutcome { end, evidence, tokens: execution.tokens, not_run: None }
}

/// What the check's run may install, and how.
pub(in crate::agent_builder) struct Plugins<'a> {
    pub installable: &'a [String],
    pub install: &'a crate::agent_builder::dry_run::Installer,
}
