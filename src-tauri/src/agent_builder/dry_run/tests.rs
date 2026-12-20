use super::*;
use crate::agent_builder::file_structure::ExampleFileInfo;
use crate::agent_builder::language::Language::{English, Indonesian};
use std::sync::Arc;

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
fn a_draft_with_no_sql_has_nothing_to_try_in_the_old_trial_but_the_full_one_tries_its_steps() {
    let no_sql = REPORT.replace("duckdb.query", "template-transform");
    assert_eq!(subflow::deterministic(&no_sql), None);
    assert_eq!(subflow::deterministic("not: [a workflow"), None);
    // Item 378's rerun 6: five of nine drafts were not tried. A draft with no query still has steps that read each other.
    let config = trial_config();
    let full = subflow::select(&no_sql, subflow::Mode::Full(config), &[], &[]).expect("the steps are tried");
    assert!(ids(&full).contains(&"numbers"), "{:?}", ids(&full));
    assert_eq!(subflow::select("not: [a workflow", subflow::Mode::Full(config), &[], &[]), None);
}

#[test]
fn the_steps_of_a_plugin_the_trial_may_not_install_are_left_out_with_what_reads_them() {
    let config = trial_config();
    let flow = |kind: &str| {
        format!(
            "version: \"1\"\nname: t\ngraph:\n  nodes:\n    - {{ id: start, type: start, variables: [{{ variable: month, type: text-input, label: Month }}] }}\n    - {{ id: cards, type: {kind}, title: Cards, template: x }}\n    - {{ id: after_cards, type: template-transform, template: \"{{{{ c }}}}\", variables: [{{ variable: c, value_selector: [cards, data] }}] }}\n    - {{ id: alone, type: template-transform, template: ok }}\n  edges:\n    - {{ source: start, target: cards }}\n    - {{ source: cards, target: after_cards }}\n    - {{ source: start, target: alone }}\n"
        )
    };
    let all = subflow::select(&flow("ui-render.card"), subflow::Mode::Full(config), &[], &[]).unwrap();
    assert_eq!(ids(&all), ["cards", "after_cards", "alone"]);
    let without =
        subflow::select(&flow("ui-render.card"), subflow::Mode::Full(config), &[], &["ui-render".to_owned()]).unwrap();
    assert_eq!(ids(&without), ["alone"], "what reads the left out plugin is out with it");
}

/// A document with a step of a plugin nobody can install and steps that need no plugin.
const WITH_A_PLUGIN_THAT_IS_MISSING: &str = r#"
version: "1"
name: trial
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: month, type: text-input, label: Month }] }
    - { id: cards, type: ui-render.card, title: Cards, template: x }
    - { id: after_cards, type: template-transform, template: "{{ c }}", variables: [{ variable: c, value_selector: [cards, data] }] }
    - { id: alone, type: template-transform, template: ok }
  edges:
    - { source: start, target: cards }
    - { source: cards, target: after_cards }
    - { source: start, target: alone }
"#;

/// Item 378's rerun 6 (uc01: "ui-render is not installed yet", the trial skipped): the plugin that cannot be installed is
/// left out and the rest is tried, and the person is told which steps were not.
#[tokio::test]
async fn a_plugin_that_cannot_be_installed_leaves_its_steps_untried_but_the_rest_is_tried() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let db = Database::open_in_memory().unwrap();
    let (asked, installer) = installer_answering(Err(InstallFailure::NotAllowed));
    let samples = Samples { db: &db, paths: &[], settings: None };
    let outcome = check_with(WITH_A_PLUGIN_THAT_IS_MISSING, &[], samples, English, &installer).await;
    let Outcome::Skipped(note) = outcome else { panic!("the untried part is said, got {outcome:?}") };
    assert!(
        note.starts_with("I tried the steps of this agent on your example files, except those of ui-render"),
        "{note}"
    );
    assert_eq!(asked.lock().unwrap().len(), 1);
    let (_, installer) = installer_answering(Err(InstallFailure::NotAllowed));
    let outcome = check_with(WITH_A_PLUGIN_THAT_IS_MISSING, &[], samples, Indonesian, &installer).await;
    let Outcome::Skipped(note) = outcome else { panic!("{outcome:?}") };
    assert!(
        note.starts_with("Saya sudah mencoba langkah agen ini pada file contoh Anda, kecuali langkah ui-render"),
        "{note}"
    );
}

