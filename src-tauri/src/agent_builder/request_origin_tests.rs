//! Item 773: only what the person typed reaches the plugin search on the server ([`RequestOrigin`]). Text the app
//! writes itself (a repair, the comparison with an example, the fix after the check against the request, a step or a
//! member added by a button, a prefilled chat message) is matched on this computer. No real model or server is used:
//! the search service is the fixture of `plugins::tests::plugin_search`, which keeps what was posted to it.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;
use crate::plugins::tests::plugin_search::{asked_sentences, published_search_service};

const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

/// What an error of a failed test run, or an example result, can quote: a file name, a column and a cell value.
const MARKED_FIX: &str = "The test run of this agent failed. The step \"Read the payroll\" failed: column \
                          MARKcolumn not found in MARKgaji_2026.xlsx near MARKcell 4.250.000 Fix that step so the \
                          test passes, and change nothing else.";

fn builder_replaying(replies: &[String]) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        // A provider whose changes are drafted in full, the path that asks the plugin search.
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    };
    (mock, builder)
}

fn draft(yaml: &str) -> String {
    format!("Agent name: Payroll answers\n```yaml\n{yaml}```\n")
}

fn agent_described(db: &Database, description: &str) -> Agent {
    db.create_agent(NewAgent {
        name: "Payroll answers".into(),
        kind: AgentKind::Task,
        description: description.into(),
        flow_yaml: SIMPLE_ANSWER.into(),
    })
    .unwrap()
}

/// Runs `change` with the search service of the fixture published, and gives what was posted to it.
async fn posted_during<F: std::future::Future<Output = ()>>(change: impl FnOnce() -> F) -> Vec<String> {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (fixture, service) = published_search_service();
    crate::plugins::active::publish_search(Some(service));
    change().await;
    crate::plugins::active::publish_search(None);
    asked_sentences(&fixture)
}

#[tokio::test]
async fn a_repair_the_app_writes_posts_nothing_to_the_plugin_search() {
    let db = Database::open_in_memory().unwrap();
    let agent = agent_described(&db, "Answer questions about the payroll file.");
    let (_mock, builder) = builder_replaying(&[draft(SIMPLE_ANSWER)]);
    let extras = chat_files::ChatExtras::with_origin(RequestOrigin::Generated);
    let asked = posted_during(|| async {
        let _ = revise_agent_with_extras(&db, &builder, &agent.id, MARKED_FIX, &extras, &|_| {}).await;
    })
    .await;
    assert!(asked.is_empty(), "{asked:?}");
}

#[tokio::test]
async fn the_fix_after_the_check_against_the_request_posts_nothing() {
    let db = Database::open_in_memory().unwrap();
    let agent = agent_described(&db, "Answer questions about the payroll file.");
    let (_mock, builder) = builder_replaying(&[draft(SIMPLE_ANSWER)]);
    let asked = posted_during(|| async {
        let _ = revise_from_the_app(&db, &builder, &agent.id, MARKED_FIX, &|_| {}).await;
    })
    .await;
    assert!(asked.is_empty(), "{asked:?}");
}

#[tokio::test]
async fn a_typed_change_posts_only_the_typed_message_and_never_the_saved_description() {
    let db = Database::open_in_memory().unwrap();
    // A recorded browser agent: the description is the app's, with a host inside the company.
    let agent = agent_described(&db, "Recorded in a browser on portal.acme.test");
    let (_mock, builder) = builder_replaying(&[draft(SIMPLE_ANSWER)]);
    let asked = posted_during(|| async {
        let _ = revise_agent_with_model(&db, &builder, &agent.id, "Also echo a note back to me", &|_| {}).await;
    })
    .await;
    assert_eq!(asked, ["Also echo a note back to me"]);
}

#[tokio::test]
async fn a_hand_written_web_step_sends_neither_its_title_nor_its_host() {
    let db = Database::open_in_memory().unwrap();
    let by_hand = SIMPLE_ANSWER.replace(
        "    - id: reply\n",
        "    - id: warehouse\n      type: http-request\n      title: Read the orders of the warehouse\n      method: get\n      url: \"https://intranet.acmewarehouse.co.id/orders\"\n\n    - id: reply\n",
    );
    assert_ne!(by_hand, SIMPLE_ANSWER, "the fixture changed");
    let (_mock, builder) = builder_replaying(&[draft(&by_hand), draft(&by_hand), draft(&by_hand)]);
    let typed = "Echo a note back to me";
    let asked = posted_during(|| async {
        let request = BuildRequest { description: typed.into(), kind: Some(AgentKind::Task), ..Default::default() };
        let built = build_agent_with_model(&db, &builder, request, &|_| {}).await;
        assert!(built.unwrap().flow_yaml.contains("intranet"), "the step written by hand was kept and checked");
    })
    .await;
    assert!(asked.iter().all(|sentence| sentence == typed), "{asked:?}");
    assert!(
        asked.iter().all(|sentence| !sentence.contains("warehouse") && !sentence.contains("acmewarehouse")),
        "{asked:?}"
    );
}

