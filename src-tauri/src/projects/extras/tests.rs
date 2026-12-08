use super::*;

const REPORT: &str = r#"
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: month, type: text-input, label: Month }
        - { variable: transactions, type: file, label: Transactions (CSV) }
    - id: numbers
      type: duckdb.query
      sql: SELECT 1 AS facts
    - id: write
      type: llm
      revise:
        checks:
          forbid: [{ text: ";", message: x }]
"#;

#[test]
fn a_report_gets_a_test_and_two_readmes() {
    let files = files_for(REPORT, "Monthly report", "workflows/monthly-report.yaml", "monthly-report");
    let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();

    assert_eq!(paths, ["tests/README.md", "deploy/README.md", "tests/monthly-report.eval.yaml"]);
    assert!(files[0].1.contains("graphrt eval tests/monthly-report.eval.yaml"));
    assert!(
        files[1].1.contains("graphrt run workflows/monthly-report.yaml") && files[1].1.contains("test each one in")
    );
}

#[test]
fn the_eval_file_is_one_graphrt_eval_reads() {
    let files = files_for(REPORT, "Monthly report", "workflows/monthly-report.yaml", "monthly-report");
    let text = &files[2].1;

    let suite = graphrt_eval::EvalSuite::parse(text, Path::new("tests")).unwrap();
    assert_eq!(suite.cases.len(), 1);
    assert_eq!(suite.cases[0].id, "sample-month");
    assert!(
        text.contains("month: '2026-10'") || text.contains("month: \"2026-10\"") || text.contains("month: 2026-10"),
        "{text}"
    );
    assert!(text.contains("tests/data/transactions") && text.contains("not-contains"), "{text}");
}

#[test]
fn a_plain_agent_gets_nothing_and_a_report_without_the_rule_has_no_semicolon_test() {
    let plain = "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: write\n      type: llm\n";
    assert!(files_for(plain, "x", "workflows/x.yaml", "x").is_empty());
    let no_rule = REPORT.replace("forbid: [{ text: \";\", message: x }]", "forbid: []");
    let files = files_for(&no_rule, "x", "workflows/x.yaml", "x");
    assert!(!files[2].1.contains("not-contains"));
}

#[test]
fn files_are_written_once_and_a_hand_edit_stays() {
    let root = tempfile::tempdir().unwrap();
    let files = files_for(REPORT, "Monthly report", "workflows/monthly-report.yaml", "monthly-report");
    write_once(root.path(), &files);
    std::fs::write(root.path().join("tests/README.md"), "mine").unwrap();
    write_once(root.path(), &files);

    assert_eq!(std::fs::read_to_string(root.path().join("tests/README.md")).unwrap(), "mine");
    assert!(
        root.path().join("deploy/README.md").is_file() && root.path().join("tests/monthly-report.eval.yaml").is_file()
    );
}
