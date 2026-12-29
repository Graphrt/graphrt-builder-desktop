//! A step's settings fitted to what its models take ([`crate::model_rules`]).
//!
//! Saving never runs this: a document is kept as the person or the builder wrote it, and each request on this
//! computer is fitted as it is sent (`model_rules::RuleFittedModel`). It runs only where nothing fits a request
//! later, or where the person sees the list first:
//!
//! - the copy of an agent that goes online ([`fit_document`]; the check before it goes online lists the changes);
//! - the one-click switch off a closing model ([`fit_node`] for each step it moved; the dialog lists the changes).
//!
//! A refused temperature is left out, an extractor on a model that refuses a forced tool reads the answer from text
//! (`reasoning_mode: prompt`), a tool step on a model that needs it asks for `reasoning_effort: none` or thinking off. The models of
//! a step's memory and of its summaries are fitted the same way. A setting whose value is a template (`{{...}}`) is
//! filled in per run and left alone. A backup model gets the step's settings: it is reported, not changed.

use graphrt_core::dsl::NodeDoc;
use serde::Serialize;
use serde_json::{Map, Value as Json};

use super::closing_models::ModelPlace;
use super::document::EditableDocument;
use crate::model_lifecycle;
use crate::model_rules::{self, EffortKey, Fix, Settings};

/// One setting the fit changed, one a model refuses that cannot be changed here (a backup, a prefill), or one
/// the person should know about.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FitChange {
    pub step_id: String,
    pub step_title: Option<String>,
    /// Where in the step the model is named.
    pub place: ModelPlace,
    pub provider: String,
    /// The model the rule is about.
    pub model: String,
    pub fix: Fix,
}

fn text(value: Option<&Json>) -> Option<String> {
    value.and_then(Json::as_str).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}

fn named(model: &Map<String, Json>) -> Option<(String, String)> {
    let (provider, name) = (text(model.get("provider"))?, text(model.get("name"))?);
    (!provider.contains("{{") && !name.contains("{{")).then_some((provider, name))
}

fn present(params: &Map<String, Json>, key: &str) -> bool {
    params.get(key).is_some_and(|value| !value.is_null())
}

fn templated(params: &Map<String, Json>, key: &str) -> bool {
    params.get(key).and_then(Json::as_str).is_some_and(|value| value.contains("{{"))
}

fn listed(config: &Map<String, Json>, key: &str) -> bool {
    config.get(key).and_then(Json::as_array).is_some_and(|list| !list.is_empty())
}

/// An agent step offers the model tools only when it has tools, skills, memory or helper agents (graphrt adds the
/// last three as tools); an `llm` step when it lists tools; an extractor when it forces its own tool.
fn sends_tools(kind: &str, config: &Map<String, Json>, extractor_forces: bool) -> bool {
    match kind {
        "agent" => {
            let memory_on = !matches!(config.get("long_term_memory"), None | Some(Json::Null | Json::Bool(false)))
                && text(config.get("long_term_memory")).as_deref() != Some("off");
            listed(config, "tools") || listed(config, "skills") || listed(config, "subagents") || memory_on
        }
        "llm" => listed(config, "tools"),
        _ => extractor_forces,
    }
}

/// The prompt ends with an assistant message (a prefill). Conversation memory is not counted: graphrt adds a user
/// message after it only in some chatbot runs, so such a step is always named.
fn ends_with_assistant(kind: &str, config: &Map<String, Json>) -> bool {
    kind == "llm"
        && config
            .get("prompt_template")
            .and_then(Json::as_array)
            .and_then(|messages| messages.last())
            .and_then(|message| message.get("role"))
            .and_then(Json::as_str)
            == Some("assistant")
}

