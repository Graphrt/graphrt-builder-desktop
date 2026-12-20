//! The check against the request with no real model: the checklist and the judge are scripted replies, the run is a
//! made result shaped like round 30's p2 deck (its failures N27, N32, N34, the campaign slide and N28), and the fix
//! is a version saved by hand. No cell of the person's data is in these fixtures.

use std::sync::{Arc, Mutex};

use graphrt_llm::mock::MockModel;

use super::checklist::{self, Check, Checklist, Item};
use super::config::{self, BriefCheckConfig};
use super::evidence::{self, Evidence, Piece};
use super::program::{self, Known, RunEnd, Verdict};
use super::rounds::{self, Checked, FixOutcome, Fixed, Stop};
use super::run::{self, RunOutcome};
use super::{check_agent, rupiah, Setup};
use crate::agent_builder::build_spend::{self, Meter, Tokens};
use crate::agent_builder::file_structure::{DeckFacts, ExampleFileInfo, SlideFacts, ValueColumn, ValueColumnKind};
use crate::agent_builder::{BuildProgress, BuildStage};
use crate::storage::models::{AgentKind, NewAgent};
use crate::storage::Database;

const P2_GOLDEN: &str = include_str!("fixtures/p2-golden-checklist.json");
const P1_GOLDEN: &str = include_str!("fixtures/p1-golden-checklist.json");
const P2_AGENT: &str = include_str!("../round29_fixtures/p2-agent.yaml");
const COUNTRIES: [&str; 5] = ["Indonesia", "Philippines", "Malaysia", "Singapore", "Vietnam"];

fn golden(text: &str) -> Checklist {
    serde_json::from_str(text).unwrap()
}

fn slide(number: usize, title: &str, texts: &[&str]) -> SlideFacts {
    SlideFacts {
        number,
        title: Some(title.to_owned()),
        texts: std::iter::once(title).chain(texts.iter().copied()).map(str::to_owned).collect(),
        tables: Vec::new(),
    }
}

/// Last month's deck, as the person gave it.
fn template() -> DeckFacts {
    DeckFacts {
        slides: vec![
            slide(1, "Summary", &["September: GMV USD 4.1M, up 3% on August"]),
            slide(2, "Campaign Indonesia", &["September campaigns: Payday Sale, 9.9"]),
            slide(3, "Markets", &["Indonesia led the month."]),
        ],
    }
}

fn example_files() -> Vec<ExampleFileInfo> {
    vec![
        ExampleFileInfo {
            name: "aurora-mbr-2026-09.pptx".into(),
            deck_facts: Some(template()),
            ..ExampleFileInfo::default()
        },
        ExampleFileInfo {
            name: "raw-transactions.csv".into(),
            value_columns: vec![ValueColumn {
                column: "Country".into(),
                kind: ValueColumnKind::Market,
                values: COUNTRIES.iter().map(|country| (*country).to_owned()).collect(),
            }],
            ..ExampleFileInfo::default()
        },
    ]
}

/// Round 30 p2 as it reached the person: the Summary and the campaign slide left at September, Malaysia and Vietnam
/// without a paragraph, a sale of USD 0 where the rate was missing, and the words of the prompt in the deck.
fn round30_deck() -> Evidence {
    Evidence {
        texts: Vec::new(),
        decks: vec![(
            "aurora-mbr-2026-10.pptx".into(),
            DeckFacts {
                slides: vec![
                    slide(1, "Summary", &["September: GMV USD 4.1M, up 3% on August"]),
                    slide(2, "Campaign Indonesia", &["September campaigns: Payday Sale, 9.9"]),
                    slide(
                        3,
                        "Markets",
                        &[
                            "Indonesia: GMV USD 1.9M, up 5%.",
                            "Philippines: CRM sales of USD 0 this month.",
                            "Singapore: from the facts list, GMV held steady.",
                        ],
                    ),
                ],
            },
        )],
        files: vec!["aurora-mbr-2026-10.pptx".into()],
    }
}

/// The same deck once fixed.
fn fixed_deck() -> Evidence {
    Evidence {
        texts: Vec::new(),
        decks: vec![(
            "aurora-mbr-2026-10.pptx".into(),
            DeckFacts {
                slides: vec![
                    slide(1, "Summary", &["October: GMV USD 4.4M, up 7% on September"]),
                    slide(2, "Campaign Indonesia", &["October campaigns: 10.10, Halloween"]),
                    slide(
                        3,
                        "Markets",
                        &[
                            "Indonesia: GMV USD 1.9M, up 5%.",
                            "Philippines: CRM sales not available (no rate given).",
                            "Malaysia: GMV USD 0.6M, up 2%.",
                            "Singapore: GMV held steady at USD 0.8M.",
                            "Vietnam: GMV USD 0.4M, up 9%.",
                        ],
                    ),
                ],
            },
        )],
        files: vec!["aurora-mbr-2026-10.pptx".into()],
    }
}

fn verdicts_of(checklist: &Checklist, end: &RunEnd, result: &Evidence) -> Vec<Verdict> {
    let files = example_files();
    let known = Known { files: &files, item_scopes: &Default::default(), money_ceilings: &Default::default() };
    checklist.items.iter().filter_map(|item| program::check(item, end, result, &known, config::config())).collect()
}

fn failed_ids(verdicts: &[Verdict]) -> Vec<&str> {
    verdicts.iter().filter(|verdict| !verdict.pass).map(|verdict| verdict.id.as_str()).collect()
}

#[test]
fn the_config_reads() {
    let config = config::config();
    assert_eq!(config.providers, ["graphrt"]);
    assert_eq!(config.judge_model, "claude-haiku-5-5", "the owner chose Haiku 5.5 of the lite tier");
    assert_eq!(config.max_repairs, 2);
    assert!(config.zero_money().is_some());
    let prompt = checklist::system_prompt(config);
    assert!(prompt.contains("`each_value`") && prompt.contains("At most 10 items"), "{prompt}");
}

#[test]
fn the_golden_checklists_read_and_fail_on_round_30_and_pass_once_fixed() {
    let p2 = golden(P2_GOLDEN);
    let broken = verdicts_of(&p2, &RunEnd::Succeeded, &round30_deck());
    assert_eq!(failed_ids(&broken), ["c2", "c3", "c4", "c5", "c6"], "{broken:#?}");
    let reasons: Vec<&str> = broken.iter().map(|verdict| verdict.reason.as_str()).collect();
    let all = reasons.join(" | ");
    for expected in ["\"Malaysia\", \"Vietnam\"", "\"Summary\"", "\"Campaign Indonesia\"", "USD 0", "\"facts list\""] {
        assert!(all.contains(expected), "{expected} missing from {all}");
    }
    assert!(!all.contains("Indonesia\", "), "a country with a paragraph is not named as missing: {all}");
    let fixed = verdicts_of(&p2, &RunEnd::Succeeded, &fixed_deck());
    assert!(failed_ids(&fixed).is_empty(), "{fixed:#?}");
    // The judged item is left to the judge.
    assert!(!fixed.iter().any(|verdict| verdict.id == "c7"));

    let p1 = golden(P1_GOLDEN);
    assert_eq!(failed_ids(&verdicts_of(&p1, &RunEnd::Succeeded, &round30_deck())), ["c2", "c3", "c4"]);
    assert!(failed_ids(&verdicts_of(&p1, &RunEnd::Succeeded, &fixed_deck())).is_empty());
}

/// Rounds 19, 21 and 24 failed when the agent ran (a rule's "length of none", `pii_detected`, "string has no method
/// split"): a failed run fails the run item with the step and the error, and leaves the rest undecided.
#[test]
fn a_run_that_fails_fails_the_run_item_only() {
    let p2 = golden(P2_GOLDEN);
    for error in ["length of none", "pii_detected: phone in prompt", "string has no method split"] {
        let end = RunEnd::Failed { step: "empty_countries".into(), error: error.into() };
        let verdicts = verdicts_of(&p2, &end, &Evidence::default());
        assert_eq!(verdicts.len(), 1, "{verdicts:?}");
        assert_eq!(verdicts[0].id, "run");
        assert!(!verdicts[0].pass);
        assert!(verdicts[0].reason.contains("empty_countries") && verdicts[0].reason.contains(error), "{verdicts:?}");
    }
}

#[test]
fn a_check_the_app_cannot_decide_is_left_to_the_judge() {
    let item = |check: Check| Item { id: "x".into(), text: "x".into(), required: true, check };
    let files = example_files();
    let known = Known { files: &files, item_scopes: &Default::default(), money_ceilings: &Default::default() };
    let deck = fixed_deck();
    let config = config::config();
    assert!(program::check(
        &item(Check::EachValue { column: "Brand".into() }),
        &RunEnd::Succeeded,
        &deck,
        &known,
        config
    )
    .is_none());
    assert!(program::check(
        &item(Check::SlidesChanged { slides: vec!["Appendix".into()] }),
        &RunEnd::Succeeded,
        &deck,
        &known,
        config
    )
    .is_none());
    // A slide named by its number.
    let by_number = program::check(
        &item(Check::SlidesChanged { slides: vec!["2".into()] }),
        &RunEnd::Succeeded,
        &round30_deck(),
        &known,
        config,
    );
    assert!(by_number.is_some_and(|verdict| !verdict.pass));
    let file = program::check(
        &item(Check::OutputFile { extension: ".xlsx".into() }),
        &RunEnd::Succeeded,
        &deck,
        &known,
        config,
    )
    .unwrap();
    assert!(!file.pass && file.reason.contains("aurora-mbr-2026-10.pptx"), "{file:?}");
}

