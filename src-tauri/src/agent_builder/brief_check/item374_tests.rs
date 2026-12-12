//! The faults item 374's economy round (Gemini build, p2) got past the check, with what that run made: its deck
//! replayed with no model (`live_eval::check_replay`, the agent's own steps on the generic dataset) and the text result
//! of the real run (masked as the judge read it). No cell of the person's data is in these fixtures.

use std::collections::{BTreeSet, HashMap};

use super::checklist::{self, Check, Item};
use super::config;
use super::evidence::{Evidence, Piece};
use super::program::{self, Known, RunEnd, Verdict};
use super::{run, scope, waiting};
use crate::agent_builder::file_structure::{DeckFacts, ExampleFileInfo, ValueColumn, ValueColumnKind};

const DECK: &str = include_str!("fixtures/item374-economy-deck.json");
const END: &str = include_str!("fixtures/item374-economy-end.txt");
const FLOW: &str = include_str!("fixtures/item374-economy-flow-before-check.yaml");
const CHECKLIST: &str = include_str!("fixtures/item374-economy-checklist-reply.json");
const P2_REQUEST: &str =
    "I want a monthly report on how our CRM channels performed. We have an Excel file with the numbers per country.";

fn deck(json: &str) -> DeckFacts {
    serde_json::from_str(json).unwrap()
}

/// The template deck of the rounds and the brands of the transactions, as the example files show them.
fn files() -> Vec<ExampleFileInfo> {
    vec![
        ExampleFileInfo {
            name: "aurora-mbr-2026-09.pptx".into(),
            deck_facts: Some(deck(include_str!("fixtures/round31-template-deck.json"))),
            ..ExampleFileInfo::default()
        },
        ExampleFileInfo {
            name: "raw-transactions.csv".into(),
            value_columns: vec![ValueColumn {
                column: "brand".into(),
                kind: ValueColumnKind::Scope,
                values: vec!["Aurora Run".into(), "Pinewood".into(), "Tidewater".into()],
            }],
            ..ExampleFileInfo::default()
        },
    ]
}

fn made(deck_json: &str, end: Option<&str>) -> Evidence {
    let name = "aurora-mbr-2026-10.pptx".to_owned();
    Evidence {
        texts: end
            .map(|text| vec![Piece { source: "result of step end".into(), text: text.to_owned() }])
            .unwrap_or_default(),
        decks: vec![(name.clone(), deck(deck_json))],
        files: vec![name],
    }
}

fn item(id: &str, check: Check) -> Item {
    Item { id: id.into(), text: id.into(), required: true, check }
}

fn verdict(check: Check, result: &Evidence, item_scopes: &HashMap<String, String>) -> Verdict {
    let files = files();
    let known = Known { files: &files, item_scopes, money_ceilings: &HashMap::new() };
    program::check(&item("x", check), &RunEnd::Succeeded, result, &known, config::config()).expect("decided")
}

fn brand_items() -> HashMap<String, String> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("raw-transactions.csv");
    std::fs::write(&path, include_str!("fixtures/round32-campaign-brands.csv")).unwrap();
    let words = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    let campaigns = scope::item_scopes(&[path.display().to_string()], &words(&["campaign"]), &words(&["brand"]));
    scope::with_scope_names(campaigns, &files(), &words(&["brand"]))
}

/// P4: the title slide kept "September 2026" over October's figures, and the check passed it: a period is not a
/// figure. A text of the template that names a month and is on the same slide unchanged is last period's now. The
/// campaign slides wait for the person's answer; the title slide does not, and goes to the builder alone.
#[test]
fn the_title_slide_that_keeps_last_month_fails() {
    let found = verdict(Check::DeckRefreshed, &made(DECK, None), &HashMap::new());
    assert!(!found.pass, "{found:?}");
    assert!(found.reason.contains("slide 1 still names last period (\"September 2026\")"), "{found:?}");
    assert!(found.reason.contains("slides 4, 7, 10, 13, 16 still show last period's figures"), "{found:?}");

    let pending: BTreeSet<usize> = [4, 7, 10, 13, 16].into_iter().collect();
    let (kept, waiting) = waiting::hold(vec![found], &pending);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].slides, [4, 7, 10, 13, 16]);
    assert_eq!(kept.len(), 1, "the title slide is not waiting");
    assert_eq!(kept[0].reason, "slide 1 still names last period (\"September 2026\")");

    // The decks of rounds 31 to 33 wrote the month on the title slide (`2026-10`).
    for (name, json) in [
        ("round 31 p2", include_str!("fixtures/round31-p2-deck.json")),
        ("round 32 p1", include_str!("fixtures/round32-p1-deck.json")),
        ("round 32 p2", include_str!("fixtures/round32-p2-deck.json")),
        ("round 33 p2", include_str!("fixtures/round33-p2-deck.json")),
    ] {
        let found = verdict(Check::DeckRefreshed, &made(json, None), &HashMap::new());
        assert!(!found.reason.contains("names last period"), "{name}: {found:?}");
    }
}

