//! The safe profile of an `agent` step (a model that picks and calls tools in a loop).
//!
//! An `agent` step is the one part of a workflow whose path is not written down in advance, so
//! the app keeps it small and asks before it changes anything. The numbers and choices live here,
//! in one place, so the owner can change them (decided on 2026-12-20, phase 1 of the agent
//! harness audit):
//!
//! - at most [`MAX_ITERATIONS`] rounds of the loop and [`MAX_TOOL_CALLS_PER_TURN`] tool calls per
//!   round, so one step makes at most `MAX_ITERATIONS` model calls and
//!   `MAX_ITERATIONS * MAX_TOOL_CALLS_PER_TURN` tool calls. graphrt's own `max_tool_calls` and `budget` per step
//!   (graphrt#431) are not written by the builder yet: an online agent may run an older graphrt that refuses them;
//! - graphrt's personal data check ([`PII_GUARD_DEFAULT`], before every round, tool results
//!   included), except [`PII_GUARD_CUSTOMER_DATA`] for a step whose job is the customers' own data
//!   ([`handles_customer_data`]): a tool that reads a CRM, an inbox or contacts, or a chatbot step
//!   that reads what a customer typed. `block` would stop those on the first email address;
//! - a plugin tool that changes something without sending (`update_order`, `delete_row`) asks
//!   before each call like one that sends (`crate::agent_graph::change_approvals`, and on this computer
//!   `ask_before_effects: [write]`, `crate::agent_graph::effect_approvals`).

use serde_json::{Map, Value as Json};

/// Most rounds of the tool loop of one `agent` step (graphrt allows 100, default 10).
pub const MAX_ITERATIONS: u64 = 8;
/// Most tool calls the model may make in one round of an `agent` step.
pub const MAX_TOOL_CALLS_PER_TURN: u64 = 4;
/// `pii_guard` of an `agent` step the builder makes: the step stops before personal data reaches the model.
pub const PII_GUARD_DEFAULT: &str = "block";
/// `pii_guard` of an `agent` step that works on the customers' own data: what was found is listed, the run goes on.
pub const PII_GUARD_CUSTOMER_DATA: &str = "warn";

/// Words in a tool's provider or name that say it reads people's own data (contacts, messages, orders).
const CUSTOMER_DATA_WORDS: &[&str] = &[
    "crm",
    "hubspot",
    "salesforce",
    "pipedrive",
    "zoho",
    "zendesk",
    "freshdesk",
    "intercom",
    "gmail",
    "outlook",
    "inbox",
    "mail",
    "email",
    "whatsapp",
    "telegram",
    "contact",
    "contacts",
    "customer",
    "customers",
    "lead",
    "leads",
    "ticket",
    "tickets",
    "order",
    "orders",
    "shopify",
    "woocommerce",
    "member",
    "members",
    "patient",
    "patients",
];

/// The message a chatbot customer typed (`sys.query`).
const CUSTOMER_MESSAGE: &str = "sys.query";

/// Whether an `agent` step works on the customers' own data: a tool of `tools` names such data
/// ([`CUSTOMER_DATA_WORDS`]), or the step reads a chatbot customer's message (`{{#sys.query#}}`).
///
/// @example `tools: [hubspot/search_contacts]` is true
/// @example `tools: [files/*]`, `query: "{{#start.topic#}}"` is false
pub fn handles_customer_data(config: &Map<String, Json>) -> bool {
    let reads_customer_message = config.values().any(|value| mentions(value, CUSTOMER_MESSAGE));
    reads_customer_message || tool_references(config).iter().any(|(provider, name)| names_customer_data(provider, name))
}

/// The `pii_guard` the builder gives an `agent` step that sets none.
pub fn default_pii_guard(config: &Map<String, Json>) -> &'static str {
    if handles_customer_data(config) {
        PII_GUARD_CUSTOMER_DATA
    } else {
        PII_GUARD_DEFAULT
    }
}

