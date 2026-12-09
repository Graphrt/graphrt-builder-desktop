//! The loop the builder's worked example teaches (`fixtures/flows/outreach_loop.yaml`), run for
//! real: a number bounded by a `code` step, a list filtered by `list-operator`, a message the
//! person changes in the approval, one status per item and a report that is counted, with one
//! model call per message and none for the report. The two `http-request` steps of the example
//! are stood in for (a start input for the search, a template for the send).

use super::*;

const OUTREACH: &str = r#"
version: "1"
name: outreach-loop
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: places, type: json, required: true }
        - { variable: max_cafes, type: number, required: false, default: 10 }
    - id: limit
      type: code
      code_language: javascript
      variables:
        - { variable: asked, value_selector: [start, max_cafes] }
      code: |
        function main({ asked }) {
          const wanted = Math.round(Number(asked) || 10);
          return { count: Math.min(20, Math.max(1, wanted)) };
        }
      outputs:
        count: { type: number }
    - id: with_phone
      type: list-operator
      variable: [start, places]
      filter_by: { enabled: true, conditions: [{ key: phone, comparison_operator: not empty }] }
    - id: each_cafe
      type: iteration
      iterator_selector: [with_phone, result]
      output_selector: [item_status, output]
      is_parallel: false
      error_handle_mode: continue-on-error
    - { id: each_cafe_start, type: iteration-start, parent: each_cafe }
    - id: draft_message
      type: llm
      parent: each_cafe
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "What is known about the cafe: {{#each_cafe.item#}}" }
    - id: approve_message
      type: human-input
      parent: each_cafe
      prompt: "Send this message to {{#each_cafe.item.name#}}? You can change it first."
      form:
        fields:
          - { name: message, label: Message, type: paragraph, required: false, default: "{{#draft_message.text#}}" }
      actions:
        - { id: send, title: Send, outcome: approve }
        - { id: skip, title: Skip, outcome: reject }
    - id: send_message
      type: template-transform
      parent: each_cafe
      template: "to {{ phone }}: {{ text }}"
      variables:
        - { variable: phone, value_selector: [each_cafe, item, phone] }
        - { variable: text, value_selector: [approve_message, message] }
    - id: mark_sent
      type: template-transform
      parent: each_cafe
      template: "sent"
      variables: [{ variable: sent, value_selector: [send_message, output] }]
    - id: mark_skipped
      type: template-transform
      parent: each_cafe
      template: "skipped"
      variables: []
    - id: item_status
      type: variable-aggregator
      parent: each_cafe
      variables:
        - [mark_sent, output]
        - [mark_skipped, output]
    - id: count_results
      type: code
      code_language: javascript
      variables:
        - { variable: found, value_selector: [start, places] }
        - { variable: cafes, value_selector: [with_phone, result] }
        - { variable: statuses, value_selector: [each_cafe, output] }
      code: |
        function main({ found, cafes, statuses }) {
          const items = (cafes || []).map((cafe, index) => ({
            name: cafe.name,
            phone: cafe.phone,
            status: (statuses || [])[index] || "failed",
          }));
          const count = (status) => items.filter((item) => item.status === status).length;
          return {
            items,
            places_found: (found || []).length,
            without_phone: (found || []).length - items.length,
            messages_sent: count("sent"),
            messages_skipped: count("skipped"),
            messages_failed: count("failed"),
          };
        }
      outputs:
        items: { type: any }
        places_found: { type: number }
        without_phone: { type: number }
        messages_sent: { type: number }
        messages_skipped: { type: number }
        messages_failed: { type: number }
    - id: end
      type: end
      outputs:
        - { variable: limit, value_selector: [limit, count] }
        - { variable: items, value_selector: [count_results, items] }
        - { variable: places_found, value_selector: [count_results, places_found] }
        - { variable: without_phone, value_selector: [count_results, without_phone] }
        - { variable: messages_sent, value_selector: [count_results, messages_sent] }
        - { variable: messages_skipped, value_selector: [count_results, messages_skipped] }
        - { variable: messages_failed, value_selector: [count_results, messages_failed] }
  edges:
    - { source: start, target: limit }
    - { source: limit, target: with_phone }
    - { source: with_phone, target: each_cafe }
    - { source: each_cafe_start, target: draft_message }
    - { source: draft_message, target: approve_message }
    - { source: approve_message, target: send_message, handle: send }
    - { source: approve_message, target: mark_skipped, handle: skip }
    - { source: send_message, target: mark_sent }
    - { source: mark_sent, target: item_status }
    - { source: mark_skipped, target: item_status }
    - { source: each_cafe, target: count_results }
    - { source: count_results, target: end }
"#;

/// The key the paused question is answered under.
fn pending_key(harness: &Harness, run_id: &str) -> String {
    let reasons = harness.db.get_run(run_id).unwrap().pause_reasons.unwrap();
    reasons[0]["resume_key"].as_str().or(reasons[0]["node_id"].as_str()).unwrap().to_owned()
}

#[tokio::test]
async fn a_bounded_filtered_loop_sends_the_changed_message_and_counts_every_item() {
    let harness = harness_with_answers(&["Hello Kopi Satu!", "Hello Kopi Tiga!"]);
    let agent = create_agent(&harness.db, OUTREACH);
    let places = json!([
        { "name": "Kopi Satu", "phone": "+62811", "rating": 4.6 },
        { "name": "Kopi Dua", "phone": "" },
        { "name": "Kopi Tiga", "phone": "+62813", "rating": 3.9 },
    ]);

    let run = harness
        .runs
        .start_run(&agent.id, RunTrigger::Manual, json!({ "places": places, "max_cafes": 50 }))
        .await
        .unwrap();
    wait_for_status_count(&harness.sink, &run.id, RunStatus::Paused, 1).await;
    // The person changes the first message, then sends it.
    let key = pending_key(&harness, &run.id);
    let answer = json!({ key: { "action": "send", "values": { "message": "Edited hello for Kopi Satu" } } });
    harness.runs.resume_run(&run.id, answer).await.unwrap();
    wait_for_status_count(&harness.sink, &run.id, RunStatus::Paused, 2).await;
    // The second cafe with a phone is skipped.
    let key = pending_key(&harness, &run.id);
    harness.runs.resume_run(&run.id, json!({ key: { "action": "skip" } })).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    assert_eq!(outputs["limit"], json!(20), "50 is bounded to 20 by the code step: {outputs}");
    assert_eq!(
        outputs["items"],
        json!([
            { "name": "Kopi Satu", "phone": "+62811", "status": "sent" },
            { "name": "Kopi Tiga", "phone": "+62813", "status": "skipped" },
        ])
    );
    assert_eq!(
        (&outputs["places_found"], &outputs["without_phone"], &outputs["messages_sent"]),
        (&json!(3), &json!(1), &json!(1)),
        "{outputs}"
    );
    assert_eq!((&outputs["messages_skipped"], &outputs["messages_failed"]), (&json!(1), &json!(0)), "{outputs}");
    // What was sent is the text the person changed, not the model's draft.
    let events = serde_json::to_string(
        &harness.db.list_run_events(&run.id).unwrap().iter().map(|r| &r.event).collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(events.contains("to +62811: Edited hello for Kopi Satu"), "the changed text is what goes out");
    assert!(!events.contains("to +62813"), "the skipped cafe was not sent to");
}
