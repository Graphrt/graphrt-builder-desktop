//! The trial run of the check: the agent once on the example files it was built from, as the person's real run would
//! go, except that every model step on Graphrt Credit asks for the cheap model and nothing is sent (the test run's
//! rewrite previews every step that sends).

use serde_json::Value as Json;

use super::evidence::{self, Evidence};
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
    /// The tokens of a run tried again with the agent's own model, after the cheap model failed.
    pub agent_model_tokens: Vec<Tokens>,
    /// What the cheap model could not do, when the run was tried again with the agent's model or not decided.
    pub cheap_model_note: Option<String>,
}

impl RunOutcome {
    fn not_run(reason: String) -> Self {
        Self {
            end: RunEnd::Succeeded,
            evidence: Evidence::default(),
            tokens: Vec::new(),
            not_run: Some(reason),
            agent_model_tokens: Vec::new(),
            cheap_model_note: None,
        }
    }

    fn with_not_run(self, not_run: Option<String>) -> Self {
        Self { not_run, ..self }
    }
}

fn move_models(value: &mut Json, model: &str, drop_params: &[String]) {
    match value {
        Json::Object(fields) => {
            let is_model_step =
                fields.get("type").and_then(Json::as_str).is_some_and(|kind| MODEL_KINDS.contains(&kind));
            if is_model_step {
                if let Some(Json::Object(choice)) = fields.get_mut("model") {
                    if choice.get("provider").and_then(Json::as_str) == Some(CREDIT_PROVIDER) {
                        choice.insert("name".to_owned(), Json::String(model.to_owned()));
                        // Parameters the cheap model refuses (round 32: "`temperature` is deprecated for this model").
                        if let Some(Json::Object(params)) = choice.get_mut("completion_params") {
                            params.retain(|name, _| !drop_params.contains(name));
                        }
                        ask_for_json(fields);
                        cap_revise(fields);
                    }
                }
            }
            fields.values_mut().for_each(|field| move_models(field, model, drop_params));
        }
        Json::Array(items) => items.iter_mut().for_each(|item| move_models(item, model, drop_params)),
        _ => {}
    }
}

/// A step moved to the cheap model asks it again at most `run_model_revise_rounds` times when its answer breaks a rule
/// of its `revise` checks. Each round sends the whole prompt again: item 374's trial runs made a second call of about
/// 70,000 tokens in every run (about Rp 750 each), and a step allowed two rounds could make a third. 0 leaves it.
fn cap_revise(step: &mut serde_json::Map<String, Json>) {
    let most = super::config::config().run_model_revise_rounds;
    if most == 0 {
        return;
    }
    if let Some(Json::Object(revise)) = step.get_mut("revise") {
        let set = revise.get("max_rounds").and_then(Json::as_u64).unwrap_or(1);
        if set > most {
            revise.insert("max_rounds".to_owned(), Json::from(most));
        }
    }
}

/// The schema of a model step's structured answer, when the step asks for one (`structured_output.schema`, or its
/// inner `schema`, and not turned off).
fn answer_schema(step: &serde_json::Map<String, Json>) -> Option<Json> {
    let off = |value: Option<&Json>| value.and_then(Json::as_bool) == Some(false);
    let output = step.get("structured_output")?;
    if off(step.get("structured_output_enabled")) || off(output.get("enabled")) {
        return None;
    }
    let schema = output.get("schema")?;
    match schema.get("schema") {
        Some(inner) if inner.is_object() => Some(inner.clone()),
        _ => schema.is_object().then(|| schema.clone()),
    }
}

