use super::*;

fn flow(sql: &str, step_read: &str) -> String {
    format!(
        r"graph:
  nodes:
    - id: deck_tables
      type: duckdb.query
      sql: >-
        {sql}
    - id: other
      type: duckdb.query
      sql: SELECT printf('%d', 3) AS x
    - id: fill
      type: pptx-template.fill
      template: uploads/a.pptx
      values:
        rows: '{{{{#{step_read}.data.value.rows#}}}}'
"
    )
}

#[test]
fn a_step_a_deck_reads_that_formats_numbers_as_text_goes_back() {
    let formatted = "SELECT list(printf('%.2f', amount)) AS rows FROM t";
    let problem = text_cells_problem(&flow(formatted, "deck_tables")).unwrap();

    assert!(problem.contains("step `deck_tables` (printf)"), "{problem}");
    assert!(problem.contains("a ratio for a percentage"), "{problem}");
    assert!(!problem.contains("`other`"), "a step no deck reads is not judged: {problem}");
}

#[test]
fn a_percent_suffix_and_a_currency_prefix_are_text_too() {
    let sql = "SELECT list(round(share * 100, 2) || '%') AS a, '$' || round(sales) AS b FROM t";
    let problem = text_cells_problem(&flow(sql, "deck_tables")).unwrap();
    assert!(problem.contains("percent_suffix") && problem.contains("currency_prefix"), "{problem}");
}

#[test]
fn numbers_as_numbers_pass() {
    let numbers = "SELECT list(json_array(round(amount, 2), share)) AS rows FROM t";
    assert_eq!(text_cells_problem(&flow(numbers, "deck_tables")), None);
}

#[test]
fn the_patterns_file_parses() {
    assert!(patterns().len() >= 5);
}
