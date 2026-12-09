use super::*;
use crate::agent_builder::file_structure::ExampleFileInfo;
use crate::agent_builder::language::Language::{English, Indonesian};

/// A report draft: read a workbook, count with SQL, write with a model, fill a deck.
const REPORT: &str = r#"
version: "1"
name: report
env:
  - { name: MAIL_TOKEN, type: secret }
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: month, type: text-input, required: true, label: Month (YYYY-MM) }
        - { variable: sales_workbook, type: file, required: true, label: Sales workbook }
        - { variable: deck, type: file, required: true, label: Last month's deck }
    - id: rows
      type: excel-csv.read
      file: "{{#start.sales_workbook#}}"
      sheet: Sales
    - id: numbers
      type: duckdb.query
      sql: "SELECT Country, SUM(Amount) AS total FROM sales GROUP BY Country"
      tables:
        - { name: sales, from: "{{#rows.data.rows#}}" }
    - id: no_contacts
      type: text-check
      text: "{{#numbers.data#}}"
    - id: write
      type: llm
      prompt_template:
        - { role: user, text: "Write the report for {{#start.month#}}: {{#numbers.data#}}" }
    - id: fill
      type: pptx-template.fill
      template: "{{#start.deck#}}"
      text: "{{#write.text#}}"
    - id: tell
      type: http-request
      method: post
      url: "https://api.example.invalid/send"
      headers: "Authorization: {{#env.MAIL_TOKEN#}}"
    - id: end
      type: end
      outputs: [ { variable: deck, value_selector: [fill, data] } ]
  edges:
    - { source: start, target: rows }
    - { source: rows, target: numbers }
    - { source: numbers, target: no_contacts }
    - { source: no_contacts, target: write }
    - { source: write, target: fill }
    - { source: fill, target: tell }
    - { source: tell, target: end }
"#;

fn ids(subflow: &subflow::Subflow) -> Vec<&str> {
    subflow.steps.iter().map(|(id, _)| id.as_str()).collect()
}

fn workbook() -> ExampleFileInfo {
    ExampleFileInfo { name: "sales-workbook.xlsx".into(), sheets: vec!["Sales".into()], ..Default::default() }
}

#[test]
fn only_the_steps_that_need_no_model_and_change_nothing_are_kept() {
    let subflow = subflow::deterministic(REPORT).unwrap();
    // The model step, the deck, the send and everything after a model are left out.
    assert_eq!(ids(&subflow), ["rows", "numbers", "no_contacts"]);
    assert!(
        !subflow.yaml.contains("llm")
            && !subflow.yaml.contains("pptx-template")
            && !subflow.yaml.contains("http-request")
    );
    // Only what the kept steps read: the workbook, not the deck or the month.
    let names: Vec<&str> = subflow.inputs.iter().map(|input| input.name.as_str()).collect();
    assert_eq!(names, ["sales_workbook"]);
    // A secret only a left-out step read is not asked for.
    assert!(!subflow.yaml.contains("MAIL_TOKEN"), "{}", subflow.yaml);
    // The kept steps stay connected, and the run has an end.
    assert!(subflow.yaml.contains("dry_run_end"), "{}", subflow.yaml);
}

#[test]
fn a_draft_with_no_sql_has_nothing_to_try() {
    let no_sql = REPORT.replace("duckdb.query", "template-transform");
    assert_eq!(subflow::deterministic(&no_sql), None);
    assert_eq!(subflow::deterministic("not: [a workflow"), None);
}

#[test]
fn a_month_the_sql_reads_gets_a_sample_month() {
    let reads_month = REPORT.replace("SELECT Country", "SELECT '{{#start.month#}}' AS m, Country");
    let subflow = subflow::deterministic(&reads_month).unwrap();
    let month = subflow.inputs.iter().find(|input| input.name == "month").unwrap();
    assert_eq!(month.sample, serde_json::json!("2026-10"));
}

#[test]
fn a_file_input_is_given_the_example_file_it_stands_for_and_nothing_else() {
    let subflow = subflow::deterministic(REPORT).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sales-workbook.xlsx");
    std::fs::write(&path, "x").unwrap();
    let paths = vec![path.display().to_string()];

    let given = inputs_for(&subflow, REPORT, &[workbook()], &paths).unwrap();
    assert_eq!(
        given.get("sales_workbook").map(|value| value.to_json()),
        Some(serde_json::json!(path.display().to_string()))
    );

    // No attached file, a file that is not here, a file no input matches, a file too large: skipped, with a reason.
    assert!(inputs_for(&subflow, REPORT, &[workbook()], &[]).unwrap_err().contains("no example file"));
    let elsewhere = vec!["/nowhere/sales-workbook.xlsx".to_owned()];
    assert!(inputs_for(&subflow, REPORT, &[workbook()], &elsewhere).unwrap_err().contains("not on this computer"));
    let other = ExampleFileInfo { name: "unrelated.csv".into(), ..Default::default() };
    assert!(inputs_for(&subflow, REPORT, &[other], &paths).unwrap_err().contains("could not tell which example file"));
}

#[test]
fn a_large_example_file_is_left_to_the_real_run() {
    let subflow = subflow::deterministic(REPORT).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sales-workbook.xlsx");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(MAX_FILE_BYTES + 1).unwrap();
    let reason = inputs_for(&subflow, REPORT, &[workbook()], &[path.display().to_string()]).unwrap_err();
    assert!(reason.contains("larger than 25 MB"), "{reason}");
}

#[test]
fn only_the_sql_s_own_errors_go_back_to_the_model() {
    let subflow = subflow::deterministic(REPORT).unwrap();
    let ambiguous = "the query: Binder Error: Ambiguous reference to column name \"DF\" (use: \"per_country.DF\" or \"per_segment.DF\")\n\nLINE 1: ...\n   ^";
    let Outcome::Problem(problem) = step_failure(&subflow, "numbers", ambiguous) else { panic!("a problem") };
    assert!(problem.contains("`numbers`") && problem.contains("Ambiguous reference to column name"), "{problem}");
    assert!(problem.contains("with its table or CTE name"), "{problem}");
    assert!(!problem.contains("LINE 1"), "the excerpt is cut: {problem}");

    let alias = "query `by_segment`: Binder Error: Alias with name \"Segment\" exists, but aliases cannot be used as part of an expression in the GROUP BY";
    let Outcome::Problem(problem) = step_failure(&subflow, "numbers", alias) else { panic!("a problem") };
    assert!(problem.contains("Read the column the table has"), "{problem}");

    // The computer's or the data's trouble is not the draft's SQL.
    assert_eq!(step_failure(&subflow, "numbers", "the plugin duckdb is not trusted"), Outcome::Passed);
    assert_eq!(step_failure(&subflow, "numbers", "IO Error: no such file"), Outcome::Passed);
    // And a step that is not SQL is not asked to fix SQL.
    assert_eq!(step_failure(&subflow, "rows", ambiguous), Outcome::Passed);
}

#[tokio::test]
async fn when_a_plugin_is_not_installed_the_trial_is_skipped_and_says_so() {
    // No plugin is published while this runs (other tests publish one under the same lock).
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let db = Database::open_in_memory().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sales-workbook.xlsx");
    std::fs::write(&path, "x").unwrap();
    let paths = vec![path.display().to_string()];
    let outcome = check(REPORT, &[workbook()], Samples { db: &db, paths: &paths }, English).await;
    let Outcome::Skipped(note) = outcome else { panic!("skipped, got {outcome:?}") };
    assert!(note.starts_with("I did not try the SQL steps on your example files:"), "{note}");
    assert!(note.contains("not installed yet"), "{note}");

    let outcome = check(REPORT, &[workbook()], Samples { db: &db, paths: &[] }, Indonesian).await;
    let Outcome::Skipped(note) = outcome else { panic!("skipped, got {outcome:?}") };
    assert!(note.starts_with("Saya belum mencoba langkah SQL"), "{note}");
}

/// A document with only built-in steps: the engine plumbing of the trial, with no plugin.
const BUILT_IN: &str = r#"
version: "1"
name: trial
graph:
  nodes:
    - { id: start, type: start }
    - { id: fine, type: template-transform, template: "ok", variables: [] }
    - { id: dry_run_end, type: end, outputs: [] }
  edges:
    - { source: start, target: fine }
    - { source: fine, target: dry_run_end }
"#;

#[tokio::test]
async fn the_engine_runs_a_model_free_document_and_reports_the_step_that_fails() {
    let db = Database::open_in_memory().unwrap();
    let good = subflow::Subflow {
        yaml: BUILT_IN.to_owned(),
        inputs: Vec::new(),
        steps: vec![("fine".into(), "template-transform".into())],
    };
    run(&db, &good, IndexMap::new()).await.unwrap();

    let failing = BUILT_IN.replace(r#"template: "ok""#, r#"template: "{{ 1 / 0 }}""#);
    let bad = subflow::Subflow { yaml: failing, ..good };
    match run(&db, &bad, IndexMap::new()).await {
        Err(Failure::Step { id, error }) => assert_eq!((id.as_str(), error.is_empty()), ("fine", false)),
        other => panic!("{other:?}"),
    }
}

// ---------------------------------------------------------------------------------------
// The real DuckDB plugin, on a computer that has it installed (skipped elsewhere)
// ---------------------------------------------------------------------------------------

const REAL_FLOW: &str = r#"
version: "1"
name: real
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: raw_transactions, type: file, required: true, label: Raw transactions CSV }
    - id: numbers
      type: duckdb.query
      tables:
        raw: { path: "uploads/{{#start.raw_transactions#}}", hash_columns: [customer_email, telephone] }
      queries:
        - { name: per_country, sql: "SELECT Country, DF, count(*) AS n FROM raw GROUP BY Country, DF" }
        - { name: per_segment, sql: "SELECT rfm, DF, sum(GMV) AS gmv FROM raw GROUP BY rfm, DF" }
      sql: "__SQL__"
    - id: tell
      type: llm
      prompt_template:
        - { role: user, text: "{{#numbers.data#}}" }
  edges:
    - { source: start, target: numbers }
    - { source: numbers, target: tell }
"#;

fn installed_plugin(name: &str) -> Option<std::path::PathBuf> {
    let folder = dirs_next_data().join("com.graphrt.desktop").join("plugins").join(name);
    folder.join("graphrt-plugin.json").is_file().then_some(folder)
}

fn dirs_next_data() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share")
}