/// A step with a structured answer, moved to the cheap model: the note that asks for one JSON object of its schema at
/// the end of its last message, and room for the answer (`run_model_max_tokens`, never lowered). The step's schema also
/// goes as `response_format`, which the router passes to a named model only since item 374: the note is the fallback.
fn ask_for_json(step: &mut serde_json::Map<String, Json>) {
    let config = super::config::config();
    let Some(schema) = answer_schema(step) else { return };
    if !config.run_model_json_note.trim().is_empty() {
        let note = json_note(&schema);
        if let Some(Json::Array(messages)) = step.get_mut("prompt_template") {
            match messages.last_mut().and_then(|message| message.get_mut("text")) {
                Some(Json::String(text)) if !text.contains(&note) => {
                    *text = format!("{}\n\n{note}", text.trim_end());
                }
                Some(_) => {}
                None => messages.push(serde_json::json!({ "role": "user", "text": note })),
            }
        }
    }
    if config.run_model_max_tokens > 0 {
        if let Some(Json::Object(choice)) = step.get_mut("model") {
            let params = choice.entry("completion_params").or_insert_with(|| Json::Object(serde_json::Map::new()));
            if let Json::Object(params) = params {
                let set = params.get("max_tokens").and_then(Json::as_u64).unwrap_or(0);
                if set < config.run_model_max_tokens {
                    params.insert("max_tokens".to_owned(), Json::from(config.run_model_max_tokens));
                }
            }
        }
    }
}

/// The note that asks for one JSON object of `schema` (`run_model_json_note`), also for a model that takes no JSON
/// schema as `response_format` (`model_rules`, DeepSeek). It names JSON, which DeepSeek's JSON mode needs in the prompt.
pub(crate) fn json_note(schema: &Json) -> String {
    // Pretty, so that no `}}` of the schema reads as the end of a template value.
    let shown = serde_json::to_string_pretty(schema).unwrap_or_default();
    let note = super::config::config().run_model_json_note.trim();
    let note =
        if note.is_empty() { "Answer with one JSON object that follows this JSON schema:\n{schema}" } else { note };
    note.replace("{schema}", &shown)
}

/// `flow_yaml` with every model step on Graphrt Credit asking for `model` (steps on the person's own keys are left as
/// they are).
///
/// # Errors
/// A short reason when the document cannot be read or written.
pub(crate) fn on_cheap_model(flow_yaml: &str, model: &str, drop_params: &[String]) -> Result<String, String> {
    let mut document: Json =
        serde_saphyr::from_str(flow_yaml).map_err(|error| format!("the agent's steps cannot be read ({error})"))?;
    move_models(&mut document, model, drop_params);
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
    drop_params: &[String],
    language: Language,
    env: &RunEnv<'_>,
) -> RunOutcome {
    let attempt = |cheap: bool| {
        let run = Attempt { db, credentials, agent_id, flow_yaml, example_paths, model, drop_params, language, env };
        async move { run.once(cheap).await }
    };
    let (plan, execution) = match attempt(true).await {
        Ok(ran) => ran,
        Err(outcome) => return *outcome,
    };
    // A model step the cheap model could not answer (round 32's p2: "no JSON value of the requested type" on a
    // narrative of 459 rows) says nothing about the workflow. The run is tried once with the agent's own model when
    // the build may pay for it; otherwise the agent is checked from its steps. Never a fix for the builder.
    if let Some(note) = cheap_model_failure(&plan, &execution, env.cheap_model_failures) {
        log::info!("the check against the request: {note}");
        if !env.agent_model_retry {
            return RunOutcome {
                tokens: execution.tokens,
                cheap_model_note: Some(note.clone()),
                ..RunOutcome::not_run(note)
            };
        }
        let cheap_tokens = execution.tokens;
        return match attempt(false).await {
            Ok((plan, execution)) => RunOutcome {
                agent_model_tokens: execution.tokens.clone(),
                tokens: cheap_tokens,
                cheap_model_note: Some(note),
                ..outcome_of(&plan, execution).await
            },
            Err(outcome) => RunOutcome { tokens: cheap_tokens, cheap_model_note: Some(note), ..*outcome },
        };
    }
    outcome_of(&plan, execution).await
}

/// One run of the check: the agent's plugins installed (or previewed), its filters on the files' values, and its
/// model steps on the cheap model (`cheap`) or on its own.
struct Attempt<'a> {
    db: &'a Database,
    credentials: &'a CredentialStore,
    agent_id: &'a str,
    flow_yaml: &'a str,
    example_paths: &'a [String],
    model: &'a str,
    drop_params: &'a [String],
    language: Language,
    env: &'a RunEnv<'a>,
}

