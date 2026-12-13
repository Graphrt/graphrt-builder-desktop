//! The rates file of a report (`config/markets.csv`) is kept in the project folder the builder made, and a plugin reads
//! below the agent's workspace: the run copies it there (round 23b: the table of the step found no file).

use super::*;

const FLOW: &str = r#"version: "1"
name: converted
graph:
  nodes:
    - { id: start, type: start }
    - id: numbers
      type: duckdb.query
      tables: { markets: { path: config/markets.csv } }
      sql: "SELECT country, rate_to_usd FROM markets"
    - { id: end, type: end }
  edges:
    - { source: start, target: numbers }
    - { source: numbers, target: end }
"#;

#[test]
fn the_rates_file_of_the_project_folder_is_put_in_the_workspace_before_the_run() {
    let home = tempfile::tempdir().unwrap();
    let files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    let mut harness = harness_with_answers(&[]);
    harness.runs = harness.runs.with_agent_files(files.clone());
    let agent = create_agent(&harness.db, FLOW);
    let file = "country,currency,rate_to_usd\nID,IDR,0.000061\n";
    crate::projects::built::save_markets(&harness.db, &agent.id, file).unwrap();
    assert!(crate::projects::built::attach(&harness.db, &home.path().join("app-data"), &agent).unwrap().is_some());

    harness.runs.put_rates_in_workspace(&agent.id, FLOW);
    let copied = files.agent_folder(&agent.id).unwrap().join("config/markets.csv");
    assert_eq!(std::fs::read_to_string(&copied).unwrap(), file);

    // The person edits the file of the folder: the next run has the edit.
    let folder = crate::projects::built::project_folder(&harness.db, &agent.id).unwrap().unwrap();
    std::fs::write(folder.join("config/markets.csv"), "country,currency,rate_to_usd\nID,IDR,0.0001\n").unwrap();
    harness.runs.put_rates_in_workspace(&agent.id, FLOW);
    assert!(std::fs::read_to_string(&copied).unwrap().contains("0.0001"));
}

#[test]
fn an_agent_that_does_not_read_the_file_or_has_no_folder_gets_nothing() {
    let home = tempfile::tempdir().unwrap();
    let files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    let mut harness = harness_with_answers(&[]);
    harness.runs = harness.runs.with_agent_files(files.clone());
    let agent = create_agent(&harness.db, FLOW);
    harness.runs.put_rates_in_workspace(&agent.id, FLOW);
    assert!(!files.agent_folder(&agent.id).unwrap().join("config").exists(), "no project folder, nothing to copy");
    harness.runs.put_rates_in_workspace(&agent.id, "graph: { nodes: [] }");
}

const SETTINGS_FLOW: &str = r#"version: "1"
name: prices
graph:
  nodes:
    - { id: start, type: start }
    - id: settings
      type: duckdb.query
      tables: { settings: { path: config/settings.csv } }
      sql: "SELECT value FROM settings"
    - { id: end, type: end }
  edges:
    - { source: start, target: settings }
    - { source: settings, target: end }
"#;

/// Item 378, rerun 8 (uc07): a change that moved the settings to the table of an agent that is one document kept the rows
/// in the app's database only (it has no project folder), and its first run stopped with `not_found: tables.settings.path`.
#[test]
fn the_table_of_settings_of_an_agent_with_no_folder_is_put_in_the_workspace_from_what_the_builder_kept() {
    let home = tempfile::tempdir().unwrap();
    let files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    let mut harness = harness_with_answers(&[]);
    harness.runs = harness.runs.with_agent_files(files.clone());
    let agent = create_agent(&harness.db, SETTINGS_FLOW);
    let table = "setting,value,note\nlimit,3,the most\n";
    // What a change does: the rows are kept, and there is no folder to write them to.
    crate::projects::built::save_settings(&harness.db, &agent.id, table).unwrap();
    assert!(crate::projects::built::project_folder(&harness.db, &agent.id).unwrap().is_none());

    harness.runs.put_rates_in_workspace(&agent.id, SETTINGS_FLOW);
    let copied = files.agent_folder(&agent.id).unwrap().join("config/settings.csv");
    assert_eq!(std::fs::read_to_string(&copied).unwrap(), table);

    // The kept text changes (a later change adds a row): the next run has it.
    let more = "setting,value,note\nlimit,3,the most\nowner,a@b.example.test,who\n";
    crate::projects::built::save_settings(&harness.db, &agent.id, more).unwrap();
    harness.runs.put_rates_in_workspace(&agent.id, SETTINGS_FLOW);
    assert_eq!(std::fs::read_to_string(&copied).unwrap(), more);
}
