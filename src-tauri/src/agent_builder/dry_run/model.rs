//! The model of a trial run: answers that cost nothing and say nothing.
//!
//! The steps after a model step (a rule on its answer, a deck filled from it) cannot be tried without an answer. The
//! trial gives each model call one made from the call itself: when the step asks for a JSON answer with a schema, a
//! value of that schema (one entry for each list, `Sample text` for a text, `1` for a number), else a short text. No
//! number of the person's data is in it, so a check that compares the text with the data finds nothing to dispute.

use futures::future::BoxFuture;
use graphrt_core::Usage;
use graphrt_llm::{ChatDelta, ChatModel, ChatRequest, ChatStream, FinishReason, LlmError, ResponseFormat};
use serde_json::{json, Value as Json};

/// A text long enough to pass a rule on the length of an answer (a report summary is asked to have a few dozen characters).
const SAMPLE_TEXT: &str = "Sample text from the trial run, long enough for a rule on its length.";

/// Answers every call with a made-up answer of the shape asked for.
#[derive(Debug, Default)]
pub(crate) struct SyntheticModel;

impl ChatModel for SyntheticModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        Box::pin(async move {
            let text = match &request.response_format {
                Some(ResponseFormat::JsonSchema { schema, .. }) => value_of(schema, 0).to_string(),
                Some(ResponseFormat::JsonObject) => json!({}).to_string(),
                _ => "Sample text from the trial run.".to_owned(),
            };
            let deltas = vec![
                Ok(ChatDelta::Text(text)),
                Ok(ChatDelta::Usage(Usage {
                    prompt_tokens: 1,
                    completion_tokens: 1,
                    total_tokens: 2,
                    ..Usage::default()
                })),
                Ok(ChatDelta::Finish(FinishReason::Stop)),
            ];
            Ok(Box::pin(futures::stream::iter(deltas)) as ChatStream)
        })
    }
}

/// A value of `schema`: its `enum` or `const` when it has one, else by `type`. Deep schemas stop at a depth.
pub(super) fn value_of(schema: &Json, depth: usize) -> Json {
    if depth > 6 {
        return Json::Null;
    }
    if let Some(first) = schema.get("enum").and_then(Json::as_array).and_then(|values| values.first()) {
        return first.clone();
    }
    if let Some(constant) = schema.get("const") {
        return constant.clone();
    }
    let kind = match schema.get("type") {
        Some(Json::String(kind)) => kind.as_str(),
        Some(Json::Array(kinds)) => {
            kinds.iter().filter_map(Json::as_str).find(|kind| *kind != "null").unwrap_or("null")
        }
        _ if schema.get("properties").is_some() => "object",
        _ => "string",
    };
    match kind {
        "object" => {
            let mut object = serde_json::Map::new();
            for (name, property) in schema.get("properties").and_then(Json::as_object).into_iter().flatten() {
                object.insert(name.clone(), value_of(property, depth + 1));
            }
            Json::Object(object)
        }
        "array" => {
            let item = schema.get("items").map_or(Json::Null, |items| value_of(items, depth + 1));
            Json::Array(vec![item])
        }
        "integer" | "number" => json!(1),
        "boolean" => json!(true),
        "null" => Json::Null,
        _ => json!(SAMPLE_TEXT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_has_the_shape_of_the_schema() {
        let schema = json!({
            "type": "object",
            "properties": {
                "summary": { "type": "string" },
                "items": { "type": "array", "items": { "type": "object", "properties": { "code": { "type": "string" }, "n": { "type": "integer" } } } },
                "kind": { "enum": ["a", "b"] },
                "flag": { "type": "boolean" }
            },
            "required": ["summary", "items"]
        });
        assert_eq!(
            value_of(&schema, 0),
            json!({ "summary": SAMPLE_TEXT, "items": [{ "code": SAMPLE_TEXT, "n": 1 }], "kind": "a", "flag": true })
        );
    }

    #[tokio::test]
    async fn a_call_without_a_schema_gets_a_short_text() {
        use futures::StreamExt;
        let mut stream = SyntheticModel.chat(ChatRequest::new("trial", Vec::new())).await.unwrap();
        let mut text = String::new();
        while let Some(Ok(delta)) = stream.next().await {
            if let ChatDelta::Text(part) = delta {
                text.push_str(&part);
            }
        }
        assert!(text.starts_with("Sample text"), "{text}");
    }
}
