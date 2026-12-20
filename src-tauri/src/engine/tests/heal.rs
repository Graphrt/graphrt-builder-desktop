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
        failed: Case { run_id: run.id.clone(), inputs: json!({"amount": 5}), files_chosen: false, role: Role::Failed },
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
        failed: Case { run_id: run.id.clone(), inputs: json!({"amount": 5}), files_chosen: false, role: Role::Failed },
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

const FILE_FLOW: &str = r#"version: "1"
name: invoice
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: invoice, type: file, required: true, label: Invoice }
    - id: end
      type: end
      outputs:
        - { variable: invoice, value_selector: [start, invoice] }
  edges:
    - { source: start, target: end }
"#;

#[tokio::test]
async fn a_replay_attaches_the_files_the_user_chose_and_never_paths_from_other_callers() {
    use crate::recordings::instrument::RecordingPlan;

    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&[], &home);
    let agent = create_agent(&harness.db, FILE_FLOW);
    let invoice = home.path().join("Invoice.pdf");
    std::fs::write(&invoice, b"%PDF-1.4").unwrap();
    let inputs = json!({ "invoice": invoice });

    // Chosen in the app and recorded: the replay gets the file again and finishes.
    let chosen = harness
        .runs
        .start_run_recorded(&agent.id, RunTrigger::Test, inputs.clone(), RecordingRequest::Record)
        .await
        .unwrap();
    wait_for_status(&harness.sink, &chosen.id, RunStatus::Succeeded).await;
    assert!(crate::engine::files_were_chosen(&harness.db, &chosen.id, &agent.flow_yaml).unwrap());
    let store = harness.runs.recordings().unwrap().clone();
    let replay = |files_chosen: bool| {
        let plan = RecordingPlan::new(store.begin_replay(&chosen.id, Vec::new()).unwrap());
        let runs = &harness.runs;
        let (agent, inputs) = (&agent, inputs.clone());
        async move { runs.observe_flow(agent, &agent.flow_yaml, inputs, files_chosen, &plan).await.unwrap() }
    };
    assert!(replay(true).await.succeeded, "the chosen file is a file again");
    // Without it the path is text, which a file input refuses: what the replay did before.
    assert!(!replay(false).await.succeeded);

    // The same path from a schedule is refused at the start step, so it never counts as chosen.
    let scheduled = harness.runs.start_run(&agent.id, RunTrigger::Schedule, inputs).await.unwrap();
    wait_for_status(&harness.sink, &scheduled.id, RunStatus::Failed).await;
    assert!(!crate::engine::files_were_chosen(&harness.db, &scheduled.id, &agent.flow_yaml).unwrap());
    // A flow without a file input has nothing to attach.
    assert!(!crate::engine::files_were_chosen(&harness.db, &chosen.id, PRICE_FLOW).unwrap());
}

/// Phase 4 of the agent harness audit: a change of an agent is checked against the runs it already made. The recording of
/// a good run is played again with the changed document, without calling anything.
#[tokio::test]
async fn a_change_is_checked_against_the_recorded_runs_of_the_agent() {
    use crate::agent_builder::brief_check::recorded_runs::{check_recorded_runs, ReplayOutcome};
    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&[], &home);
    let working = PRICE_FLOW.replace("amount.value.toFixed(2)", "amount.toFixed(2)");
    let agent = create_agent(&harness.db, &working);
    // No recorded run yet: nothing to check.
    assert!(check_recorded_runs(&harness.runs, &harness.db, &agent).await.unwrap().is_empty());
    let run = harness
        .runs
        .start_run_recorded(&agent.id, RunTrigger::Manual, json!({"amount": 5}), RecordingRequest::Record)
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    // A change that keeps the step right: the recorded run still finishes.
    let renamed =
        harness.db.update_agent_flow(&agent.id, &working.replace("name: price", "name: price-2"), "rename").unwrap();
    let checks = check_recorded_runs(&harness.runs, &harness.db, &renamed).await.unwrap();
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].run_id, run.id);
    assert_eq!(checks[0].outcome, ReplayOutcome::Finished);

    // A change that breaks the code step: the same recorded run now fails there.
    let broken = harness.db.update_agent_flow(&agent.id, PRICE_FLOW, "read the value field").unwrap();
    let checks = check_recorded_runs(&harness.runs, &harness.db, &broken).await.unwrap();
    assert!(matches!(&checks[0].outcome, ReplayOutcome::Failed { step, .. } if step == "format"), "{checks:?}");
}