#[test]
fn the_checklist_reply_is_read_leniently_and_safely() {
    let reply = r#"Here it is:
```json
{"items": [
  {"id": "c1", "text": "Every market has a paragraph", "required": true, "check": {"kind": "each_value", "column": "Country"}},
  {"id": "c2", "text": "Slides updated", "required": true, "check": {"kind": "slides_changed", "slides": []}},
  {"id": "run", "text": "It runs", "required": true, "check": {"kind": "run_ok"}},
  {"id": "c1", "text": "Duplicate id", "check": {"kind": "judge"}},
  {"text": "", "check": {"kind": "judge"}},
  {"text": "Sent on the 3rd at 9", "check": {"kind": "telepathy"}}
]}
```"#;
    let parsed = checklist::parse(reply, 10).unwrap();
    let kinds: Vec<(&str, &Check, bool)> =
        parsed.items.iter().map(|item| (item.id.as_str(), &item.check, item.required)).collect();
    assert_eq!(
        kinds,
        [
            ("c1", &Check::EachValue { column: "Country".into() }, true),
            ("c2", &Check::Judge, true),
            ("c3", &Check::Judge, true),
            ("c6", &Check::Judge, false),
        ],
        "an incomplete or unknown check is judged, the app's own item and kind are the app's"
    );
    assert_eq!(checklist::parse(reply, 2).unwrap().items.len(), 2);
    assert!(checklist::parse("no json here", 10).is_none());
    assert!(checklist::parse(r#"{"items": []}"#, 10).is_none());

    let with_run = parsed.clone().with_app_items(&config::config().app_items, |_| true, true);
    assert_eq!(with_run.items[0].id, checklist::RUN_ITEM_ID);
    assert_eq!(with_run.items[0].text, "Agent berjalan dengan file contoh tanpa error");
    assert_eq!(
        parsed.clone().with_app_items(&config::config().app_items, |_| false, false).items.len(),
        parsed.items.len()
    );
    let document_only = with_run.for_document_only();
    assert!(document_only.items.iter().all(|item| item.check == Check::Judge));
    assert!(!document_only.items.iter().any(|item| item.id == checklist::RUN_ITEM_ID));
}

#[test]
fn the_judge_reply_gives_verdicts_only_for_what_it_judged() {
    let items = [
        Item { id: "c7".into(), text: "a".into(), required: false, check: Check::Judge },
        Item { id: "c8".into(), text: "b".into(), required: true, check: Check::Judge },
        Item { id: "c9".into(), text: "c".into(), required: true, check: Check::Judge },
    ];
    let asked: Vec<&Item> = items.iter().collect();
    let reply = r#"{"results": [{"id": "c7", "pass": true}, {"id": "c8", "pass": false, "reason": "no paragraph; write to budi@example.com"}, {"id": "c9"}]}"#;
    let verdicts = super::judge::parse(reply, &asked);
    assert_eq!(verdicts.len(), 2, "an item without a pass is not judged: {verdicts:?}");
    assert!(verdicts[0].pass);
    assert!(!verdicts[1].pass && verdicts[1].reason.contains("[EMAIL]") && !verdicts[1].reason.contains("budi@"));
    assert!(super::judge::parse("I cannot tell", &asked).is_empty());
}

#[test]
fn the_judge_reads_masked_text_and_never_a_table() {
    let evidence = Evidence {
        texts: vec![
            Piece {
                source: "result of step narrative".into(),
                text: "Call Budi at +62 812 3456 7890 or budi@example.com".into(),
            },
            Piece { source: "table detail.xlsx".into(), text: "secret-cell-value\t42".into() },
        ],
        decks: Vec::new(),
        files: vec!["detail.xlsx".into()],
    };
    let judged = evidence.for_judge(10_000);
    assert!(judged.contains("[EMAIL]") && judged.contains("[PHONE]"), "{judged}");
    assert!(!judged.contains("budi@example.com") && !judged.contains("3456"), "{judged}");
    assert!(!judged.contains("secret-cell-value"), "a table's cells never reach the judge: {judged}");
    assert!(judged.contains("detail.xlsx"), "it is named: {judged}");
    // The app's own checks read the table.
    assert!(evidence.all_text().contains("secret-cell-value"));
    assert!(evidence::cut("abcdef", 3).starts_with("abc ["));
    assert_eq!(Evidence::default().for_judge(100), "(the run made no text and no file)");
}

#[test]
fn the_trial_run_moves_credit_model_steps_to_the_cheap_model_only() {
    let moved = run::on_cheap_model(P2_AGENT, "claude-haiku-5-5", &[]).unwrap();
    assert!(!moved.contains("graphrt-auto"), "every Graphrt Credit step asks for the cheap model");
    assert!(moved.contains("claude-haiku-5-5"));
    let own_key = "version: \"1\"\ngraph:\n  nodes:\n  - id: write\n    type: llm\n    model:\n      provider: openai\n      name: gpt-4o\n";
    assert!(
        run::on_cheap_model(own_key, "claude-haiku-5-5", &[]).unwrap().contains("gpt-4o"),
        "the person's own key stays"
    );
    assert!(run::on_cheap_model("graph: [", "x", &[]).is_err());
}

#[test]
fn rupiah_is_written_the_indonesian_way() {
    assert_eq!(rupiah(38_249.6), "Rp 38.250");
    assert_eq!(rupiah(75_000.0), "Rp 75.000");
    assert_eq!(rupiah(950.0), "Rp 950");
    assert_eq!(rupiah(1_234_567.0), "Rp 1.234.567");
}

// ---- The stopping rules, with scripted checks and fixes ----

fn item(id: &str, required: bool) -> Item {
    Item { id: id.into(), text: format!("item {id}"), required, check: Check::Judge }
}

fn verdict(id: &str, pass: bool) -> Verdict {
    Verdict { id: id.into(), pass, reason: if pass { String::new() } else { format!("{id} missing") } }
}

/// Runs the rounds over scripted checks (each checks the version the fixes reached, starting at 1); returns the
/// outcome and the verdicts each fix was given.
async fn scripted(
    items: &[Item],
    checks: Vec<Checked>,
    gate: Vec<Option<Stop>>,
    fix_outcome: FixOutcome,
) -> (rounds::Outcome, Vec<Vec<Verdict>>) {
    let checks = Mutex::new(checks.into_iter());
    let gate = Mutex::new(gate.into_iter());
    let asked = Mutex::new(Vec::new());
    let version = Mutex::new(1_i64);
    let outcome = rounds::run(
        items,
        2,
        || {
            let next = checks.lock().unwrap().next().expect("a check was scripted");
            let next = Checked { version: *version.lock().unwrap(), ..next };
            async move { next }
        },
        || {
            let next = gate.lock().unwrap().next().flatten();
            async move { next }
        },
        |verdicts: Vec<Verdict>| {
            asked.lock().unwrap().push(verdicts);
            let mut version = version.lock().unwrap();
            let before = *version;
            let outcome = match &fix_outcome {
                FixOutcome::Changed(_) => {
                    *version += 1;
                    FixOutcome::Changed(Fixed { summary: "changed".into(), previous_version: before })
                }
                other => other.clone(),
            };
            async move { outcome }
        },
    )
    .await;
    (outcome, asked.into_inner().unwrap())
}

fn changes() -> FixOutcome {
    FixOutcome::Changed(Fixed { summary: String::new(), previous_version: 0 })
}

fn checked(verdicts: Vec<Verdict>) -> Checked {
    Checked { verdicts, ..Checked::default() }
}

/// Round 30 p1: the same problem six times. Now: one fix, the same item fails again, stop.
#[tokio::test]
async fn the_same_failure_after_a_fix_stops_the_rounds() {
    let items = [item("a", true), item("b", true)];
    let same = || checked(vec![verdict("a", true), verdict("b", false)]);
    let (outcome, asked) =
        scripted(&items, vec![same(), same(), same(), same(), same(), same()], vec![], changes()).await;
    assert_eq!(outcome.stop, Stop::NoProgress);
    assert_eq!(outcome.fixes.len(), 1);
    assert_eq!(outcome.checks, 2);
    assert_eq!(asked.len(), 1);
    assert_eq!(outcome.restore, None, "the version after the fix is as good as the one before: it stays");
    let request = rounds::fix_request("Fix these:", &items, &asked[0]);
    assert!(request.starts_with("Fix these:\n- item b (b missing)"), "{request}");
}

#[tokio::test]
async fn a_fix_that_makes_it_worse_goes_back_to_the_version_before() {
    let items = [item("a", true), item("b", true)];
    let first = checked(vec![verdict("a", true), verdict("b", false)]);
    let worse = checked(vec![verdict("a", false), verdict("b", false)]);
    let (outcome, _) = scripted(&items, vec![first.clone(), worse], vec![], changes()).await;
    assert_eq!(outcome.stop, Stop::Worse);
    assert_eq!(outcome.restore, Some(1));
    assert_eq!(outcome.verdicts, first.verdicts, "the verdicts are those of the version kept");
    // A fix after which the agent no longer runs is worse too.
    let broken = Checked { not_checked: Some("a plugin is missing".into()), ..Checked::default() };
    let (outcome, _) = scripted(&items, vec![first, broken], vec![], changes()).await;
    assert_eq!((outcome.stop, outcome.restore), (Stop::Worse, Some(1)));
}

#[tokio::test]
async fn a_fix_that_trades_one_failure_for_fewer_is_kept() {
    let items = [item("a", true), item("b", true), item("c", true)];
    let first = checked(vec![verdict("a", true), verdict("b", false), verdict("c", false)]);
    let better = checked(vec![verdict("a", false), verdict("b", true), verdict("c", true)]);
    let passed = checked(vec![verdict("a", true), verdict("b", true), verdict("c", true)]);
    let (outcome, asked) = scripted(&items, vec![first, better, passed], vec![], changes()).await;
    assert_eq!(outcome.stop, Stop::Passed);
    assert_eq!(outcome.fixes.len(), 2);
    assert_eq!(outcome.restore, None);
    let second = rounds::fix_request("Fix:", &items, &asked[1]);
    assert!(second.contains("item a") && !second.contains("item b"), "{second}");
}

/// Whatever ends the rounds, the best version checked is kept, not the last one: here the last fix left the same
/// required item failing (no progress) and broke an optional one.
#[tokio::test]
async fn the_rounds_keep_the_best_version() {
    let items = [item("a", true), item("b", true), item("d", false)];
    let first = checked(vec![verdict("a", false), verdict("b", false), verdict("d", true)]);
    let best = checked(vec![verdict("a", false), verdict("b", true), verdict("d", true)]);
    let last = checked(vec![verdict("a", false), verdict("b", true), verdict("d", false)]);
    let (outcome, _) = scripted(&items, vec![first, best.clone(), last], vec![], changes()).await;
    assert_eq!(outcome.stop, Stop::NoProgress);
    assert_eq!(outcome.restore, Some(2), "version 2 was the best checked");
    assert_eq!(outcome.verdicts, best.verdicts);
}

#[tokio::test]
async fn the_gate_the_builder_and_the_limits_stop_the_rounds() {
    let items = [item("a", true), item("b", false)];
    let failing = || checked(vec![verdict("a", false), verdict("b", false)]);
    let (outcome, asked) = scripted(&items, vec![failing()], vec![Some(Stop::OutOfBudget)], changes()).await;
    assert_eq!((outcome.stop, asked.len()), (Stop::OutOfBudget, 0));
    let (outcome, _) = scripted(&items, vec![failing()], vec![Some(Stop::Declined)], changes()).await;
    assert_eq!(outcome.stop, Stop::Declined);
    let (outcome, _) = scripted(&items, vec![failing()], vec![], FixOutcome::NoChange).await;
    assert_eq!(outcome.stop, Stop::NoChange);
    // The builder asked the person: the rounds wait for the answer in the chat.
    let (outcome, asked) = scripted(&items, vec![failing()], vec![], FixOutcome::Asked).await;
    assert_eq!((outcome.stop, asked.len()), (Stop::NeedsAnswer, 1));
    // Only the optional item fails: nothing to fix.
    let (outcome, asked) =
        scripted(&items, vec![checked(vec![verdict("a", true), verdict("b", false)])], vec![], changes()).await;
    assert_eq!((outcome.stop, asked.len()), (Stop::Passed, 0));
    // Two fixes, each better, then still failing: out of repairs.
    let items = [item("a", true), item("b", true), item("c", true)];
    let (outcome, _) = scripted(
        &items,
        vec![
            checked(vec![verdict("a", false), verdict("b", false), verdict("c", false)]),
            checked(vec![verdict("a", true), verdict("b", false), verdict("c", false)]),
            checked(vec![verdict("a", true), verdict("b", true), verdict("c", false)]),
        ],
        vec![],
        changes(),
    )
    .await;
    assert_eq!((outcome.stop, outcome.fixes.len()), (Stop::OutOfRepairs, 2));
    let not_checked = Checked { not_checked: Some("no key".into()), ..Checked::default() };
    let (outcome, _) = scripted(&items, vec![not_checked], vec![], changes()).await;
    assert_eq!(outcome.stop, Stop::NotChecked("no key".into()));
}

// ---- The whole check of an agent, with a scripted cheap model and a made run ----

fn database_with_agent() -> (Database, String) {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Monthly CRM report".into(),
            kind: AgentKind::Task,
            description: "Every month, make the CRM channel report per country into last month's deck.".into(),
            flow_yaml: P2_AGENT.into(),
        })
        .unwrap();
    (db, agent.id)
}