/// An agent with no example file is tried too: what reads a file is left out, the rest runs.
#[tokio::test]
async fn an_agent_with_no_example_file_is_tried_on_the_steps_that_read_none() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let db = Database::open_in_memory().unwrap();
    let (asked, installer) = installer_answering(Ok(()));
    let flow = WITH_A_PLUGIN_THAT_IS_MISSING.replace("ui-render.card", "template-transform");
    let outcome = check_with(&flow, &[], Samples { db: &db, paths: &[], settings: None }, English, &installer).await;
    assert!(matches!(outcome, Outcome::Passed), "{outcome:?}");
    assert!(asked.lock().unwrap().is_empty());
    let records = take_records(&[]);
    assert!(records.iter().any(|record| record.status == "ran"), "{records:?}");
}

/// Item 378's rerun 11 (uc10): a second file input no example file stands for left out the steps that read it, and the trial
/// said it ran. What it did not try is said.
#[tokio::test]
async fn the_steps_of_a_file_input_with_no_example_file_are_said_not_to_be_tried() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let db = Database::open_in_memory().unwrap();
    let flow = r#"
version: "1"
name: trial
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: stok_file, type: file, required: true, label: "Stok (stok.xlsx)" }
        - { variable: settings_file, type: file, required: true, label: "Pengaturan (settings.csv)" }
    - { id: fine, type: template-transform, template: "ok", variables: [{ variable: stok, value_selector: [start, stok_file] }] }
    - { id: reads_settings, type: template-transform, template: "{{ f }}", variables: [{ variable: f, value_selector: [start, settings_file] }] }
    - { id: dry_run_end, type: end, outputs: [] }
  edges:
    - { source: start, target: fine }
    - { source: start, target: reads_settings }
    - { source: fine, target: dry_run_end }
    - { source: reads_settings, target: dry_run_end }
"#;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stok.xlsx");
    std::fs::write(&path, "x").unwrap();
    let paths = vec![path.display().to_string()];
    let stok = ExampleFileInfo { name: "stok.xlsx".to_owned(), ..ExampleFileInfo::default() };
    let outcome = check(flow, &[stok], Samples { db: &db, paths: &paths, settings: None }, English).await;
    let Outcome::Skipped(note) = outcome else { panic!("the left out steps are said, got {outcome:?}") };
    assert!(note.contains("`settings_file`") && note.contains("no example file stands for it"), "{note}");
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
    assert!(inputs_for(&subflow, REPORT, &[workbook()], &[]).unwrap_err().to_string().contains("no example file"));
    let elsewhere = vec!["/nowhere/sales-workbook.xlsx".to_owned()];
    assert!(inputs_for(&subflow, REPORT, &[workbook()], &elsewhere)
        .unwrap_err()
        .to_string()
        .contains("not on this computer"));
    let other = ExampleFileInfo { name: "unrelated.csv".into(), ..Default::default() };
    assert!(inputs_for(&subflow, REPORT, &[other], &paths).unwrap_err().to_string().contains("no example file for"));
}

#[test]
fn a_large_example_file_is_left_to_the_real_run() {
    let subflow = subflow::deterministic(REPORT).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sales-workbook.xlsx");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(max_file_bytes() + 1).unwrap();
    let reason = inputs_for(&subflow, REPORT, &[workbook()], &[path.display().to_string()]).unwrap_err();
    assert!(reason.to_string().contains("larger than 25 MB"), "{reason}");
}

