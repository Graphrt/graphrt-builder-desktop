//! `file` / `file-list` start inputs: paths the user chose in the app become
//! graphrt files; the same paths from other callers stay text and are refused.

use super::*;

const FILE_INPUT_FLOW: &str = r#"
version: "1"
name: file-input
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: invoice, type: file, required: true, label: Invoice }
        - { variable: photos, type: file-list, label: Photos }
    - id: end
      type: end
      outputs:
        - { variable: invoice, value_selector: [start, invoice] }
        - { variable: photos, value_selector: [start, photos] }
  edges:
    - { source: start, target: end }
"#;

fn chosen_inputs(dir: &tempfile::TempDir) -> serde_json::Value {
    let invoice_path = dir.path().join("Invoice.pdf");
    let photo_path = dir.path().join("cat.png");
    std::fs::write(&invoice_path, b"%PDF-1.4").unwrap();
    std::fs::write(&photo_path, b"png").unwrap();
    json!({ "invoice": invoice_path, "photos": [photo_path] })
}

#[tokio::test]
async fn files_chosen_in_the_app_reach_the_flow_as_files() {
    let harness = harness_with_answers(&[]);
    let agent = create_agent(&harness.db, FILE_INPUT_FLOW);
    let dir = tempfile::tempdir().unwrap();

    let run = harness.runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, chosen_inputs(&dir)).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    assert_eq!(outputs["invoice"]["$file"], json!(true));
    assert_eq!(outputs["invoice"]["name"], json!("Invoice.pdf"));
    assert_eq!(outputs["invoice"]["transfer"], json!("local_file"));
    assert_eq!(outputs["photos"][0]["name"], json!("cat.png"));
}

#[tokio::test]
async fn paths_from_other_callers_are_not_turned_into_files() {
    let harness = harness_with_answers(&[]);
    let agent = create_agent(&harness.db, FILE_INPUT_FLOW);
    let dir = tempfile::tempdir().unwrap();

    let run = harness.runs.start_run(&agent.id, RunTrigger::Schedule, chosen_inputs(&dir)).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
}

#[tokio::test]
async fn a_missing_chosen_file_is_refused_before_a_run_is_recorded() {
    let harness = harness_with_answers(&[]);
    let agent = create_agent(&harness.db, FILE_INPUT_FLOW);
    let dir = tempfile::tempdir().unwrap();
    let missing_path = dir.path().join("gone.pdf");

    let error = harness
        .runs
        .start_run_with_chosen_files(&agent.id, RunTrigger::Test, json!({ "invoice": missing_path }))
        .await
        .unwrap_err();

    assert!(matches!(&error, AppError::InvalidInput(message) if message.contains("Invoice")), "{error:?}");
    assert!(harness.db.list_runs(&RunFilter::default()).unwrap().is_empty());
}

/// Reads the chosen CSV with the `files` tools, at `uploads/<input>` as the builder writes it.
const READ_WITH_FILE_TOOLS_FLOW: &str = r#"
version: "1"
name: read-chosen-file
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: sales, type: file, required: true, label: Sales data }
        - { variable: extras, type: file-list, label: Other files }
    - id: read
      type: tool
      provider_id: files
      tool_name: read
      tool_parameters:
        path: { type: mixed, value: "uploads/{{#start.sales#}}" }
    - id: end
      type: end
      outputs:
        - { variable: sales, value_selector: [start, sales] }
        - { variable: content, value_selector: [read, text] }
        - { variable: extras, value_selector: [start, extras] }
  edges:
    - { source: start, target: read }
    - { source: read, target: end }
"#;

fn harness_with_agent_files(home: &tempfile::TempDir) -> Harness {
    let mut harness = harness_with_answers(&[]);
    let agent_files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    harness.runs = harness.runs.with_agent_files(agent_files);
    harness
}

#[tokio::test]
async fn file_tools_read_a_chosen_file_from_the_agent_workspace() {
    let home = tempfile::tempdir().unwrap();
    let harness = harness_with_agent_files(&home);
    let agent = create_agent(&harness.db, READ_WITH_FILE_TOOLS_FLOW);
    let sales_path = home.path().join("sales.csv");
    std::fs::write(&sales_path, "region,total\nnorth,1200\n").unwrap();
    let notes_path = home.path().join("notes.md");
    std::fs::write(&notes_path, "# Notes\n").unwrap();

    let inputs = json!({ "sales": sales_path, "extras": [notes_path, sales_path] });
    let run = harness.runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, inputs).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    assert_eq!(outputs["sales"]["name"], json!("sales.csv"));
    assert_eq!(outputs["sales"]["transfer"], json!("tool_file"));
    assert!(outputs["sales"]["reference"].as_str().unwrap().starts_with("workspace:"), "{outputs}");
    let content = outputs["content"].as_str().unwrap();
    assert!(content.contains("north,1200"), "{content}");
    // Each file of a list is copied too; a name already taken is numbered.
    let extras = outputs["extras"].as_array().unwrap();
    let names: Vec<&str> = extras.iter().map(|file| file["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["notes.md", "sales-2.csv"]);
    assert!(extras.iter().all(|file| file["transfer"] == json!("tool_file")), "{extras:?}");
}

#[tokio::test]
async fn a_chosen_file_the_file_tools_cannot_take_is_refused_before_a_run_is_recorded() {
    let home = tempfile::tempdir().unwrap();
    let harness = harness_with_agent_files(&home);
    let agent = create_agent(&harness.db, READ_WITH_FILE_TOOLS_FLOW);
    let program_path = home.path().join("tool.exe");
    std::fs::write(&program_path, b"MZ\x90\x00\x03\x00\x00\x00\x04\x00").unwrap();

    let error = harness
        .runs
        .start_run_with_chosen_files(&agent.id, RunTrigger::Test, json!({ "sales": program_path }))
        .await
        .unwrap_err();

    assert!(matches!(&error, AppError::InvalidInput(message) if message.starts_with("Sales data: ")), "{error:?}");
    assert!(harness.db.list_runs(&RunFilter::default()).unwrap().is_empty());
}

#[tokio::test]
async fn a_flow_without_file_tools_keeps_the_chosen_file_where_it_is() {
    let home = tempfile::tempdir().unwrap();
    let harness = harness_with_agent_files(&home);
    let agent = create_agent(&harness.db, FILE_INPUT_FLOW);

    let run =
        harness.runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, chosen_inputs(&home)).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    assert_eq!(outputs["invoice"]["transfer"], json!("local_file"));
}