/// The two SQL errors of the retest, and a query that is fine, against the real DuckDB plugin and a
/// synthetic CSV. Needs the duckdb plugin installed in the app's folder and node; skipped otherwise.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_duckdb_finds_the_binding_errors_the_static_checks_miss() {
    let (Some(folder), true) =
        (installed_plugin("duckdb"), std::process::Command::new("node").arg("--version").output().is_ok())
    else {
        eprintln!("the duckdb plugin or node is not installed here: skipped");
        return;
    };
    let rig = crate::plugins::tests::Fixture::new();
    rig.service.link_project_plugin(&folder).await.unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.service.activate();

    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("raw-transactions.csv");
    std::fs::write(
        &csv,
        "Country,DF,rfm,GMV,customer_email,telephone\nID,a,r1,10.5,x@example.test,+1-555-0100\nVN,b,r2,20,y@example.test,+1-555-0101\n",
    )
    .unwrap();
    let paths = vec![csv.display().to_string()];
    let files = [ExampleFileInfo { name: "raw-transactions.csv".into(), ..Default::default() }];
    let db = Database::open_in_memory().unwrap();
    let try_sql = |sql: &str| {
        let flow = REAL_FLOW.replace("__SQL__", sql);
        let (db, paths, files) = (&db, &paths, &files);
        async move { check(&flow, files, Samples { db, paths }, English).await }
    };

    let ambiguous = try_sql("SELECT DF, n, gmv, list_transform([1], x -> x) AS one FROM per_country JOIN per_segment ON per_country.DF = per_segment.DF").await;
    let alias = try_sql("SELECT Country AS c, count(*) AS n FROM raw GROUP BY lower(c)").await;
    let fine = try_sql("SELECT per_country.Country, per_country.DF, n FROM per_country").await;
    crate::plugins::active::publish(None);

    let Outcome::Problem(ambiguous) = ambiguous else { panic!("expected a problem, got {ambiguous:?}") };
    assert!(ambiguous.contains("Ambiguous reference to column name"), "{ambiguous}");
    let Outcome::Problem(alias) = alias else { panic!("expected a problem, got {alias:?}") };
    assert!(alias.contains("aliases cannot be used as part of an expression in the GROUP BY"), "{alias}");
    assert_eq!(fine, Outcome::Passed);
}