#[test]
fn only_the_sql_s_own_errors_go_back_to_the_model() {
    let subflow = subflow::deterministic(REPORT).unwrap();
    let ambiguous = "the query: Binder Error: Ambiguous reference to column name \"DF\" (use: \"per_country.DF\" or \"per_segment.DF\")\n\nLINE 1: ...\n   ^";
    let Outcome::Problem(problem) = step_failure(&subflow, "numbers", ambiguous, "") else { panic!("a problem") };
    assert!(problem.contains("`numbers`") && problem.contains("Ambiguous reference to column name"), "{problem}");
    assert!(problem.contains("with its table or CTE name"), "{problem}");
    assert!(!problem.contains("LINE 1"), "the excerpt is cut: {problem}");

    let alias = "query `by_segment`: Binder Error: Alias with name \"Segment\" exists, but aliases cannot be used as part of an expression in the GROUP BY";
    let Outcome::Problem(problem) = step_failure(&subflow, "numbers", alias, "") else { panic!("a problem") };
    assert!(problem.contains("Read the column the table has"), "{problem}");

    // The computer's or the data's trouble is not the draft's SQL.
    assert_eq!(step_failure(&subflow, "numbers", "the plugin duckdb is not trusted", ""), Outcome::Passed);
    assert_eq!(step_failure(&subflow, "numbers", "IO Error: no such file", ""), Outcome::Passed);
    // And a step that is not SQL is not asked to fix SQL.
    assert_eq!(step_failure(&subflow, "rows", ambiguous, ""), Outcome::Passed);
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
    let outcome = check(REPORT, &[workbook()], Samples { db: &db, paths: &paths, settings: None }, English).await;
    let Outcome::Skipped(note) = outcome else { panic!("skipped, got {outcome:?}") };
    assert!(note.starts_with("I did not try the SQL steps on your example files:"), "{note}");
    assert!(note.contains("not installed yet"), "{note}");

    // With no example file the steps that read it are left out; nothing else is left to try.
    let outcome = check(REPORT, &[workbook()], Samples { db: &db, paths: &[], settings: None }, Indonesian).await;
    assert!(matches!(outcome, Outcome::Passed), "{outcome:?}");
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
        Err(Failure::Step { id, error, .. }) => assert_eq!((id.as_str(), error.is_empty()), ("fine", false)),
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
        async move { check(&flow, files, Samples { db, paths, settings: None }, English).await }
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
      prompt_template:
        - { role: user, text: "Facts: {{#numbers.data.value#}}" }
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
    let wrong = check(as_a_query, &files, Samples { db: &db, paths: &paths, settings: None }, English).await;
    let right_closing = check(&closing, &files, Samples { db: &db, paths: &paths, settings: None }, English).await;
    let right_result = check(&by_result, &files, Samples { db: &db, paths: &paths, settings: None }, English).await;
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
    let Outcome::Problem(problem) = step_failure(&subflow, "tiles", refused, "") else { panic!("a problem") };
    assert!(problem.contains("`tiles`") && problem.contains("unknown field `value_raw`"), "{problem}");
    assert!(problem.contains("60 characters"), "{problem}");
    // A computer's trouble at that step is still not the draft's.
    assert_eq!(step_failure(&subflow, "tiles", "the plugin ui-render is not trusted", ""), Outcome::Passed);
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

// ---------------------------------------------------------------------------------------
// The full trial: model steps answered by a made-up model, approvals passed
// ---------------------------------------------------------------------------------------

const FULL_FLOW: &str = r#"
version: "1"
name: full
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: month, type: text-input, required: true, label: Month }
        - { variable: countries, type: text-input, required: true, default: "ID,VN", label: Countries }
        - { variable: raw_transactions, type: file, required: true, label: Raw transactions CSV }
        - { variable: deck, type: file, required: true, label: Last month's deck }
    - id: numbers
      type: duckdb.query
      tables:
        raw: { path: "uploads/{{#start.raw_transactions#}}", hash_columns: [customer_email, telephone] }
      params: { month: "{{#start.month#}}" }
      sql: "SELECT {'countries': (SELECT list(DISTINCT Country) FROM raw), 'month': $month} AS value"
    - id: write
      type: llm
      model: { provider: graphrt, name: graphrt-auto }
      prompt_template:
        - { role: user, text: "Write: {{#numbers.data.value#}}" }
      structured_output_enabled: true
      structured_output:
        schema:
          type: object
          properties: { summary: { type: string }, items: { type: array, items: { type: object, properties: { code: { type: string } } } } }
    - id: check
      type: rule-check
      values:
        facts: [numbers, data, value]
        countries: [start, countries]
      rules:
        - { id: missing, when: "__WHEN__", severity: error, message: "Some countries have no data" }
      on_fail: error
    - id: approve
      type: human-input
      title: Approve
      prompt: "Approve? {{#write.structured_output.summary#}}"
      options:
        - { id: approve, title: Approve, outcome: approve }
        - { id: skip, title: Skip, outcome: reject }
    - id: send
      type: whatsapp-api.send_text
      to: "+620000"
      text: "{{#write.structured_output.summary#}}"
    - id: end
      type: end
      outputs:
        - { variable: summary, value_selector: [write, structured_output, summary] }
  edges:
    - { source: start, target: numbers }
    - { source: numbers, target: write }
    - { source: write, target: check }
    - { source: check, target: approve }
    - { source: approve, target: send, handle: approve }
    - { source: send, target: end }
"#;

#[test]
fn the_full_trial_keeps_model_steps_and_approvals_and_leaves_out_what_sends() {
    let config = trial_config();
    let subflow =
        subflow::select(&FULL_FLOW.replace("__WHEN__", "true"), subflow::Mode::Full(config), &[], &[]).unwrap();
    let ids: Vec<&str> = subflow.steps.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["numbers", "write", "check", "approve"], "the message to WhatsApp is left out");
    let document: serde_json::Value = serde_saphyr::from_str(&subflow.yaml).unwrap();
    let nodes = document.pointer("/graph/nodes").and_then(|nodes| nodes.as_array()).unwrap();
    let node = |id: &str| nodes.iter().find(|node| node["id"] == id).unwrap();
    assert_eq!(node("write")["model"]["provider"], "openai", "the made-up model answers");
    assert_eq!(node("approve")["type"], "template-transform", "the approval approves");
    // A file input with no example leaves out what reads it.
    let without_deck = subflow::select(
        &FULL_FLOW.replace("__WHEN__", "true"),
        subflow::Mode::Full(config),
        &["raw_transactions".to_owned()],
        &[],
    );
    assert!(without_deck.is_none(), "nothing reads the example file any more, no SQL step is left to try");
}

