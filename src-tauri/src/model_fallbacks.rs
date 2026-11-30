//! Backup models of model steps: `model.fallbacks` (graphrt's failover, graphrt#223).
//!
//! When the main model's provider is down (server errors, timeouts, no connection, or a rate
//! limit after the step's retries) graphrt asks the backup models in order; wrong keys and
//! invalid requests never switch. Here the app only reads and trims the list:
//!
//! - [`fallback_providers`]: the providers the backups use, so their keys go online too.
//! - [`keep_fallbacks`]: the online copy keeps only the backups the online tools can run (a
//!   model on this computer cannot answer online, older tools do not read the list at all).

use serde_json::Value as Json;

use crate::error::{AppError, AppResult};

/// One backup model as the workflow names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    pub provider: String,
    pub name: String,
}

impl Fallback {
    /// `provider/name`, as people and graphrt name a model.
    pub fn label(&self) -> String {
        format!("{}/{}", self.provider, self.name)
    }
}

fn read(flow_yaml: &str) -> AppResult<Json> {
    serde_saphyr::from_str(flow_yaml).map_err(|error| AppError::Workflow(format!("could not read the agent: {error}")))
}

/// The backups of every `model` mapping in the document, in order, with duplicates.
fn collect(value: &Json, out: &mut Vec<Fallback>) {
    match value {
        Json::Object(object) => {
            if let Some(list) = object.get("model").and_then(|model| model.get("fallbacks")).and_then(Json::as_array) {
                out.extend(list.iter().filter_map(parse));
            }
            for (key, child) in object {
                if key != "model" {
                    collect(child, out);
                }
            }
        }
        Json::Array(items) => items.iter().for_each(|item| collect(item, out)),
        _ => {}
    }
}

fn parse(entry: &Json) -> Option<Fallback> {
    let text = |field: &str| entry.get(field)?.as_str().map(str::trim).filter(|value| !value.is_empty());
    Some(Fallback { provider: text("provider")?.to_owned(), name: text("name")?.to_owned() })
}

/// The distinct providers of the workflow's backup models, in first-use order.
///
/// # Errors
/// `Workflow` when the document cannot be read.
pub fn fallback_providers(flow_yaml: &str) -> AppResult<Vec<String>> {
    let mut all = Vec::new();
    collect(&read(flow_yaml)?, &mut all);
    let mut providers: Vec<String> = Vec::new();
    for fallback in all {
        if !providers.contains(&fallback.provider) {
            providers.push(fallback.provider);
        }
    }
    Ok(providers)
}

/// Drops the backups `keep` refuses from every model step. Returns the document (the same
/// text when nothing was dropped, otherwise rewritten without comments, like a model switch)
/// and the dropped backups.
///
/// # Errors
/// `Workflow` when the document cannot be read or written.
pub fn keep_fallbacks(flow_yaml: &str, keep: &dyn Fn(&Fallback) -> bool) -> AppResult<(String, Vec<Fallback>)> {
    let mut document = read(flow_yaml)?;
    let mut dropped = Vec::new();
    trim(&mut document, keep, &mut dropped);
    if dropped.is_empty() {
        return Ok((flow_yaml.to_owned(), dropped));
    }
    let written = serde_saphyr::to_string(&document)
        .map_err(|error| AppError::Workflow(format!("could not write the agent: {error}")))?;
    Ok((written, dropped))
}

fn trim(value: &mut Json, keep: &dyn Fn(&Fallback) -> bool, dropped: &mut Vec<Fallback>) {
    match value {
        Json::Object(object) => {
            if let Some(Json::Object(model)) = object.get_mut("model") {
                if let Some(Json::Array(list)) = model.get_mut("fallbacks") {
                    list.retain(|entry| match parse(entry) {
                        Some(fallback) if keep(&fallback) => true,
                        Some(fallback) => {
                            dropped.push(fallback);
                            false
                        }
                        // An entry graphrt would refuse is not this filter's business.
                        None => true,
                    });
                    if list.is_empty() {
                        model.remove("fallbacks");
                    }
                }
            }
            for (key, child) in object.iter_mut() {
                if key != "model" {
                    trim(child, keep, dropped);
                }
            }
        }
        Json::Array(items) => items.iter_mut().for_each(|item| trim(item, keep, dropped)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = r#"
name: support
graph:
  nodes:
    - { id: start, type: start }
    - id: reply
      type: agent
      query: "{{#sys.query#}}"
      model:
        provider: openai
        name: gpt-4o-mini
        fallbacks:
          - { provider: azure-openai, name: gpt-4o-mini-prod }
          - { provider: ollama, name: llama3.2 }
    - id: sort
      type: question-classifier
      model: { provider: openai, name: gpt-4o-mini, fallbacks: [{ provider: anthropic, name: claude-haiku-4-5 }] }
      query_variable_selector: [sys, query]
      classes: [{ id: "1", name: a }]
    - { id: end, type: end, outputs: [] }
"#;

    #[test]
    fn lists_the_backup_providers_once_in_order() {
        assert_eq!(fallback_providers(FLOW).unwrap(), ["azure-openai", "ollama", "anthropic"]);
        assert!(fallback_providers("name: x\ngraph: { nodes: [] }").unwrap().is_empty());
    }

    #[test]
    fn graphrt_takes_backups_and_they_are_not_main_models() {
        let summary = crate::flow::summarize_flow(FLOW).unwrap();
        assert_eq!(summary.model_providers, ["openai"], "a missing backup key never blocks a run here");
    }

    #[test]
    fn keeps_what_is_accepted_and_names_what_is_dropped() {
        let (same, dropped) = keep_fallbacks(FLOW, &|_| true).unwrap();
        assert_eq!(same, FLOW, "nothing dropped: the text is untouched");
        assert!(dropped.is_empty());

        let (online, dropped) = keep_fallbacks(FLOW, &|fallback| fallback.provider != "ollama").unwrap();
        assert_eq!(dropped.iter().map(Fallback::label).collect::<Vec<_>>(), ["ollama/llama3.2"]);
        assert_eq!(fallback_providers(&online).unwrap(), ["azure-openai", "anthropic"]);

        let (none, dropped) = keep_fallbacks(FLOW, &|_| false).unwrap();
        assert_eq!(dropped.len(), 3);
        assert!(!none.contains("fallbacks"), "an empty list is removed: {none}");
        let document: Json = serde_saphyr::from_str(&none).unwrap();
        assert_eq!(document["graph"]["nodes"][1]["model"]["name"], "gpt-4o-mini");
    }
}