fn run_with(evidence: Evidence) -> RunOutcome {
    RunOutcome {
        end: RunEnd::Succeeded,
        evidence,
        tokens: vec![Tokens { prompt: 15_000, completion: 4_000, ..Tokens::default() }; 4],
        not_run: None,
        agent_model_tokens: Vec::new(),
        cheap_model_note: None,
    }
}

/// The checklist reply: the golden p2 items without the app's own.
fn checklist_reply() -> String {
    let mut golden = golden(P2_GOLDEN);
    golden.items.retain(|item| item.check != Check::RunOk);
    serde_json::to_string(&golden).unwrap()
}

fn test_config() -> BriefCheckConfig {
    BriefCheckConfig { ask_wait_seconds: 1, ..config::config().clone() }
}

#[tokio::test]
async fn round_30_p2_is_caught_fixed_and_told_with_its_cost() {
    let (db, agent_id) = database_with_agent();
    let cheap = Arc::new(MockModel::new(vec![
        MockModel::text(&checklist_reply()),
        MockModel::text(r#"{"results": [{"id": "c7", "pass": false, "reason": "the paragraphs give no change"}]}"#),
        MockModel::text(r#"{"results": [{"id": "c7", "pass": true}]}"#),
    ]));
    let config = test_config();
    let files = example_files();
    let meter = Meter::with_limits(75_000, 50_000);
    let messages = Mutex::new(Vec::new());
    let on_progress = |progress: BuildProgress| messages.lock().unwrap().push((progress.stage, progress.message));
    let setup = Setup {
        db: &db,
        agent_id: &agent_id,
        config: &config,
        cheap: build_spend::MeteredModel::wrap(cheap.clone()),
        meter: meter.clone(),
        on_progress: &on_progress,
        files: &files,
        structure_note: Some("aurora-mbr-2026-09.pptx: slides Summary, Campaign Indonesia, Markets"),
        with_example_files: true,
        example_paths: &[],
    };
    let runs = Mutex::new(vec![round30_deck(), fixed_deck()].into_iter());
    let run = |_flow: String| {
        let next = runs.lock().unwrap().next().expect("two runs");
        async move { run_with(next) }
    };
    let requests = Mutex::new(Vec::new());
    let fix = |request: String| {
        requests.lock().unwrap().push(request);
        let before = db.get_agent(&agent_id).unwrap().current_version;
        db.update_agent_flow(&agent_id, &P2_AGENT.replace("Monthly CRM", "Monthly CRM (fixed)"), "fixed").unwrap();
        async move { FixOutcome::Changed(Fixed { summary: "filled the slides".into(), previous_version: before }) }
    };
    let result = build_spend::metered(meter.clone(), check_agent(&setup, run, fix)).await.unwrap().unwrap();

    assert!(result.passed, "{}", result.summary);
    let requests = requests.into_inner().unwrap();
    assert_eq!(requests.len(), 1);
    for expected in ["Malaysia", "Vietnam", "Summary", "Campaign Indonesia", "USD 0", "facts list", "no change"] {
        assert!(requests[0].contains(expected), "{expected} missing from the fix request: {}", requests[0]);
    }
    assert!(requests[0].contains("What the agent made on the example files"), "read_output: {}", requests[0]);
    assert!(requests[0].contains("replace_steps"), "the fix may send only the steps it changes");
    assert_eq!(
        result.tools,
        [
            "run_cheap",
            "check_brief",
            "read_output",
            "search_plugins",
            "patch_steps",
            "validate",
            "dry_run",
            "run_cheap",
            "check_brief"
        ]
    );
    assert!(result.summary.starts_with("Check against your request: 13 of 13 items met."), "{}", result.summary);
    assert!(result.summary.contains("Build cost: about Rp ") && result.summary.contains("(limit Rp 75.000)"));
    // The checklist call saw the request and the structure, the judge the masked deck, never a cell.
    let asked = cheap.requests();
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0].model, "claude-haiku-5-5");
    let judge_text = format!("{:?}", asked[1].messages);
    assert!(judge_text.contains("Malaysia") || judge_text.contains("Philippines"), "the judge reads the deck");
    // What was spent: two runs of four cheap calls and the cheap model's three calls, all on the build's meter.
    let spent = meter.spent_idr();
    assert!(spent > 0.0 && spent < 5_000.0, "{spent}");
    // The checklist is kept with the agent, and the chat holds the outcome.
    assert!(db.get_agent_setting(&agent_id, checklist::SETTING_KEY).unwrap().is_some());
    let stages: Vec<BuildStage> = messages.into_inner().unwrap().into_iter().map(|(stage, _)| stage).collect();
    assert!(stages.contains(&BuildStage::Repairing) && stages.last() == Some(&BuildStage::Done), "{stages:?}");
}