/// Round 24: the rule `facts.countries | length < (countries.split(',') | length)` ran only at the first run. The trial
/// runs the draft on the example file with a made-up model and the approval passed, so the rule is evaluated on the
/// real facts and the failure goes back to the model like a SQL error. Needs the duckdb plugin and node.
#[tokio::test(flavor = "multi_thread")]
async fn the_full_trial_finds_a_rule_that_fails_when_it_runs() {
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
        "Country,DF,customer_email,telephone\nID,a,x@example.test,+1-555-0100\nVN,b,y@example.test,+1-555-0101\n",
    )
    .unwrap();
    let paths = vec![csv.display().to_string()];
    let files = [ExampleFileInfo { name: "raw-transactions.csv".into(), ..Default::default() }];
    let db = Database::open_in_memory().unwrap();
    let outcome = |when: &str| {
        let flow = FULL_FLOW.replace("__WHEN__", when);
        let (db, paths, files) = (&db, &paths, &files);
        async move { check(&flow, files, Samples { db, paths, settings: None }, English).await }
    };
    let split = outcome("facts.countries | length < (countries.split(',') | length)").await;
    let fine = outcome("facts.countries | length < (countries | length)").await;
    crate::plugins::active::publish(None);
    let Outcome::Problem(problem) = split else { panic!("expected a problem, got {split:?}") };
    assert!(problem.contains("step `check`") && problem.contains("split"), "{problem}");
    assert!(matches!(fine, Outcome::Passed), "{fine:?}");
}

// ---------------------------------------------------------------------------------------
// The plugins the trial lacks: installed by the app, or the person is told the agent was not tried
// ---------------------------------------------------------------------------------------

/// A stand-in for the app's installer that records the plugins it was asked for and answers `answer`.
type Asked = Arc<std::sync::Mutex<Vec<Vec<String>>>>;

