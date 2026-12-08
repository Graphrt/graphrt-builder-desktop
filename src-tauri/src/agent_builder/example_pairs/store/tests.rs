use super::*;
use crate::storage::models::{Agent, AgentKind, AgentStatus};

fn agent(id: &str) -> Agent {
    Agent {
        id: id.to_owned(),
        name: "Monthly report".to_owned(),
        kind: AgentKind::Task,
        description: "monthly report".to_owned(),
        status: AgentStatus::Draft,
        flow_yaml: "version: 1\n".to_owned(),
        current_version: 1,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn files(dir: &Path) -> (String, String) {
    let input = dir.join("sales.csv");
    let expected = dir.join("report.csv");
    std::fs::write(&input, "a,b\n1,2\n").unwrap();
    std::fs::write(&expected, "Region,Revenue\nNorth,5000\n").unwrap();
    (input.to_string_lossy().into_owned(), expected.to_string_lossy().into_owned())
}

#[test]
fn the_example_is_kept_as_copies_with_a_workflow_and_a_test_the_cli_runs() {
    let source = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (input, expected) = files(source.path());
    let facts = [Facts::from_text("report.csv", "Region,Revenue\nNorth,5000\n")];
    let saved = save(data.path(), &agent("a1"), &[input], &[expected], &["sales".to_owned()], &facts).unwrap();
    // The person's files may move: the copies are what counts.
    std::fs::remove_file(source.path().join("sales.csv")).unwrap();
    assert!(saved.inputs[0].exists() && saved.expected[0].exists());
    let folder = &saved.folder;
    assert_eq!(std::fs::read_to_string(folder.join("workflow.yaml")).unwrap(), "version: 1\n");
    let eval = std::fs::read_to_string(folder.join("example.eval.yaml")).unwrap();
    assert!(eval.contains("inputs/sales.csv") && eval.contains("numbers") && eval.contains("workflow.yaml"), "{eval}");
    assert!(std::fs::read_to_string(folder.join("README.md")).unwrap().contains("graphrt eval example.eval.yaml"));
    let loaded = load(data.path(), "a1").unwrap();
    assert_eq!((loaded.inputs, loaded.expected), (saved.inputs, saved.expected));
}

#[test]
fn two_files_of_the_same_name_are_both_kept() {
    let source = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (first, expected) = files(source.path());
    let second = other.path().join("sales.csv");
    std::fs::write(&second, "x\n").unwrap();
    let saved = save(data.path(), &agent("a1"), &[first, second.to_string_lossy().into_owned()], &[expected], &[], &[])
        .unwrap();
    assert_eq!(saved.inputs.len(), 2);
    assert_ne!(saved.inputs[0], saved.inputs[1]);
}

#[test]
fn an_agent_id_that_is_a_path_keeps_nothing_and_a_missing_file_is_named() {
    let data = tempfile::tempdir().unwrap();
    assert!(save(data.path(), &agent("../x"), &[], &[], &[], &[]).is_err());
    assert!(load(data.path(), "../x").is_none());
    assert!(save(data.path(), &agent("a1"), &["/nonexistent/in.csv".to_owned()], &[], &[], &[]).is_err());
}

#[test]
fn forgetting_removes_the_examples_of_an_agent_and_nothing_else() {
    let source = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let (input, expected) = files(source.path());
    save(data.path(), &agent("a1"), std::slice::from_ref(&input), std::slice::from_ref(&expected), &[], &[]).unwrap();
    save(data.path(), &agent("a2"), &[input], &[expected], &[], &[]).unwrap();
    forget(data.path(), "a1").unwrap();
    forget(data.path(), "a1").unwrap();
    assert!(load(data.path(), "a1").is_none() && load(data.path(), "a2").is_some());
}