#[tokio::test]
async fn a_round_past_the_limit_is_not_started_and_a_no_stops_the_fixing() {
    for (limit, confirm_above, expected) in [
        (1_000_u64, 0_u64, "another fix would pass the build's cost limit"),
        (75_000, 0, "the extra cost was not approved"),
    ] {
        let (db, agent_id) = database_with_agent();
        let cheap = Arc::new(MockModel::new(vec![
            MockModel::text(&checklist_reply()),
            MockModel::text(r#"{"results": [{"id": "c7", "pass": true}]}"#),
        ]));
        let config = test_config();
        let files = example_files();
        let meter = Meter::with_limits(limit, confirm_above);
        let on_progress = |_: BuildProgress| {};
        let setup = Setup {
            db: &db,
            agent_id: &agent_id,
            config: &config,
            cheap: cheap.clone(),
            meter,
            on_progress: &on_progress,
            files: &files,
            structure_note: None,
            with_example_files: true,
            example_paths: &[],
        };
        let run = |_flow: String| async { run_with(round30_deck()) };
        let fixed = Mutex::new(0);
        let fix = |_request: String| {
            *fixed.lock().unwrap() += 1;
            async { FixOutcome::NoChange }
        };
        let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
        assert!(!result.passed);
        assert_eq!(*fixed.lock().unwrap(), 0, "no fix was paid");
        assert!(result.summary.contains(expected), "{}", result.summary);
        assert!(result.summary.contains("✗ Every country in the data has its own paragraph"), "{}", result.summary);
    }
}

#[tokio::test]
async fn without_example_files_the_judge_reads_the_steps() {
    let (db, agent_id) = database_with_agent();
    let cheap = Arc::new(MockModel::new(vec![
        MockModel::text(
            r#"{"items": [{"id": "c1", "text": "Runs on the 3rd at 9", "required": true, "check": {"kind": "judge"}}, {"id": "c2", "text": "Writes a deck", "required": true, "check": {"kind": "output_file", "extension": "pptx"}}]}"#,
        ),
        MockModel::text(r#"{"results": [{"id": "c1", "pass": true}, {"id": "c2", "pass": true}]}"#),
    ]));
    let config = test_config();
    let on_progress = |_: BuildProgress| {};
    let setup = Setup {
        db: &db,
        agent_id: &agent_id,
        config: &config,
        cheap: cheap.clone(),
        meter: Meter::with_limits(25_000, 50_000),
        on_progress: &on_progress,
        files: &[],
        structure_note: None,
        with_example_files: false,
        example_paths: &[],
    };
    let run = |_flow: String| async { panic!("no run without example files") };
    let fix = |_request: String| async { FixOutcome::NoChange };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
    assert!(result.passed, "{}", result.summary);
    assert!(result.summary.contains("2 of 2"), "{}", result.summary);
    let judge_text = format!("{:?}", cheap.requests()[1].messages);
    assert!(judge_text.contains("workflow document") && judge_text.contains("graph"), "the steps are what is judged");
}

#[tokio::test]
async fn an_agent_that_cannot_run_here_has_its_steps_checked_and_the_reason_told() {
    let (db, agent_id) = database_with_agent();
    let cheap =
        Arc::new(MockModel::new(vec![MockModel::text(&checklist_reply()), MockModel::text(r#"{"results": []}"#)]));
    let config = test_config();
    let files = example_files();
    let on_progress = |_: BuildProgress| {};
    let setup = Setup {
        db: &db,
        agent_id: &agent_id,
        config: &config,
        cheap,
        meter: Meter::with_limits(75_000, 50_000),
        on_progress: &on_progress,
        files: &files,
        structure_note: None,
        with_example_files: true,
        example_paths: &[],
    };
    let run = |_flow: String| async {
        RunOutcome { not_run: Some("pptx-template is not installed yet".into()), ..run_with(Evidence::default()) }
    };
    let fix = |_request: String| async { FixOutcome::NoChange };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
    assert!(result.summary.contains("pptx-template is not installed yet"), "{}", result.summary);
    assert!(result.summary.contains("could not be checked"), "{}", result.summary);
}

/// The research report's target: a p2 build with one round of fixing stays under Rp 55,000 (tokens of rounds 29/30).
#[test]
fn a_simulated_p2_build_stays_under_its_target() {
    let meter = Meter::with_limits(75_000, 50_000);
    let call = |model: &str, prompt: u64, completion: u64| {
        meter.add(model, Tokens { prompt, completion, ..Tokens::default() })
    };
    call("claude-opus-5-5", 38_000, 13_000); // first draft
    call("claude-sonnet-5-5", 48_000, 8_000); // one repair of the draft
    call("claude-haiku-5-5", 6_000, 1_000); // checklist
    for _ in 0..4 {
        call("claude-haiku-5-5", 15_000, 4_000); // trial run
    }
    call("claude-haiku-5-5", 25_000, 2_000); // judge
    call("claude-sonnet-5-5", 48_000, 8_000); // fix after the check
    for _ in 0..4 {
        call("claude-haiku-5-5", 15_000, 4_000); // run again
    }
    call("claude-haiku-5-5", 25_000, 2_000); // judge again
    let spent = meter.spent_idr();
    assert!(spent < 55_000.0, "{spent}");
    assert!(spent > 20_000.0, "{spent}");
}

#[test]
fn a_zero_money_amount_is_told_from_a_small_one() {
    let pattern = config::config().zero_money().unwrap();
    for zero in
        ["CRM sales of USD 0 this month.", "sales USD 0.", "Rp 0,00 in October", "$0 spent", "0 USD", "total IDR0"]
    {
        assert!(pattern.is_match(zero), "{zero}");
    }
    for not_zero in ["GMV USD 0.6M", "USD 0,5 juta", "10 USD", "USD 100", "1.0 USD", "Rp 0.25M", "2020 sales"] {
        assert!(!pattern.is_match(not_zero), "{not_zero}");
    }
}

/// Round 31's p1: the checklist reply stopped at the output limit in the middle of an item. The items written in full
/// are kept.
#[test]
fn a_checklist_cut_at_the_output_limit_keeps_its_whole_items() {
    let cut = r#"{"items": [{"id": "c1", "text": "Total Email + WA sama dengan total CRM", "required": true, "check": {"kind": "judge"}}, {"id": "c2", "text": "Negara yang datanya kosong dilaporkan", "required": true, "check": {"kind": "judge"}}, {"id": "c3", "text": "Narasi per negara dan per seg"#;
    let parsed = checklist::parse(cut, 10).expect("the whole items are kept");
    let ids: Vec<&str> = parsed.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["c1", "c2"]);
    assert!(checklist::parse(r#"{"items": [{"id": "c1", "te"#, 10).is_none());
    assert!(config::config().max_reply_tokens >= 4000);
}

/// The checklist reply of round 31's p1 as the log kept it (its first 300 characters: the reply stopped at the output
/// limit inside an item, and the log cut it again). Its one whole item is kept, with the app's own item first.
#[test]
fn the_cut_checklist_of_round_31_p1_keeps_its_whole_item() {
    let recorded = include_str!("fixtures/round31-p1-checklist-cut.txt");
    let parsed = checklist::parse(recorded, 10).expect("the whole item is kept").with_app_items(
        &config::config().app_items,
        |_| true,
        true,
    );
    let ids: Vec<&str> = parsed.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            checklist::RUN_ITEM_ID,
            "app_no_leak",
            "app_fresh_figures",
            "app_money_format",
            "app_rate_format",
            "app_money_currency",
            "app_one_scope",
            "app_own_paragraphs",
            "c1"
        ]
    );
    assert_eq!(parsed.items[8].text, "Total Email + WA sama dengan total CRM, dan hasil pengecekannya tercatat");
    assert!(parsed.items[8].required);
}

// ---- Round 31: the decks the agents of p1 and p2 made, read by the app's own checks (no model) ----

fn round31_deck(json: &str) -> DeckFacts {
    serde_json::from_str(json).unwrap()
}

fn round31_files() -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "aurora-mbr-2026-09.pptx".into(),
        deck_facts: Some(round31_deck(include_str!("fixtures/round31-template-deck.json"))),
        ..ExampleFileInfo::default()
    }]
}

fn round31_made(json: &str, name: &str) -> Evidence {
    Evidence { texts: Vec::new(), decks: vec![(name.into(), round31_deck(json))], files: vec![name.into()] }
}

/// The app's items as a deck build gets them, then the items of the round's checklist given.
fn round31_checklist(extra: Vec<Item>) -> Checklist {
    Checklist { items: extra }.with_app_items(&config::config().app_items, |_| true, false)
}

fn verdict_of<'a>(verdicts: &'a [Verdict], id: &str) -> &'a Verdict {
    verdicts.iter().find(|verdict| verdict.id == id).unwrap_or_else(|| panic!("no verdict for {id}: {verdicts:#?}"))
}

fn round31_verdicts(checklist: &Checklist, made: &Evidence) -> Vec<Verdict> {
    let files = round31_files();
    let known = Known { files: &files, item_scopes: &Default::default(), money_ceilings: &Default::default() };
    checklist
        .items
        .iter()
        .filter_map(|item| program::check(item, &RunEnd::Succeeded, made, &known, config::config()))
        .collect()
}

/// p1's deck (round 31, 23 of 27): the contribution and Summary slides kept September's figures, one country's
/// "Overall performance" paragraph is on the slides of all five, and the template's path is on the first slide.
#[test]
fn the_check_catches_what_round_31_p1_put_in_its_deck() {
    let made = round31_made(include_str!("fixtures/round31-p1-deck.json"), "aurora-run-mbr-2026-10.pptx");
    let verdicts = round31_verdicts(&round31_checklist(Vec::new()), &made);

    let stale = verdict_of(&verdicts, "app_fresh_figures");
    assert!(!stale.pass);
    assert_eq!(stale.reason, "slides 2, 4, 5, 7, 8, 10, 11, 13, 14, 16, 18 still show last period's figures");
    let repeated = verdict_of(&verdicts, "app_own_paragraphs");
    assert!(!repeated.pass);
    assert!(repeated.reason.contains("3, 6, 9, 12, 15"), "{}", repeated.reason);
    let leak = verdict_of(&verdicts, "app_no_leak");
    assert!(!leak.pass);
    assert!(leak.reason.contains("a file path on slide 1"), "{}", leak.reason);
    assert!(!leak.reason.contains("/home/"), "the path is named, never quoted: {}", leak.reason);
}

/// p2's deck (round 31, 22 of 27): raw JSON on the Summary slide and the campaign slides of September. The Email and
/// WhatsApp split is in the table of each country (October's figures), so the item about the split passes; no slide
/// text outside the leaked JSON talks about the channels.
#[test]
fn the_check_catches_what_round_31_p2_put_in_its_deck() {
    let made = round31_made(include_str!("fixtures/round31-p2-deck.json"), "aurora-mbr-2026-10.pptx");
    let channels = Item {
        id: "c5".into(),
        text: "The report breaks down performance by CRM channel, such as Email and WhatsApp.".into(),
        required: false,
        check: Check::Mentions { terms: vec!["Email".into(), "WhatsApp|WA".into()] },
    };
    let verdicts = round31_verdicts(&round31_checklist(vec![channels]), &made);

    let leak = verdict_of(&verdicts, "app_no_leak");
    assert!(!leak.pass);
    assert!(leak.reason.contains("raw data of a step (JSON) on slide 18"), "{}", leak.reason);
    let stale = verdict_of(&verdicts, "app_fresh_figures");
    assert!(!stale.pass);
    // The campaign slides, and (item 374, Q1) the "New Vs Existing" table of each contribution slide, which kept
    // September's customers under October's concept table: the slides' figures as a whole had changed.
    assert_eq!(
        stale.reason,
        "slides 4, 7, 10, 13, 16 still show last period's figures; the tables of slides 2, 5, 8, 11, 14 still show last \
         period's figures"
    );
    assert!(verdict_of(&verdicts, "app_own_paragraphs").pass, "every country has its own paragraph in p2");
    assert!(verdict_of(&verdicts, "c5").pass, "the tables split the channels (row Email, row WA)");
    // Outside the leaked JSON no slide text names the channels: the narrative's paragraph about them is lost.
    let config = config::config();
    let outside_json = Evidence {
        texts: Vec::new(),
        decks: vec![(
            "deck".into(),
            DeckFacts {
                slides: made.decks[0]
                    .1
                    .slides
                    .iter()
                    .map(|slide| SlideFacts {
                        texts: slide.texts.iter().filter(|text| !config.leaks()[0].is_match(text)).cloned().collect(),
                        tables: Vec::new(),
                        ..slide.clone()
                    })
                    .collect(),
            },
        )],
        files: Vec::new(),
    };
    let prose = Item {
        id: "c5p".into(),
        text: "Email and WhatsApp in the text".into(),
        required: false,
        check: Check::Mentions { terms: vec!["Email".into(), "WhatsApp|WA".into()] },
    };
    let files = round31_files();
    let in_prose = program::check(
        &prose,
        &RunEnd::Succeeded,
        &outside_json,
        &Known { files: &files, item_scopes: &Default::default(), money_ceilings: &Default::default() },
        config,
    )
    .unwrap();
    assert!(!in_prose.pass, "no slide text outside the JSON names the channels: {in_prose:?}");
}

/// The same checks pass on the template itself shown as this month's (no false failure on a refreshed deck).
#[test]
fn a_deck_with_new_figures_and_own_paragraphs_passes() {
    let mut deck = round31_deck(include_str!("fixtures/round31-p2-deck.json"));
    for slide in &mut deck.slides {
        for text in &mut slide.texts {
            if text.starts_with('{') {
                *text = "Indonesia led October with 461 customers through Email and WhatsApp.".into();
            }
            *text = text.replace("202609", "202610");
        }
        for table in &mut slide.tables {
            // Round 31's deck kept September's "New Vs Existing" table (item 374, Q1): this month's has other counts.
            let new_vs_existing = table.cells.iter().any(|row| row.iter().any(|cell| cell == "New Purchases"));
            for row in &mut table.cells {
                for cell in row {
                    *cell = cell.replace("202609", "202610");
                    if new_vs_existing && cell.chars().next().is_some_and(|first| first.is_ascii_digit()) {
                        cell.push('1');
                    }
                }
            }
        }
    }
    let made = Evidence { texts: Vec::new(), decks: vec![("deck.pptx".into(), deck)], files: vec!["deck.pptx".into()] };
    let channels = Item {
        id: "c5".into(),
        text: "Email and WhatsApp".into(),
        required: false,
        check: Check::Mentions { terms: vec!["Email".into(), "WhatsApp|WA".into()] },
    };
    let verdicts = round31_verdicts(&round31_checklist(vec![channels]), &made);
    for id in ["app_no_leak", "app_fresh_figures", "app_own_paragraphs", "c5"] {
        assert!(verdict_of(&verdicts, id).pass, "{id}: {verdicts:#?}");
    }
}

