//! The monthly report from a CSV, on the fixture files: the example input and the result wanted.
//! The agent's versions are stood in for by functions over the real input file, so the loop is
//! measured with no model.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;
use refine::{refine, Fixed, Limits, RunResult};

fn fixture(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-pairs").join(name).to_string_lossy().into_owned()
}

/// What the first draft of the agent made: the regions' orders and revenue, and a total of the
/// first region only; no Share column.
fn first_draft(input: &str) -> String {
    let (totals, _) = totals_of(input);
    let north = totals.get("North").copied().unwrap_or_default();
    let mut text = String::from("Region,Orders,Revenue\n");
    for (region, (orders, revenue)) in &totals {
        text.push_str(&format!("{region},{orders},{revenue}\n"));
    }
    text.push_str(&format!("Total,{},{}\n", north.0, north.1));
    text
}

/// What the agent made after it was told about the gaps: every figure worked out from the input.
fn fixed_draft(input: &str) -> String {
    let (totals, (orders, revenue)) = totals_of(input);
    let mut text = String::from("Region,Orders,Revenue,Share\n");
    for (region, (region_orders, region_revenue)) in &totals {
        let share = f64::from(*region_revenue) * 100.0 / f64::from(revenue);
        text.push_str(&format!("{region},{region_orders},{region_revenue},{share:.1}%\n"));
    }
    text.push_str(&format!("Total,{orders},{revenue},100%\n"));
    text
}

fn totals_of(input: &str) -> (BTreeMap<String, (u32, u32)>, (u32, u32)) {
    let mut totals: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    for line in input.lines().skip(1) {
        let cells: Vec<&str> = line.split(',').collect();
        let (orders, revenue) = (cells[2].parse::<u32>().unwrap_or(0), cells[3].parse::<u32>().unwrap_or(0));
        let entry = totals.entry(cells[1].to_owned()).or_default();
        entry.0 += orders;
        entry.1 += revenue;
    }
    let all = totals.values().fold((0, 0), |sum, value| (sum.0 + value.0, sum.1 + value.1));
    (totals, all)
}

#[tokio::test]
async fn the_loop_takes_a_first_draft_that_misses_the_total_and_a_column_to_a_full_match() {
    let input = std::fs::read_to_string(fixture("transactions.csv")).unwrap();
    let expected = vec![Facts::read(std::path::Path::new(&fixture("monthly-summary-expected.csv"))).await.unwrap()];
    let version = std::cell::Cell::new(0_u8);
    let requests = std::cell::RefCell::new(Vec::new());
    let outcome = refine::refine(
        &expected,
        Language::English,
        Limits::default(),
        || {
            let text = if version.get() == 0 { first_draft(&input) } else { fixed_draft(&input) };
            let result = RunResult {
                produced: vec![Facts::from_text("monthly-summary.csv", &text)],
                model_calls: 3,
                flow_yaml: "graph: {}".into(),
                not_run: None,
            };
            async move { result }
        },
        |request| {
            requests.borrow_mut().push(request);
            version.set(1);
            async move {
                Some(Fixed {
                    summary: "Added the Share column and the total of all regions".into(),
                    previous_version: 1,
                })
            }
        },
    )
    .await;
    assert_eq!(outcome.stop, Stop::Matched);
    let percents: Vec<u32> = outcome.rounds.iter().map(|round| round.percent).collect();
    // Before: figures and columns of the example are partly missing. After: all of them are there.
    assert!(percents[0] < 80 && percents[1] == 100, "{percents:?}");
    let asked = requests.borrow();
    assert!(asked[0].contains("\"Share\"") && asked[0].contains("2,079,567"), "{}", asked[0]);
    assert_eq!((outcome.run_calls, outcome.builder_calls), (6, 1));
    // What the person reads when it is done.
    assert_eq!(closing_words(&outcome, Language::English), "The agent's result matches your example after 1 fix(es).");
    assert!(closing_words(&outcome, Language::Indonesian).contains("setelah 1 perbaikan"));
}

#[tokio::test]
async fn the_builder_is_told_the_structure_of_the_result_but_not_its_values() {
    let note = request_note(&[fixture("monthly-summary-expected.csv")]).await.unwrap().unwrap();
    assert!(note.contains("columns Region, Orders, Revenue, Share") && note.contains("figures"), "{note}");
    assert!(!note.contains("2,079,567") && !note.contains("1,234,567"), "{note}");
    assert!(request_note(&[]).await.unwrap().is_none());
}

#[tokio::test]
async fn a_summary_for_the_chat_names_what_is_left_when_the_limits_are_reached() {
    let expected = vec![Facts::from_text("e.csv", "Region,Share\nNorth,59.4%\n")];
    let outcome = refine(
        &expected,
        Language::Indonesian,
        Limits { max_fixes: 1, max_model_calls: 10 },
        || async {
            RunResult {
                produced: vec![Facts::from_text("o.csv", "Region\nNorth\n")],
                flow_yaml: "x".into(),
                ..RunResult::default()
            }
        },
        |_| async { Some(Fixed { summary: "s".into(), previous_version: 1 }) },
    )
    .await;
    let words = closing_words(&outcome, Language::Indonesian);
    assert!(words.contains("belum sepenuhnya cocok") && words.contains("kolom yang belum ada"), "{words}");
}
