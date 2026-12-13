//! Addresses and numbers the builder wrote into the text of a guarded model step.
//!
//! A model step with `pii_guard: block` stops before the call when what it is about to send holds an email
//! address or a number of a person, and the guard does not know whose it is. Item 378's rerun 5 (uc04) wrote the
//! team's own shared mailbox into the system prompt ("using the shared mailbox support@...") and every run stopped with
//! `1 email (message 1 (system))`. The step never needs the address: the send step reads it from the settings, so the
//! literal is taken out of the text of each guarded step (the same shapes the guard stops on, see
//! `block_checks::leave_out_rules`) and the steps keep reading the values from their own sources.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value as Json;

/// What stands where an address or a number was.
const EMAIL_LEFT_OUT: &str = "[address left out]";
const NUMBER_LEFT_OUT: &str = "[number left out]";

static EMAIL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)+").ok());
/// A phone number with `+`, the local form of an Indonesian number, a long number (a card, a NIK) and a dotted NPWP.
static NUMBERS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"\+[0-9](?:[ .\-]?[0-9]){7,14}",
        r"(?:\b0|\b62[ .\-]?)8[0-9]{1,2}(?:[ .\-]?[0-9]){7,10}\b",
        r"[0-9](?:[ \-]?[0-9]){12,18}",
        r"\b[0-9]{2}\.[0-9]{3}\.[0-9]{3}\.[0-9]-[0-9]{3}\.[0-9]{3}\b",
    ]
    .iter()
    .filter_map(|pattern| Regex::new(pattern).ok())
    .collect()
});

fn is_guarded(node: &Json) -> bool {
    node.get("pii_guard").and_then(Json::as_str) == Some("block")
}

fn leave_out(text: &str) -> Option<String> {
    let mut left = text.to_owned();
    if let Some(email) = EMAIL.as_ref() {
        left = email.replace_all(&left, EMAIL_LEFT_OUT).into_owned();
    }
    for number in NUMBERS.iter() {
        left = number.replace_all(&left, NUMBER_LEFT_OUT).into_owned();
    }
    (left != text).then_some(left)
}

fn strip_strings(value: &mut Json) -> usize {
    match value {
        Json::String(text) => match leave_out(text) {
            Some(left) => {
                *text = left;
                1
            }
            None => 0,
        },
        Json::Array(items) => items.iter_mut().map(strip_strings).sum(),
        Json::Object(fields) => fields.values_mut().map(strip_strings).sum(),
        _ => 0,
    }
}

/// `flow_yaml` with the addresses and numbers written in the text of its guarded model steps taken out. Unchanged when
/// there are none or the document cannot be read or written back.
pub(crate) fn leave_literals_out(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let changed: usize = nodes.iter_mut().filter(|node| is_guarded(node)).map(strip_strings).sum();
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{changed} text(s) of guarded model steps had an address or a number written in; left out");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after leaving addresses out of a prompt: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RERUN5_UC04: &str = include_str!("brief_check/fixtures/item378-rerun5-uc04-flow.yaml");

    #[test]
    fn the_shared_mailbox_in_the_system_prompt_of_rerun5_uc04_is_left_out() {
        assert!(RERUN5_UC04.contains("support@meridian-logistics.example.test"));
        let left = leave_literals_out(RERUN5_UC04.to_owned());
        assert!(!left.contains('@') || !left.contains("example.test"), "{left}");
        assert!(left.contains("using the shared mailbox [address left out]"), "{left}");
        // The step still reads its values from their sources.
        assert!(left.contains("{{#process_emails.item.subject#}}"));
        assert!(left.contains("pii_guard: block"));
        assert_eq!(leave_literals_out(left.clone()), left, "a second pass changes nothing");
    }

    #[test]
    fn numbers_are_left_out_and_steps_without_the_guard_are_not_touched() {
        let flow = |guard: &str| {
            format!(
                "version: \"1\"\nname: T\ngraph:\n  nodes:\n    - id: m\n      type: llm\n      prompt_template:\n      - role: system\n        text: Call +62 812 5550 0111 or 0812-5550-0111 or write to ops@example.test\n{guard}  edges: []\n"
            )
        };
        let guarded = leave_literals_out(flow("      pii_guard: block\n"));
        assert!(!guarded.contains("5550") && !guarded.contains("ops@"), "{guarded}");
        assert_eq!(guarded.matches("[number left out]").count(), 2, "{guarded}");
        let open = flow("");
        assert_eq!(leave_literals_out(open.clone()), open);
    }
}
