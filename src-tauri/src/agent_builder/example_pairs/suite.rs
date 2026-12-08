//! The example as a test the `graphrt` CLI runs again: a `graphrt eval` file whose assertions are
//! the figures and the structure of the example result.
//!
//! The assertions are `graphrt eval`'s own (`numbers`, `icontains-all`), so the CLI scores a run the
//! way the app does. They read the text the agent gives back; the app also reads the files the
//! agent writes, which `graphrt eval` does not yet.

use graphrt_core::grounding::compare_numbers;
use graphrt_core::grounding::figures::NumberRules;
use serde_json::{json, Value as Json};

use super::facts::Facts;

/// Most figures of the example the suite checks, so a very large table stays a small file.
const MAX_FIGURES: usize = 2000;
/// Most column and section names the suite checks.
const MAX_NAMES: usize = 100;

/// The figures an example result writes, as it writes them.
pub fn figures_of(facts: &Facts) -> Vec<String> {
    let mut figures = compare_numbers("", &facts.text, NumberRules::default()).reference_only;
    figures.truncate(MAX_FIGURES);
    figures
}

fn names_of(facts: &Facts) -> Vec<String> {
    let mut names: Vec<String> = facts.tables.iter().flat_map(|table| table.columns.clone()).collect();
    names.extend(facts.sections.iter().cloned());
    names.dedup();
    names.truncate(MAX_NAMES);
    names
}

/// The eval file of one case. `workflow` is the workflow's path from the eval file, `vars` the
/// start inputs the example input files are given to (name, path from the folder the CLI is run in).
pub fn eval_suite(agent_name: &str, case: &str, workflow: &str, vars: &[(String, String)], expected: &[Facts]) -> Json {
    let mut asserts: Vec<Json> = Vec::new();
    for facts in expected {
        let figures = figures_of(facts);
        if !figures.is_empty() {
            asserts.push(json!({ "type": "numbers", "value": figures.join(" "), "metric": "figures" }));
        }
        let names = names_of(facts);
        if !names.is_empty() {
            asserts.push(json!({ "type": "icontains-all", "value": names, "metric": "structure" }));
        }
    }
    let vars: serde_json::Map<String, Json> =
        vars.iter().map(|(name, path)| (name.clone(), Json::String(path.clone()))).collect();
    json!({
        "description": format!("{agent_name}: the result of the example input matches the example result"),
        "workflow": workflow,
        "tests": [{ "id": case, "vars": vars, "assert": asserts }],
    })
}

#[cfg(test)]
mod tests;