impl Attempt<'_> {
    async fn once(&self, cheap: bool) -> Result<(rewrite::Plan, runner::Execution), Box<RunOutcome>> {
        let Self { db, credentials, agent_id, flow_yaml, example_paths, model, drop_params, language, env } = *self;
        let trusted = db.trusted_lookup_hosts(agent_id).unwrap_or_else(|_| TrustedHosts::none());
        let mut previewed: Vec<String> = Vec::new();
        let mut tried_install = false;
        loop {
            let mut plan = rewrite::plan_for_check(flow_yaml, &trusted, &previewed)
                .map_err(|reason| Box::new(RunOutcome::not_run(reason)))?;
            if cheap {
                plan.yaml = on_cheap_model(&plan.yaml, model, drop_params)
                    .map_err(|reason| Box::new(RunOutcome::not_run(reason)))?;
            }
            // A filter the person fills in on a run (the brands, the markets) takes the values of the example files,
            // as the trial run of a draft does, not a made-up sample: round 32's p1 had no default for its DF values,
            // the sample matched no row, and the check failed the agent on a gate the person's run passes.
            with_values_of_the_files(&mut plan, flow_yaml, env.files);
            let setup = runner::Setup {
                db,
                credentials,
                mode: rewrite::Mode::Real,
                trusted_hosts: &trusted,
                example_paths,
                agent_id: Some(agent_id),
                language,
                models: env.models,
            };
            let execution = runner::execute(&plan, &setup).await;
            if execution.missing_plugins.is_empty() || tried_install {
                return Ok((plan, execution));
            }
            tried_install = true;
            let (install, preview) = to_install_or_preview(&execution.missing_plugins, env.installable);
            if !install.is_empty() {
                match (env.install)(install.clone()).await {
                    Ok(()) => log::info!("the check against the request installed {}", install.join(", ")),
                    Err(failure) => {
                        log::info!(
                            "the check against the request could not install {}: {failure:?}",
                            install.join(", ")
                        );
                        return Ok((plan, execution));
                    }
                }
            }
            if !preview.is_empty() {
                log::info!("the check against the request previews the steps of {}", preview.join(", "));
            }
            previewed.extend(preview);
        }
    }
}

/// How an `agent` step ends when it did not finish on its own (`stopped_reason`): the last round was forced to answer.
const AGENT_LIMIT_STOPS: &[&str] = &["max_iterations", "max_tool_calls", "budget"];

/// One sentence for the agent steps of `plan` that the check run stopped at a limit, `None` when every one ended on its own.
/// The check of an agent step is what it makes, not the path it took; a step forced to answer at its limit did not finish
/// its work, so the run is not "ran without an error" and the builder is asked for a narrower job.
pub(in crate::agent_builder) fn agent_steps_at_their_limit(
    plan: &rewrite::Plan,
    execution: &runner::Execution,
) -> Option<String> {
    let stopped: Vec<String> = plan
        .steps
        .iter()
        .filter(|step| step.kind == "agent")
        .filter_map(|step| {
            let reason = execution.outputs.get(&step.id)?.get("stopped_reason")?.as_str()?;
            AGENT_LIMIT_STOPS.contains(&reason).then(|| format!("`{}` ({reason})", step.id))
        })
        .collect();
    (!stopped.is_empty()).then(|| {
        format!(
            "the agent step {} stopped at its limit before it finished its work: give it a narrower job, or do the \
             parts whose order is known as fixed steps",
            stopped.join(", ")
        )
    })
}

