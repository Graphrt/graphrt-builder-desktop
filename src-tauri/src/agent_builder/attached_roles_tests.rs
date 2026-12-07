//! A build with files of the three roles: what reaches the model, and what a draft must do.
//! Fixture files and a scripted model: no real model is called.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::knowledge_files::KnowledgeBaseRef;
use super::*;
use crate::credentials::{ModelChoice, ModelProvider};
use crate::storage::models::AgentKind;
use crate::storage::Database;

const ANSWER_FLOW: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

const CV: &str = "Bima Pangestu, senior engineer.\nContact bima.p@example.org or +62 812-3456-7890.\n\
ID 3174091234567890. Built payment systems in Rust (2016-2024).";

fn anthropic_builder(mock: &Arc<MockModel>) -> BuilderModel {
    BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into(), "openai".into()],
    }
}

/// The answer flow with a retrieval step in front of the model step.
fn flow_reading(base_id: &str) -> String {
    ANSWER_FLOW
        .replace(
            "    - id: answer_question\n",
            &format!(
                "    - {{ id: look_up, type: knowledge-retrieval, query_variable_selector: [start, question], \
                 dataset_ids: [\"{base_id}\"] }}\n    - id: answer_question\n"
            ),
        )
        .replace(
            "- { source: start, target: answer_question }",
            "- { source: start, target: look_up }\n    - { source: look_up, target: answer_question }",
        )
}

fn reply(flow: &str) -> String {
    format!("Agent name: Price answers\n```yaml\n{flow}```\n")
}

#[tokio::test]
async fn background_files_reach_the_model_as_a_short_masked_text_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let cv = dir.path().join("cv.txt");
    std::fs::write(&cv, CV).unwrap();
    let mock = Arc::new(MockModel::new(vec![MockModel::text(&reply(ANSWER_FLOW))]));
    let db = Database::open_in_memory().unwrap();
    let request = BuildRequest {
        description: "Write cover letters in the style of my CV".into(),
        kind: Some(AgentKind::Task),
        context_files: vec![cv.to_string_lossy().into_owned()],
        ..Default::default()
    };

    build_agent_with_model(&db, &anthropic_builder(&mock), request, &|_| {}).await.unwrap();

    let requests = mock.requests();
    assert_eq!(requests.len(), 1, "drafted in full: a plan has no place for the background");
    let prompt = requests[0].messages[1].text();
    assert!(prompt.contains("Background the person attached"), "{prompt}");
    assert!(prompt.contains("senior engineer") && prompt.contains("(2016-2024)"), "{prompt}");
    for hidden in ["bima.p@example.org", "812-3456-7890", "3174091234567890"] {
        assert!(!prompt.contains(hidden), "{hidden} reached the model:\n{prompt}");
    }
    assert!(!prompt.contains(&cv.to_string_lossy().into_owned()), "the folder stays on this computer");
}

#[tokio::test]
async fn a_file_with_a_role_its_type_cannot_have_is_refused_before_any_model_call() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("policy.pdf");
    std::fs::write(&pdf, b"%PDF-1.4").unwrap();
    let mock = Arc::new(MockModel::new(vec![]));
    let db = Database::open_in_memory().unwrap();
    let request = BuildRequest {
        description: "Answer questions".into(),
        kind: Some(AgentKind::Task),
        example_files: vec![pdf.to_string_lossy().into_owned()],
        ..Default::default()
    };

    let error = build_agent_with_model(&db, &anthropic_builder(&mock), request, &|_| {}).await.unwrap_err();

    assert!(matches!(&error, AppError::InvalidInput(message) if message.contains("policy.pdf")), "{error:?}");
    assert!(mock.requests().is_empty());
}

#[tokio::test]
async fn knowledge_files_are_told_by_base_and_name_and_a_draft_that_does_not_read_the_base_is_sent_back() {
    let base = KnowledgeBaseRef { id: "kb_prices".into(), file_names: vec!["Price list.xlsx".into()] };
    let mock = Arc::new(MockModel::new(vec![
        MockModel::text(&reply(ANSWER_FLOW)),
        MockModel::text(&reply(&flow_reading("kb_prices"))),
    ]));
    let db = Database::open_in_memory().unwrap();
    let request = BuildRequest {
        description: "Answer customer questions about our prices".into(),
        kind: Some(AgentKind::Task),
        knowledge_files: vec![],
        knowledge_base: Some(base),
        ..Default::default()
    };

    let agent = build_agent_with_model(&db, &anthropic_builder(&mock), request, &|_| {}).await.unwrap();

    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "one repair round for the missing retrieval step");
    let first = requests[0].messages[1].text();
    assert!(first.contains("kb_prices") && first.contains("Price list.xlsx"), "{first}");
    let repair = requests[1].messages.last().unwrap().text();
    assert!(repair.contains("no `knowledge-retrieval` step reads it") && repair.contains("kb_prices"), "{repair}");
    assert!(agent.flow_yaml.contains("knowledge-retrieval") && agent.flow_yaml.contains("kb_prices"));
}
