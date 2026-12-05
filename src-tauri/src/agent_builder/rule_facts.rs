//! A `rule-check` rule may only read facts the facts step has.
//!
//! The report example of the prompt has a rule whose message says `{{ facts.month }}`, and models
//! copied that message into reports whose SQL gives no `month`: the rule then fails on the first
//! run with a template error, or says "No country rows were found for" and nothing after it. The
//! facts of a `duckdb.query` step are the keys of the object its closing `SELECT { ... }` builds,
//! so every `facts.<name>` a rule reads (in `when`, `for_each`, `section` or `message`) is
//! compared with those keys.

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::Value as Json;

/// The rule fields that hold an expression or a template.
const RULE_FIELDS: &[&str] = &["when", "for_each", "section", "message"];

/// The problem to send back when a rule reads `facts.<name>` and the SQL step the facts come
/// from has no such key; `None` otherwise, also when the keys cannot be told (the facts are
/// not an object literal, or do not come from a SQL step).
pub(super) fn rule_reads_missing_fact(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for rule_check in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        let Some(values) = rule_check.get("values").and_then(Json::as_object) else { continue };
        let Some(rules) = rule_check.get("rules").and_then(Json::as_array) else { continue };
        for (alias, selector) in values {
            let Some(step_id) = selector.as_array().and_then(|path| path.first()).and_then(Json::as_str) else {
                continue;
            };
            let Some(step) = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step_id)) else {
                continue;
            };
            if step.get("type").and_then(Json::as_str) != Some("duckdb.query") {
                continue;
            }
            let Some(keys) = step.get("sql").and_then(Json::as_str).and_then(object_keys) else { continue };
            for rule in rules {
                let rule_id = rule.get("id").and_then(Json::as_str).unwrap_or("?");
                for name in names_read(rule, alias) {
                    if !keys.contains(&name) {
                        problems.push(format!(
                            "rule `{rule_id}` reads `{alias}.{name}`, but the SQL of `{step_id}` gives no `{name}` ({}): \
                             read only what the facts hold, or add `'{name}': ...` to the SELECT of `{step_id}`",
                            listed(&keys)
                        ));
                    }
                }
            }
        }
    }
    problems.dedup();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// The first names read after `alias.` in the fields of `rule`, once each, in order.
fn names_read(rule: &Json, alias: &str) -> Vec<String> {
    let Ok(pattern) = Regex::new(&format!(r"\b{}\.([A-Za-z_][A-Za-z0-9_]*)", regex::escape(alias))) else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for field in RULE_FIELDS {
        let Some(text) = rule.get(*field).and_then(Json::as_str) else { continue };
        for capture in pattern.captures_iter(text) {
            let name = capture[1].to_owned();
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn listed(keys: &BTreeSet<String>) -> String {
    let shown: Vec<String> = keys.iter().map(|key| format!("`{key}`")).collect();
    format!("it has {}", shown.join(", "))
}

/// The keys of the object literal the closing SQL selects (`SELECT { 'a': ..., 'b': ... } AS facts`),
/// the top level of the first `{ }` outside strings. `None` when there is no such literal, or no key.
pub(super) fn object_keys(sql: &str) -> Option<BTreeSet<String>> {
    let chars: Vec<char> = sql.chars().collect();
    let mut keys = BTreeSet::new();
    let (mut depth, mut seen_object, mut at) = (0_usize, false, 0);
    while at < chars.len() {
        match chars[at] {
            '\'' => {
                let start = at + 1;
                at += 1;
                // A doubled quote is a quote inside the string.
                while at < chars.len() && !(chars[at] == '\'' && chars.get(at + 1) != Some(&'\'')) {
                    at += if chars[at] == '\'' { 2 } else { 1 };
                }
                let text: String = chars[start..at.min(chars.len())].iter().collect::<String>().replace("''", "'");
                let after = chars[(at + 1).min(chars.len())..].iter().find(|c| !c.is_whitespace());
                if depth == 1 && after == Some(&':') {
                    keys.insert(text);
                }
            }
            '{' => {
                depth += 1;
                seen_object = true;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 && seen_object {
                    break;
                }
            }
            _ => {}
        }
        at += 1;
    }
    (!keys.is_empty()).then_some(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(sql: &str, rules: &str) -> String {
        let sql: String = sql.lines().map(|line| format!("        {line}\n")).collect();
        format!(
            "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      sql: |-\n{sql}    - id: qc\n      type: rule-check\n      values: {{ facts: [numbers, data, value] }}\n      rules:\n{rules}"
        )
    }

    const SQL: &str =
        "SELECT {'month': $month, 'countries': (SELECT list({'country': country, 'gmv': gmv}) FROM c)} AS value";

    #[test]
    fn a_fact_the_sql_does_not_give_is_a_problem_naming_what_it_has() {
        let rules = "        - { id: none, when: \"facts.countries | length == 0\", severity: error, message: \"No rows for {{ facts.period }}\" }\n";
        let problem = rule_reads_missing_fact(&flow(SQL, rules)).unwrap();
        assert!(problem.contains("rule `none` reads `facts.period`"), "{problem}");
        assert!(problem.contains("`countries`") && problem.contains("`month`"), "{problem}");
        assert!(!problem.contains("facts.countries") && !problem.contains("`gmv`"), "{problem}");
    }

    #[test]
    fn facts_the_sql_gives_are_fine_in_every_rule_field() {
        let rules = "        - { id: none, when: \"facts.countries | length == 0\", severity: error, message: \"No rows for {{ facts.month }}\" }\n        - { id: low, for_each: facts.countries, when: item.gmv < 1, severity: warning, section: \"{{ item.country }}\", message: \"{{ item.country }} is low\" }\n";
        assert_eq!(rule_reads_missing_fact(&flow(SQL, rules)), None);
    }

    #[test]
    fn a_missing_fact_is_found_in_for_each_and_section_too() {
        let rules =
            "        - { id: low, for_each: facts.stores, when: item.gmv < 1, severity: warning, message: m }\n";
        assert!(rule_reads_missing_fact(&flow(SQL, rules)).unwrap().contains("`facts.stores`"));
    }

    #[test]
    fn facts_that_cannot_be_listed_are_not_judged() {
        let rules = "        - { id: none, when: \"facts.anything | length == 0\", severity: error, message: m }\n";
        assert_eq!(rule_reads_missing_fact(&flow("SELECT list(x) AS value FROM t", rules)), None);
        let other = "graph:\n  nodes:\n    - id: read\n      type: excel-csv.extract_blocks\n    - id: qc\n      type: rule-check\n      values: { facts: [read, data, facts] }\n      rules:\n        - { id: a, when: \"facts.x | length == 0\", severity: error, message: m }\n";
        assert_eq!(rule_reads_missing_fact(other), None);
    }

    #[test]
    fn a_quote_inside_a_key_or_a_value_does_not_end_the_object_early() {
        let sql = "SELECT {'it''s': 1, 'label': 'a:b}', 'n': 2} AS value";
        let keys = object_keys(sql).unwrap();
        assert_eq!(keys.into_iter().collect::<Vec<_>>(), vec!["it's".to_owned(), "label".to_owned(), "n".to_owned()]);
    }

    #[test]
    fn the_report_example_of_the_prompt_passes() {
        let example = crate::agent_builder::report_job::report_example_for_this_runtime();
        assert_eq!(rule_reads_missing_fact(&example), None);
    }
}