/// The settings a step sends with its own model (`place` Step), or a memory or summary model with its own
/// `completion_params` (no tools, no prompt of the step).
fn settings_of(place: ModelPlace, kind: &str, config: &Map<String, Json>, params: &Map<String, Json>) -> Settings {
    let own = place == ModelPlace::Step;
    let extractor_forces = own
        && kind == "parameter-extractor"
        && text(config.get("reasoning_mode")).is_none_or(|mode| mode == "function_call");
    let thinking = params.get("thinking");
    Settings {
        temperature: present(params, "temperature"),
        top_p: present(params, "top_p"),
        top_k: present(params, "top_k"),
        thinking_budget: thinking.is_some_and(model_rules::is_thinking_budget),
        thinking_off: thinking.is_some_and(model_rules::is_thinking_off),
        forced_tool: extractor_forces,
        reasoning_effort: text(params.get("reasoning_effort")),
        effort: text(params.get("effort")),
        sends_tools: own && sends_tools(kind, config, extractor_forces),
        ends_with_assistant: own && ends_with_assistant(kind, config),
        json_schema: own && asks_for_schema(kind, config),
    }
}

/// An `llm` step with a `structured_output` schema: graphrt asks its model with a JSON schema as `response_format`.
fn asks_for_schema(kind: &str, config: &Map<String, Json>) -> bool {
    let off = |value: Option<&Json>| value.and_then(Json::as_bool) == Some(false);
    let Some(output) = config.get("structured_output") else { return false };
    kind == "llm"
        && !off(config.get("structured_output_enabled"))
        && !off(output.get("enabled"))
        && output.get("schema").is_some_and(Json::is_object)
}

/// `fixes` without those that would change a setting given as a template: it is filled in per run, and the
/// request rule on this computer sees the value.
fn without_templates(fixes: Vec<Fix>, params: &Map<String, Json>) -> Vec<Fix> {
    let effort_templated = templated(params, "reasoning_effort") || templated(params, "effort");
    fixes
        .into_iter()
        .filter(|fix| match fix {
            Fix::RemoveSampling { setting } => !templated(params, setting),
            Fix::SetEffort { .. } | Fix::RemoveEffort { .. } => !effort_templated,
            _ => true,
        })
        .collect()
}

/// Applies `fixes` to the `completion_params` of `model`. Returns whether the step must read text
/// (`reasoning_mode: prompt`).
fn apply(model: &mut Map<String, Json>, fixes: &[Fix]) -> bool {
    let mut params = match model.remove("completion_params") {
        Some(Json::Object(params)) => params,
        _ => Map::new(),
    };
    let mut reads_text = false;
    for fix in fixes {
        match fix {
            Fix::RemoveSampling { setting } => {
                params.remove(setting);
            }
            Fix::RemoveThinkingBudget | Fix::RemoveThinkingOff => {
                params.remove("thinking");
            }
            Fix::NoForcedTool => reads_text = true,
            Fix::SetEffort { key, to, .. } => {
                params.insert(key.as_str().into(), Json::String(to.clone()));
            }
            Fix::RemoveEffort { key, .. } => {
                params.remove(key.as_str());
            }
            Fix::TurnThinkingOff { .. } => {
                params.insert("thinking".into(), model_rules::thinking_disabled());
                params.remove("reasoning_effort");
                params.remove("effort");
            }
            Fix::EndsWithAssistant
            | Fix::ThinkingCountsInMaxTokens { .. }
            | Fix::JsonSchemaAsJsonObject
            | Fix::BackupThinks => {}
        }
    }
    if !params.is_empty() {
        model.insert("completion_params".into(), Json::Object(params));
    }
    reads_text
}