/// What a run gave, for the checks.
async fn outcome_of(plan: &rewrite::Plan, execution: runner::Execution) -> RunOutcome {
    let at_limit = agent_steps_at_their_limit(plan, &execution);
    let end = match &execution.ended {
        runner::Ended::Succeeded if !execution.partial.is_empty() => RunEnd::Partial {
            reason: crate::agent_builder::partial_run::sentences(&execution.partial, Language::English),
        },
        runner::Ended::Succeeded if at_limit.is_some() => RunEnd::Partial { reason: at_limit.unwrap_or_default() },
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
    RunOutcome { end, evidence, tokens: execution.tokens, ..RunOutcome::not_run(String::new()) }.with_not_run(None)
}

/// "the cheap model could not answer step `write` (…)" when the run failed at a model step with an error of the
/// model's answer (`cheap_model_failures`): not a fault of the workflow.
pub(in crate::agent_builder) fn cheap_model_failure(
    plan: &rewrite::Plan,
    execution: &runner::Execution,
    patterns: &[String],
) -> Option<String> {
    let runner::Ended::Failed { id, error } = &execution.ended else { return None };
    let kind = plan.steps.iter().find(|step| &step.id == id).map(|step| step.kind.as_str())?;
    if !MODEL_KINDS.contains(&kind) {
        return None;
    }
    let lowered = error.to_lowercase();
    patterns
        .iter()
        .any(|pattern| !pattern.trim().is_empty() && lowered.contains(&pattern.to_lowercase()))
        .then(|| format!("the cheap model could not answer step `{id}` ({})", evidence::cut(error, 160)))
}

/// What the check's run needs from the app besides the agent: what it may install and how, the structure of the
/// example files (the values the agent's filters take), and the models (the person's, unless a test gives others).
pub(in crate::agent_builder) struct RunEnv<'a> {
    /// Errors of a model step that are the cheap model's, not the workflow's (`cheap_model_failures`).
    pub cheap_model_failures: &'a [String],
    /// Whether a run the cheap model could not finish is tried again with the agent's own model.
    pub agent_model_retry: bool,
    pub installable: &'a [String],
    pub install: &'a crate::agent_builder::dry_run::Installer,
    pub files: &'a [crate::agent_builder::file_structure::ExampleFileInfo],
    pub models: Option<&'a dyn crate::engine::ModelRegistrySource>,
}

/// The start inputs of `plan` that a filter of the agent compares with a column of the example files get the values of
/// that column (`dry_run::filter_inputs`), in place of the made-up sample of a test run. An input with no default that
/// names such a column ("DF values to cover", round 31's p2, whose query only splits the list) gets its first values
/// too, as the trial run gives a filter.
pub(in crate::agent_builder) fn with_values_of_the_files(
    plan: &mut rewrite::Plan,
    flow_yaml: &str,
    files: &[crate::agent_builder::file_structure::ExampleFileInfo],
) {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return };
    let nodes: Vec<Json> = document
        .get("graph")
        .and_then(|graph| graph.get("nodes"))
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let values = crate::agent_builder::dry_run::filter_inputs(&nodes, files);
    let variables: Vec<Json> = nodes
        .iter()
        .find(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .and_then(|start| start.get("variables")?.as_array().cloned())
        .unwrap_or_default();
    let columns: Vec<&crate::agent_builder::file_structure::ValueColumn> =
        files.iter().flat_map(|file| file.value_columns.iter()).collect();
    let named_column = |name: &str| -> Option<Json> {
        let variable =
            variables.iter().find(|variable| variable.get("variable").and_then(Json::as_str) == Some(name))?;
        if variable.get("default").is_some_and(|default| !default.is_null()) {
            return None;
        }
        let words =
            format!("{} {}", name.replace('_', " "), variable.get("label").and_then(Json::as_str).unwrap_or_default())
                .to_lowercase();
        let column = columns.iter().find(|column| {
            let column_name = column.column.trim_matches('"').to_lowercase();
            !column_name.is_empty()
                && regex::Regex::new(&format!(r"\b{}\b", regex::escape(&column_name)))
                    .is_ok_and(|word| word.is_match(&words))
        })?;
        Some(Json::String(column.values.iter().take(5).cloned().collect::<Vec<_>>().join(",")))
    };
    // A list ("Countries to cover, separated by commas", `countries`) keeps several values; one value ("Brand to cover",
    // `brand`, which round 32's p2 read with `LIKE`) keeps the first only: every brand joined matched no row.
    let is_list = |name: &str| {
        let label = variables
            .iter()
            .find(|variable| variable.get("variable").and_then(Json::as_str) == Some(name))
            .and_then(|variable| variable.get("label").and_then(Json::as_str))
            .unwrap_or_default()
            .to_lowercase();
        name.ends_with('s')
            || ["comma", "separated", "koma", "dipisah", "list", "daftar"].iter().any(|word| label.contains(word))
    };
    for (name, value) in &mut plan.inputs {
        if let Some(found) = values.get(name).cloned().or_else(|| named_column(name)) {
            *value = match found {
                Json::String(text) if !is_list(name) => {
                    Json::String(text.split(',').next().unwrap_or_default().trim().to_owned())
                }
                other => other,
            };
        }
    }
}
