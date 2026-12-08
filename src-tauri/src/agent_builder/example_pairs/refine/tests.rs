use std::cell::RefCell;

use super::*;
use crate::agent_builder::example_pairs::facts::Facts;

const EXPECTED: &str = "Region,Orders,Revenue\nNorth,1520,\"1,234,567\"\nTotal,2500,\"2,079,567\"\n";

fn result(text: &str) -> RunResult {
    RunResult {
        produced: vec![Facts::from_text("out.csv", text)],
        model_calls: 2,
        flow_yaml: "steps: []".into(),
        not_run: None,
    }
}

fn expected() -> Vec<Facts> {
    vec![Facts::from_text("e.csv", EXPECTED)]
}

/// Runs the loop on a scripted agent: the n-th run gives `runs[n]`, every fix works.
async fn script(runs: Vec<RunResult>, limits: Limits, fixes: bool) -> (Outcome, Vec<String>) {
    let queue = RefCell::new(runs.into_iter());
    let requests = RefCell::new(Vec::new());
    let outcome = refine(
        &expected(),
        Language::English,
        limits,
        || {
            let next = queue.borrow_mut().next().unwrap_or_default();
            async move { next }
        },
        |request| {
            requests.borrow_mut().push(request);
            let version = i64::try_from(requests.borrow().len()).unwrap_or(0);
            async move { fixes.then(|| Fixed { summary: format!("fix {version}"), previous_version: version }) }
        },
    )
    .await;
    (outcome, requests.into_inner())
}

#[tokio::test]
async fn a_result_that_matches_at_once_costs_one_run_and_no_builder_call() {
    let (outcome, requests) = script(vec![result(EXPECTED)], Limits::default(), true).await;
    assert_eq!(outcome.stop, Stop::Matched);
    assert_eq!((outcome.run_calls, outcome.builder_calls, requests.len()), (2, 0, 0));
}

#[tokio::test]
async fn the_builder_is_asked_with_the_gaps_until_the_result_matches() {
    let first = "Region,Orders\nNorth,1520\nTotal,2500\n";
    let second = "Region,Orders,Revenue\nNorth,1520,\"1,234,567\"\nTotal,2500,\"2,000,000\"\n";
    let (outcome, requests) =
        script(vec![result(first), result(second), result(EXPECTED)], Limits::default(), true).await;
    assert_eq!(outcome.stop, Stop::Matched);
    assert_eq!(outcome.fixes, ["fix 1", "fix 2"]);
    assert_eq!(outcome.rounds.iter().map(|round| round.percent).collect::<Vec<_>>(), [57, 85, 100]);
    assert!(
        requests[0].contains("columns missing from the result") && requests[0].contains("Revenue"),
        "{}",
        requests[0]
    );
    assert!(requests[1].contains("2,079,567"), "{}", requests[1]);
    assert_eq!((outcome.run_calls, outcome.builder_calls), (6, 2));
}

#[tokio::test]
async fn the_fixes_allowed_are_the_limit() {
    let wrong = result("Region\nNorth\n");
    let runs = vec![wrong.clone(), wrong.clone(), wrong.clone(), wrong];
    let (outcome, requests) = script(runs, Limits { max_fixes: 2, max_model_calls: 100 }, true).await;
    assert_eq!(outcome.stop, Stop::OutOfFixes);
    assert_eq!(requests.len(), 2);
    assert!(!outcome.report.passed());
}

#[tokio::test]
async fn the_model_call_budget_stops_the_loop_before_another_fix() {
    let wrong = result("Region\nNorth\n");
    let (outcome, requests) =
        script(vec![wrong.clone(), wrong.clone(), wrong], Limits { max_fixes: 5, max_model_calls: 3 }, true).await;
    assert_eq!(outcome.stop, Stop::OutOfBudget);
    assert_eq!(requests.len(), 1, "run 2 + fix 1 = 3 calls");
}

#[tokio::test]
async fn a_fix_that_changed_nothing_ends_the_loop() {
    let (outcome, requests) = script(vec![result("Region\nNorth\n")], Limits::default(), false).await;
    assert_eq!(outcome.stop, Stop::NoChange);
    assert_eq!(requests.len(), 1);
}

#[tokio::test]
async fn a_fix_that_makes_it_worse_keeps_the_better_version() {
    let better = result("Region,Orders,Revenue\nNorth,1520,\"1,234,567\"\n");
    let worse = result("Region\nNorth\n");
    let (outcome, _) = script(vec![better, worse], Limits::default(), true).await;
    assert_eq!(outcome.stop, Stop::Worse);
    assert_eq!(outcome.restore, Some(1), "back to the version before the fix");
    assert!(outcome.report.percent() > outcome.rounds[1].percent, "the report is the better one");
}

#[tokio::test]
async fn an_agent_that_cannot_run_ends_the_loop_with_the_reason() {
    let stuck = RunResult { not_run: Some("a key is missing".into()), ..RunResult::default() };
    let (outcome, requests) = script(vec![stuck], Limits::default(), true).await;
    assert_eq!(outcome.stop, Stop::NotRun("a key is missing".into()));
    assert!(requests.is_empty());
}

#[tokio::test]
async fn a_workflow_that_holds_the_answer_does_not_pass() {
    let mut cheat = result(EXPECTED);
    cheat.flow_yaml = "prompt: say total 2,079,567".into();
    let (outcome, requests) = script(vec![cheat, result(EXPECTED)], Limits::default(), true).await;
    assert_eq!(outcome.stop, Stop::Matched);
    assert_eq!(requests.len(), 1, "the first run was a gap of its own");
    assert!(requests[0].contains("written into the agent's steps"));
}
