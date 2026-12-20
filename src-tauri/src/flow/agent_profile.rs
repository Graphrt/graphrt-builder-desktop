//! The safe profile of an `agent` step (a model that picks and calls tools in a loop).
//!
//! An `agent` step is the one part of a workflow whose path is not written down in advance, so
//! the app keeps it small and asks before it changes anything. The numbers and choices live here,
//! in one place, so the owner can change them (decided on 2026-12-20, phase 1 of the agent
//! harness audit):
//!
//! - at most [`MAX_ITERATIONS`] rounds of the loop and [`MAX_TOOL_CALLS_PER_TURN`] tool calls per
//!   round, so one step makes at most `MAX_ITERATIONS` model calls and
//!   `MAX_ITERATIONS * MAX_TOOL_CALLS_PER_TURN` tool calls; with graphrt 2.0.0 the step's own limits too
//!   ([`MAX_TOOL_CALLS_PER_STEP`] tool calls over all its rounds, [`STEP_MAX_TOTAL_TOKENS`] tokens). An online agent
//!   whose graphrt is older gets a copy without them ([`without_step_limits`]): it refuses fields it does not know;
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
/// Most tool calls of one run of an `agent` step, over all its rounds (graphrt `max_tool_calls`, since 2.0.0).
pub const MAX_TOOL_CALLS_PER_STEP: u64 = 24;
/// Most billable tokens of one run of an `agent` step (graphrt `budget.max_total_tokens`, since 2.0.0).
pub const STEP_MAX_TOTAL_TOKENS: u64 = 200_000;
/// The first graphrt that knows an agent step's `max_tool_calls`, `budget` and `ask_before_effects`.
pub const STEP_LIMITS_SINCE: &str = "2.0.0";
/// The fields of an `agent` step that graphrt before [`STEP_LIMITS_SINCE`] refuses.
const STEP_LIMIT_FIELDS: &[&str] = &["max_tool_calls", "budget", "ask_before_effects"];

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

/// Whether a graphrt of `version` knows the step's own limits (`None`: a graphrt too old to say its version).
pub fn knows_step_limits(version: Option<&str>) -> bool {
    version.and_then(|version| crate::plugins::version_is_at_least(version, STEP_LIMITS_SINCE)).unwrap_or(false)
}

/// `flow_yaml` without the fields of [`STEP_LIMIT_FIELDS`] on its `agent` steps, for a graphrt that refuses them.
/// Unchanged when no step has one, or when the document cannot be read or written back.
pub fn without_step_limits(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut removed = 0;
    for step in nodes
        .iter_mut()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("agent"))
        .filter_map(Json::as_object_mut)
    {
        for field in STEP_LIMIT_FIELDS {
            removed += usize::from(step.remove(*field).is_some());
        }
    }
    if removed == 0 {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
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
    fn an_older_graphrt_gets_the_steps_without_their_own_limits() {
        assert!(knows_step_limits(Some("2.0.0")) && knows_step_limits(Some("2.1.3")));
        assert!(!knows_step_limits(Some("1.1.0")) && !knows_step_limits(None) && !knows_step_limits(Some("x")));
        let flow = "version: \"1\"\nname: T\ngraph:\n  nodes:\n    - id: a\n      type: agent\n      max_iterations: 8\n      \
                    max_tool_calls: 24\n      budget: { max_total_tokens: 200000 }\n      ask_before_effects: [write]\n  edges: []\n";
        let older = without_step_limits(flow.to_owned());
        let document: Json = serde_saphyr::from_str(&older).unwrap();
        let step = &document["graph"]["nodes"][0];
        assert!(
            step.get("max_tool_calls").is_none()
                && step.get("budget").is_none()
                && step.get("ask_before_effects").is_none()
        );
        assert_eq!(step["max_iterations"], 8);
        let plain = "version: \"1\"\nname: T\ngraph:\n  nodes: []\n  edges: []\n".to_owned();
        assert_eq!(without_step_limits(plain.clone()), plain);
    }

    #[test]
    fn an_agent_named_customer_is_still_the_app_s_own() {
        // The user's own agent and the workspace files are not a customer data source.
        let step = config(json!({ "query": "{{#start.topic#}}", "tools": ["agents/customer-helper"] }));
        assert_eq!(default_pii_guard(&step), PII_GUARD_DEFAULT);
    }
}
