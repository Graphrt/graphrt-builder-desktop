//! The models of an agent that their vendor shut down or will shut down soon ([`crate::model_lifecycle`]), and
//! the one change that moves every one of them to its replacement.
//!
//! A model is named in more places than a step's `model`: its backups (`model.fallbacks`), the model that reads
//! saved notes into the memory graph (`long_term_memory.graph.model`) and the one that summarizes a long
//! conversation (`context_window.summarize.model`). All of them are read and changed, in every step kind.
//!
//! Nothing here changes an agent by itself: the person clicks, and the change is a new version that can be
//! restored (`commands::cost::replace_closing_models`).

use chrono::NaiveDate;
use graphrt_core::dsl::NodeDoc;
use serde::Serialize;
use serde_json::{Map, Value as Json};

use super::document::EditableDocument;
use super::model_fit::FitChange;
use crate::error::AppResult;
use crate::model_lifecycle::{self, Closing};
use crate::model_rules::Fix;

/// Where in a step a model is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelPlace {
    /// The step's own model.
    Step,
    /// One of its backup models.
    Backup,
    /// The model of its long-term memory.
    Memory,
    /// The model that summarizes a long conversation.
    Summary,
}

/// A step that names a listed model.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosingStep {
    pub id: String,
    pub title: Option<String>,
    pub place: ModelPlace,
}

/// A list price in US dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
}

/// One listed model of the agent, with the steps that name it and the price of it and of its replacement.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosingModel {
    #[serde(flatten)]
    pub closing: Closing,
    /// What the vendor charges for it now (for a name Google answers with another model: that model's price).
    pub price: Option<Price>,
    pub replacement_price: Option<Price>,
    pub steps: Vec<ClosingStep>,
}

fn price_of(provider: &str, model: &str) -> Option<Price> {
    crate::engine::prices::list_price(provider, model).map(|(input, output)| Price { input, output })
}

/// A `{provider, name}` mapping with plain texts (a template is not a model name).
fn named_model(value: &Json) -> Option<(&str, &str)> {
    let text = |field: &str| value.get(field)?.as_str().map(str::trim).filter(|text| !text.is_empty());
    let (provider, name) = (text("provider")?, text("name")?);
    (!provider.contains("{{") && !name.contains("{{")).then_some((provider, name))
}

/// Calls `visit` with every model mapping of a step's config, where it is and a way to change it. `place` is
/// where the mappings found under `value` are.
fn walk(value: &mut Json, place: ModelPlace, visit: &mut dyn FnMut(&mut Map<String, Json>, ModelPlace)) {
    match value {
        Json::Object(object) => {
            if let Some(Json::Object(model)) = object.get_mut("model") {
                if named_model(&Json::Object(model.clone())).is_some() {
                    visit(model, place);
                }
                if let Some(Json::Array(backups)) = model.get_mut("fallbacks") {
                    for backup in backups.iter_mut() {
                        if let Json::Object(backup) = backup {
                            if named_model(&Json::Object(backup.clone())).is_some() {
                                visit(backup, ModelPlace::Backup);
                            }
                        }
                    }
                }
            }
            for (key, child) in object.iter_mut() {
                let inner = match key.as_str() {
                    "model" => continue,
                    "long_term_memory" => ModelPlace::Memory,
                    "context_window" => ModelPlace::Summary,
                    _ => place,
                };
                walk(child, inner, visit);
            }
        }
        Json::Array(items) => items.iter_mut().for_each(|item| walk(item, place, visit)),
        _ => {}
    }
}

fn model_of(mapping: &Map<String, Json>) -> Option<(String, String)> {
    let text = |field: &str| mapping.get(field).and_then(Json::as_str).map(|text| text.trim().to_owned());
    Some((text("provider")?, text("name")?))
}

/// Every `(provider, model)` the steps of `flow_yaml` name, in every place (each once). Empty when the document
/// cannot be read.
pub fn named_models(flow_yaml: &str) -> Vec<(String, String)> {
    let Ok(document) = EditableDocument::parse(flow_yaml) else { return Vec::new() };
    let mut found: Vec<(String, String)> = Vec::new();
    for node in &document.workflow.graph.nodes {
        let mut config = Json::Object(node.config.clone());
        walk(&mut config, ModelPlace::Step, &mut |mapping, _| {
            if let Some(model) = model_of(mapping).filter(|model| !found.contains(model)) {
                found.push(model);
            }
        });
    }
    found
}