/// `settings` after `fixes`, for the backups that get them.
fn after(mut settings: Settings, fixes: &[Fix], kind: &str, config: &Map<String, Json>) -> Settings {
    for fix in fixes {
        match fix {
            Fix::RemoveSampling { setting } => match setting.as_str() {
                "temperature" => settings.temperature = false,
                "top_p" => settings.top_p = false,
                _ => settings.top_k = false,
            },
            Fix::RemoveThinkingBudget => settings.thinking_budget = false,
            Fix::RemoveThinkingOff => settings.thinking_off = false,
            Fix::NoForcedTool => {
                settings.forced_tool = false;
                settings.sends_tools = sends_tools(kind, config, false);
            }
            Fix::SetEffort { key: EffortKey::ReasoningEffort, to, .. } => settings.reasoning_effort = Some(to.clone()),
            Fix::SetEffort { key: EffortKey::Effort, to, .. } => settings.effort = Some(to.clone()),
            Fix::RemoveEffort { key: EffortKey::ReasoningEffort, .. } => settings.reasoning_effort = None,
            Fix::RemoveEffort { key: EffortKey::Effort, .. } => settings.effort = None,
            Fix::TurnThinkingOff { .. } => {
                settings.thinking_off = true;
                settings.thinking_budget = false;
                settings.reasoning_effort = None;
                settings.effort = None;
            }
            // A saved step keeps its schema: the backups get it too.
            Fix::EndsWithAssistant
            | Fix::ThinkingCountsInMaxTokens { .. }
            | Fix::JsonSchemaAsJsonObject
            | Fix::BackupThinks => {}
        }
    }
    settings
}

fn params_of(model: &Map<String, Json>) -> Map<String, Json> {
    match model.get("completion_params") {
        Some(Json::Object(params)) => params.clone(),
        _ => Map::new(),
    }
}

/// What `rule_for(provider, name)` asks of `settings`, without the changes to templated values.
pub(crate) fn fixes_for(provider: &str, name: &str, settings: &Settings, params: &Map<String, Json>) -> Vec<Fix> {
    model_lifecycle::rule_for(provider, name)
        .map(|rule| without_templates(model_rules::decide(rule, settings), params))
        .unwrap_or_default()
}

/// Fits the step's own model (when `places` has `Step`) and reports what its backups refuse of the settings after
/// that (when it has `Backup`).
fn fit_step_model(node: &mut NodeDoc, places: &[ModelPlace], changes: &mut Vec<FitChange>) {
    let kind = node.kind.clone();
    let config = node.config.clone();
    let Some(Json::Object(model)) = node.config.get_mut("model") else { return };
    let Some((provider, name)) = named(model) else { return };
    let params = params_of(model);
    let settings = settings_of(ModelPlace::Step, &kind, &config, &params);
    let mut fixes =
        if places.contains(&ModelPlace::Step) { fixes_for(&provider, &name, &settings, &params) } else { Vec::new() };
    // A step moved by hand from DeepSeek (thinking off from the switch) to OpenAI keeps `thinking`, which neither
    // OpenAI nor Azure OpenAI knows: this computer leaves it out of each request, the online copy leaves it out here.
    let foreign_thinking = (provider == "openai" || provider == "azure-openai") && params.contains_key("thinking");
    if places.contains(&ModelPlace::Step) && foreign_thinking && !fixes.contains(&Fix::RemoveThinkingOff) {
        fixes.push(Fix::RemoveThinkingOff);
    }
    let reads_text = apply(model, &fixes);
    let backups: Vec<(String, String)> = model
        .get("fallbacks")
        .and_then(Json::as_array)
        .map(|list| list.iter().filter_map(Json::as_object).filter_map(named).collect())
        .unwrap_or_default();
    if reads_text {
        node.config.insert("reasoning_mode".into(), Json::String("prompt".into()));
    }
    let change = |place, provider: &str, model: &str, fix: Fix| FitChange {
        step_id: node.id.clone(),
        step_title: node.title.clone(),
        place,
        provider: provider.to_owned(),
        model: model.to_owned(),
        fix,
    };
    let fitted = after(settings, &fixes, &kind, &config);
    changes.extend(fixes.into_iter().map(|fix| change(ModelPlace::Step, &provider, &name, fix)));
    for (backup_provider, backup_name) in backups.into_iter().filter(|_| places.contains(&ModelPlace::Backup)) {
        for fix in fixes_for(&backup_provider, &backup_name, &fitted, &params) {
            changes.push(change(ModelPlace::Backup, &backup_provider, &backup_name, fix));
        }
    }
    if places.contains(&ModelPlace::Backup) {
        for found in backups_refusing_thinking(node) {
            if !changes.contains(&found) {
                changes.push(found);
            }
        }
    }
}

