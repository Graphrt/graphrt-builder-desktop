//! The models of an agent that their vendor shut down or will shut down soon ([`crate::model_lifecycle`]), and
//! the one change that moves every one of them to its replacement.
//!
//! A model is named in more places than a step's `model`: its backups (`model.fallbacks`), the model that reads
//! saved notes into the memory graph (`long_term_memory.graph.model`) and the one that summarizes a long
//! conversation (`context_window.summarize.model`). All of them are read and changed, in every step kind.
//!
//! Nothing here changes an agent by itself: the person clicks, and the change is a new version that can be
//! restored (`commands::agents::replace_closing_models`).

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Map, Value as Json};

use super::document::EditableDocument;
use super::model_fit::FitChange;
use crate::error::AppResult;
use crate::model_lifecycle::{self, Closing};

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
/// place a step names one, and every step fitted to what its new model takes ([`super::model_fit`]: a refused
/// temperature is left out, an extractor on a model without forced tools reads text...). Returns the document and
/// the settings that changed, `None` when the agent names no listed model.
///
/// # Errors
/// `Workflow` when the document cannot be read or written.
pub fn replace_closing_models(flow_yaml: &str, today: NaiveDate) -> AppResult<Option<(String, Vec<FitChange>)>> {
    let base = EditableDocument::parse(flow_yaml)?;
    let mut workflow = base.workflow.clone();
    let mut changed = false;
    for node in &mut workflow.graph.nodes {
        let mut config = Json::Object(std::mem::take(&mut node.config));
        walk(&mut config, ModelPlace::Step, &mut |mapping, _| {
            let Some((provider, name)) = model_of(mapping) else { return };
            if let Some(closing) = model_lifecycle::closing(&provider, &name, today) {
                mapping.insert("name".into(), Json::String(closing.replacement));
                changed = true;
            }
        });
        if let Json::Object(config) = config {
            node.config = config;
        }
    }
    if !changed {
        return Ok(None);
    }
    Ok(Some(super::model_fit::fit_document(&base.to_yaml(&workflow)?)))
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
                    error.rfind(&format!("{provider}/{name}: ")).map(|position| (position, (provider, name)))
                })
                .max_by_key(|(position, _)| *position)
                .map_or(main, |(_, model)| model)
        }
        _ => return None,
    };
    let (provider, name) = failing;
    let closing = model_lifecycle::closing(&provider, &name, today)
        .filter(|closing| closing.closed && closing.answered_by.is_none())?;
    Some(ClosedModelFailure {
        provider,
        model: closing.model,
        closes: closing.closes,
        replacement: closing.replacement,
    })
}

/// The company behind a provider, as people know it.
fn vendor_name(provider: &str) -> &str {
    match provider {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "gemini" => "Google",
        other => other,
    }
}

/// The stored error of a step that failed on a closed model, in plain English (the screens show their own
/// sentence in the person's language and keep this one under the technical details). `said`: the provider's words.
pub fn closed_model_message(failure: &ClosedModelFailure, said: &str) -> String {
    format!(
        "{vendor} shut down the model {model} on {date}, so this step can no longer run. Open the agent and switch \
         its steps to {replacement}. {vendor} said: {said}",
        vendor = vendor_name(&failure.provider),
        model = failure.model,
        date = failure.closes.format("%-d %B %Y"),
        replacement = failure.replacement,
    )
}

#[cfg(test)]
#[path = "closing_models_tests.rs"]
mod tests;
