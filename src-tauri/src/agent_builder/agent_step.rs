//! The builder's `agent` steps get the safe profile ([`crate::flow::agent_profile`]) without a repair round.
//!
//! - `max_iterations` at most [`MAX_ITERATIONS`] (a missing one is graphrt's 10, so it is written too);
//! - with tools, `max_tool_calls_per_turn` at most [`MAX_TOOL_CALLS_PER_TURN`] and `max_tool_calls` (over all rounds)
//!   at most [`MAX_TOOL_CALLS_PER_STEP`];
//! - a `budget` of the step's own when it has none: [`STEP_MAX_TOTAL_TOKENS`] tokens;
//! - a `pii_guard` when neither the step nor the document sets one: `block`, or `warn` for a step that works on
//!   the customers' own data ([`crate::flow::agent_profile::default_pii_guard`]).
//!
//! A step's own smaller limit and its own `pii_guard` (also `off`) stay: they are the model's choice.

use serde_json::{json, Map, Value as Json};

use crate::flow::agent_profile::{
    default_pii_guard, MAX_ITERATIONS, MAX_TOOL_CALLS_PER_STEP, MAX_TOOL_CALLS_PER_TURN, STEP_MAX_TOTAL_TOKENS,
};

const AGENT_KIND: &str = "agent";
const ITERATIONS_KEY: &str = "max_iterations";
const TOOL_CALLS_KEY: &str = "max_tool_calls_per_turn";
const GUARD_KEY: &str = "pii_guard";
const STEP_TOOL_CALLS_KEY: &str = "max_tool_calls";
const BUDGET_KEY: &str = "budget";

/// `flow_yaml` with the safe profile on its `agent` steps. Unchanged when nothing changes, or when the document
/// cannot be read or written back.
pub(super) fn apply_safe_profile(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let document_guard = document.contains_key(GUARD_KEY);
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let changed = nodes
        .iter_mut()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some(AGENT_KIND))
        .filter_map(Json::as_object_mut)
        .map(|step| apply_to_step(step, document_guard))
        .filter(|changed| *changed)
        .count();
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{changed} agent step(s) given the safe limits and the personal data check");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after limiting its agent steps: {error}");
            flow_yaml
        }
    }
}

/// Applies the profile to one `agent` step's config; true when it changed.
fn apply_to_step(step: &mut Map<String, Json>, document_guard: bool) -> bool {
    let mut changed = cap(step, ITERATIONS_KEY, MAX_ITERATIONS);
    let has_tools = step.get("tools").and_then(Json::as_array).is_some_and(|tools| !tools.is_empty());
    if has_tools {
        changed |= cap(step, TOOL_CALLS_KEY, MAX_TOOL_CALLS_PER_TURN);
        changed |= cap(step, STEP_TOOL_CALLS_KEY, MAX_TOOL_CALLS_PER_STEP);
    }
    if !step.contains_key(BUDGET_KEY) {
        step.insert(BUDGET_KEY.to_owned(), json!({ "max_total_tokens": STEP_MAX_TOTAL_TOKENS }));
        changed = true;
    }
    if !document_guard && !step.contains_key(GUARD_KEY) {
        let guard = default_pii_guard(step);
        step.insert(GUARD_KEY.to_owned(), json!(guard));
        changed = true;
    }
    changed
}

