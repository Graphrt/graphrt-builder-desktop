//! A document's steps fitted to what their models take ([`crate::model_rules`]).
//!
//! Every document the app saves goes through [`fit_document`] (`storage::agents`), so a step moved to another
//! model by any path (the one-click switch, the Nodes view, the builder, Put it online's provider switch, an
//! import) keeps only settings the model takes: a refused temperature is left out, an extractor on a model that
//! refuses a forced tool reads the answer from text (`reasoning_mode: prompt`), a tool step on a model that needs it
//! asks for `reasoning_effort: none`. The comment block at the top stays, like every edit in the app.
//!
//! A backup model of a step gets the step's settings. On this computer each request to it is fitted as it is sent
//! (`model_rules::RuleFittedModel`); an online copy cannot do that, so those cases are reported, not changed.

use serde::Serialize;
use serde_json::{Map, Value as Json};

use super::document::EditableDocument;
use crate::model_lifecycle;
use crate::model_rules::{self, EffortKey, Fix, Settings};

/// One setting the fit changed, or one a backup model refuses.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FitChange {
    pub step_id: String,
    pub step_title: Option<String>,
    pub provider: String,
    /// The model the rule is about.
    pub model: String,
    pub fix: Fix,
    /// The model is a backup of the step: the change is made only on this computer, as each request is sent.
    pub backup: bool,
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

/// The settings a step sends with its model.
fn step_settings(kind: &str, config: &Map<String, Json>, params: &Map<String, Json>) -> Settings {
    let extractor_forces =
        kind == "parameter-extractor" && text(config.get("reasoning_mode")).is_none_or(|mode| mode == "function_call");
    let llm_tools =
        kind == "llm" && config.get("tools").and_then(Json::as_array).is_some_and(|tools| !tools.is_empty());
    Settings {
        temperature: present(params, "temperature"),
        top_p: present(params, "top_p"),
        top_k: present(params, "top_k"),
        thinking_budget: params.get("thinking").is_some_and(model_rules::is_thinking_budget),
        forced_tool: extractor_forces,
        reasoning_effort: text(params.get("reasoning_effort")),
        effort: text(params.get("effort")),
        sends_tools: kind == "agent" || extractor_forces || llm_tools,
    }
}

/// Applies `fixes` to a step's `config` and the `completion_params` of its model.
fn apply(config: &mut Map<String, Json>, fixes: &[Fix]) {
    let mut reasoning_mode = None;
    if let Some(Json::Object(model)) = config.get_mut("model") {
        let mut params = match model.remove("completion_params") {
            Some(Json::Object(params)) => params,
            _ => Map::new(),
        };
        for fix in fixes {
            match fix {
                Fix::RemoveSampling { setting } => {
                    params.remove(setting);
                }
                Fix::RemoveThinkingBudget => {
                    params.remove("thinking");
                }
                Fix::NoForcedTool => reasoning_mode = Some("prompt"),
                Fix::SetEffort { key, to, .. } => {
                    params.insert(key.as_str().into(), Json::String(to.clone()));
                }
                Fix::RemoveEffort { key, .. } => {
                    params.remove(key.as_str());
                }
            }
        }
        if !params.is_empty() {
            model.insert("completion_params".into(), Json::Object(params));
        }
    }
    if let Some(mode) = reasoning_mode {
        config.insert("reasoning_mode".into(), Json::String(mode.into()));
    }
}

/// `flow_yaml` with every step fitted to its model's rules, and what changed. The text is returned as it is when
/// nothing changes or when it cannot be read as a workflow (a draft the checks will refuse anyway).
pub fn fit_document(flow_yaml: &str) -> (String, Vec<FitChange>) {
    let Ok(base) = EditableDocument::parse(flow_yaml) else { return (flow_yaml.to_owned(), Vec::new()) };
    let mut workflow = base.workflow.clone();
    let mut changes = Vec::new();
    let mut changed = false;
    for node in &mut workflow.graph.nodes {
        let Some(Json::Object(model)) = node.config.get("model") else { continue };
        let Some((provider, name)) = named(model) else { continue };
        let empty = Map::new();
        let params = match model.get("completion_params") {
            Some(Json::Object(params)) => params.clone(),
            _ => empty,
        };
        let backups: Vec<(String, String)> = model
            .get("fallbacks")
            .and_then(Json::as_array)
            .map(|list| list.iter().filter_map(Json::as_object).filter_map(named).collect())
            .unwrap_or_default();
        let settings = step_settings(&node.kind, &node.config, &params);
        let mut after = settings.clone();
        if let Some(rule) = model_lifecycle::rule_for(&provider, &name) {
            let fixes = model_rules::decide(rule, &settings);
            if !fixes.is_empty() {
                apply(&mut node.config, &fixes);
                changed = true;
                for fix in &fixes {
                    match fix {
                        Fix::RemoveSampling { setting } => match setting.as_str() {
                            "temperature" => after.temperature = false,
                            "top_p" => after.top_p = false,
                            _ => after.top_k = false,
                        },
                        Fix::RemoveThinkingBudget => after.thinking_budget = false,
                        Fix::NoForcedTool => {
                            after.forced_tool = false;
                            after.sends_tools = node.kind == "agent";
                        }
                        Fix::SetEffort { key: EffortKey::ReasoningEffort, to, .. } => {
                            after.reasoning_effort = Some(to.clone())
                        }
                        Fix::SetEffort { key: EffortKey::Effort, to, .. } => after.effort = Some(to.clone()),
                        Fix::RemoveEffort { key: EffortKey::ReasoningEffort, .. } => after.reasoning_effort = None,
                        Fix::RemoveEffort { key: EffortKey::Effort, .. } => after.effort = None,
                    }
                    changes.push(FitChange {
                        step_id: node.id.clone(),
                        step_title: node.title.clone(),
                        provider: provider.clone(),
                        model: name.clone(),
                        fix: fix.clone(),
                        backup: false,
                    });
                }
            }
        }
        for (backup_provider, backup_name) in backups {
            let Some(rule) = model_lifecycle::rule_for(&backup_provider, &backup_name) else { continue };
            for fix in model_rules::decide(rule, &after) {
                changes.push(FitChange {
                    step_id: node.id.clone(),
                    step_title: node.title.clone(),
                    provider: backup_provider.clone(),
                    model: backup_name.clone(),
                    fix,
                    backup: true,
                });
            }
        }
    }
    if !changed {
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
