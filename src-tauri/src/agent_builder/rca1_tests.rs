//! Item 378's root-cause proposal 1: everything the static checks find goes back in one message.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::{validate_draft, BuilderModel, DraftTrust};
use crate::credentials::{ModelChoice, ModelProvider};
use crate::flow::TrustedHosts;

fn builder() -> BuilderModel {
    BuilderModel {
        model: Arc::new(MockModel::new(Vec::new())),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    }
}

/// A draft that is wrong at three levels, which used to cost one model call each: a model of a provider that is not set
/// up, a plugin step with a field it does not have, a request that sends with no approval before it.
const THREE_LEVELS: &str = r#"version: "1"
name: three-levels
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: topic, type: text-input, label: Topic }] }
    - id: write
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template: [{ role: user, text: "Write about {{#start.topic#}}" }]
    - id: out
      type: excel-csv.write
      sheets: {}
    - id: send
      type: http-request
      method: post
      url: https://hooks.example.com/notify
      body:
        type: json
        data: '{"text": "{{#write.text#}}"}'
    - { id: end, type: end, outputs: [] }
  edges:
    - { source: start, target: write }
    - { source: write, target: out }
    - { source: out, target: send }
    - { source: send, target: end }
"#;

#[tokio::test]
async fn a_draft_wrong_at_three_levels_is_sent_back_with_all_three() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    let trusted = TrustedHosts::default();
    let trust = DraftTrust {
        trusted_hosts: &trusted,
        proposed_hosts: &[],
        agents: &[],
        columns: &[],
        files: &[],
        request: "write a note and send it",
        asks_email_account: true,
    };
    let problem = validate_draft(THREE_LEVELS, &builder(), &trust);
    crate::plugins::active::publish_catalog(None);

    let problem = problem.expect_err("the draft is wrong");
    assert!(problem.contains("openai"), "the provider that is not set up: {problem}");
    assert!(problem.contains("missing required config field `rows`"), "the plugin step's field: {problem}");
    assert!(problem.contains("`excel-csv.write` has fields (* required): rows* (array)"), "its contract: {problem}");
    assert!(problem.contains("send data without asking the user first"), "the missing approval: {problem}");
    // The step's field problem is said once, by the check of the fields (with the step's contract), not again by the compiler.
    assert_eq!(problem.matches("missing required config field `rows`").count(), 1, "{problem}");
    assert!(problem.matches(". Also: ").count() >= 2, "{problem}");
}