fn installer_answering(
    answer: Result<(), InstallFailure>,
) -> (Asked, impl Fn(Vec<String>) -> futures::future::BoxFuture<'static, Result<(), InstallFailure>> + Send + Sync) {
    let asked: Arc<std::sync::Mutex<Vec<Vec<String>>>> = Arc::default();
    let seen = asked.clone();
    (asked, move |names: Vec<String>| {
        seen.lock().unwrap().push(names);
        let answer = answer.clone();
        Box::pin(async move { answer })
    })
}

fn sample_workbook(dir: &tempfile::TempDir) -> Vec<String> {
    let path = dir.path().join("sales-workbook.xlsx");
    std::fs::write(&path, "x").unwrap();
    vec![path.display().to_string()]
}

#[tokio::test]
async fn when_the_plugins_cannot_be_installed_the_person_is_told_the_agent_was_not_tried_and_why() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let db = Database::open_in_memory().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = sample_workbook(&dir);
    let _ = take_records(&paths);

    for (failure, english, indonesian) in [
        (InstallFailure::Unreachable, "no internet connection", "tidak ada koneksi internet"),
        (InstallFailure::TimedOut, "took too long", "memakan waktu terlalu lama"),
        (InstallFailure::Refused("the checksum did not match".into()), "the checksum did not match", "gagal dipasang"),
        (InstallFailure::NotAllowed, "not installed yet", "belum terpasang"),
    ] {
        let (asked, installer) = installer_answering(Err(failure.clone()));
        let outcome =
            check_with(REPORT, &[workbook()], Samples { db: &db, paths: &paths, settings: None }, English, &installer)
                .await;
        let Outcome::Skipped(note) = outcome else { panic!("skipped, got {outcome:?}") };
        // The install was tried for what the draft lacks, once.
        let asked = asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "{failure:?}");
        assert!(asked[0].contains(&"duckdb".to_owned()) && asked[0].contains(&"excel-csv".to_owned()), "{asked:?}");
        assert!(note.starts_with("I did not try the SQL steps on your example files:"), "{note}");
        assert!(note.contains("the agent has not been trial-run"), "{note}");
        assert!(note.contains(english), "{failure:?}: {note}");
        let outcome = check_with(
            REPORT,
            &[workbook()],
            Samples { db: &db, paths: &paths, settings: None },
            Indonesian,
            &installer,
        )
        .await;
        let Outcome::Skipped(note) = outcome else { panic!("skipped, got {outcome:?}") };
        assert!(note.starts_with("Saya belum mencoba langkah SQL"), "{note}");
        assert!(note.contains("belum diuji jalan") && note.contains(indonesian), "{failure:?}: {note}");
    }

    // The report of the round reads that the trial was skipped, and why.
    let records = take_records(&paths);
    assert_eq!(records.len(), 8);
    assert!(records.iter().all(|record| record.status == "skipped" && record.installed.is_empty()), "{records:?}");
    assert!(records[0].reason.contains("no internet connection"), "{records:?}");
}

/// Round 27: the trial was skipped in every build because the harness had published no plugin service to install from.
/// The harness starts its service as the app does (`lib.rs`), so the trial finds it.
#[tokio::test]
async fn the_harness_publishes_the_plugin_service_the_trial_installs_from() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_search(None);
    let rig = crate::plugins::tests::Fixture::new();
    let service = crate::agent_builder::live_eval::start_like_the_app_for_tests(rig.service);
    assert!(crate::plugins::active::current_search().is_some_and(|found| Arc::ptr_eq(&found, &service)));
    crate::plugins::active::publish_search(None);
    crate::plugins::active::publish(None);
}

