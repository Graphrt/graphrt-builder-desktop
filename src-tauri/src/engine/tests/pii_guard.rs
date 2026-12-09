//! The `pii_guard` the builder puts on model steps stops a run before the model is called.

use super::*;

const GUARDED: &str = r#"version: "1"
name: reply
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: message, type: paragraph, required: true }
    - id: draft
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      pii_guard: block
      prompt_template:
        - { role: user, text: "Reply to: {{#start.message#}}" }
    - id: end
      type: end
      outputs:
        - { variable: reply, value_selector: [draft, text] }
  edges:
    - { source: start, target: draft }
    - { source: draft, target: end }
"#;

#[tokio::test]
async fn a_guarded_step_stops_on_an_email_and_calls_no_model() {
    // The model has no answer: a call would fail with another error than `pii_detected`.
    let harness = harness_with_answers(&[]);
    let agent = create_agent(&harness.db, GUARDED);
    let run = harness
        .runs
        .start_run(&agent.id, RunTrigger::Manual, json!({"message": "Mail me at budi@contoh.test"}))
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let failed = harness.db.get_run(&run.id).unwrap();
    assert_eq!(failed.error_type.as_deref(), Some("pii_detected"), "{failed:?}");
    // What was found is named by type and place, never by value.
    let message = failed.error_message.unwrap_or_default();
    assert!(message.contains("email") && !message.contains("budi@contoh.test"), "{message}");
}

#[tokio::test]
async fn a_guarded_step_lets_a_message_without_personal_data_through() {
    let harness = harness_with_answers(&["Thanks, we will look into it."]);
    let agent = create_agent(&harness.db, GUARDED);
    let run =
        harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"message": "My order is late"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
}

/// Round 21: a float printed with its rounding noise (`0.08960000000000001`, 17 digits) passes the Luhn check and
/// stopped every report agent on "1 card". Numbers of a report are not a card; a real card number still is.
#[tokio::test]
async fn a_float_with_rounding_noise_is_not_a_card_but_a_card_still_stops_the_run() {
    let harness = harness_with_answers(&["Share of CRM traffic is steady."]);
    let agent = create_agent(&harness.db, GUARDED);
    let run = harness
        .runs
        .start_run(&agent.id, RunTrigger::Manual, json!({"message": "{\"% CRM of All Traffic\": 0.08960000000000001}"}))
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let harness = harness_with_answers(&[]);
    let agent = create_agent(&harness.db, GUARDED);
    let run = harness
        .runs
        .start_run(&agent.id, RunTrigger::Manual, json!({"message": "share 0.0896 and card 4111 1111 1111 1111"}))
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let failed = harness.db.get_run(&run.id).unwrap();
    assert_eq!(failed.error_type.as_deref(), Some("pii_detected"), "{failed:?}");
    assert!(failed.error_message.unwrap_or_default().contains("1 card"));
}
