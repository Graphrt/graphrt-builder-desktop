use super::*;

#[test]
fn the_width_of_a_select_counts_the_columns_at_the_top_level() {
    assert_eq!(select_width("SELECT {'a': 1, 'b': 2} AS facts FROM t"), 1);
    assert_eq!(select_width("SELECT a, b, (SELECT list(x, y) FROM u) AS c FROM t"), 3);
    assert_eq!(select_width("WITH s AS (SELECT 1, 2) SELECT count(*) AS n FROM s"), 1);
    assert_eq!(select_width("SELECT (SELECT COUNT(DISTINCT c) FROM by_country) AS n, (SELECT 1) AS m"), 2);
    assert_eq!(select_width("SELECT 'a, b' AS text, 2 AS two"), 2);
}

#[test]
fn a_prompt_that_reads_value_of_a_wide_query_goes_back() {
    let flow = "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      queries:\n        - { name: facts, sql: \"SELECT 5 AS countries_found, (SELECT list(c) FROM t) AS countries\" }\n    - id: write\n      type: llm\n      prompt_template:\n        - { role: user, text: 'Facts: {{#numbers.data.results.facts.value#}}' }\n";
    let problem = wide_value_problem(flow).unwrap();
    assert!(
        problem.contains("step `write` reads `{{#numbers.data.results.facts.value#}}`")
            && problem.contains("2 columns"),
        "{problem}"
    );
    assert!(problem.contains(".row"), "{problem}");
    assert_eq!(wide_value_problem(&flow.replace(".value#", ".row#")), None);
    assert_eq!(
        wide_value_problem(
            &flow.replace("5 AS countries_found, (SELECT list(c) FROM t) AS countries", "{'n': 5} AS facts")
        ),
        None
    );
}
