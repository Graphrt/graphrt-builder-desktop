use super::*;

fn flow(rules: &str) -> String {
    format!(
        r"graph:
  nodes:
    - id: numbers
      type: duckdb.query
      sql: >-
        SELECT {{'countries': (SELECT list({{'country': country, 'orders': orders}}) FROM per_country)}} AS facts
    - id: write
      type: llm
      grounding: {{ facts: [[numbers, data, value]], check: numbers }}
    - id: qc
      type: rule-check
      values: {{ facts: [numbers, data, value] }}
      rules:
{rules}
"
    )
}

const ONLY_EMPTY: &str = "        - { id: no_countries, when: 'facts.countries | length == 0', severity: error, message: none }\n        - { id: wrong_month, when: 'facts.month is none', severity: error, message: none }";
const PER_ENTITY: &str = "        - { id: no_countries, when: 'facts.countries | length == 0', severity: error, message: none }\n        - { id: no_orders, for_each: facts.countries, when: 'item.orders == 0', severity: warning, section: '{{ item.country }}', message: none }";

#[test]
fn rules_that_only_look_at_empty_lists_go_back() {
    let problem = entity_qc_problem(&flow(ONLY_EMPTY)).unwrap();

    assert!(problem.contains("`countries` of step `numbers`"), "{problem}");
    assert!(problem.contains("for_each: facts.<list>"), "{problem}");
}

#[test]
fn a_rule_for_each_entity_or_no_entities_or_no_rule_check_passes() {
    assert_eq!(entity_qc_problem(&flow(PER_ENTITY)), None);
    let totals = "graph:\n  nodes:\n    - id: n\n      type: duckdb.query\n      sql: SELECT {'total': 1} AS facts\n    - id: qc\n      type: rule-check\n      rules:\n        - { id: a, when: 'x', severity: error, message: m }\n";
    assert_eq!(entity_qc_problem(totals), None);
    let no_check = "graph:\n  nodes:\n    - id: n\n      type: duckdb.query\n      sql: \"SELECT {'countries': (SELECT list({'c': c}) FROM t)} AS facts\"\n";
    assert_eq!(entity_qc_problem(no_check), None);
}

#[test]
fn the_reply_names_the_checks_in_the_language_of_the_job() {
    let en = checks_line(&flow(PER_ENTITY), Language::English).unwrap();
    assert_eq!(en, "Checks it runs before the report is made: no countries, no orders.");
    let id = checks_line(&flow(ONLY_EMPTY), Language::Indonesian).unwrap();
    assert!(id.starts_with("Cek yang dijalankan sebelum laporan jadi: no countries, wrong month"), "{id}");
}

#[test]
fn one_rule_is_no_list_and_a_long_list_is_cut() {
    let one = "        - { id: only, when: 'x', severity: error, message: m }";
    assert_eq!(checks_line(&flow(one), Language::English), None);
    let many: String =
        (0..9).map(|n| format!("        - {{ id: rule_{n}, when: 'x', severity: error, message: m }}\n")).collect();
    let line = checks_line(&flow(&many), Language::English).unwrap();
    assert!(line.ends_with("rule 5, and 3 more."), "{line}");
}

#[test]
fn a_list_of_a_step_no_model_is_grounded_on_is_not_the_reports_entities() {
    let app_made = "graph:\n  nodes:\n    - id: deck_tables\n      type: duckdb.query\n      sql: \"SELECT {'deck_tables': (SELECT list({'code': code}) FROM cc)} AS value\"\n    - id: qc\n      type: rule-check\n      rules:\n        - { id: a, when: 'x', severity: error, message: m }\n";
    assert_eq!(entity_qc_problem(app_made), None);
}
