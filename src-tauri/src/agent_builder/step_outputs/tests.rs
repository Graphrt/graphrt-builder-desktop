use super::*;

const P2_FACTS_AS_A_QUERY: &str = include_str!("fixtures/p2-eval4-t5.yaml");
const P2_FIRST_TURN: &str = include_str!("fixtures/p2-eval4-t1.yaml");
const P1_CLOSING_SQL: &str = include_str!("fixtures/p1-eval4.yaml");

#[test]
fn facts_written_as_a_named_query_but_read_as_the_closing_value_go_back_to_the_model() {
    let problem = reads_of_missing_sql_output(P2_FACTS_AS_A_QUERY).unwrap();
    assert!(problem.contains("`compute_facts.data.value`, but `compute_facts` has no closing `sql`"), "{problem}");
    // Every step that reads the missing value is named: the model step, the rules and the deck.
    for reader in ["facts_check", "rules_check", "write_report", "fill_deck"] {
        assert!(problem.contains(&format!("`{reader}`")), "{reader}: {problem}");
    }
    // The way out names the query the facts are in, and the other way.
    assert!(problem.contains("`facts`") && problem.contains("data.results.<name>.value"), "{problem}");
    assert!(problem.contains("move that SELECT into the step's own `sql`"), "{problem}");
}

#[test]
fn the_first_turn_of_the_same_run_is_judged_by_the_same_rule() {
    // Whatever the first draft did, the answer is the same kind of sentence or none; never a panic.
    if let Some(problem) = reads_of_missing_sql_output(P2_FIRST_TURN) {
        assert!(problem.contains("compute_facts") || problem.contains("data."), "{problem}");
    }
}

#[test]
fn a_closing_sql_read_as_value_is_fine() {
    assert_eq!(reads_of_missing_sql_output(P1_CLOSING_SQL), None);
}

fn step(extra: &str, read: &str) -> String {
    format!(
        "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n{extra}    - id: tell\n      type: llm\n      prompt: \"{read}\"\n"
    )
}

const QUERIES: &str = "      queries:\n        - { name: by_country, sql: \"SELECT 1 AS n\" }\n";
const CLOSING: &str = "      sql: \"SELECT {'month': $month, 'stores': 1} AS facts\"\n";

#[test]
fn a_named_query_is_read_through_results() {
    assert_eq!(reads_of_missing_sql_output(&step(QUERIES, "{{#numbers.data.results.by_country.rows#}}")), None);
    assert_eq!(reads_of_missing_sql_output(&step(QUERIES, "{{#numbers.data.results.by_country.value#}}")), None);
    let both = format!("{QUERIES}{CLOSING}");
    assert_eq!(
        reads_of_missing_sql_output(&step(
            &both,
            "{{#numbers.data.value.stores#}} {{#numbers.data.results.by_country.rows#}}"
        )),
        None
    );
}

#[test]
fn a_query_that_is_not_there_or_a_field_a_result_lacks_is_named() {
    let problem = reads_of_missing_sql_output(&step(QUERIES, "{{#numbers.data.results.by_store.rows#}}")).unwrap();
    assert!(problem.contains("no query named `by_store` (it has `by_country`)"), "{problem}");
    let problem = reads_of_missing_sql_output(&step(QUERIES, "{{#numbers.data.results.by_country.items#}}")).unwrap();
    assert!(problem.contains("`rows`") && problem.contains("`value`"), "{problem}");
    let problem = reads_of_missing_sql_output(&step(CLOSING, "{{#numbers.data.results.x.rows#}}")).unwrap();
    assert!(problem.contains("has no `queries`"), "{problem}");
}

#[test]
fn a_key_the_closing_sql_does_not_select_is_named_with_the_ones_it_has() {
    let problem = reads_of_missing_sql_output(&step(CLOSING, "{{#numbers.data.value.countries#}}")).unwrap();
    assert!(problem.contains("gives no `countries` (it has `month`, `stores`)"), "{problem}");
    assert_eq!(
        reads_of_missing_sql_output(&step(CLOSING, "{{#numbers.data.value.stores#}} {{#numbers.data.value#}}")),
        None
    );
    // A selector given as a list is read the same way.
    let listed = "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      queries:\n        - { name: facts, sql: \"SELECT 1 AS facts\" }\n    - id: qc\n      type: rule-check\n      values: { facts: [numbers, data, value] }\n      rules: []\n";
    assert!(reads_of_missing_sql_output(listed).unwrap().contains("`qc` reads `numbers.data.value`"));
}

