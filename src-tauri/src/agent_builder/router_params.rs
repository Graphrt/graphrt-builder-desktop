//! A model step on the router's own choice takes no sampling settings it did not pick.
//!
//! Item 375's second chatbot recording failed 11 of 12 questions with `model_bad_request: temperature is deprecated for
//! this model`: the step asked for `graphrt-auto`, the router chose a model that refuses `temperature`, and the step had
//! one. The router decides the model, so the document leaves `temperature` out for those steps.

use serde_json::Value as Json;

/// `flow_yaml` without `completion_params.temperature` on the model steps whose model is `graphrt-auto`.
pub(super) fn drop_temperature_for_router_choice(flow_yaml: String) -> String {
    let Ok(mut document) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else { return flow_yaml };
    let mut changed = false;
    for node in nodes {
        if node.pointer("/model/name").and_then(Json::as_str) != Some("graphrt-auto") {
            continue;
        }
        if let Some(params) = node.pointer_mut("/model/completion_params").and_then(Json::as_object_mut) {
            changed |= params.remove("temperature").is_some();
            if params.is_empty() {
                if let Some(model) = node.get_mut("model").and_then(Json::as_object_mut) {
                    model.remove("completion_params");
                }
            }
        }
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&document).unwrap_or(flow_yaml)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = "graph:\n  nodes:\n    - { id: a, type: llm, model: { provider: graphrt, name: graphrt-auto, completion_params: { temperature: 0.2 } } }\n    - { id: b, type: llm, model: { provider: openai, name: gpt-4o-mini, completion_params: { temperature: 0.2 } } }\n    - { id: c, type: llm, model: { provider: graphrt, name: graphrt-auto, completion_params: { temperature: 0.2, max_tokens: 100 } } }\n  edges: []\n";

    #[test]
    fn only_the_steps_the_router_chooses_for_lose_their_temperature() {
        let mended = drop_temperature_for_router_choice(FLOW.to_owned());
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        assert_eq!(document.pointer("/graph/nodes/0/model/completion_params"), None);
        assert_eq!(document.pointer("/graph/nodes/1/model/completion_params/temperature"), Some(&Json::from(0.2)));
        assert_eq!(document.pointer("/graph/nodes/2/model/completion_params/temperature"), None);
        assert_eq!(document.pointer("/graph/nodes/2/model/completion_params/max_tokens"), Some(&Json::from(100)));
        assert_eq!(drop_temperature_for_router_choice(mended.clone()), mended);
    }
}