/// The real installer of the app, with no internet: the plugin catalog does not answer, and the trial says so.
#[tokio::test]
async fn the_real_installer_reports_no_connection_and_no_service() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_search(None);
    assert_eq!(install_missing(vec!["duckdb".into()]).await, Err(InstallFailure::NoService));
    assert_eq!(
        install_missing(vec!["some-other-plugin".into()]).await,
        Err(InstallFailure::NotAllowed),
        "a plugin that is not on the list is never installed by the trial"
    );
    // A service whose catalog cannot be fetched (nothing is served to its downloader).
    let rig = crate::plugins::tests::Fixture::new();
    let service = crate::agent_builder::live_eval::start_like_the_app_for_tests(rig.service);
    assert_eq!(install_missing(vec!["duckdb".into()]).await, Err(InstallFailure::Unreachable));
    drop(service);
    crate::plugins::active::publish_search(None);
    crate::plugins::active::publish(None);
}

/// A plugin the trial lacks is installed and the trial then runs: the app's installer is asked for it, and the SQL is
/// tried with the real DuckDB plugin. Needs the duckdb plugin on this computer and node; skipped elsewhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_plugin_is_installed_and_the_trial_then_runs() {
    let (Some(folder), true) =
        (installed_plugin("duckdb"), std::process::Command::new("node").arg("--version").output().is_ok())
    else {
        eprintln!("the duckdb plugin or node is not installed here: skipped");
        return;
    };
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let rig = Arc::new(crate::plugins::tests::Fixture::new());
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
    let asked: Arc<std::sync::Mutex<Vec<Vec<String>>>> = Arc::default();
    let (seen, installing) = (asked.clone(), rig.clone());
    // What the install does: the plugin is there, trusted and active afterwards.
    let installer = move |names: Vec<String>| {
        seen.lock().unwrap().push(names);
        let (rig, folder) = (installing.clone(), folder.clone());
        Box::pin(async move {
            rig.service
                .link_project_plugin(&folder)
                .await
                .map_err(|error| InstallFailure::Refused(error.to_string()))?;
            rig.service.activate();
            Ok(())
        }) as futures::future::BoxFuture<'static, Result<(), InstallFailure>>
    };
    let _ = take_records(&paths);
    let flow = REAL_FLOW.replace("__SQL__", "SELECT per_country.Country, n FROM per_country");
    let outcome =
        check_with(&flow, &files, Samples { db: &db, paths: &paths, settings: None }, English, &installer).await;
    let bad = REAL_FLOW
        .replace("__SQL__", "SELECT DF, n FROM per_country JOIN per_segment ON per_country.DF = per_segment.DF");
    let found = check_with(&bad, &files, Samples { db: &db, paths: &paths, settings: None }, English, &installer).await;
    crate::plugins::active::publish(None);

    assert_eq!(outcome, Outcome::Passed);
    assert!(matches!(found, Outcome::Problem(ref problem) if problem.contains("Ambiguous reference")), "{found:?}");
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "the first trial installed, the second found the plugin there: {asked:?}");
    assert_eq!(asked[0], vec!["duckdb".to_owned()]);
    let records = take_records(&paths);
    assert_eq!(records[0].status, "ran");
    assert_eq!(records[0].installed, vec!["duckdb".to_owned()]);
    assert_eq!(records[1].status, "found a problem");
}

#[test]
fn the_masking_plugin_is_one_the_app_installs_by_itself() {
    // Item 378's rerun 6, uc02: a chatbot that masks personal data answered nothing, because no one installed it.
    assert!(trial_config().installable.iter().any(|name| name == "pii-mask"));
    assert!(crate::agent_builder::brief_check::config::config()
        .installable_plugins
        .iter()
        .any(|name| name == "pii-mask"));
}

// ---------------------------------------------------------------------------------------
// Item 378, run-fail proposal 2: what the trial runs, and what it calls a problem or "ran"
// ---------------------------------------------------------------------------------------

fn catalog_of(plugins: serde_json::Value) -> Arc<crate::plugins::models::CatalogIndex> {
    Arc::new(serde_json::from_value(serde_json::json!({ "schema": 1, "plugins": plugins })).unwrap())
}

fn plugin_entry(name: &str, network: bool, secrets: bool) -> serde_json::Value {
    serde_json::json!({
        "name": name, "version": "0.1.0", "tarball_url": format!("https://plugins.example.test/{name}.tgz"),
        "sha256": "a".repeat(64), "permissions": { "network": network, "secrets": secrets }
    })
}