/// The retest's draft: the facts are a named query, everything reads `data.value`. With the real DuckDB
/// plugin the trial finds that the step gave no `value`, and that a good draft passes.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_duckdb_result_is_compared_with_what_later_steps_read() {
    let (Some(folder), true) =
        (installed_plugin("duckdb"), std::process::Command::new("node").arg("--version").output().is_ok())
    else {
        eprintln!("the duckdb plugin or node is not installed here: skipped");
        return;
    };
    let rig = crate::plugins::tests::Fixture::new();
    rig.service.link_project_plugin(&folder).await.unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.service.activate();

    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("raw-transactions.csv");
    std::fs::write(
        &csv,
        "Country,DF,rfm,GMV,customer_email,telephone\nID,a,r1,10.5,x@example.test,1\nVN,b,r2,20,y@example.test,2\n",
    )
    .unwrap();
    let paths = vec![csv.display().to_string()];
    let files = [ExampleFileInfo { name: "raw-transactions.csv".into(), ..Default::default() }];
    let db = Database::open_in_memory().unwrap();

    let as_a_query = r#"
version: "1"
name: real
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: raw_transactions, type: file, required: true, label: Raw transactions CSV }
    - id: numbers
      type: duckdb.query
      tables:
        raw: { path: "uploads/{{#start.raw_transactions#}}", hash_columns: [customer_email, telephone] }
      queries:
        - name: facts
          sql: "SELECT {'countries': (SELECT list({'country': Country}) FROM raw)} AS facts"
    - id: qc
      type: rule-check
      values: { facts: [numbers, data, value] }
      rules:
        - { id: none, when: "facts.countries | length == 0", severity: error, message: "No countries" }
      on_fail: error
    - id: tell
      type: llm
      prompt: "Facts: {{#numbers.data.value#}}"
    - id: end
      type: end
      outputs: []
  edges:
    - { source: start, target: numbers }
    - { source: numbers, target: qc }
    - { source: qc, target: tell }
    - { source: tell, target: end }
