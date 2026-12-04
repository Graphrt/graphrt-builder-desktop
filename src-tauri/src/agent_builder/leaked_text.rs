//! Sentences written for one kind of agent that turn up in another.
//!
//! The chatbot guide tells a drafting model to end every model step that writes to a customer
//! with "Write your reply in the same language as the customer's message: English if they write
//! English, Indonesian if they write Indonesian, and so on." A retest found it in the prompt of a
//! monthly report agent, which has no customer and a language of its own. The guide now says
//! it is for chatbots; here the sentence is taken out of every document that is not a chatbot,
//! so a model that copies it anyway does not leave it in the agent.

use serde_json::Value as Json;

/// What the sentence says, from its first words to its last, however a model shortened it.
const SENTENCE_START: &str = "Write your reply in the same language as the customer's message";
const SENTENCE_END: &str = "and so on.";

/// `flow_yaml` without the customer-language sentence when the document is not a chatbot (no
/// `answer` step reading a `message` input). Unchanged otherwise, or when it has none.
pub(super) fn drop_customer_language_from_other_agents(flow_yaml: String) -> String {
    if !flow_yaml.contains("same language as the customer") {
        return flow_yaml;
    }
    let Ok(mut document) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    if is_chatbot(&document) {
        return flow_yaml;
    }
    let mut removed = 0;
    strip(&mut document, &mut removed);
    if removed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&document) {
        Ok(yaml) => {
            log::info!(
                "the customer-language sentence was removed from {removed} text(s) of an agent with no customer"
            );
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back without the customer-language sentence: {error}");
            flow_yaml
        }
    }
}

/// A chatbot answers through an `answer` step and reads the customer's `message`.
fn is_chatbot(document: &Json) -> bool {
    let Some(nodes) = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array) else {
        return false;
    };
    let answers = nodes.iter().any(|node| node.get("type").and_then(Json::as_str) == Some("answer"));
    let has_message_input = nodes.iter().any(|node| {
        node.get("variables").and_then(Json::as_array).is_some_and(|variables| {
            variables.iter().any(|variable| variable.get("variable").and_then(Json::as_str) == Some("message"))
        })
    });
    answers && has_message_input
}

fn strip(value: &mut Json, removed: &mut usize) {
    match value {
        Json::String(text) => {
            if let Some(cleaned) = without_sentence(text) {
                *text = cleaned;
                *removed += 1;
            }
        }
        Json::Array(items) => items.iter_mut().for_each(|item| strip(item, removed)),
        Json::Object(fields) => fields.values_mut().for_each(|field| strip(field, removed)),
        _ => {}
    }
}

/// `text` without the sentence, or `None` when it does not hold it.
fn without_sentence(text: &str) -> Option<String> {
    let start = text.find(SENTENCE_START)?;
    let after = &text[start..];
    let end = after
        .find(SENTENCE_END)
        .map_or(after.find(". ").map_or(after.len(), |dot| dot + 1), |at| at + SENTENCE_END.len());
    let (before, behind) = (text[..start].trim_end(), after[end..].trim_start());
    Some(match (before.is_empty(), behind.is_empty()) {
        (false, false) => format!("{before} {behind}"),
        (true, _) => behind.to_owned(),
        (_, true) => before.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENTENCE: &str = "Write your reply in the same language as the customer's message: English if they write English, Indonesian if they write Indonesian, and so on.";

    fn report(extra: &str) -> String {
        format!(
            "version: \"1\"\nname: report\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: system, text: \"Write the monthly report in English. {SENTENCE}{extra}\" }}\n  edges: []\n"
        )
    }

    #[test]
    fn a_report_agent_loses_the_customer_sentence_and_keeps_the_rest() {
        let cleaned = drop_customer_language_from_other_agents(report(" Use no semicolons."));
        assert!(!cleaned.contains("customer"), "{cleaned}");
        assert!(cleaned.contains("Write the monthly report in English. Use no semicolons."), "{cleaned}");
        // Running it again changes nothing.
        assert_eq!(drop_customer_language_from_other_agents(cleaned.clone()), cleaned);
    }

    #[test]
    fn a_chatbot_keeps_it() {
        let chatbot = format!(
            "version: \"1\"\nname: bot\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - {{ variable: message, type: paragraph }}\n    - {{ id: write, type: llm, prompt_template: [ {{ role: system, text: \"{SENTENCE}\" }} ] }}\n    - {{ id: reply, type: answer, answer: \"{{{{#write.text#}}}}\" }}\n  edges: []\n"
        );
        assert_eq!(drop_customer_language_from_other_agents(chatbot.clone()), chatbot);
    }
}