/// Round 31's p2 checklist promised a schedule nobody asked for: the prompt now forbids it.
#[test]
fn the_checklist_prompt_forbids_items_the_request_does_not_name() {
    let prompt = checklist::system_prompt(config::config());
    assert!(prompt.contains("Never add a schedule"), "{prompt}");
    assert!(prompt.contains("`mentions`"), "{prompt}");
}

// ---- Round 32: the false failures of the check's run (E, F) and of the repeat check (G), from its recordings ----

const ROUND32_P1_BEFORE_FIX: &str = include_str!("fixtures/round32-p1-flow-before-fix.yaml");

/// E: p1's DF values had no default; the check's run gave the input a made-up sample, no row matched and the data
/// gate failed the agent. The input now takes the DF values of the example files, as the trial run of a draft does.
#[test]
fn a_filter_input_of_the_check_run_takes_the_values_of_the_example_files() {
    let files = vec![ExampleFileInfo {
        name: "raw-transactions.csv".into(),
        value_columns: vec![ValueColumn {
            column: "DF".into(),
            kind: ValueColumnKind::Scope,
            values: ["AuroraRun.id", "AuroraRun.ph", "AuroraRun.my", "AuroraRun.sg", "AuroraRun.vn"]
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }],
        ..ExampleFileInfo::default()
    }];
    let trusted = crate::flow::TrustedHosts::none();
    let mut plan = crate::agent_builder::test_run::rewrite::plan(
        ROUND32_P1_BEFORE_FIX,
        crate::agent_builder::test_run::rewrite::Mode::Real,
        &trusted,
        None,
    )
    .unwrap();
    let df = |plan: &crate::agent_builder::test_run::rewrite::Plan| {
        plan.inputs.iter().find(|(name, _)| name == "df_values").map(|(_, value)| value.clone())
    };
    let before = df(&plan).expect("df_values is a start input");
    assert!(!before.as_str().unwrap_or_default().contains("AuroraRun"), "the made-up sample of round 32: {before}");
    run::with_values_of_the_files(&mut plan, ROUND32_P1_BEFORE_FIX, &files);
    assert_eq!(df(&plan).unwrap(), "AuroraRun.id,AuroraRun.ph,AuroraRun.my,AuroraRun.sg,AuroraRun.vn");
}

/// F: the narrative step of p1 asks `temperature: 0.2`; moved to Haiku 5.5 the router refused it. The check's run now
/// leaves out the parameters the cheap model refuses (`run_model_drop_params`), and keeps the others.
#[test]
fn the_cheap_model_gets_no_parameter_it_refuses() {
    let drop = &config::config().run_model_drop_params;
    assert!(drop.contains(&"temperature".to_owned()));
    let moved = run::on_cheap_model(ROUND32_P1_BEFORE_FIX, "claude-haiku-5-5", drop).unwrap();
    assert!(ROUND32_P1_BEFORE_FIX.contains("temperature: 0.2"));
    assert!(!moved.contains("temperature"), "{moved}");
    assert!(moved.contains("claude-haiku-5-5"));
    let own_key = "version: \"1\"\ngraph:\n  nodes:\n  - id: write\n    type: llm\n    model:\n      provider: openai\n      name: gpt-4o\n      completion_params: { temperature: 0.3 }\n";
    assert!(run::on_cheap_model(own_key, "claude-haiku-5-5", drop).unwrap().contains("temperature"), "own keys stay");
}

/// G: p1's deck of round 32 repeats each country's headline in its "Overall performance" box: two slides of one entry,
/// not a repeat across entries. The repeat check passes it, and still fails round 31's p1 (one paragraph on five
/// countries). The stale check still finds the campaign slides of September.
#[test]
fn a_paragraph_on_two_slides_of_one_entry_is_not_a_repeat() {
    let made = round31_made(include_str!("fixtures/round32-p1-deck.json"), "aurora-run-mbr-2026-10.pptx");
    let verdicts = round31_verdicts(&round31_checklist(Vec::new()), &made);
    assert!(verdict_of(&verdicts, "app_own_paragraphs").pass, "{verdicts:#?}");
    assert!(verdict_of(&verdicts, "app_no_leak").pass, "{verdicts:#?}");
    let stale = verdict_of(&verdicts, "app_fresh_figures");
    assert_eq!(stale.reason, "slides 4, 7, 10, 13, 16 still show last period's figures");

    let round31 = round31_made(include_str!("fixtures/round31-p1-deck.json"), "aurora-run-mbr-2026-10.pptx");
    let verdicts = round31_verdicts(&round31_checklist(Vec::new()), &round31);
    assert!(!verdict_of(&verdicts, "app_own_paragraphs").pass, "round 31's p1 is still caught");
}

/// Round 31's p2 (found by the replay of the check): its DF values to cover had no default and its query only splits
/// the list, so no filter compares it with a column. The input names the column `DF`, and gets its first values.
#[test]
fn an_input_that_names_a_column_of_the_files_takes_its_values() {
    let flow = include_str!("fixtures/round31-p2-flow-t1.yaml");
    let files = vec![ExampleFileInfo {
        name: "raw-transactions.csv".into(),
        value_columns: vec![ValueColumn {
            column: "DF".into(),
            kind: ValueColumnKind::Scope,
            values: ["AuroraRun.id", "AuroraRun.ph", "AuroraRun.my", "AuroraRun.sg", "AuroraRun.vn", "Pinewood.id"]
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }],
        ..ExampleFileInfo::default()
    }];
    let trusted = crate::flow::TrustedHosts::none();
    let mut plan = crate::agent_builder::test_run::rewrite::plan(
        flow,
        crate::agent_builder::test_run::rewrite::Mode::Real,
        &trusted,
        None,
    )
    .unwrap();
    run::with_values_of_the_files(&mut plan, flow, &files);
    let markets = plan.inputs.iter().find(|(name, _)| name == "markets").map(|(_, value)| value.clone()).unwrap();
    assert_eq!(markets, "AuroraRun.id,AuroraRun.ph,AuroraRun.my,AuroraRun.sg,AuroraRun.vn");
    let month = plan.inputs.iter().find(|(name, _)| name == "month").map(|(_, value)| value.clone()).unwrap();
    assert_eq!(month, "2026-10", "an input that names no column keeps its sample");
}

/// The value of an end step that is the path of the saved deck is not a leak (found by the replay of rounds 31 and
/// 32); the same path written on a slide is.
#[test]
fn the_path_of_the_saved_file_is_not_a_leak_but_a_path_on_a_slide_is() {
    let leak = Item { id: "leak".into(), text: "no leak".into(), required: true, check: Check::NoMetaText };
    let files = example_files();
    let known = Known { files: &files, item_scopes: &Default::default(), money_ceilings: &Default::default() };
    let saved = Evidence {
        texts: vec![Piece {
            source: "result of step end".into(),
            text: "/home/person/agent/reports/aurora-mbr-2026-10.pptx".into(),
        }],
        decks: Vec::new(),
        files: vec!["aurora-mbr-2026-10.pptx".into()],
    };
    assert!(program::check(&leak, &RunEnd::Succeeded, &saved, &known, config::config()).unwrap().pass);
    let on_a_slide = round31_made(include_str!("fixtures/round31-p1-deck.json"), "deck.pptx");
    assert!(!program::check(&leak, &RunEnd::Succeeded, &on_a_slide, &known, config::config()).unwrap().pass);
}

/// J (round 32's p2): the narrative step failed on the cheap model ("no JSON value of the requested type"). That is
/// the cheap model's failure, not the workflow's; a failure of a data step stays the workflow's.
#[test]
fn a_model_step_the_cheap_model_could_not_answer_is_told_apart_from_a_failed_workflow() {
    use crate::agent_builder::test_run::{rewrite, runner};
    let flow = include_str!("fixtures/round32-p2-flow-before-fix.yaml");
    let trusted = crate::flow::TrustedHosts::none();
    let plan = rewrite::plan(flow, rewrite::Mode::Real, &trusted, None).unwrap();
    let failed = |id: &str, error: &str| runner::Execution {
        ended: runner::Ended::Failed { id: id.into(), error: error.into() },
        succeeded: Vec::new(),
        outputs: Default::default(),
        model_calls: 0,
        missing_plugins: Vec::new(),
        tokens: Vec::new(),
        files: Vec::new(),
        partial: Vec::new(),
        denied_calls: Vec::new(),
    };
    let patterns = &config::config().cheap_model_failures;
    let note = run::cheap_model_failure(
        &plan,
        &failed("write", "model output contains no JSON value of the requested type"),
        patterns,
    );
    assert!(note.as_deref().is_some_and(|note| note.contains("step `write`")), "{note:?}");
    let data_step = plan.steps.iter().find(|step| step.kind == "duckdb.query").unwrap().id.clone();
    assert!(
        run::cheap_model_failure(&plan, &failed(&data_step, "no JSON value of the requested type"), patterns).is_none()
    );
    assert!(run::cheap_model_failure(&plan, &failed("write", "rule check failed"), patterns).is_none());
}

/// Round 32's p2 (second run): `brand` ("Brand to cover") is one value the agent reads with `LIKE`; given every brand
/// of the file joined, no row matched and the data gate failed. One value for a singular input, a list for a list.
#[test]
fn a_singular_input_takes_one_value_and_a_list_takes_several() {
    let flow = include_str!("fixtures/round32-p2b-flow-before-fix.yaml");
    let column = |name: &str, kind: ValueColumnKind, values: &[&str]| ValueColumn {
        column: name.into(),
        kind,
        values: values.iter().map(|value| (*value).to_owned()).collect(),
    };
    let files = vec![ExampleFileInfo {
        name: "raw-transactions.csv".into(),
        value_columns: vec![
            column("brand", ValueColumnKind::Scope, &["Aurora Run", "Pinewood", "Tidewater"]),
            column("Country", ValueColumnKind::Market, &["ID", "PH", "MY", "SG", "VN"]),
        ],
        ..ExampleFileInfo::default()
    }];
    let trusted = crate::flow::TrustedHosts::none();
    let mut plan = crate::agent_builder::test_run::rewrite::plan(
        flow,
        crate::agent_builder::test_run::rewrite::Mode::Real,
        &trusted,
        None,
    )
    .unwrap();
    run::with_values_of_the_files(&mut plan, flow, &files);
    let input =
        |name: &str| plan.inputs.iter().find(|(input, _)| input == name).map(|(_, value)| value.clone()).unwrap();
    assert_eq!(input("brand"), "Aurora Run");
    assert_eq!(input("countries"), "ID,PH,MY,SG,VN");
}

