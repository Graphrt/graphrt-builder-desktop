//! Changing which model a step of a saved workflow uses, and reading which model each step calls
//! (the savings advice moves a step to a cheaper model; its test runs the whole workflow on one).

use serde_json::{json, Value as Json};

use super::document::EditableDocument;
use crate::error::{AppError, AppResult};

/// Step kinds that call a model.
pub const MODEL_STEP_KINDS: [&str; 4] = ["llm", "question-classifier", "parameter-extractor", "agent"];

/// One step moved to another model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSwitch {
    pub node_id: String,
    pub provider: String,
    pub model: String,
}

/// `flow_yaml` with the model of each step of `switches` replaced (the rest of the step's model
/// settings, such as `completion_params`, stay). Comments inside the document are lost, as for
/// every edit made on the canvas.
///
/// # Errors
/// `InvalidInput` for a step that does not exist or does not call a model, `Workflow` when the
/// document cannot be read or written.
pub fn with_models(flow_yaml: &str, switches: &[ModelSwitch]) -> AppResult<String> {
    let base = EditableDocument::parse(flow_yaml)?;
    let mut workflow = base.workflow.clone();
    for switch in switches {
        let step = workflow
            .graph
            .nodes
            .iter_mut()
            .find(|node| *node.id == *switch.node_id)
            .ok_or_else(|| AppError::InvalidInput(format!("the step {} does not exist", switch.node_id)))?;
        if !MODEL_STEP_KINDS.contains(&step.kind.as_str()) {
            return Err(AppError::InvalidInput(format!("the step {} does not use a model", switch.node_id)));
        }
        let mut model = match step.config.get("model") {
            Some(Json::Object(model)) => model.clone(),
            _ => serde_json::Map::new(),
        };
        model.insert("provider".into(), json!(switch.provider));
        model.insert("name".into(), json!(switch.model));
        step.config.insert("model".into(), Json::Object(model));
    }
    base.to_yaml(&workflow)
}

/// A step that calls a model, and the provider and model it names (`None` when it names none or
/// the name is a variable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelStep {
    pub id: String,
    pub provider: Option<String>,
    pub model: Option<String>,
}

/// Every step that calls a model.
///
/// # Errors
/// `Workflow` when the document cannot be read.
pub fn model_steps(flow_yaml: &str) -> AppResult<Vec<ModelStep>> {
    let base = EditableDocument::parse(flow_yaml)?;
    Ok(base
        .workflow
        .graph
        .nodes
        .iter()
        .filter(|node| MODEL_STEP_KINDS.contains(&node.kind.as_str()))
        .map(|node| {
            let model = node.config.get("model");
            let text = |key: &str| {
                model.and_then(|m| m.get(key)).and_then(Json::as_str).filter(|v| !v.contains("{{")).map(str::to_owned)
            };
            ModelStep { id: node.id.to_string(), provider: text("provider"), model: text("name") }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = r#"version: "1"
name: support
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: extract
      type: llm
      model: { provider: openai, name: gpt-5.4, completion_params: { max_tokens: 200 } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - { id: answer, type: answer, answer: "{{#extract.text#}}" }
  edges:
    - { source: start, target: extract }
    - { source: extract, target: answer }
"#;

    #[test]
    fn a_step_moves_to_another_model_and_keeps_its_other_settings() {
        let switch = ModelSwitch { node_id: "extract".into(), provider: "openai".into(), model: "gpt-4o-mini".into() };
        let changed = with_models(FLOW, &[switch]).unwrap();
        let steps = model_steps(&changed).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(
            (steps[0].id.as_str(), steps[0].provider.as_deref(), steps[0].model.as_deref()),
            ("extract", Some("openai"), Some("gpt-4o-mini"))
        );
        assert!(changed.contains("max_tokens"), "{changed}");
        assert!(crate::flow::compile_flow(&changed).is_ok());
    }

    #[test]
    fn a_step_that_is_missing_or_calls_no_model_is_refused() {
        let missing = ModelSwitch { node_id: "nope".into(), provider: "openai".into(), model: "m".into() };
        assert!(matches!(with_models(FLOW, &[missing]), Err(AppError::InvalidInput(_))));
        let answer = ModelSwitch { node_id: "answer".into(), provider: "openai".into(), model: "m".into() };
        assert!(matches!(with_models(FLOW, &[answer]), Err(AppError::InvalidInput(_))));
    }

    #[test]
    fn a_model_that_is_a_variable_is_not_a_name() {
        let flow = FLOW.replace("name: gpt-5.4", "name: \"{{#start.q#}}\"");
        let steps = model_steps(&flow).unwrap();
        assert_eq!((steps[0].id.as_str(), steps[0].model.as_deref()), ("extract", None));
    }
}
