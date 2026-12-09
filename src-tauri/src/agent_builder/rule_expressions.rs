//! A rule of a `rule-check` that calls what the rule engine does not have.
//!
//! Round 24's rule `facts.countries | length < (countries.split(',') | length)` built fine and failed at the first run:
//! the engine has filters (`length`, `string`, `default`...) and no methods on a value. Which names exist is the
//! engine's to say, so the question goes to graphrt itself ([`graphrt_core::nodes::rule_check::expression_problem`]):
//! each `when` and `for_each` is evaluated with the step's value names set to a text, a number, a list and a map in
//! turn, and one that stops on an unknown method, filter, test or function every time goes back to the model with the
//! engine's own words. Nothing here lists a function.

use graphrt_core::nodes::rule_check::expression_problem;
use serde_json::Value as Json;

/// The message for the model when a rule's expression calls something the engine does not have; `None` when none does.
pub(super) fn unknown_call_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut found = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let names: Vec<&str> = node
            .get("values")
            .and_then(Json::as_object)
            .into_iter()
            .flat_map(|values| values.keys().map(String::as_str))
            .collect();
        for rule in node.get("rules").and_then(Json::as_array).into_iter().flatten() {
            let rule_id = rule.get("id").and_then(Json::as_str).unwrap_or("?");
            for field in ["when", "for_each"] {
                let Some(expression) = rule.get(field).and_then(Json::as_str) else { continue };
                if let Some(problem) = expression_problem(expression, &names) {
                    found
                        .push(format!("step `{id}`, rule `{rule_id}`, `{field}` (`{}`): {problem}", expression.trim()));
                }
            }
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{}. A rule's expression has the engine's filters (`length`, `string`, `default`, `is none`, `is number`...) \
             and no methods on a value (`.split(...)`, `.items()`, `.lower()`): compute what the rule needs in the SQL \
             step and compare it with a filter",
            found.join("; ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(when: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: stop_checks\n      type: rule-check\n      values:\n        facts: [numbers, data, value]\n        countries: [start, countries]\n      rules:\n        - {{ id: missing, when: \"{when}\", severity: error, message: x }}\n"
        )
    }

    #[test]
    fn a_method_on_a_value_goes_back_with_the_engines_words() {
        let problem =
            unknown_call_problem(&flow("facts.countries | length < (countries.split(',') | length)")).unwrap();
        assert!(problem.contains("step `stop_checks`, rule `missing`") && problem.contains("split"), "{problem}");
        assert!(problem.contains("no methods on a value"), "{problem}");
    }

    #[test]
    fn filters_tests_and_a_syntax_the_engine_has_pass() {
        for good in [
            "facts.countries is none or facts.countries | length == 0",
            "countries | length > 2",
            "facts.n is number and facts.n < 30",
        ] {
            assert_eq!(unknown_call_problem(&flow(good)), None, "{good}");
        }
    }
}