// ---- Round 32's p2 deck: the other brands' campaigns and the money written as stored ----

fn round32_campaign_brands() -> std::collections::HashMap<String, String> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("raw-transactions.csv");
    std::fs::write(&path, include_str!("fixtures/round32-campaign-brands.csv")).unwrap();
    let columns = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    super::scope::item_scopes(&[path.display().to_string()], &columns(&["campaign"]), &columns(&["brand"]))
}

fn round32_items() -> Checklist {
    let item = |id: &str, check: Check| Item { id: id.into(), text: id.into(), required: true, check };
    Checklist {
        items: vec![
            item("money", Check::MoneyFormat),
            item("one", Check::OneScope { items: vec!["campaign".into()], scope: vec!["brand".into()] }),
        ],
    }
}

/// p2 of round 32 (21 of 27): the least performing campaigns of slides 4 and 7 are Pinewood's and Tidewater's, and the
/// narrative wrote "IDR 720,695,525.3". Both are caught by the app's own checks; the campaigns' brands come from the
/// example transactions, read on this computer.
#[test]
fn the_check_catches_the_other_brands_and_the_raw_money_of_round_32_p2() {
    let scopes = round32_campaign_brands();
    assert!(scopes.len() > 50, "{}", scopes.len());
    assert!(!scopes.contains_key("automation_flow"), "an item of every brand is left out");
    let files = example_files();
    let known = Known { files: &files, item_scopes: &scopes, money_ceilings: &Default::default() };
    let check = |made: &Evidence| -> Vec<Verdict> {
        round32_items()
            .items
            .iter()
            .filter_map(|item| program::check(item, &RunEnd::Succeeded, made, &known, config::config()))
            .collect()
    };
    let p2 = round31_made(include_str!("fixtures/round32-p2-deck.json"), "aurora-mbr-2026-10.pptx");
    let verdicts = check(&p2);
    let money = verdict_of(&verdicts, "money");
    assert!(!money.pass && money.reason.contains("IDR 720,695,525.3"), "{money:?}");
    let one = verdict_of(&verdicts, "one");
    assert!(!one.pass, "{one:?}");
    assert!(one.reason.contains("other brands than Aurora Run") && one.reason.contains("Pinewood"), "{one:?}");
    assert!(one.reason.contains("Tidewater"), "{one:?}");

    // No false failure on the decks of the rounds before (one brand). Round 31's p1 wrote the money of its tables as a
    // report shows it ("USD 53,088"); round 32's p1 and round 31's p2 wrote "45043.47" under "CRM Sales (USD)", which
    // the check missed until item 374.
    for (name, deck, money_ok) in [
        ("round 32 p1", include_str!("fixtures/round32-p1-deck.json"), false),
        ("round 31 p2", include_str!("fixtures/round31-p2-deck.json"), false),
        ("round 31 p1", include_str!("fixtures/round31-p1-deck.json"), true),
    ] {
        let verdicts = check(&round31_made(deck, "deck.pptx"));
        assert!(verdict_of(&verdicts, "one").pass, "{name}: {verdicts:#?}");
        let money = verdict_of(&verdicts, "money");
        if money_ok {
            assert!(money.pass, "{name}: {money:?}");
        } else {
            assert!(!money.pass && money.reason.contains("under \"CRM Sales (USD)\""), "{name}: {money:?}");
        }
    }
}

#[test]
fn money_written_as_a_report_shows_it_passes() {
    let pattern_hits = |text: &str| {
        let made = Evidence {
            texts: Vec::new(),
            decks: vec![("deck.pptx".into(), DeckFacts { slides: vec![slide(1, "Summary", &[text])] })],
            files: Vec::new(),
        };
        let files = example_files();
        let item = Item { id: "m".into(), text: "m".into(), required: true, check: Check::MoneyFormat };
        !program::check(
            &item,
            &RunEnd::Succeeded,
            &made,
            &Known { files: &files, item_scopes: &Default::default(), money_ceilings: &Default::default() },
            config::config(),
        )
        .unwrap()
        .pass
    };
    for bad in ["IDR 720,695,525.3 in sales", "VND 326,836,535.8.", "USD 45043.47 sales"] {
        assert!(pattern_hits(bad), "{bad}");
    }
    for good in ["USD 45,043.47 in sales", "USD 4.4M this month", "VND 326,836,535.80", "Rp 1.250", "461 customers"] {
        assert!(!pattern_hits(good), "{good}");
    }
}

/// The one-scope item is on the checklist of an agent for one brand (a start input `brand`, or a request that names
/// one), not on one for every brand.
#[test]
fn the_one_brand_item_is_for_an_agent_of_one_brand() {
    let brands = ExampleFileInfo {
        name: "raw-transactions.csv".into(),
        value_columns: vec![ValueColumn {
            column: "brand".into(),
            kind: ValueColumnKind::Scope,
            values: vec!["Aurora Run".into(), "Pinewood".into(), "Tidewater".into()],
        }],
        ..ExampleFileInfo::default()
    };
    let scopes = vec!["brand".to_owned()];
    let p2b = include_str!("fixtures/round32-p2b-flow-before-fix.yaml");
    assert!(super::scope::covers_one_scope(p2b, "I want a monthly report", std::slice::from_ref(&brands), &scopes));
    assert!(super::scope::covers_one_scope(
        "graph: {}",
        "report for the brand Aurora Run",
        std::slice::from_ref(&brands),
        &scopes
    ));
    assert!(!super::scope::covers_one_scope(
        "graph: {}",
        "a report of every brand",
        std::slice::from_ref(&brands),
        &scopes
    ));
}

/// Round 33's p2 (defect M): a text result of about 10,700 characters and 19 slides. The judge read the first 12,000
/// characters, the cut fell on slide 3, and it failed "the concept table and the uplift comparison of each country"
/// because it saw them for Indonesia only. Every slide is in what it reads now, with its tables, and a part that does
/// not fit whole is marked.
#[tokio::test]
async fn the_judge_sees_every_slide_of_round_33_and_a_cut_part_is_marked() {
    let end: serde_json::Value = serde_json::from_str(include_str!("fixtures/round33-p2-end.json")).unwrap();
    let mut made = Evidence::read(&[("end".to_owned(), end)], &[]).await;
    made.decks.push(("crm-report-2026-10.pptx".into(), round31_deck(include_str!("fixtures/round33-p2-deck.json"))));
    made.files.push("crm-report-2026-10.pptx".into());
    let limit = config::config().evidence_chars;
    let judged = made.for_judge(limit);
    assert!(judged.chars().count() <= limit + 200, "{} of {limit}", judged.chars().count());
    for slide in 1..=19 {
        assert!(judged.contains(&format!("crm-report-2026-10.pptx, slide {slide} ")), "slide {slide} is shown");
    }
    for code in ["ID", "PH", "MY", "SG", "VN"] {
        let contributions = judged
            .split("\n## ")
            .find(|part| part.contains(&format!("Aurora Run {code}: CRM Contributions")) && part.contains("Uplift"))
            .unwrap_or_else(|| panic!("the contribution slide of {code} with its uplift table: {judged}"));
        assert!(contributions.contains("Concept") && !contributions.contains(evidence::CUT_MARK), "{contributions}");
    }
    // At the old 12,000 the long text result is the one cut, not the slides, and it says so.
    let tight = made.for_judge(12_000);
    assert!(tight.contains("crm-report-2026-10.pptx, slide 19 "), "{tight}");
    let result = tight.split("\n## ").next().unwrap();
    assert!(result.contains(evidence::CUT_MARK) && result.contains("more characters]"), "{result}");
    assert!(
        config::config().judge_prompt.contains("[cut: N more characters]"),
        "the judge is told what the mark means"
    );
}