/// The listed models the agent names, on `today`, in the order the steps name them first.
///
/// # Errors
/// `Workflow` when the document cannot be read.
pub fn closing_models(flow_yaml: &str, today: NaiveDate) -> AppResult<Vec<ClosingModel>> {
    let document = EditableDocument::parse(flow_yaml)?;
    let mut found: Vec<ClosingModel> = Vec::new();
    for node in &document.workflow.graph.nodes {
        let mut config = Json::Object(node.config.clone());
        walk(&mut config, ModelPlace::Step, &mut |mapping, place| {
            let Some((provider, name)) = model_of(mapping) else { return };
            let Some(closing) = model_lifecycle::closing(&provider, &name, today) else { return };
            let step = ClosingStep { id: node.id.clone(), title: node.title.clone(), place };
            match found.iter_mut().find(|known| known.closing.provider == provider && known.closing.model == name) {
                Some(known) => {
                    if !known.steps.contains(&step) {
                        known.steps.push(step);
                    }
                }
                None => {
                    let price_name = closing.answered_by.clone().unwrap_or_else(|| name.clone());
                    found.push(ClosingModel {
                        price: price_of(&provider, &price_name),
                        replacement_price: price_of(&provider, &closing.replacement),
                        closing,
                        steps: vec![step],
                    });
                }
            }
        });
    }
    Ok(found)
}

/// The saved default model when it is on the list (no steps: it is the person's setting, not an agent's).
pub fn closing_default(choice: &crate::credentials::ModelChoice, today: NaiveDate) -> Option<ClosingModel> {
    let provider = choice.provider.registry_name();
    let closing = model_lifecycle::closing(provider, &choice.name, today)?;
    let price_name = closing.answered_by.clone().unwrap_or_else(|| choice.name.clone());
    Some(ClosingModel {
        price: price_of(provider, &price_name),
        replacement_price: price_of(provider, &closing.replacement),
        closing,
        steps: Vec::new(),
    })
}

/// `flow_yaml` with every listed model (closed or still closing on `today`) moved to its replacement, in every
/// place a step names one, and each moved model fitted to what it takes ([`super::model_fit`]: a refused
/// temperature is left out, an extractor on a model without forced tools reads text...). Only the places that were
/// moved are fitted. Returns the document, what changed and the moves it made, `None` when the agent names no listed model.
///
/// Two cases are said and not changed. A step whose prompt ends with an assistant message stays on its model when
/// the replacement refuses that (`Fix::EndsWithAssistant`): only the person can rewrite the prompt. A step with an
/// output limit that moves to a model that thinks by default keeps its limit, and is named
/// (`Fix::ThinkingCountsInMaxTokens`). A model that moves from its vendor's mode without thinking to the same model
/// that thinks by default (`deepseek-chat` to `deepseek-flash`) gets thinking turned off, so the step works as it did
/// (`Fix::TurnThinkingOff`).
///
/// # Errors
/// `Workflow` when the document cannot be read or written.
pub fn replace_closing_models(flow_yaml: &str, today: NaiveDate) -> AppResult<Option<Replaced>> {
    let base = EditableDocument::parse(flow_yaml)?;
    let mut workflow = base.workflow.clone();
    let mut changes = Vec::new();
    let mut listed = false;
    let mut moves: Vec<String> = Vec::new();
    for node in &mut workflow.graph.nodes {
        let mut moved: Vec<Move> = Vec::new();
        let mut config = Json::Object(std::mem::take(&mut node.config));
        walk(&mut config, ModelPlace::Step, &mut |mapping, place| {
            let Some((provider, name)) = model_of(mapping) else { return };
            if let Some(closing) = model_lifecycle::closing(&provider, &name, today) {
                mapping.insert("name".into(), Json::String(closing.replacement.clone()));
                moved.push(Move {
                    place,
                    provider,
                    old: name,
                    new: closing.replacement,
                    thinking_off: closing.thinking_off,
                });
            }
        });
        if let Json::Object(config) = config {
            node.config = config;
        }
        if moved.is_empty() {
            continue;
        }
        listed = true;
        let places: Vec<ModelPlace> = moved.iter().map(|moved| moved.place).collect();
        let mut fitted = node.clone();
        let mut node_changes = super::model_fit::fit_node(&mut fitted, &places);
        let own = moved.iter().find(|moved| moved.place == ModelPlace::Step);
        // Only the step's own model refusing its prompt keeps the step on its model; a backup that refuses it is
        // only named.
        let kept = own.is_some()
            && node_changes
                .iter()
                .any(|change| change.place == ModelPlace::Step && change.fix == Fix::EndsWithAssistant);
        if let (true, Some(own)) = (kept, own) {
            // The step stays on its model: fit only its other moved places.
            if let Some(Json::Object(model)) = node.config.get_mut("model") {
                model.insert("name".into(), Json::String(own.old.clone()));
            }
            let others: Vec<ModelPlace> = places.iter().copied().filter(|place| *place != ModelPlace::Step).collect();
            fitted = node.clone();
            node_changes = super::model_fit::fit_node(&mut fitted, &others);
            node_changes.insert(0, change_of(node, ModelPlace::Step, &own.provider, &own.new, Fix::EndsWithAssistant));
        }
        for moved in moved.iter().filter(|moved| moved.thinking_off && !(kept && moved.place == ModelPlace::Step)) {
            if moved.place == ModelPlace::Backup {
                // A backup has no settings of its own: it thinks, unless the step's settings say otherwise or this
                // computer turns it off for the step's tools.
                let tools_off = node_changes.iter().any(|change| {
                    change.place == ModelPlace::Backup
                        && change.model == moved.new
                        && matches!(change.fix, Fix::TurnThinkingOff { .. })
                });
                if !sets_thinking(&fitted) && !tools_off {
                    node_changes.push(change_of(&fitted, moved.place, &moved.provider, &moved.new, Fix::BackupThinks));
                }
            } else if turn_thinking_off(&mut fitted, moved.place) {
                let fix = Fix::TurnThinkingOff { tools: false };
                node_changes.push(change_of(&fitted, moved.place, &moved.provider, &moved.new, fix));
            }
        }
        for found in super::model_fit::backups_refusing_thinking(&fitted) {
            if !node_changes.contains(&found) {
                node_changes.push(found);
            }
        }
        if let (false, Some(own)) = (kept, own) {
            if let Some(max_tokens) = newly_thinking_limit(&fitted, &own.provider, &own.old, &own.new) {
                let fix = Fix::ThinkingCountsInMaxTokens { max_tokens };
                node_changes.push(change_of(node, ModelPlace::Step, &own.provider, &own.new, fix));
            }
        }
        for moved in &moved {
            let step = format!("{} to {}", moved.old, moved.new);
            if !(kept && moved.place == ModelPlace::Step) && !moves.contains(&step) {
                moves.push(step);
            }
        }
        *node = fitted;
        changes.extend(node_changes);
    }
    if !listed {
        return Ok(None);
    }
    Ok(Some(Replaced { flow_yaml: base.to_yaml(&workflow)?, changes, moves }))
}

