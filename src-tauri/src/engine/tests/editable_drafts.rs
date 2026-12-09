//! An approval that shows drafts lets the person edit them, and the edit is what the run
//! outputs (`agent_builder::drafts`), against a real graphrt run and a mock model.

use super::*;
use crate::agent_builder::make_drafts_editable;

/// What the builder wrote for "draft a change log and a post, stop for me to edit and approve":
/// the drafts are in the question's prompt, its only field is a note, and `end` reads the model's text.
const AS_WRITTEN: &str = r#"
version: "1"
name: release-drafts
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: notes, type: text-input, required: true } ] }
    - id: draft_change_log
      type: llm
      title: Write the change log
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template: [ { role: user, text: "Change log for {{#start.notes#}}" } ]
    - id: draft_social_post
      type: llm
      title: Write the post
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template: [ { role: user, text: "Post for {{#start.notes#}}" } ]
    - id: show_drafts
      type: human-input
      title: Show the drafts
      prompt: "Here are the drafts:\n\n**Change log:**\n{{#draft_change_log.text#}}\n\n**Post:**\n{{#draft_social_post.text#}}\n\nEdit or approve?"
      form:
        fields:
          - { name: edit_note, label: Note, type: text, required: false }
      actions:
        - { id: approve, title: Approve }
    - id: end
      type: end
      outputs:
        - { variable: change_log, value_selector: [draft_change_log, text] }
        - { variable: social_post, value_selector: [draft_social_post, text] }
  edges:
    - { source: start, target: draft_change_log }
    - { source: draft_change_log, target: draft_social_post }
    - { source: draft_social_post, target: show_drafts }
    - { source: show_drafts, target: end, handle: approve }
"#;

/// Runs the flow to its question, answers it with `values`, and returns the run's outputs.
async fn outputs_after_answering(flow_yaml: &str, values: serde_json::Value) -> serde_json::Value {
    let harness = harness_with_answers(&["Original change log", "Original post"]);
    let agent = create_agent(&harness.db, flow_yaml);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"notes": "v1"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Paused).await;
    harness.runs.resume_run(&run.id, json!({"show_drafts": {"action": "approve", "values": values}})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    harness.db.get_run(&run.id).unwrap().outputs.unwrap()
}

#[tokio::test]
async fn as_written_the_note_never_reaches_the_result() {
    // The reason for the fix: the person can only type a note, and the result stays the model's text.
    let outputs = outputs_after_answering(AS_WRITTEN, json!({"edit_note": "Shorter please"})).await;
    assert_eq!(outputs, json!({"change_log": "Original change log", "social_post": "Original post"}));
}

#[tokio::test]
async fn an_edited_draft_is_what_the_run_outputs() {
    let editable = make_drafts_editable(AS_WRITTEN.to_owned());
    let outputs = outputs_after_answering(
        &editable,
        json!({"draft_change_log": "Edited change log", "draft_social_post": "Original post"}),
    )
    .await;
    assert_eq!(outputs, json!({"change_log": "Edited change log", "social_post": "Original post"}));
}

#[tokio::test]
async fn approving_without_touching_a_draft_keeps_the_models_text() {
    let editable = make_drafts_editable(AS_WRITTEN.to_owned());
    let harness = harness_with_answers(&["Original change log", "Original post"]);
    let agent = create_agent(&harness.db, &editable);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"notes": "v1"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Paused).await;
    // The question offers each draft as the field's default, as the review page shows it.
    let reasons = harness.db.get_run(&run.id).unwrap().pause_reasons.unwrap();
    let fields = reasons[0]["data"]["fields"].as_array().unwrap().clone();
    let default_of = |name: &str| fields.iter().find(|field| field["name"] == name).unwrap()["default"].clone();
    assert_eq!(default_of("draft_change_log"), "Original change log");
    assert_eq!(default_of("draft_social_post"), "Original post");
    harness
        .runs
        .resume_run(
            &run.id,
            json!({"show_drafts": {"action": "approve", "values": {
                "draft_change_log": default_of("draft_change_log"), "draft_social_post": default_of("draft_social_post")}}}),
        )
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    assert_eq!(
        harness.db.get_run(&run.id).unwrap().outputs.unwrap(),
        json!({"change_log": "Original change log", "social_post": "Original post"})
    );
}