/// Sets `key` to `limit` unless it is already a whole number from 1 to `limit`; true when it changed.
fn cap(step: &mut Map<String, Json>, key: &str, limit: u64) -> bool {
    let within = step.get(key).and_then(Json::as_u64).is_some_and(|value| (1..=limit).contains(&value));
    if within {
        return false;
    }
    step.insert(key.to_owned(), json!(limit));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::agent_profile::{PII_GUARD_CUSTOMER_DATA, PII_GUARD_DEFAULT};

    fn flow(step: &str) -> String {
        format!(
            "version: \"1\"\nname: T\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - id: work\n      type: agent\n      \
             model: {{ provider: openai, name: gpt-4o-mini }}\n      instruction: Do the job\n{step}    - {{ id: end, type: end }}\n  \
             edges:\n    - {{ source: start, target: work }}\n    - {{ source: work, target: end }}\n"
        )
    }

    fn step_of(yaml: &str) -> Map<String, Json> {
        let document: Json = serde_saphyr::from_str(yaml).unwrap();
        document["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == "work")
            .and_then(Json::as_object)
            .cloned()
            .unwrap()
    }

    #[test]
    fn a_step_without_limits_gets_the_safe_ones() {
        let step = step_of(&apply_safe_profile(flow(
            "      query: \"{{#start.topic#}}\"\n      tools: [files/*, mcp:maps/search_places]\n",
        )));
        assert_eq!(step[ITERATIONS_KEY], json!(MAX_ITERATIONS));
        assert_eq!(step[TOOL_CALLS_KEY], json!(MAX_TOOL_CALLS_PER_TURN));
        assert_eq!(step[STEP_TOOL_CALLS_KEY], json!(MAX_TOOL_CALLS_PER_STEP));
        assert_eq!(step[BUDGET_KEY], json!({ "max_total_tokens": STEP_MAX_TOTAL_TOKENS }));
        assert_eq!(step[GUARD_KEY], json!(PII_GUARD_DEFAULT));
    }

    #[test]
    fn the_step_s_own_budget_and_a_smaller_tool_call_limit_stay() {
        let own = step_of(&apply_safe_profile(flow(
            "      tools: [files/*]\n      max_tool_calls: 10\n      budget: { max_cost_micros: 50000 }\n",
        )));
        assert_eq!(own[STEP_TOOL_CALLS_KEY], json!(10));
        assert_eq!(own[BUDGET_KEY], json!({ "max_cost_micros": 50000 }));
        let big = step_of(&apply_safe_profile(flow("      tools: [files/*]\n      max_tool_calls: 99\n")));
        assert_eq!(big[STEP_TOOL_CALLS_KEY], json!(MAX_TOOL_CALLS_PER_STEP));
    }

    #[test]
    fn limits_above_the_profile_come_down_and_smaller_ones_stay() {
        let high = step_of(&apply_safe_profile(flow(
            "      max_iterations: 15\n      max_tool_calls_per_turn: 10\n      tools: [files/*]\n",
        )));
        assert_eq!(high[ITERATIONS_KEY], json!(MAX_ITERATIONS));
        assert_eq!(high[TOOL_CALLS_KEY], json!(MAX_TOOL_CALLS_PER_TURN));
        let small = step_of(&apply_safe_profile(flow(
            "      max_iterations: 3\n      max_tool_calls_per_turn: 2\n      tools: [files/*]\n",
        )));
        assert_eq!(small[ITERATIONS_KEY], json!(3));
        assert_eq!(small[TOOL_CALLS_KEY], json!(2));
        let zero = step_of(&apply_safe_profile(flow("      max_iterations: 0\n")));
        assert_eq!(zero[ITERATIONS_KEY], json!(MAX_ITERATIONS), "graphrt refuses 0");
    }

    #[test]
    fn a_step_without_tools_gets_no_tool_call_limit() {
        let step = step_of(&apply_safe_profile(flow("      query: \"{{#start.topic#}}\"\n")));
        assert!(!step.contains_key(TOOL_CALLS_KEY) && !step.contains_key(STEP_TOOL_CALLS_KEY));
    }

    #[test]
    fn customer_data_steps_list_what_they_find_instead_of_stopping() {
        let crm = step_of(&apply_safe_profile(flow("      tools: [hubspot/search_contacts]\n")));
        assert_eq!(crm[GUARD_KEY], json!(PII_GUARD_CUSTOMER_DATA));
        let chatbot = step_of(&apply_safe_profile(flow("      query: \"{{#sys.query#}}\"\n")));
        assert_eq!(chatbot[GUARD_KEY], json!(PII_GUARD_CUSTOMER_DATA));
    }

    #[test]
    fn the_step_s_or_the_document_s_own_guard_stays() {
        let own = step_of(&apply_safe_profile(flow("      pii_guard: \"off\"\n      max_iterations: 4\n")));
        assert_eq!(own[GUARD_KEY], json!("off"));
        let document = flow("      max_iterations: 4\n").replace("name: T\n", "name: T\npii_guard: warn\n");
        let step = step_of(&apply_safe_profile(document));
        assert!(!step.contains_key(GUARD_KEY), "the document's guard covers the step");
    }

    #[test]
    fn a_document_in_profile_is_returned_as_it_was() {
        let fine = flow(
            "      max_iterations: 6\n      max_tool_calls_per_turn: 3\n      max_tool_calls: 12\n      tools: [files/*]\n      \
             pii_guard: block\n      budget: { max_total_tokens: 1000 }\n",
        );
        assert_eq!(apply_safe_profile(fine.clone()), fine);
        assert_eq!(apply_safe_profile("not: [yaml".to_owned()), "not: [yaml");
    }
}
