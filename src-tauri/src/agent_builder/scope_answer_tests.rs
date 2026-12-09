//! A person answers the question about which brands the report covers: the filter is applied and the reminder goes.
//!
//! The first reply asks which brand (the file holds two and no query filters them) and says the numbers hold all of
//! them; every later turn repeated "Still open from before: the brand or store filter" (round 20 turns 2 to 5). Once
//! the answer is in the queries nothing is asked and nothing is open.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;
use crate::storage::models::AgentKind;

const EXAMPLE: &str = include_str!("../../fixtures/flows/report_from_data.yaml");
const CSV: &str = "order_id,order_date,store,brand,amount,customer_email,customer_phone\n\
ORD-1,2026-10-03,Kopi Senja,Aurora Run,1520.75,ana@example.test,+62 811 000 111\n\
ORD-2,2026-10-04,Kopi Senja,Pinewood,400.5,budi@example.test,+62 811 000 222\n";

fn reply(flow_yaml: &str) -> String {
    format!("Agent name: Monthly Store Report\n```yaml\n{flow_yaml}```\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn once_the_brand_is_answered_it_is_filtered_and_no_reminder_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("sales.csv");
    std::fs::write(&csv, CSV).unwrap();
    let unfiltered = report_job::for_this_runtime(EXAMPLE);
    let filtered = report_job::for_this_runtime(
        &EXAMPLE.replace("= $month GROUP BY store", "= $month AND brand = 'Aurora Run' GROUP BY store"),
    );
    // The build: the first draft and the same one again (the check about the brands is given up after one round);
    // the change: the answer written into the query.
    let replies = [unfiltered.clone(), unfiltered, filtered];
    let mock = Arc::new(MockModel::new(replies.iter().map(|document| MockModel::text(&reply(document))).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    };
    let db = Database::open_in_memory().unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    let request = BuildRequest {
        description: "Each month a short note per store".into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.to_string_lossy().into_owned()],
        ..Default::default()
    };
    let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();
    let first = db.list_builder_messages(&agent.id).unwrap()[0].explanation.clone().unwrap_or_default();
    assert!(first.contains("`brand`") && first.contains("Aurora Run, Pinewood"), "the question is asked: {first}");

    let revised = history::revise_with_chat_history(
        &db,
        &agent.id,
        "Only Aurora Run",
        revise_agent_with_model(&db, &builder, &agent.id, "Only Aurora Run", &|_| {}),
    )
    .await;
    crate::plugins::active::publish_catalog(None);
    let revised = revised.unwrap();

    assert!(revised.agent.flow_yaml.contains("brand = 'Aurora Run'"), "{}", revised.agent.flow_yaml);
    assert!(!revised.explanation.contains("Still open"), "no reminder: {}", revised.explanation);
    assert!(
        !revised.explanation.contains("Which ones does the report cover"),
        "not asked again: {}",
        revised.explanation
    );
}
