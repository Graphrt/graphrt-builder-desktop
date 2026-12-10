//! Stage 2 of item 370 in the builder's draft loop, with a scripted model: a change sent as a patch of steps, the
//! repair rounds that stop when the same problem comes back, and the build's cost limit that keeps the last draft.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;
use crate::storage::models::{AgentKind, NewAgent};

const APPROVAL_LOOP: &str = include_str!("../../fixtures/flows/approval_loop.yaml");
const INVALID_REFERENCE: &str = include_str!("../../fixtures/flows/invalid_reference.yaml");

fn builder_replaying(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    };
    (mock, builder)
}

fn fenced(yaml: &str) -> String {
    format!("Agent name: Broken\n```yaml\n{yaml}```\n")
}

/// A chat change answered with only the step it changes: the step is replaced by id, every other step stays.
#[tokio::test]
async fn a_change_sent_as_a_patch_replaces_only_its_step() {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Cafe offers".into(),
            kind: AgentKind::Task,
            description: "Send cafes an offer on WhatsApp after I approve each message.".into(),
            flow_yaml: APPROVAL_LOOP.into(),
        })
        .unwrap();
    let patch = r#"I made the message shorter.
```yaml
replace_steps:
  - id: draft_message
    type: llm
    title: Write a short message
    parent: each_cafe
    model:
      provider: anthropic
      name: claude-haiku-4-5
      completion_params: { temperature: 0.7, max_tokens: 300 }
    prompt_template:
      - role: system
        text: "You write short, friendly WhatsApp messages to small businesses. No more than 40 words."
      - role: user
        text: "Write a message to {{#each_cafe.item.name#}} ({{#each_cafe.item.address#}}) presenting this offer: {{#start.offer#}}"
```"#;
    let (mock, builder) = builder_replaying(vec![patch.to_owned()]);
    let revision =
        revise_agent_with_model(&db, &builder, &agent.id, "Make the message at most 40 words", &|_| {}).await.unwrap();
    assert_eq!(mock.requests().len(), 1, "one call: the patch applied and passed the checks");
    assert!(revision.agent.flow_yaml.contains("40 words"), "{}", revision.agent.flow_yaml);
    assert!(revision.agent.flow_yaml.contains("Send the WhatsApp message"), "the other steps stay");
    assert_eq!(revision.changed_step_ids, ["draft_message"]);
}

/// A patch naming a step that is not there goes back as the problem of the round, and the change asks again.
#[tokio::test]
async fn a_patch_that_does_not_apply_is_sent_back() {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Cafe offers".into(),
            kind: AgentKind::Task,
            description: "Send cafes an offer on WhatsApp after I approve each message.".into(),
            flow_yaml: APPROVAL_LOOP.into(),
        })
        .unwrap();
    let wrong = "```yaml\nremove_steps: [no_such_step]\n```".to_owned();
    let (mock, builder) = builder_replaying(vec![wrong.clone(), wrong.clone(), wrong]);
    let error = revise_agent_with_model(&db, &builder, &agent.id, "Drop the extra step", &|_| {}).await.unwrap_err();
    assert!(matches!(error, AppError::DraftNotValid { .. }), "{error:?}");
    let requests = mock.requests();
    let repair = format!("{:?}", requests[1].messages.last().unwrap());
    assert!(repair.contains("no_such_step"), "the problem names the step: {repair}");
    assert!(repair.contains("replace_steps"), "a repair of a change offers a patch: {repair}");
}

/// Round 30's p1 spent six repair rounds on one problem. With example files (seven rounds allowed) the rounds now stop
/// when the same problem comes back after the targeted round: three calls, not eight.
#[tokio::test]
async fn the_same_problem_back_twice_stops_the_repair_rounds() {
    let db = Database::open_in_memory().unwrap();
    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("sales.csv");
    std::fs::write(&csv, "Country,GMV\nID,10\nPH,3\n").unwrap();
    let replies = vec![fenced(INVALID_REFERENCE); 8];
    let (mock, builder) = builder_replaying(replies);
    let request = BuildRequest {
        description: "Answer questions about our sales".into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };
    let error = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap_err();
    assert!(matches!(error, AppError::DraftNotValid { .. }), "{error:?}");
    // The first draft, one repair, the targeted repair, then the account of the failure.
    let calls = mock.requests().len();
    assert!(calls <= 4, "{calls} calls");
}

/// A repair round that would pass the build's limit is not started: the build keeps its last draft and says why.
#[tokio::test]
async fn the_cost_limit_keeps_the_last_draft() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(vec![fenced(INVALID_REFERENCE); 3]);
    let meter = build_spend::Meter::with_limits(1, 0);
    let request = BuildRequest { description: "Answer questions about our menu".into(), ..Default::default() };
    let built = build_spend::metered(meter.clone(), build_agent_with_model(&db, &builder, request, &|_| {})).await;
    let agent = built.expect("the last draft is kept");
    assert_eq!(mock.requests().len(), 1, "no repair round was paid");
    assert!(meter.limit_reached());
    let chat = format!("{:?}", db.list_builder_messages(&agent.id).unwrap());
    assert!(chat.contains("cost limit"), "{chat}");
}