/// `(provider, name)` of the entries of `tools` (`"provider/name"` or `{provider, name}`); `name` may be `*`.
pub fn tool_references(config: &Map<String, Json>) -> Vec<(String, String)> {
    let Some(tools) = config.get("tools").and_then(Json::as_array) else { return Vec::new() };
    tools
        .iter()
        .filter_map(|entry| match entry {
            Json::String(reference) => {
                reference.split_once('/').map(|(provider, name)| (provider.trim().to_owned(), name.trim().to_owned()))
            }
            Json::Object(fields) => {
                let provider = fields.get("provider").and_then(Json::as_str)?;
                let name = fields.get("name").or_else(|| fields.get("tool")).and_then(Json::as_str)?;
                Some((provider.trim().to_owned(), name.trim().to_owned()))
            }
            _ => None,
        })
        .collect()
}

/// Whether `provider` is one of the app's own: the agent's workspace files or the user's other agents.
pub fn is_app_provider(provider: &str) -> bool {
    provider.trim() == crate::agent_steps::AGENT_TOOL_PROVIDER
        || crate::agent_files::abilities::is_file_tool_provider(provider)
}

fn names_customer_data(provider: &str, name: &str) -> bool {
    !is_app_provider(provider)
        && words(provider).chain(words(name)).any(|word| CUSTOMER_DATA_WORDS.contains(&word.as_str()))
}

/// Lowercase words of `mcp:hubspot`, `search_contacts`, `getOrders` or `gmail-api`.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut spaced = String::with_capacity(text.len() + 4);
    let mut previous_lowercase = false;
    for character in text.chars() {
        if character.is_ascii_uppercase() && previous_lowercase {
            spaced.push(' ');
        }
        previous_lowercase = character.is_ascii_lowercase() || character.is_ascii_digit();
        spaced.push(if character.is_ascii_alphanumeric() { character.to_ascii_lowercase() } else { ' ' });
    }
    spaced.split_whitespace().map(str::to_owned).collect::<Vec<_>>().into_iter()
}

fn mentions(value: &Json, needle: &str) -> bool {
    match value {
        Json::String(text) => text.contains(needle),
        Json::Array(items) => {
            let selector = items.len() >= 2 && items[0] == "sys" && items[1] == "query";
            selector || items.iter().any(|item| mentions(item, needle))
        }
        Json::Object(fields) => fields.values().any(|field| mentions(field, needle)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config(value: Json) -> Map<String, Json> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn tools_that_read_customer_records_get_the_listing_guard() {
        for tools in [
            json!(["hubspot/search_contacts"]),
            json!(["mcp:gmail/list_messages"]),
            json!(["crm/*"]),
            json!([{ "provider": "shop", "name": "getOrders" }]),
            json!(["whatsapp-api/read_chat"]),
        ] {
            let step = config(json!({ "tools": tools }));
            assert!(handles_customer_data(&step), "{tools}");
            assert_eq!(default_pii_guard(&step), PII_GUARD_CUSTOMER_DATA);
        }
    }

    #[test]
    fn a_chatbot_step_reads_what_a_customer_typed() {
        let chatbot = config(json!({ "query": "{{#sys.query#}}", "tools": ["files/*"] }));
        assert_eq!(default_pii_guard(&chatbot), PII_GUARD_CUSTOMER_DATA);
        let selector = config(json!({ "query_variable_selector": ["sys", "query"] }));
        assert!(handles_customer_data(&selector));
    }

    #[test]
    fn other_steps_get_the_blocking_guard() {
        for step in [
            json!({ "query": "{{#start.topic#}}", "tools": ["files/*", "documents/create_pdf"] }),
            json!({ "query": "{{#start.topic#}}", "tools": ["mcp:maps/search_places", "agents/researcher"] }),
            json!({ "query": "{{#start.topic#}}" }),
            // `order` inside another word is not the word
            json!({ "tools": ["weather/forecast_border"] }),
        ] {
            assert_eq!(default_pii_guard(&config(step.clone())), PII_GUARD_DEFAULT, "{step}");
        }
    }

    #[test]
    fn an_agent_named_customer_is_still_the_app_s_own() {
        // The user's own agent and the workspace files are not a customer data source.
        let step = config(json!({ "query": "{{#start.topic#}}", "tools": ["agents/customer-helper"] }));
        assert_eq!(default_pii_guard(&step), PII_GUARD_DEFAULT);
    }
}
