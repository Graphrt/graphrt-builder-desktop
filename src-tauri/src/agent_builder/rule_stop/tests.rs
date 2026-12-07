use super::*;

const P2: &str = include_str!("../step_outputs/fixtures/p2-eval4-t5.yaml");
const P1: &str = include_str!("../step_outputs/fixtures/p1-eval4.yaml");

fn check(on_fail: &str, rules: &str) -> String {
    format!(
        "graph:\n  nodes:\n    - id: qc\n      type: rule-check\n      values: {{ facts: [n, data, value] }}\n      rules:\n{rules}{on_fail}"
    )
}

const EMPTY: &str = "        - { id: none, when: \"facts.stores | length == 0\", severity: error, message: m }\n";
const TOTAL: &str = "        - { id: total, when: \"facts.a != facts.b\", severity: error, message: m }\n";
const WARNING: &str = "        - { id: low, when: \"facts.a < 1\", severity: warning, message: m }\n";

fn on_fail_of(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).unwrap();
    document.pointer("/graph/nodes/0/on_fail").and_then(Json::as_str).map(str::to_owned)
}

#[test]
fn an_empty_facts_rule_that_lets_the_run_go_on_is_made_to_stop() {
    let mended = stop_on_empty_facts(check("      on_fail: output\n", &format!("{EMPTY}{WARNING}")));
    assert_eq!(on_fail_of(&mended).as_deref(), Some("error"));
    // No `on_fail` at all is the default, `output`.
    assert_eq!(on_fail_of(&stop_on_empty_facts(check("", EMPTY))).as_deref(), Some("error"));
}

#[test]
fn the_retest_draft_stops_on_its_empty_country_rule() {
    let mended = stop_on_empty_facts(P2.to_owned());
    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    let qc = document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == "rules_check").unwrap();
    assert_eq!(qc["on_fail"], "error");
    assert_eq!(qc["rules"][0]["id"], "countries_present", "the rules are untouched");
}

#[test]
fn other_rule_checks_are_left_as_they_are() {
    for flow in [
        check("      on_fail: output\n", WARNING),
        check("      on_fail: output\n", &format!("{EMPTY}{TOTAL}")),
        check("      on_fail: error\n", EMPTY),
        "graph:\n  nodes: []\n".to_owned(),
    ] {
        assert_eq!(stop_on_empty_facts(flow.clone()), flow);
    }
}

#[test]
fn an_empty_facts_rule_beside_another_error_rule_goes_back_to_the_model() {
    let mixed = check("      on_fail: output\n", &format!("{EMPTY}{TOTAL}"));
    let problem = mixed_error_rules_problem(&mixed).unwrap();
    assert!(
        problem.contains("`none`") && problem.contains("`total`") && problem.contains("on_fail: error"),
        "{problem}"
    );
    // The first-draft of the retest has exactly this shape.
    let problem = mixed_error_rules_problem(P1).unwrap();
    assert!(problem.contains("`no_country`") && problem.contains("`mismatch_total`"), "{problem}");
    assert_eq!(mixed_error_rules_problem(&check("      on_fail: error\n", &format!("{EMPTY}{TOTAL}"))), None);
    assert_eq!(mixed_error_rules_problem(&check("      on_fail: output\n", EMPTY)), None);
}

#[test]
fn what_counts_as_a_rule_over_empty_facts() {
    let rule = |when: &str| serde_json::json!({ "id": "r", "when": when, "severity": "error", "message": "m" });
    for when in
        ["facts.a | length == 0", "facts.a|length==0", "facts.a | length < 1", "facts.a | length <= 0", "not facts.a"]
    {
        assert!(is_empty_guard(&rule(when)), "{when}");
    }
    for when in ["facts.a | length == 5", "facts.a != facts.b", "facts.a | length > 0", "facts.total < 0"] {
        assert!(!is_empty_guard(&rule(when)), "{when}");
    }
    let warning = serde_json::json!({ "when": "facts.a | length == 0", "severity": "warning" });
    assert!(!is_empty_guard(&warning));
    let each = serde_json::json!({ "when": "item.rows | length == 0", "severity": "error", "for_each": "facts.a" });
    assert!(!is_empty_guard(&each));
}

#[test]
fn a_rule_that_compares_two_sources_warns_and_a_guard_of_empty_facts_still_stops() {
    let flow = "graph:\n  nodes:\n    - id: qc\n      type: rule-check\n      on_fail: error\n      rules:\n        - { id: none, severity: error, when: \"facts.countries | length == 0\" }\n        - { id: five, severity: error, when: \"facts.countries | length != 5\" }\n        - { id: sources, severity: error, when: \"facts.total_email_wa != crm.crm_total\" }\n        - { id: each, severity: error, for_each: facts.countries, when: \"item.a != item.b\" }\n        - { id: sum, severity: error, when: \"facts.t.crm != (facts.t.email + facts.t.wa)\" }\n";
    let out = warn_on_source_mismatch(flow.to_owned());
    let document: Json = serde_saphyr::from_str(&out).unwrap();
    let severities: Vec<&str> = document["graph"]["nodes"][0]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| rule["severity"].as_str().unwrap())
        .collect();
    assert_eq!(severities, ["error", "error", "warning", "warning", "warning"]);
    assert_eq!(warn_on_source_mismatch(out.clone()), out);
}