#[test]
fn a_step_read_through_a_file_has_a_closing_value() {
    let by_file = "      file: metrics/facts.sql\n";
    assert_eq!(reads_of_missing_sql_output(&step(by_file, "{{#numbers.data.value.anything#}}")), None);
}

#[test]
fn other_steps_and_other_outputs_are_not_judged() {
    let flow = "graph:\n  nodes:\n    - id: read\n      type: excel-csv.read\n    - id: tell\n      type: llm\n      prompt: \"{{#read.data.value#}} {{#numbers.data.tables#}}\"\n    - id: numbers\n      type: duckdb.query\n      sql: SELECT 1 AS value\n";
    assert_eq!(reads_of_missing_sql_output(flow), None);
}

// ---- the trial run's check, with outputs shaped as the plugin gives them ----

fn outputs(step: &str, data: Json) -> Outputs {
    Outputs::from([(step.to_owned(), serde_json::json!({ "data": data }))])
}

/// What `duckdb.query` gives for a step with named queries and no closing `sql`.
fn queries_only() -> Outputs {
    outputs(
        "compute_facts",
        serde_json::json!({
            "tables": ["transactions"],
            "results": { "facts": { "rows": [{ "facts": { "month": "2026-10" } }], "value": { "month": "2026-10" }, "row_count": 1 } }
        }),
    )
}

#[test]
fn what_the_step_really_gave_decides_a_read_of_it() {
    let problem = reads_missing_in_outputs(P2_FACTS_AS_A_QUERY, &queries_only()).unwrap();
    assert!(problem.contains("`compute_facts.data.value`"), "{problem}");
    assert!(problem.contains("there it has `tables`, `results`"), "{problem}");
    assert!(problem.contains("`write_report`") && problem.contains("`fill_deck`"), "{problem}");
}

#[test]
fn a_read_that_is_there_is_fine_and_so_is_a_step_that_did_not_run() {
    let with_value = outputs(
        "compute_facts",
        serde_json::json!({ "value": { "country_rollup": [], "segment_rollup": [], "segment_customers": [], "uplift_rollup": [] }, "rows": [] }),
    );
    assert_eq!(reads_missing_in_outputs(P2_FACTS_AS_A_QUERY, &with_value), None);
    assert_eq!(reads_missing_in_outputs(P2_FACTS_AS_A_QUERY, &Outputs::new()), None);
    // A none on the way is not a missing key: nothing is known past it.
    let none = outputs("compute_facts", serde_json::json!({ "value": null }));
    assert_eq!(reads_missing_in_outputs(P2_FACTS_AS_A_QUERY, &none), None);
}

#[test]
fn a_key_the_facts_object_lacks_is_named_on_the_example_files() {
    let facts = outputs("compute_facts", serde_json::json!({ "value": { "month": "2026-10" } }));
    let problem = reads_missing_in_outputs(P2_FACTS_AS_A_QUERY, &facts).unwrap();
    assert!(problem.contains("`compute_facts.data.value.country_rollup`") && problem.contains("`month`"), "{problem}");
}

#[test]
fn a_rule_over_empty_facts_that_raised_is_the_problem_not_the_data() {
    let flags = |rule: &str| {
        Outputs::from([(
            "rules_check".to_owned(),
            serde_json::json!({ "flags": [{ "rule": rule, "severity": "error", "message": "No country data was found for ." }] }),
        )])
    };
    let problem = empty_guard_raised(P2_FACTS_AS_A_QUERY, &flags("countries_present")).unwrap();
    assert!(
        problem.contains("`countries_present`") && problem.contains("No country data was found for ."),
        "{problem}"
    );
    assert!(problem.contains("came out empty"), "{problem}");
    assert_eq!(empty_guard_raised(P2_FACTS_AS_A_QUERY, &flags("another_rule")), None);
    assert_eq!(empty_guard_raised(P2_FACTS_AS_A_QUERY, &Outputs::new()), None);
}
