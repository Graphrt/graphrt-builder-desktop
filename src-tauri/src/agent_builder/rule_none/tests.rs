use super::*;

fn flow(when: &str) -> String {
    format!(
        "graph:\n  nodes:\n    - id: reader\n      type: excel-csv.extract_blocks\n    - id: check\n      type: rule-check\n      values: {{ facts: [reader, data, facts] }}\n      rules:\n        - {{ id: r, when: \"{when}\", severity: error, message: m }}\n"
    )
}

#[test]
fn the_rule_of_round_19_is_a_problem_with_the_way_to_guard_it() {
    let problem = rule_fails_on_empty_facts(&flow("facts.countries | length == 0")).expect("a problem");

    assert!(problem.contains("step `check`, rule `r`"), "{problem}");
    assert!(problem.contains("facts.countries | length == 0") && problem.contains("none"), "{problem}");
    assert!(problem.contains("`<value> is none or <the test>`"), "{problem}");
}

#[test]
fn guarded_rules_and_rules_that_accept_none_pass() {
    for when in [
        "facts.countries is none or facts.countries | length == 0",
        "facts.orders is number and facts.orders < 30",
        "facts.countries is not none and facts.countries | length > 2",
        "not facts.countries",
    ] {
        assert_eq!(rule_fails_on_empty_facts(&flow(when)), None, "{when}");
    }
}

#[test]
fn a_rule_for_each_item_and_a_document_without_rules_are_left_alone() {
    let each = "graph:\n  nodes:\n    - id: check\n      type: rule-check\n      values: { facts: [a, b] }\n      rules:\n        - { id: r, for_each: facts.items, when: 'item.x | length > 1', message: m }\n";
    assert_eq!(rule_fails_on_empty_facts(each), None);
    assert_eq!(rule_fails_on_empty_facts("graph:\n  nodes: []\n"), None);
}

#[test]
fn the_facts_of_a_sql_step_are_not_checked_because_the_app_writes_their_lists_as_empty_lists() {
    let document = "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n    - id: check\n      type: rule-check\n      values: { facts: [numbers, data, value] }\n      rules:\n        - { id: r, when: 'facts.countries | length == 0', severity: error, message: m }\n";
    assert_eq!(rule_fails_on_empty_facts(document), None);
}