/// P6: "45043.47" under "CRM Sales (USD)", where the template wrote "USD 53,088". The cell names no currency of its own,
/// so the patterns of `bad_money_patterns` did not see it.
#[test]
fn a_raw_amount_under_a_money_heading_fails() {
    let found = verdict(Check::MoneyFormat, &made(DECK, Some(END)), &HashMap::new());
    assert!(!found.pass, "{found:?}");
    assert!(
        found.reason.contains("\"45043.47\" under \"CRM Sales (USD)\" on slide 2 of aurora-mbr-2026-10.pptx"),
        "{found:?}"
    );
    let formatted =
        verdict(Check::MoneyFormat, &made(include_str!("fixtures/round31-p1-deck.json"), None), &HashMap::new());
    assert!(formatted.pass, "{formatted:?}");
}

/// P5: the report entries "Indonesia Pinewood" and "Philippines Tidewater" in Aurora Run's report. They name the brands
/// and none of their campaigns, and the agent's brand input is the optional `brand_filter`: the one-brand item was not
/// on the checklist, and its check looked for campaigns only.
#[test]
fn the_other_brands_of_the_economy_report_are_caught() {
    let words = vec!["brand".to_owned()];
    assert!(scope::covers_one_scope(FLOW, P2_REQUEST, &files(), &words), "the `brand_filter` input");
    let no_input = "graph:\n  nodes:\n  - id: start\n    type: start\n    variables: []\n";
    assert!(scope::covers_one_scope(no_input, P2_REQUEST, &files(), &words), "the deck names Aurora Run only");
    let without_deck: Vec<ExampleFileInfo> = files().into_iter().filter(|file| file.deck_facts.is_none()).collect();
    assert!(!scope::covers_one_scope(no_input, "a report of every brand", &without_deck, &words));

    let found = verdict(Check::OneScope { items: vec![], scope: vec![] }, &made(DECK, Some(END)), &brand_items());
    assert!(!found.pass, "{found:?}");
    assert!(found.reason.contains("other brands than Aurora Run"), "{found:?}");
    assert!(found.reason.contains("Pinewood") && found.reason.contains("Tidewater"), "{found:?}");

    // One brand in the decks of rounds 31 to 33 (round 32's p2 named the other brands' campaigns, caught before).
    for (name, json) in [
        ("round 31 p2", include_str!("fixtures/round31-p2-deck.json")),
        ("round 32 p1", include_str!("fixtures/round32-p1-deck.json")),
        ("round 33 p2", include_str!("fixtures/round33-p2-deck.json")),
    ] {
        let found = verdict(Check::OneScope { items: vec![], scope: vec![] }, &made(json, None), &brand_items());
        assert!(found.pass, "{name}: {found:?}");
    }
}

/// P7: the item "The figures come from the Excel data, the transaction CSV and the SKU Parquet files" failed because the
/// report does not name its sources, and two fixes (about Rp 10,700) put "figures are drawn from the Excel data" in the
/// report. Such an item is left out; the others stay.
#[test]
fn an_item_about_where_the_figures_come_from_is_left_out() {
    let config = config::config();
    let made = checklist::parse(CHECKLIST, config.max_items).unwrap();
    assert!(made.items.iter().any(|item| item.id == "c2"));
    let kept = checklist::without_dropped(made, &config.checklist_drop_patterns).unwrap();
    let ids: Vec<&str> = kept.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["c1", "c3", "c4", "c5", "c6"]);
    for golden in [include_str!("fixtures/p1-golden-checklist.json"), include_str!("fixtures/p2-golden-checklist.json")]
    {
        let golden: checklist::Checklist = serde_json::from_str(golden).unwrap();
        let count = golden.items.len();
        let kept = checklist::without_dropped(golden, &config.checklist_drop_patterns).unwrap();
        assert_eq!(kept.items.len(), count, "the golden checklists keep every item");
    }
    // A program check is the app's: it is never left out by its words.
    let program_item = checklist::Checklist {
        items: vec![Item {
            id: "c9".into(),
            text: "Figures come from the data".into(),
            required: true,
            check: Check::Mentions { terms: vec!["Email".into()] },
        }],
    };
    assert!(checklist::without_dropped(program_item, &config.checklist_drop_patterns).is_some());
}