const LOCAL_AND_NETWORK_PLUGINS: &str = r#"
version: "1"
name: mixed
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: note, type: paragraph, required: true } ] }
    - { id: mask, type: pii-mask.mask, text: "{{#start.note#}}", detect: [email] }
    - { id: weather, type: weather.get_forecast, city: Jakarta }
    - { id: mystery, type: mystery.get_thing, thing: 1 }
    - { id: sender, type: pii-mask.send_report, text: x }
    - { id: end, type: end, outputs: [ { variable: masked, value_selector: [mask, data] } ] }
  edges:
    - { source: start, target: mask }
    - { source: start, target: weather }
    - { source: start, target: mystery }
    - { source: start, target: sender }
    - { source: mask, target: end }
"#;

/// A step of a plugin the catalog says reaches nothing outside the computer is run, whatever the plugin is called, when it
/// sends nothing; a plugin with a network, a plugin the catalog does not list, and a step that sends are left out.
#[tokio::test]
async fn the_trial_runs_the_steps_of_a_plugin_that_reaches_nothing_outside_and_leaves_out_the_rest() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(catalog_of(serde_json::json!([
        plugin_entry("pii-mask", false, false),
        plugin_entry("weather", true, false),
    ]))));
    let config = trial_config();
    let with_catalog = subflow::select(LOCAL_AND_NETWORK_PLUGINS, subflow::Mode::Full(config), &[], &[]);
    crate::plugins::active::publish_catalog(None);
    let without_catalog = subflow::select(LOCAL_AND_NETWORK_PLUGINS, subflow::Mode::Full(config), &[], &[]);
    let kept = |subflow: &Option<subflow::Subflow>| -> Vec<String> {
        subflow.as_ref().map(|subflow| subflow.steps.iter().map(|(id, _)| id.clone()).collect()).unwrap_or_default()
    };
    assert_eq!(kept(&with_catalog), ["mask"], "pii-mask runs; the network, the unlisted and the sending step do not");
    // With no catalog the five plugins of `trial_run.yaml` (pii-mask now among them) still run.
    assert_eq!(kept(&without_catalog), ["mask"]);
}

const STOPS_ON_AN_ADDRESS: &str = r#"
version: "1"
name: stops
graph:
  nodes:
    - { id: start, type: start, variables: [] }
    - { id: facts, type: template-transform, template: "Write to gudang@warunggrosir.example.test", variables: [] }
    - id: no_contacts
      type: text-check
      text: [facts, output]
      forbid: [ { detect: email }, { detect: phone } ]
      on_fail: error
    - { id: end, type: end, outputs: [ { variable: text, value_selector: [facts, output] } ] }
  edges:
    - { source: start, target: facts }
    - { source: facts, target: no_contacts }
    - { source: no_contacts, target: end }
"#;

/// Item 378's rerun 8 (uc10): the trial stopped at a `text-check` that failed, called it "not a fault of the draft" and
/// recorded "ran"; the saved agent stopped at the same step at its first run.
#[tokio::test]
async fn a_text_check_that_stops_the_run_is_a_problem_of_the_draft_not_a_trial_that_ran() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let db = Database::open_in_memory().unwrap();
    let paths = vec!["/nonexistent/text-check-trial.csv".to_owned()];
    let (_, installer) = installer_answering(Ok(()));
    let outcome =
        check_with(STOPS_ON_AN_ADDRESS, &[], Samples { db: &db, paths: &paths, settings: None }, English, &installer)
            .await;
    let Outcome::Problem(problem) = outcome else { panic!("expected a problem, got {outcome:?}") };
    assert!(problem.contains("step `no_contacts`") && problem.contains("contains an email address"), "{problem}");
    let records = take_records(&paths);
    assert!(records.iter().all(|record| record.status == "found a problem"), "{records:?}");
}