#[test]
fn a_fair_share_keeps_short_parts_whole_and_cuts_long_ones_at_a_line() {
    let parts = vec![
        ("## a".to_owned(), "short".to_owned()),
        ("## b".to_owned(), (0..200).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n")),
        ("## c".to_owned(), "x".repeat(50)),
    ];
    let shared = evidence::share_out(&parts, 1_200);
    assert!(shared.contains("## a\nshort") && shared.contains(&"x".repeat(50)), "{shared}");
    let long = shared.split("## b\n").nth(1).unwrap().split("\n\n## c").next().unwrap();
    assert!(long.ends_with("more characters]"), "{long}");
    let kept = long.rsplit_once(" [cut:").unwrap().0;
    assert!(kept.lines().last().unwrap().starts_with("line "), "cut at the end of a line: {kept}");
    assert!(shared.chars().count() <= 1_200, "{}", shared.chars().count());
}

/// Round 33's p2: the app asked which figure orders the campaigns (slides 4, 7, 10, 13, 16) and the check sent the
/// builder twice to fix those slides, which it could not do without the answer. They wait now; the Summary slide 18,
/// which the app does not ask about, is still a failure to fix.
#[test]
fn what_the_app_still_asks_about_waits_for_the_answer() {
    let flow = include_str!("fixtures/round33-p2-flow-t1.yaml");
    let pending = super::waiting::pending_slides(flow, &round31_files());
    for slide in [4, 7, 10, 13, 16] {
        assert!(pending.contains(&slide), "campaign slide {slide} is asked about: {pending:?}");
    }
    assert!(!pending.contains(&18), "the Summary slide has the app's rule: {pending:?}");
    let verdicts = vec![
        Verdict {
            id: "app_fresh_figures".into(),
            pass: false,
            reason: "slides 4, 7, 10, 13, 16, 18 still show last period's figures".into(),
        },
        Verdict { id: "c9".into(), pass: false, reason: "Slides 4 and 7 show no campaign topic".into() },
        Verdict { id: "c1".into(), pass: true, reason: String::new() },
        Verdict { id: "c7".into(), pass: false, reason: "no uplift table".into() },
    ];
    let (kept, waiting) = super::waiting::hold(verdicts, &pending);
    assert_eq!(kept.len(), 3, "{kept:?}");
    assert_eq!(kept[0].reason, "slide 18 still show last period's figures");
    assert_eq!(kept[2].reason, "no uplift table", "a reason without slides is as it was");
    assert_eq!(waiting.len(), 2);
    assert_eq!(waiting[0].slides, [4, 7, 10, 13, 16]);
    assert_eq!((waiting[1].id.as_str(), waiting[1].slides.as_slice()), ("c9", [4, 7].as_slice()));
    // Once the step that answers the question is there, nothing waits.
    let answered =
        flow.replacen("graph:\n  nodes:\n", "graph:\n  nodes:\n  - id: campaign_slides\n    type: duckdb.query\n", 1);
    assert_ne!(answered, flow);
    let pending = super::waiting::pending_slides(&answered, &round31_files());
    assert!(!pending.contains(&4), "{pending:?}");
}

/// An item that only waits is not a failure the rounds fix: no fix is asked for, and the chat says it waits.
#[tokio::test]
async fn an_item_that_waits_sends_no_fix_and_the_chat_says_so() {
    let items =
        vec![Item { id: "app_fresh_figures".into(), text: "fresh".into(), required: true, check: Check::Judge }];
    let fixes = Arc::new(Mutex::new(0));
    let fixes_ref = fixes.clone();
    let outcome = rounds::run(
        &items,
        2,
        || async {
            Checked {
                waiting: vec![super::waiting::Waiting { id: "app_fresh_figures".into(), slides: vec![4, 7] }],
                ..Checked::default()
            }
        },
        || async { None },
        move |_| {
            *fixes_ref.lock().unwrap() += 1;
            async { FixOutcome::NoChange }
        },
    )
    .await;
    assert_eq!(outcome.stop, Stop::Passed);
    assert_eq!(*fixes.lock().unwrap(), 0, "nothing is sent to the builder");
    let checklist = Checklist { items };
    let words = super::closing_words(
        &checklist,
        &outcome,
        None,
        None,
        &Meter::for_build(true),
        crate::agent_builder::language::Language::English,
    );
    assert!(words.contains("… fresh (slides 4, 7 wait for your answer)"), "{words}");
    assert!(words.contains("wait for your answer to the question in the chat"), "{words}");
}

#[test]
fn a_short_look_shows_the_parts_in_order_and_cuts_once() {
    let parts: Vec<(String, String)> = (1..=20).map(|n| (format!("## slide {n}"), "word ".repeat(60))).collect();
    let shown = evidence::share_out(&parts, 2_500);
    assert!(shown.starts_with("## slide 1\nword word"), "{shown}");
    assert_eq!(shown.matches(evidence::CUT_MARK).count(), 1, "{shown}");
    assert!(shown.chars().count() <= 2_600, "{}", shown.chars().count());
}

/// Round 33: Haiku answered the narrative `write` with no JSON value three times, and each run was tried again with
/// the agent's model (about Rp 13,500). The router sends no `response_format` to a named model and the step's prompt
/// never asks for JSON, so the cheap run's step now asks for one JSON object of its schema, with room for the answer.
#[test]
fn a_structured_step_on_the_cheap_model_asks_for_json_of_its_schema() {
    let flow = include_str!("fixtures/round33-p2-flow-t1.yaml");
    let drop = &config::config().run_model_drop_params;
    let moved = run::on_cheap_model(flow, "claude-haiku-5-5", drop).unwrap();
    let document: serde_json::Value = serde_saphyr::from_str(&moved).unwrap();
    let nodes = document["graph"]["nodes"].as_array().unwrap();
    let write = nodes.iter().find(|node| node["id"] == "write").unwrap();
    let last = write["prompt_template"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap();
    assert!(last.contains("Answer with one JSON object and nothing else"), "{last}");
    assert!(last.contains("\"summary_lines\""), "the step's own schema is shown: {last}");
    let note = &last[last.find("ANSWER FORMAT").unwrap()..];
    assert!(!note.contains("}}"), "no `}}` that reads as the end of a template value: {note}");
    assert_eq!(write["model"]["completion_params"]["max_tokens"], 12000);
    assert_eq!(write["model"]["name"], "claude-haiku-5-5");
    // Once, and a step with no structured answer is left as it was.
    let twice = run::on_cheap_model(&moved, "claude-haiku-5-5", drop).unwrap();
    assert_eq!(twice.matches("ANSWER FORMAT").count(), 1);
    let plain = "version: \"1\"\ngraph:\n  nodes:\n  - id: ask\n    type: llm\n    model: { provider: graphrt, name: graphrt-auto }\n    prompt_template:\n    - role: user\n      text: hi\n";
    let moved_plain = run::on_cheap_model(plain, "claude-haiku-5-5", drop).unwrap();
    assert!(!moved_plain.contains("ANSWER FORMAT") && !moved_plain.contains("max_tokens"), "{moved_plain}");
}

// ---- Item 373: a small model's build wrote Indonesia's rupiah as dollars ----

/// The USD figures of the example workbook of the report rounds (`template-detail-report.xlsx`, sample data), added up
/// on this computer.
fn item373_ceilings() -> std::collections::HashMap<String, f64> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("template-detail-report.xlsx");
    std::fs::write(&path, include_bytes!("fixtures/item373-template-detail-report.xlsx")).unwrap();
    super::money_scale::ceilings(&[path.display().to_string()], &config::config().money_currencies)
}

/// B-p2 of item 373 (Gemini Flash-Lite repairs) wrote "USD 720,695,525.30" for Indonesia and "USD 326,836,535" for
/// Vietnam: the market's own money labelled USD. `money_format` passes both; `money_scale` fails them, because all USD
/// figures of the example files add up to about USD 516,000. The decks of rounds 31 to 33 (true USD amounts) pass.
#[test]
fn local_money_written_as_usd_fails_and_true_usd_amounts_pass() {
    let ceilings = item373_ceilings();
    let usd = ceilings.get("USD").copied().unwrap_or_default();
    assert!((500_000.0..530_000.0).contains(&usd), "{ceilings:?}");
    assert_eq!(ceilings.len(), 1, "only USD is labelled: {ceilings:?}");
    let files = example_files();
    let known = Known { files: &files, item_scopes: &Default::default(), money_ceilings: &ceilings };
    let item = Item { id: "cur".into(), text: "cur".into(), required: true, check: Check::MoneyScale };
    let check = |made: &Evidence| program::check(&item, &RunEnd::Succeeded, made, &known, config::config()).unwrap();

    let round33 = include_str!("fixtures/round33-p2-deck.json");
    for (name, deck) in [
        ("round 33 p2", round33),
        ("round 32 p2", include_str!("fixtures/round32-p2-deck.json")),
        ("round 32 p1", include_str!("fixtures/round32-p1-deck.json")),
        ("round 31 p2", include_str!("fixtures/round31-p2-deck.json")),
        ("round 31 p1", include_str!("fixtures/round31-p1-deck.json")),
    ] {
        let verdict = check(&round31_made(deck, "deck.pptx"));
        assert!(verdict.pass, "{name}: {verdict:?}");
    }

    let b_p2 = round33.replace("USD 45,043.47", "USD 720,695,525.30");
    assert_ne!(b_p2, round33);
    let verdict = check(&round31_made(&b_p2, "aurora-mbr-2026-10.pptx"));
    assert!(!verdict.pass, "{verdict:?}");
    assert!(
        verdict.reason.contains("USD 720,695,525.30") && verdict.reason.contains("another currency"),
        "{verdict:?}"
    );
    // Vietnam's dong in Indonesian notation, and as a result of a step (not what a person reads: left alone).
    let vn = round33.replace("USD 45,043.47", "USD 326.836.535");
    assert!(!check(&round31_made(&vn, "deck.pptx")).pass);
    let step_only = Evidence {
        texts: vec![Piece { source: "result of step write".into(), text: "USD 720,695,525.30".into() }],
        decks: Vec::new(),
        files: Vec::new(),
    };
    assert!(check(&step_only).pass);
    // Without labelled figures in the example files the app cannot decide: the item is judged.
    let none = Known { files: &files, item_scopes: &Default::default(), money_ceilings: &Default::default() };
    assert!(
        program::check(&item, &RunEnd::Succeeded, &round31_made(&b_p2, "deck.pptx"), &none, config::config()).is_none()
    );
}

/// Item 374's round 3 (R1, R5): the economy agent's run ended "succeeded" before any step that writes, and made
/// nothing. The run item fails, and the judge is not asked about no evidence (six calls in the round).
#[tokio::test]
async fn a_run_that_made_nothing_fails_and_asks_the_judge_nothing() {
    let (db, agent_id) = database_with_agent();
    let cheap = Arc::new(MockModel::new(vec![MockModel::text(&checklist_reply())]));
    let config = test_config();
    let files = example_files();
    let on_progress = |_: BuildProgress| {};
    let setup = Setup {
        db: &db,
        agent_id: &agent_id,
        config: &config,
        cheap: cheap.clone(),
        meter: Meter::with_limits(75_000, 50_000),
        on_progress: &on_progress,
        files: &files,
        structure_note: None,
        with_example_files: true,
        example_paths: &[],
    };
    let run = |_flow: String| async { run_with(Evidence::default()) };
    let fix = |_request: String| async { FixOutcome::NoChange };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
    assert!(result.summary.contains("the run ended without an error but made nothing"), "{}", result.summary);
    assert_eq!(cheap.requests().len(), 1, "the checklist only, no judge");
}

/// Item 378's rerun 4: uc08's turn 4 (an Excel table, an email to the people, the person's approval first) and uc02's
/// turn 3 (a mask for personal data) ended "cannot be built" and the check said all was met, since the brief and the
/// description grow only with a change that is made. The request is now an item of the check, judged on the agent as it
/// is, and the check says it is not met.
#[tokio::test]
async fn a_request_that_could_not_be_built_is_a_failing_item_of_the_check_until_the_agent_does_it() {
    let (db, agent_id) = database_with_agent();
    let lost = "Hasilnya dua file: notulen (Markdown atau Word) dan tabel tugas (Excel). Sebelum dikirim ke peserta lewat email, saya mau melihat dan menyetujuinya dulu.";
    crate::agent_builder::unbuilt::record(&db, &agent_id, lost);
    let cheap = Arc::new(MockModel::new(vec![
        MockModel::text(
            r#"{"items": [{"id": "c1", "text": "Runs on the 3rd at 9", "required": true, "check": {"kind": "judge"}}]}"#,
        ),
        MockModel::text(
            r#"{"results": [{"id": "c1", "pass": true}, {"id": "unbuilt_1", "pass": false, "reason": "no step writes an Excel table or asks before the email"}]}"#,
        ),
    ]));
    let config = test_config();
    let on_progress = |_: BuildProgress| {};
    let setup = Setup {
        db: &db,
        agent_id: &agent_id,
        config: &config,
        cheap: cheap.clone(),
        meter: Meter::with_limits(25_000, 50_000),
        on_progress: &on_progress,
        files: &[],
        structure_note: None,
        with_example_files: false,
        example_paths: &[],
    };
    let run = |_flow: String| async { panic!("no run without example files") };
    let fix = |_request: String| async { FixOutcome::NoChange };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
    assert!(!result.passed, "{}", result.summary);
    assert!(result.summary.contains("1 of 2"), "the lost request counts: {}", result.summary);
    assert!(result.summary.contains("tabel tugas"), "{}", result.summary);
    let judged = format!("{:?}", cheap.requests()[1].messages);
    assert!(judged.contains("unbuilt_1") && judged.contains("tabel tugas"), "the judge is asked about it: {judged}");
    // It stays kept while it fails, and the checklist the build kept does not hold it.
    assert_eq!(crate::agent_builder::unbuilt::kept(&db, &agent_id), vec![lost.to_owned()]);
    let kept: Checklist = serde_json::from_value(
        db.get_agent_setting(&agent_id, checklist::SETTING_KEY).unwrap().expect("a kept checklist"),
    )
    .unwrap();
    assert!(kept.items.iter().all(|item| !item.id.starts_with("unbuilt_")), "{kept:?}");
}

/// The same request once the agent does it: the item passes and is no longer kept.
#[tokio::test]
async fn a_request_the_agent_now_does_is_no_longer_kept() {
    let (db, agent_id) = database_with_agent();
    crate::agent_builder::unbuilt::record(&db, &agent_id, "Ask me before the email is sent.");
    let cheap = Arc::new(MockModel::new(vec![
        MockModel::text(
            r#"{"items": [{"id": "c1", "text": "Runs on the 3rd at 9", "required": true, "check": {"kind": "judge"}}]}"#,
        ),
        MockModel::text(r#"{"results": [{"id": "c1", "pass": true}, {"id": "unbuilt_1", "pass": true}]}"#),
    ]));
    let config = test_config();
    let on_progress = |_: BuildProgress| {};
    let setup = Setup {
        db: &db,
        agent_id: &agent_id,
        config: &config,
        cheap,
        meter: Meter::with_limits(25_000, 50_000),
        on_progress: &on_progress,
        files: &[],
        structure_note: None,
        with_example_files: false,
        example_paths: &[],
    };
    let run = |_flow: String| async { panic!("no run without example files") };
    let fix = |_request: String| async { FixOutcome::NoChange };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
    assert!(result.passed, "{}", result.summary);
    assert!(crate::agent_builder::unbuilt::kept(&db, &agent_id).is_empty());
}

fn setup_for<'a>(
    db: &'a Database,
    agent_id: &'a str,
    config: &'a BriefCheckConfig,
    cheap: Arc<MockModel>,
    files: &'a [ExampleFileInfo],
    on_progress: &'a (dyn Fn(BuildProgress) + Send + Sync),
) -> Setup<'a> {
    Setup {
        db,
        agent_id,
        config,
        cheap,
        meter: Meter::with_limits(75_000, 50_000),
        on_progress,
        files,
        structure_note: None,
        with_example_files: true,
        example_paths: &[],
    }
}