/// P8: the narrative step asks itself again up to twice when its answer breaks one of its `revise` checks. Each round
/// on the cheap model sends the whole prompt again (about 70,000 tokens in item 374's runs): at most one round now.
#[test]
fn the_cheap_run_asks_a_step_again_once_at_most() {
    let config = config::config();
    let rounds_of = |yaml: &str| -> Vec<u64> {
        let document: serde_json::Value = serde_saphyr::from_str(yaml).unwrap();
        document["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|node| node.pointer("/data/revise/max_rounds").or_else(|| node.pointer("/revise/max_rounds")))
            .filter_map(serde_json::Value::as_u64)
            .collect()
    };
    assert_eq!(rounds_of(FLOW), [2]);
    let moved = run::on_cheap_model(FLOW, &config.run_model, &config.run_model_drop_params).unwrap();
    assert_eq!(rounds_of(&moved), [config.run_model_revise_rounds]);
    assert_eq!(config.run_model_revise_rounds, 1);
}

// ---- Round 2 (2026-12-12): the decks of the saved runs ----

const R2_GOOD: &str = include_str!("fixtures/item374-r2-good-deck.json");
const R2_ECONOMY: &str = include_str!("fixtures/item374-r2-economy-deck.json");

/// Q1: the good build's deck wrote October's paragraph over September's concept and "New Vs Existing" tables. The
/// slide's figures as a whole were not the template's, and the check passed it: each table is compared now.
#[test]
fn a_table_left_as_last_month_fails_under_a_new_paragraph() {
    let found = verdict(Check::DeckRefreshed, &made(R2_GOOD, None), &HashMap::new());
    assert!(!found.pass, "{found:?}");
    assert!(
        found.reason.contains("the tables of slides 2, 5, 8, 11, 14 still show last period's figures"),
        "{found:?}"
    );
    assert!(!found.reason.contains("names last period"), "its title slide says 2026-10: {found:?}");
    // The economy build's tables hold October's figures; its title slide does not.
    let economy = verdict(Check::DeckRefreshed, &made(R2_ECONOMY, None), &HashMap::new());
    assert!(!economy.reason.contains("the tables of"), "{economy:?}");
    assert!(economy.reason.contains("slide 1 still names last period (\"September 2026\")"), "{economy:?}");
}

/// Q7: "local sales of 4,225,942,346.20" (no currency) and "Open rate: 0.295", "CTR: 0.0235" (ratios) in the good
/// build's deck.
#[test]
fn money_without_its_currency_and_raw_ratios_fail() {
    let money = verdict(Check::MoneyFormat, &made(R2_GOOD, None), &HashMap::new());
    assert!(!money.pass && money.reason.contains("sales of 4,225,942,346.20"), "{money:?}");
    let rates = verdict(Check::RateFormat, &made(R2_GOOD, None), &HashMap::new());
    assert!(!rates.pass && rates.reason.contains("rate: 0.295"), "{rates:?}");
    // The economy deck writes its rates as percentages ("Open rate: 47.87%"); its money cell is raw (P6).
    assert!(verdict(Check::RateFormat, &made(R2_ECONOMY, None), &HashMap::new()).pass);
    let economy = verdict(Check::MoneyFormat, &made(R2_ECONOMY, None), &HashMap::new());
    assert!(!economy.pass && economy.reason.contains("45043.47"), "{economy:?}");
    // No false failure on the decks of rounds 31 to 33 for the rates.
    for json in [
        include_str!("fixtures/round31-p2-deck.json"),
        include_str!("fixtures/round32-p2-deck.json"),
        include_str!("fixtures/round33-p2-deck.json"),
    ] {
        assert!(verdict(Check::RateFormat, &made(json, None), &HashMap::new()).pass);
    }
}

// ---- Round 3 (2026-12-12) ----

/// R1: the economy agent's `read_campaign_detail` had no edge into it; graphrt compiled it and the run ended
/// "succeeded" before `write` and the deck step. The step is named; the good agent and every recorded flow of rounds
/// 31 to 33 and item 374 have none.
#[tokio::test]
async fn a_step_no_edge_leads_to_is_found() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
    let economy = include_str!("fixtures/item374-r3-economy-flow-final.yaml");
    assert_eq!(
        crate::flow::find_unreachable_steps(economy).unwrap(),
        ["read_campaign_detail", "read_campaign_detail_personal_data_check"]
    );
    for (name, flow) in [
        ("round 3 good", include_str!("fixtures/item374-r3-good-flow-final.yaml")),
        ("round 2 economy", include_str!("fixtures/item374-r2-economy-flow-t5.yaml")),
        ("round 2 good", include_str!("fixtures/item374-r2-good-flow-t5.yaml")),
        ("round 1 economy", include_str!("fixtures/item374-economy-flow-t1.yaml")),
        ("round 33 p2", include_str!("fixtures/round33-p2-flow-t1.yaml")),
        ("round 32 p2", include_str!("fixtures/round32-p2-flow-before-fix.yaml")),
        ("round 31 p1", include_str!("fixtures/round31-p1-flow-t1.yaml")),
        ("round 31 p2", include_str!("fixtures/round31-p2-flow-t1.yaml")),
    ] {
        let found = crate::flow::find_unreachable_steps(flow);
        assert!(found.as_ref().is_ok_and(Vec::is_empty), "{name}: {found:?}");
    }
    crate::plugins::active::publish_catalog(None);
}