#[tokio::test]
async fn a_run_that_stops_for_the_computers_reason_is_recorded_as_stopped_not_as_ran() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let db = Database::open_in_memory().unwrap();
    let paths = vec!["/nonexistent/stopped-trial.csv".to_owned()];
    let (_, installer) = installer_answering(Ok(()));
    let flow = STOPS_ON_AN_ADDRESS.replace("Write to gudang@warunggrosir.example.test", "{{ 1 / 0 }}");
    let outcome = check_with(&flow, &[], Samples { db: &db, paths: &paths, settings: None }, English, &installer).await;
    assert!(matches!(outcome, Outcome::Passed), "{outcome:?}");
    let records = take_records(&paths);
    let record = records.first().expect("one record");
    assert_eq!(record.status, "stopped early", "{records:?}");
    assert!(record.reason.starts_with("at step `facts`"), "{}", record.reason);
}

#[test]
fn the_status_of_a_trial_says_what_happened() {
    assert_eq!(status_of(&Outcome::Passed, &Tried::Ran).0, "ran");
    assert_eq!(status_of(&Outcome::Passed, &Tried::Nothing).0, "nothing to try");
    let (status, reason) = status_of(&Outcome::Passed, &Tried::StoppedAt("send".into(), "no trust".into()));
    assert_eq!((status, reason.as_str()), ("stopped early", "at step `send`: no trust"));
}

/// A plugin step the engine refuses (`invalid_input`) is the draft's own fault, with the plugin's words for it: the
/// detectors it knows come back to the model (rerun 8's uc04 wrote `credit_card`; the plugin lists `card`).
#[test]
fn the_error_of_a_plugin_goes_back_with_the_step_in_the_words_of_the_plugin() {
    let flow = subflow::Subflow {
        yaml: String::new(),
        inputs: Vec::new(),
        steps: vec![("mask_subject".into(), "pii-mask.mask".into())],
    };
    let said = "iteration item 0 failed: `detect` knows email, phone, nik, npwp, card, account, person, address; not: credit_card";
    let Outcome::Problem(problem) = step_failure(&flow, "mask_subject", said, "invalid_input") else {
        panic!("expected a problem")
    };
    assert!(problem.contains("step `mask_subject`") && problem.contains("not: credit_card"), "{problem}");
    assert!(problem.contains("`detect` knows email, phone, nik, npwp, card"), "{problem}");
}

const AGENT_THEN_CHECK: &str = r#"
version: "1"
name: triage
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: request, type: paragraph, required: true } ] }
    - id: triage
      type: agent
      title: Sort the request
      model: { provider: anthropic, name: claude-sonnet-4-5 }
      instruction: "Sort the request"
      query: "{{#start.request#}}"
      tools: [crm/search_contacts, crm/update_contact]
      require_approval: [crm/update_contact]
      max_iterations: 6
      pii_guard: block
    - id: check
      type: text-check
      text: "{{#triage.text#}}"
      rules: [ { kind: not_empty } ]
    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [triage, text] } ] }
  edges:
    - { source: start, target: triage }
    - { source: triage, target: check }
    - { source: check, target: end }
"#;

/// Phase 4 of the agent harness audit: the full trial keeps an `agent` step, on the made-up model and without its tools,
/// so the check after its answer is tried instead of being left out with it.
#[test]
fn the_full_trial_runs_an_agent_step_without_its_tools_and_the_check_after_it() {
    let config = trial_config();
    let subflow = subflow::select(AGENT_THEN_CHECK, subflow::Mode::Full(config), &[], &[]).unwrap();
    let ids: Vec<&str> = subflow.steps.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["triage", "check"]);
    let document: serde_json::Value = serde_saphyr::from_str(&subflow.yaml).unwrap();
    let nodes = document.pointer("/graph/nodes").and_then(|nodes| nodes.as_array()).unwrap();
    let triage = nodes.iter().find(|node| node["id"] == "triage").unwrap();
    assert_eq!(triage["model"]["provider"], "openai", "the made-up model answers");
    for field in ["tools", "require_approval"] {
        assert!(triage.get(field).is_none(), "`{field}` is taken away: {triage}");
    }
    assert_eq!(triage["max_iterations"], 6, "the rest of the step stays");
    // The old trial (no model) still leaves the agent and what reads it out.
    assert!(subflow::deterministic(AGENT_THEN_CHECK).is_none());
}