"#;
    let closing = as_a_query.replace("      queries:\n        - name: facts\n          sql:", "      sql:");
    let by_result = as_a_query.replace("{{#numbers.data.value#}}", "{{#numbers.data.results.facts.value#}}");
    let wrong = check(as_a_query, &files, Samples { db: &db, paths: &paths }, English).await;
    let right_closing = check(&closing, &files, Samples { db: &db, paths: &paths }, English).await;
    let right_result = check(&by_result, &files, Samples { db: &db, paths: &paths }, English).await;
    crate::plugins::active::publish(None);

    let Outcome::Problem(wrong) = wrong else { panic!("expected a problem, got {wrong:?}") };
    assert!(wrong.contains("`numbers.data.value`") && wrong.contains("`tell`"), "{wrong}");
    assert_eq!(right_closing, Outcome::Passed);
    // The rule still reads `data.value`, which that draft lacks: the trial says so.
    assert!(matches!(right_result, Outcome::Problem(ref problem) if problem.contains("`qc`")), "{right_result:?}");
}

#[test]
fn a_tile_step_is_tried_on_the_example_files_and_a_refusal_goes_back_to_the_model() {
    let with_tiles = REPORT.replace(
        "    - id: no_contacts\n",
        "    - id: tiles\n      type: ui-render.show_stats\n      items: \"{{#numbers.data#}}\"\n    - id: no_contacts\n",
    );
    let subflow = subflow::deterministic(&with_tiles).unwrap();
    assert!(ids(&subflow).contains(&"tiles"), "{:?}", ids(&subflow));

    let refused =
        "invalid_input: at /items/0/value_raw: unknown field `value_raw` (allowed: label, value, format, currency)";
    let Outcome::Problem(problem) = step_failure(&subflow, "tiles", refused) else { panic!("a problem") };
    assert!(problem.contains("`tiles`") && problem.contains("unknown field `value_raw`"), "{problem}");
    assert!(problem.contains("60 characters"), "{problem}");
    // A computer's trouble at that step is still not the draft's.
    assert_eq!(step_failure(&subflow, "tiles", "the plugin ui-render is not trusted"), Outcome::Passed);
}

#[test]
fn the_sentence_that_the_sql_steps_were_not_tried_is_said_once_in_a_chat() {
    let sentence = "I did not try the SQL steps on your example files: duckdb, excel-csv are not installed yet.";
    let earlier = vec![format!("Added an approval step. {sentence} Still open from before: the brand filter.")];
    let now = format!("Changed the schedule. {sentence} Still open from before: the brand filter.");

    let said = without_repeated_skip(&now, &earlier, Language::English);

    assert_eq!(said, "Changed the schedule. Still open from before: the brand filter.");
    assert_eq!(without_repeated_skip(&now, &[], Language::English), now, "the first time it is said");
    let other = vec!["I did not try the SQL steps on your example files: node is not installed yet.".to_owned()];
    assert_eq!(without_repeated_skip(&now, &other, Language::English), now, "another reason is said again");
}

/// The report guide never tells the model to ask the person for a template map (round 19: "provide a template map").
#[test]
fn the_report_guide_does_not_send_a_business_person_to_write_a_template_map() {
    let guide = include_str!("../guides/reports.md");
    assert!(!guide.contains("ask for one in Questions"), "the guide still asks for a map");
    assert!(guide.contains("Never ask the person for a template map"));
}
