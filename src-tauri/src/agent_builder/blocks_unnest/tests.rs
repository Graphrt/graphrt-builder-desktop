use super::*;

const FLOW: &str = r#"
graph:
  nodes:
    - { id: read_crm, type: excel-csv.extract_blocks, sheet: S }
    - id: facts
      type: duckdb.query
      tables:
        crm: { rows: "{{#read_crm.data.facts#}}" }
      queries:
        - name: crm_country
          sql: "SELECT f.name FROM crm f, UNNEST(f.rows) AS t(j)"
"#;

#[test]
fn unnest_of_the_rows_of_sheet_blocks_goes_back_with_the_way_that_works() {
    let problem = unnest_problem(FLOW).unwrap();
    assert!(problem.contains("query `crm_country` of step `facts`"), "{problem}");
    assert!(problem.contains("from_json(rows, '[\"JSON\"]')"), "{problem}");
}

#[test]
fn json_functions_other_tables_and_other_steps_pass() {
    assert_eq!(unnest_problem(&FLOW.replace("UNNEST(f.rows)", "UNNEST(from_json(f.rows, '[\"JSON\"]'))")), None);
    assert_eq!(unnest_problem(&FLOW.replace("{{#read_crm.data.facts#}}", "{{#read_other.data.rows#}}")), None);
}