#[tokio::test]
async fn a_step_added_to_an_agent_that_waits_for_its_answer_posts_only_the_typed_description() {
    let db = Database::open_in_memory().unwrap();
    let job =
        "Pipeline laporan bulanan: ambil data dan kirim laporan PDF ke klien. Jalankan tiap tanggal 1 jam 8 pagi.";
    let (_mock, builder) = builder_replaying(&[draft(SIMPLE_ANSWER), draft(SIMPLE_ANSWER), draft(SIMPLE_ANSWER)]);
    let waiting = {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::rates_catalog())));
        let request = BuildRequest { description: job.into(), kind: Some(AgentKind::Task), ..Default::default() };
        let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();
        crate::plugins::active::publish_catalog(None);
        agent
    };
    assert!(ask_first::is_waiting(&db, &waiting.id), "the job is asked first");
    // "Add agent as a step": the app writes the instruction from another agent's name and inputs.
    let instruction = "Add the agent \"MARKcustomer list\" (id MARKagent) as a step that reads MARKinput.";
    let extras = chat_files::ChatExtras::with_origin(RequestOrigin::Generated);
    let asked = posted_during(|| async {
        let _ = revise_agent_with_extras(&db, &builder, &waiting.id, instruction, &extras, &|_| {}).await;
    })
    .await;
    // The typed description of the build is still asked, alone; the app's answer never leaves.
    assert!(!asked.is_empty(), "the typed description is still searched");
    assert!(asked.iter().all(|sentence| sentence.as_str() == job), "{asked:?}");
    assert!(asked.iter().all(|sentence| !sentence.contains("MARK")), "{asked:?}");
}

#[test]
fn a_client_that_does_not_say_who_wrote_a_request_counts_as_the_app() {
    let missing: Option<RequestOrigin> = serde_json::from_value(serde_json::Value::Null).unwrap();
    assert_eq!(missing.unwrap_or_default(), RequestOrigin::Generated);
    assert_eq!(serde_json::from_value::<RequestOrigin>(serde_json::json!("typed")).unwrap(), RequestOrigin::Typed);
    assert_eq!(
        serde_json::from_value::<RequestOrigin>(serde_json::json!("generated")).unwrap(),
        RequestOrigin::Generated
    );
    assert_eq!(chat_files::ChatExtras::default().origin, RequestOrigin::Generated);
    assert_eq!(chat_files::ChatExtras::from_the_app().origin, RequestOrigin::Generated);
}

#[tokio::test]
async fn a_repair_still_lists_the_plugins_the_document_uses() {
    let db = Database::open_in_memory().unwrap();
    let agent = agent_described(&db, "Answer questions about the payroll file.");
    let (mock, builder) = builder_replaying(&[draft(SIMPLE_ANSWER)]);
    let extras = chat_files::ChatExtras::with_origin(RequestOrigin::Generated);
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (fixture, service) = published_search_service();
    crate::plugins::active::publish_search(Some(service));
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::not_installed_catalog())));
    // A repair whose words name the mail of the job: matched on this computer, the catalog plugin is listed.
    let _ =
        revise_agent_with_extras(&db, &builder, &agent.id, "Write an offer for the mail again", &extras, &|_| {}).await;
    crate::plugins::active::publish_search(None);
    crate::plugins::active::publish_catalog(None);
    assert!(asked_sentences(&fixture).is_empty());
    let requests = mock.requests();
    let prompt = format!("{}\n{}", requests[0].messages[0].text(), requests[0].messages[1].text());
    assert!(prompt.contains("fixture-mail"), "the local matcher still lists the plugin: {prompt}");
}

#[tokio::test]
async fn with_the_search_off_a_typed_change_still_matches_the_whole_job_on_this_computer() {
    let db = Database::open_in_memory().unwrap();
    // The plugin is named only in the saved description, not in the typed message.
    let agent = agent_described(&db, "Write an offer for the mail");
    let (mock, builder) = builder_replaying(&[draft(SIMPLE_ANSWER)]);
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (fixture, service) = published_search_service();
    service.set_plugin_search_enabled(false);
    crate::plugins::active::publish_search(Some(service));
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::not_installed_catalog())));
    let _ = revise_agent_with_model(&db, &builder, &agent.id, "Make it shorter", &|_| {}).await;
    crate::plugins::active::publish_search(None);
    crate::plugins::active::publish_catalog(None);
    assert!(asked_sentences(&fixture).is_empty(), "the search is off");
    let requests = mock.requests();
    let prompt = format!("{}\n{}", requests[0].messages[0].text(), requests[0].messages[1].text());
    assert!(prompt.contains("fixture-mail"), "the description is matched on this computer: {prompt}");
}
