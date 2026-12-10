//! The shape of `revise` a model keeps getting wrong, mended by the app.
//!
//! `revise.message` is `{ text: "..." }` (or `{ file: ... }`) in graphrt. Models write the sentence itself
//! (`message: "Split sentences with a full stop..."`), and the compile says `revise: invalid type: string ..., expected
//! struct Message`. That was the first repair round of all four builds of rounds 27 and 29 (Rp 7,000 to 9,000 each, and a
//! whole document written again). The meaning is not in doubt, so the app writes the shape.

use serde_json::{json, Value as Json};

/// `flow_yaml` with each `revise.message` that is a text written as `{ text: <it> }`; returned as it is when none is.
pub(super) fn message_as_text_field(flow_yaml: String) -> String {
    if !flow_yaml.contains("revise") {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut changed = false;
    for node in nodes.iter_mut() {
        let Some(message) = node.pointer_mut("/revise/message") else { continue };
        if let Some(text) = message.as_str().map(str::to_owned) {
            *message = json!({ "text": text });
            changed = true;
        }
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WRITE: &str = "graph:\n  nodes:\n    - id: write\n      type: llm\n      revise:\n        max_rounds: 2\n        message: Split sentences with a full stop.\n        checks: { forbid: [{ text: \";\" }] }\n    - id: other\n      type: llm\n      revise:\n        message: { text: Already right }\n    - id: plain\n      type: llm\n";

    #[test]
    fn a_message_written_as_a_text_becomes_the_field_graphrt_reads() {
        let mended = message_as_text_field(WRITE.to_owned());
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        let nodes = document["graph"]["nodes"].as_array().unwrap();
        assert_eq!(nodes[0]["revise"]["message"]["text"], "Split sentences with a full stop.");
        assert_eq!(nodes[0]["revise"]["max_rounds"], 2, "the rest of revise stays");
        assert_eq!(nodes[1]["revise"]["message"]["text"], "Already right");
        // The document compiles in graphrt now (it said "expected struct Message" before).
        let full = "version: \"1\"\nname: t\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - id: write\n      type: llm\n      model: { provider: openai, name: gpt-4o-mini }\n      prompt_template: [{ role: user, text: hi }]\n      revise:\n        message: Say it again.\n    - { id: end, type: end, outputs: [{ variable: t, value_selector: [write, text] }] }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: end }\n";
        assert!(crate::flow::compile_flow(full).is_err(), "as the model wrote it");
        assert!(crate::flow::compile_flow(&message_as_text_field(full.to_owned())).is_ok());
    }

    #[test]
    fn a_document_with_nothing_to_mend_is_returned_as_it_is() {
        let right = "graph:\n  nodes:\n    - id: a\n      type: llm\n      revise:\n        message: { text: ok }\n";
        assert_eq!(message_as_text_field(right.to_owned()), right);
        assert_eq!(message_as_text_field("graph: [".to_owned()), "graph: [");
    }
}