const PLUGIN_ERROR: &str =
    "iteration item 0 failed: `detect` knows email, phone, nik, npwp, card, account, person, address; not: credit_card";

/// Item 378's rerun 8 (uc04, uc10): the check ended "0 of N items met" because the agent did not run, said so in the chat,
/// and the agent was saved looking finished. Now an agent that still stops with a run error after the fixes is marked not
/// ready, said first in the chat, and shows in the lists of what needs the person; the plugin's own words are in the
/// request of the fix.
#[tokio::test]
async fn an_agent_that_still_stops_with_a_run_error_after_the_fixes_is_marked_not_ready() {
    let (db, agent_id) = database_with_agent();
    let cheap =
        Arc::new(MockModel::new(vec![MockModel::text(&checklist_reply()), MockModel::text(r#"{"results": []}"#)]));
    let (config, files, on_progress) = (test_config(), example_files(), |_: BuildProgress| {});
    let setup = setup_for(&db, &agent_id, &config, cheap, &files, &on_progress);
    let run = |_flow: String| async {
        RunOutcome {
            end: RunEnd::Failed { step: "mask_subject".into(), error: PLUGIN_ERROR.into() },
            ..run_with(Evidence::default())
        }
    };
    let requests = Mutex::new(Vec::new());
    let fix = |request: String| {
        requests.lock().unwrap().push(request);
        let before = db.get_agent(&agent_id).unwrap().current_version;
        db.update_agent_flow(&agent_id, &format!("{P2_AGENT}\n# tried"), "tried").unwrap();
        async move { FixOutcome::Changed(Fixed { summary: "tried".into(), previous_version: before }) }
    };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();

    assert!(!result.passed && !result.ready, "{}", result.summary);
    assert!(result.summary.starts_with("Not ready to run:"), "{}", result.summary);
    assert!(result.summary.contains("not: credit_card"), "the plugin's words are in the chat: {}", result.summary);
    let requests = requests.into_inner().unwrap();
    assert!(!requests.is_empty() && requests[0].contains("`detect` knows email, phone, nik"), "{requests:?}");
    // The mark is kept with the agent as it is now, and the Problems list shows it.
    let mark = crate::agent_builder::readiness::current(&db, &agent_id).expect("marked not ready");
    assert!(mark.reason.contains("mask_subject") && mark.reason.contains("credit_card"), "{mark:?}");
}

#[tokio::test]
async fn an_agent_that_runs_to_the_end_is_ready_and_loses_an_earlier_mark() {
    let (db, agent_id) = database_with_agent();
    let version = db.get_agent(&agent_id).unwrap().current_version;
    crate::agent_builder::readiness::mark(&db, &agent_id, version, "step `x` failed: old").unwrap();
    let cheap = Arc::new(MockModel::new(vec![
        MockModel::text(&checklist_reply()),
        MockModel::text(r#"{"results": [{"id": "c7", "pass": true}]}"#),
    ]));
    let (config, files, on_progress) = (test_config(), example_files(), |_: BuildProgress| {});
    let setup = setup_for(&db, &agent_id, &config, cheap, &files, &on_progress);
    let run = |_flow: String| async { run_with(fixed_deck()) };
    let fix = |_request: String| async { FixOutcome::NoChange };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
    assert!(result.ready, "{}", result.summary);
    assert!(crate::agent_builder::readiness::current(&db, &agent_id).is_none());
    assert!(!result.summary.starts_with("Not ready"), "{}", result.summary);
}

/// An item of the request that is not met is not a run error: the agent ran, it is ready.
#[tokio::test]
async fn an_item_that_is_not_met_does_not_make_an_agent_that_runs_not_ready() {
    let (db, agent_id) = database_with_agent();
    let cheap = Arc::new(MockModel::new(vec![
        MockModel::text(&checklist_reply()),
        MockModel::text(r#"{"results": [{"id": "c7", "pass": false, "reason": "no change in the paragraphs"}]}"#),
    ]));
    let (config, files, on_progress) = (test_config(), example_files(), |_: BuildProgress| {});
    let setup = setup_for(&db, &agent_id, &config, cheap, &files, &on_progress);
    let run = |_flow: String| async { run_with(round30_deck()) };
    let fix = |_request: String| async { FixOutcome::NoChange };
    let result = check_agent(&setup, run, fix).await.unwrap().unwrap();
    assert!(!result.passed && result.ready, "{}", result.summary);
    assert!(crate::agent_builder::readiness::current(&db, &agent_id).is_none());
}

#[test]
fn a_run_that_ended_well_with_items_that_failed_does_not_pass_the_run_item_and_the_other_items_are_still_checked() {
    let item = |id: &str, check: Check| Item { id: id.into(), text: id.into(), required: true, check };
    let end = RunEnd::Partial { reason: "step \"Check each\" failed on 2 of 5 sample items: missing output".into() };
    let config = config::config();
    let known = Known {
        files: &[],
        item_scopes: &std::collections::HashMap::new(),
        money_ceilings: &std::collections::HashMap::new(),
    };
    let evidence = Evidence::default();
    let run =
        program::check(&item("run", Check::RunOk), &end, &evidence, &known, config).expect("the run item is decided");
    assert!(!run.pass && run.reason.contains("2 of 5 sample items"), "{run:?}");
    // What the steps made is checked as for any run (here: no zero amount in nothing), not skipped as after a failed run.
    let other = program::check(&item("money", Check::NoZeroMoney), &end, &evidence, &known, config);
    assert!(other.as_ref().is_none_or(|verdict| verdict.pass), "{other:?}");
    // The same run ended without items that failed passes the run item as before (it made nothing here: the other rule).
    assert!(program::check(&item("run", Check::RunOk), &RunEnd::Succeeded, &evidence, &known, config).is_some());
}

/// Phase 4 of the agent harness audit: an agent step is checked by what it makes, and one that the check run stopped at
/// its limit (forced to answer) did not finish its work.
#[test]
fn an_agent_step_stopped_at_its_limit_is_not_a_run_without_an_error() {
    use crate::agent_builder::test_run::{rewrite, runner};
    let flow = r#"
version: "1"
name: triage
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: request, type: paragraph, required: true } ] }
    - id: triage
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "{{#start.request#}}"
      tools: [files/*]
    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [triage, text] } ] }
  edges:
    - { source: start, target: triage }
    - { source: triage, target: end }
"#;
    let plan = rewrite::plan(flow, rewrite::Mode::Real, &crate::flow::TrustedHosts::none(), None).unwrap();
    let ended_with = |reason: &str| runner::Execution {
        ended: runner::Ended::Succeeded,
        succeeded: vec!["triage".into(), "end".into()],
        outputs: [("triage".to_owned(), serde_json::json!({ "text": "done", "stopped_reason": reason }))]
            .into_iter()
            .collect(),
        model_calls: 1,
        missing_plugins: Vec::new(),
        tokens: Vec::new(),
        files: Vec::new(),
        partial: Vec::new(),
        denied_calls: Vec::new(),
    };
    for reason in ["max_iterations", "max_tool_calls", "budget"] {
        let said = run::agent_steps_at_their_limit(&plan, &ended_with(reason)).expect(reason);
        assert!(said.contains("`triage`") && said.contains(reason), "{said}");
    }
    assert_eq!(run::agent_steps_at_their_limit(&plan, &ended_with("completed")), None);
}