/// What [`replace_closing_models`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct Replaced {
    pub flow_yaml: String,
    pub changes: Vec<FitChange>,
    /// The models really moved (`old to new`, each once); empty when every listed step stays on its model.
    pub moves: Vec<String>,
}

/// One model the switch moved, in one place of a step.
struct Move {
    place: ModelPlace,
    provider: String,
    old: String,
    new: String,
    /// The old name was the new model's mode without thinking ([`Closing::thinking_off`]).
    thinking_off: bool,
}

fn change_of(node: &NodeDoc, place: ModelPlace, provider: &str, model: &str, fix: Fix) -> FitChange {
    FitChange {
        step_id: node.id.clone(),
        step_title: node.title.clone(),
        place,
        provider: provider.to_owned(),
        model: model.to_owned(),
        fix,
    }
}

/// The step's own settings set thinking or a reasoning level, which its backups get too.
fn sets_thinking(node: &NodeDoc) -> bool {
    node.config
        .get("model")
        .and_then(|model| model.get("completion_params"))
        .and_then(Json::as_object)
        .is_some_and(|params| ["thinking", "reasoning_effort", "effort"].iter().any(|key| params.contains_key(*key)))
}

/// Writes `thinking: {type: disabled}` into the settings of the model at `place` (a step's own, its memory's or its
/// summaries'; a backup has no settings of its own), unless they set thinking or a reasoning level already.
/// Returns whether it wrote it.
fn turn_thinking_off(node: &mut NodeDoc, place: ModelPlace) -> bool {
    let model = match place {
        ModelPlace::Step => node.config.get_mut("model"),
        ModelPlace::Memory => node.config.get_mut("long_term_memory").and_then(|memory| memory.get_mut("graph")),
        ModelPlace::Summary => node.config.get_mut("context_window").and_then(|window| window.get_mut("summarize")),
        ModelPlace::Backup => None,
    };
    let model = match (place, model) {
        (ModelPlace::Step, Some(Json::Object(model))) => model,
        (_, Some(Json::Object(inner))) => match inner.get_mut("model") {
            Some(Json::Object(model)) => model,
            _ => return false,
        },
        _ => return false,
    };
    let params = model.entry("completion_params").or_insert_with(|| Json::Object(Map::new()));
    let Json::Object(params) = params else { return false };
    if ["thinking", "reasoning_effort", "effort"].iter().any(|key| params.contains_key(*key)) {
        return false;
    }
    params.insert("thinking".into(), crate::model_rules::thinking_disabled());
    true
}

