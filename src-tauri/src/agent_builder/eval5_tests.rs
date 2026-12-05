//! The fifth retest's drafts through the whole build with a scripted model: what the app does to
//! the document before it is saved. No real model is called, so these show what reaches the
//! prompt and the result of a run, not how a real model words its answer.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;

const P2: &str = include_str!("eval5_fixtures/p2-eval5.yaml");

const P2_JOB: &str = "I want a monthly report on how our CRM channels performed, with numbers per country. Also use \
                      the raw transactions CSV to count customers per segment, and fill last month's deck.";

fn builder_replying(reply: String) -> BuilderModel {
    BuilderModel {
        model: Arc::new(MockModel::new(vec![MockModel::text(&reply)])),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into(), "azure-openai".into()],
    }
}

#[tokio::test]
async fn a_report_draft_is_saved_with_the_entry_lines_and_without_the_example_counters() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    let db = Database::open_in_memory().unwrap();
    let builder = builder_replying(format!("I build the report.\nAgent name: CRM report\n```yaml\n{P2}```\n"));
    let request = BuildRequest { description: P2_JOB.into(), kind: Some(AgentKind::Task), ..Default::default() };

    let built = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    crate::plugins::active::publish_catalog(None);

    let saved = built.unwrap().flow_yaml;
    assert!(!saved.contains("messages_sent") && !saved.contains("places_found"), "{saved}");
    assert!(saved.contains("Also write one entry for each segment, none left out."), "{saved}");
    assert!(saved.contains("a title in words (the country or segment spelled out)"), "{saved}");
    // The instruction of the document says it once.
    assert_eq!(saved.matches("Also write one entry").count(), 1, "{saved}");
}