/// The OpenAI and Azure OpenAI backups of a step whose settings carry `thinking` (a DeepSeek step with thinking off):
/// graphrt sends the setting on to a backup of the same API, and neither knows it. This computer leaves it out for
/// OpenAI (`model_rules::fit_request`); Azure OpenAI and an online copy send it.
pub(crate) fn backups_refusing_thinking(node: &NodeDoc) -> Vec<FitChange> {
    let Some(Json::Object(model)) = node.config.get("model") else { return Vec::new() };
    if text(model.get("provider")).as_deref() != Some("deepseek") || !params_of(model).contains_key("thinking") {
        return Vec::new();
    }
    model
        .get("fallbacks")
        .and_then(Json::as_array)
        .map(|list| list.iter().filter_map(Json::as_object).filter_map(named).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|(provider, _)| provider == "openai" || provider == "azure-openai")
        .map(|(provider, name)| FitChange {
            step_id: node.id.clone(),
            step_title: node.title.clone(),
            place: ModelPlace::Backup,
            provider,
            model: name,
            fix: Fix::RemoveThinkingOff,
        })
        .collect()
}

/// The models of a step's memory and summaries, at the paths graphrt reads them from.
const INNER_MODELS: [(&str, &str, ModelPlace); 2] =
    [("long_term_memory", "graph", ModelPlace::Memory), ("context_window", "summarize", ModelPlace::Summary)];

fn fit_inner_models(node: &mut NodeDoc, places: &[ModelPlace], changes: &mut Vec<FitChange>) {
    for (outer, inner, place) in INNER_MODELS.into_iter().filter(|(_, _, place)| places.contains(place)) {
        let Some(Json::Object(model)) =
            node.config.get_mut(outer).and_then(|value| value.get_mut(inner)).and_then(|value| value.get_mut("model"))
        else {
            continue;
        };
        let Some((provider, name)) = named(model) else { continue };
        let params = params_of(model);
        let settings = settings_of(place, &node.kind, &Map::new(), &params);
        let fixes = fixes_for(&provider, &name, &settings, &params);
        apply(model, &fixes);
        changes.extend(fixes.into_iter().map(|fix| FitChange {
            step_id: node.id.clone(),
            step_title: node.title.clone(),
            place,
            provider: provider.clone(),
            model: name.clone(),
            fix,
        }));
    }
}

/// Every place of a step that names a model.
pub const ALL_PLACES: [ModelPlace; 4] = [ModelPlace::Step, ModelPlace::Backup, ModelPlace::Memory, ModelPlace::Summary];

/// Fits the models of one step at `places` (its own, its memory's and its summaries'; backups are only reported)
/// and returns what changed and what could not be changed. A prompt that ends with an assistant message cannot be
/// fitted: it is reported.
pub fn fit_node(node: &mut NodeDoc, places: &[ModelPlace]) -> Vec<FitChange> {
    let mut changes = Vec::new();
    fit_step_model(node, places, &mut changes);
    fit_inner_models(node, places, &mut changes);
    changes
}

/// `flow_yaml` with every step fitted ([`fit_node`]), and what changed. The text is returned as it is when nothing
/// changes or when it cannot be read as a workflow (a draft the checks will refuse anyway).
pub fn fit_document(flow_yaml: &str) -> (String, Vec<FitChange>) {
    let Ok(base) = EditableDocument::parse(flow_yaml) else { return (flow_yaml.to_owned(), Vec::new()) };
    let mut workflow = base.workflow.clone();
    let changes: Vec<FitChange> =
        workflow.graph.nodes.iter_mut().flat_map(|node| fit_node(node, &ALL_PLACES)).collect();
    if !changes.iter().any(|change| change.place != ModelPlace::Backup && change.fix.changes_a_setting()) {
        return (flow_yaml.to_owned(), changes);
    }
    match base.to_yaml(&workflow) {
        Ok(fitted) => (fitted, changes),
        Err(error) => {
            log::warn!("could not write the fitted document, it is kept as it is: {error}");
            (flow_yaml.to_owned(), Vec::new())
        }
    }
}

#[cfg(test)]
#[path = "model_fit_tests.rs"]
mod tests;