/// The step's output limit, when it moves from a model that does not think by itself to one that does: the
/// thinking then counts in that limit.
fn newly_thinking_limit(node: &NodeDoc, provider: &str, old: &str, new: &str) -> Option<u64> {
    let thinks = |name: &str| model_lifecycle::rule_for(provider, name).is_some_and(|rule| rule.thinks_by_default);
    let params = node.config.get("model")?.get("completion_params")?;
    let max_tokens = params.get("max_tokens")?.as_u64()?;
    // A step that sets its own thinking already counts it in the limit.
    (thinks(new) && !thinks(old) && params.get("thinking").is_none()).then_some(max_tokens)
}

/// The error kind of a step that failed because its vendor shut its model down (the list and the date say so, not
/// the provider's words): the run screens explain it in the person's language with [`ClosedModelFailure`].
pub const CLOSED_MODEL_ERROR_TYPE: &str = "model_closed";

/// What a failed step or run carries next to `error_type: model_closed` (as `closed_model`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedModelFailure {
    pub provider: String,
    pub model: String,
    pub closes: NaiveDate,
    pub replacement: String,
    /// The step is in this workflow of the agent's imported project: its file has to be changed, the one-click
    /// switch does not change project files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The step is in this helper agent (its name): that agent has to be switched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub helper: Option<String>,
    /// What the provider answered, in its own words: without graphrt's label of the kind of error ("bad request",
    /// which an unknown model is not) and without the models it names when a step has backups. Empty when the
    /// provider said nothing (the model has no price, and graphrt refused to call it): the screens show this, and
    /// only this, as the original message.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider_message: String,
}

/// The listed model that made step `node_id` fail, when its vendor shut it down on or before `today`. Only the
/// list and the date decide, never the provider's words; the error text is read only for graphrt's own prefix that
/// names the model that failed when a step has backups (`after a/x (server error); openai/gpt-4o-mini: ...`).
///
/// - `model_bad_request`: the step's own model, or the backup graphrt names as the last one it tried (a backup is
///   asked only after the main model's provider was down, and can then be refused itself).
/// - `price_missing`: the run has a money limit and the step's own model has no price; for a closed model that is
///   because the model is gone, so the shutdown is the explanation.
///
/// A memory or summary model is never the cause: graphrt skips a refused summary and reads memory in the
/// background, so neither fails a step.
pub fn closed_model_of_failure(
    flow_yaml: &str,
    node_id: &str,
    error_type: &str,
    error: &str,
    today: NaiveDate,
) -> Option<ClosedModelFailure> {
    let document = EditableDocument::parse(flow_yaml).ok()?;
    let node = document.workflow.graph.nodes.iter().find(|node| node.id == node_id)?;
    let model = node.config.get("model")?.as_object()?;
    let main = model_of(model)?;
    let failing = match error_type {
        "price_missing" => main,
        "model_bad_request" => {
            let backups: Vec<(String, String)> = model
                .get("fallbacks")
                .and_then(Json::as_array)
                .map(|list| list.iter().filter_map(Json::as_object).filter_map(model_of).collect())
                .unwrap_or_default();
            std::iter::once(main.clone())
                .chain(backups)
                .filter_map(|(provider, name)| {
                    named_at(error, &format!("{provider}/{name}: ")).map(|position| (position, (provider, name)))
                })
                .max_by_key(|(position, _)| *position)
                .map_or(main, |(_, model)| model)
        }
        _ => return None,
    };
    let (provider, name) = failing;
    let closing = model_lifecycle::closing(&provider, &name, today)
        .filter(|closing| closing.closed && closing.answered_by.is_none())?;
    let provider_message = match error_type {
        "model_bad_request" => provider_words(error, &provider, &name).to_owned(),
        // graphrt's own words: it did not call the model.
        _ => String::new(),
    };
    Some(ClosedModelFailure {
        provider,
        model: closing.model,
        closes: closing.closes,
        replacement: closing.replacement,
        workflow: None,
        helper: None,
        provider_message,
    })
}

