//! Healing a failed run with the real engine, a stand-in for the model that proposes, and a
//! recording made by a real run.

use futures::future::BoxFuture;
use graphrt_heal::{Budget, Context, Edit, Proposal, ProposeError, Proposed, Proposer, Role};

use super::recording::recording_harness;
use super::*;
use crate::heal::case::{failure_of_run, Case};
use crate::heal::{mend, HealReport, Healing, Mended};

/// Always proposes the same edits.
struct FixedProposer(Vec<Edit>);

impl Proposer for FixedProposer {
    fn propose<'a>(&'a self, _context: &'a Context) -> BoxFuture<'a, Result<Proposed, ProposeError>> {
        let edits = self.0.clone();
        Box::pin(async move {
            Ok(Proposed {
                proposal: Proposal { explanation: "the price is a plain number now".into(), edits },
                tokens: 10,
            })
        })
    }
}

/// A price read from a field that the data does not have any more.
const PRICE_FLOW: &str = r#"version: "1"
name: price
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: amount, type: number, required: true }
    - id: format
      type: code
      code_language: javascript
      code: |
        function main({ amount }) {
          return { text: amount.value.toFixed(2) };
        }
      variables:
        - { variable: amount, value_selector: [start, amount] }
      outputs:
        text: { type: string }
    - id: end
      type: end
      outputs:
        - { variable: text, value_selector: [format, text] }
  edges:
    - { source: start, target: format }
    - { source: format, target: end }
"#;

#[tokio::test]
async fn a_failed_run_is_mended_with_an_edit_proved_against_its_recording() {
    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&[], &home);
    let agent = create_agent(&harness.db, PRICE_FLOW);
    let run = harness
        .runs
        .start_run_recorded(&agent.id, RunTrigger::Manual, json!({"amount": 5}), RecordingRequest::Record)
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let stored = harness.db.get_run(&run.id).unwrap();
    let failure = failure_of_run(&harness.db, &stored).unwrap().expect("a failed step");
    assert_eq!(failure.node_id, "format");

    let store = harness.runs.recordings().unwrap().clone();
    let healing = Healing {
        runs: &harness.runs,
        store: &store,
        agent: &agent,
        flow_yaml: &agent.flow_yaml,
        failed: Case { run_id: run.id.clone(), inputs: json!({"amount": 5}), role: Role::Failed },
        earlier: Vec::new(),
        secrets: Vec::new(),
        failure_from_events: Some(failure),
    };
    let fix = Edit { find: "amount.value.toFixed(2)".into(), replace: "amount.toFixed(2)".into() };
    let mended = mend(healing, &FixedProposer(vec![fix]), Budget::default()).await.unwrap();
    let Mended::Healed { failed, healed } = mended else { panic!("expected a proposal") };
    assert_eq!(failed.step, "format");
    assert!(healed.diff.contains("-          return { text: amount.value.toFixed(2) };"), "{}", healed.diff);
    assert!(healed.diff.contains("+          return { text: amount.toFixed(2) };"));
    assert_eq!(healed.changes.nodes, ["format"]);
    assert_eq!(healed.evidence.len(), 1);
}

#[tokio::test]
async fn an_edit_that_does_not_fix_the_failure_is_never_shown() {
    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&[], &home);
    let agent = create_agent(&harness.db, PRICE_FLOW);
    let run = harness
        .runs
        .start_run_recorded(&agent.id, RunTrigger::Manual, json!({"amount": 5}), RecordingRequest::Record)
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let store = harness.runs.recordings().unwrap().clone();
    let healing = Healing {
        runs: &harness.runs,
        store: &store,
        agent: &agent,
        flow_yaml: &agent.flow_yaml,
        failed: Case { run_id: run.id.clone(), inputs: json!({"amount": 5}), role: Role::Failed },
        earlier: Vec::new(),
        secrets: Vec::new(),
        failure_from_events: None,
    };
    // Still reads a field that is not there.
    let not_a_fix = Edit { find: "toFixed(2)".into(), replace: "toFixed(1)".into() };
    let mended =
        mend(healing, &FixedProposer(vec![not_a_fix]), Budget { max_rounds: 2, max_tokens: 1000 }).await.unwrap();
    assert!(matches!(mended, Mended::Report(HealReport::GaveUp { tried: 2, .. })));
}