/// graphrt's labels in front of a provider's answer to a model call: the kind of error and, in a loop or an
/// iteration, which round or item failed (`iteration item 2 failed: bad request: …`).
const GRAPHRT_LABELS: [&str; 3] = ["bad request: ", "iteration item ", "loop round "];

/// What `provider/model` answered, from graphrt's error text of the step: after graphrt's name of that model when a
/// step with backups tried several (`bad request: after a/x (server error); openai/gpt-4o-mini: <answer>`), and
/// without graphrt's labels ([`GRAPHRT_LABELS`]).
pub fn provider_words<'a>(error: &'a str, provider: &str, model: &str) -> &'a str {
    let named = format!("{provider}/{model}: ");
    let mut words = named_at(error, &named).map_or(error, |position| &error[position + named.len()..]).trim();
    loop {
        let Some(label) = GRAPHRT_LABELS.iter().find(|label| words.starts_with(**label)) else {
            return words;
        };
        words = if *label == "bad request: " {
            &words[label.len()..]
        } else {
            // `iteration item <n> failed: ` / `loop round <n> failed: `
            let rest = &words[label.len()..];
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            match rest[digits..].strip_prefix(" failed: ") {
                Some(after) if digits > 0 => after,
                _ => return words,
            }
        }
        .trim_start();
    }
}

/// A refused model call as people read it: without graphrt's kind (`model_bad_request: `, in front of a run's own
/// error) and its "bad request" label, which is wrong for an unknown model (OpenAI answers 404). The round or item
/// of a loop or iteration stays. Any other error is returned as it is. Same rule as `withoutBadRequestLabel` in
/// `src/pages/agent-run/runErrorText.ts`.
pub fn without_bad_request_label(error: &str) -> String {
    let text = error.strip_prefix("model_bad_request: ").unwrap_or(error);
    let mut kept = 0;
    loop {
        let rest = &text[kept..];
        if let Some(after) = rest.strip_prefix("bad request: ") {
            return format!("{}{}", &text[..kept], after.trim_start());
        }
        let Some(label) = ["iteration item ", "loop round "].into_iter().find(|label| rest.starts_with(label)) else {
            return if kept == 0 && text.len() == error.len() { error.to_owned() } else { text.to_owned() };
        };
        let digits = rest[label.len()..].chars().take_while(char::is_ascii_digit).count();
        let prefix = label.len() + digits + " failed: ".len();
        if digits == 0 || !rest[label.len() + digits..].starts_with(" failed: ") {
            return text.to_owned();
        }
        kept += prefix;
    }
}

/// Where `named` (`provider/model: `) last starts a name in `error`: never in the middle of a longer provider name
/// (`azure-openai/gpt-4o-mini: ` does not name `openai/gpt-4o-mini`).
fn named_at(error: &str, named: &str) -> Option<usize> {
    error
        .match_indices(named)
        .map(|(position, _)| position)
        .filter(|position| {
            error[..*position]
                .chars()
                .next_back()
                .is_none_or(|before| !(before.is_alphanumeric() || before == '-' || before == '_'))
        })
        .last()
}

/// The company behind a provider, as people know it.
fn vendor_name(provider: &str) -> &str {
    match provider {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "gemini" => "Google",
        "deepseek" => "DeepSeek",
        other => other,
    }
}

/// The stored error of a step that failed on a closed model, in plain English (the screens show their own
/// sentence in the person's language and keep this one under the technical details), ending with what the provider
/// said when it said something ([`ClosedModelFailure::provider_message`]).
pub fn closed_model_message(failure: &ClosedModelFailure) -> String {
    let next = match (&failure.workflow, &failure.helper) {
        (Some(workflow), _) => format!(
            "Change the model to {} in the file of the project workflow {workflow}: the one-click switch does not \
             change project files.",
            failure.replacement
        ),
        (None, Some(helper)) => format!("Open the agent {helper} and switch its steps to {}.", failure.replacement),
        (None, None) => format!("Open the agent and switch its steps to {}.", failure.replacement),
    };
    let vendor = vendor_name(&failure.provider);
    let message = format!(
        "{vendor} shut down the model {model} on {date}, so this step can no longer run. {next}",
        model = failure.model,
        date = failure.closes.format("%-d %B %Y"),
    );
    if failure.provider_message.is_empty() {
        message
    } else {
        format!("{message} {vendor} said: {}", failure.provider_message)
    }
}

#[cfg(test)]
#[path = "closing_models_tests.rs"]
mod tests;
