//! The p1 draft of the first loop round (gpt-5.4-mini as the builder), replayed through what the
//! app does for what it got wrong. No model is called.

use serde_json::Value as Json;

use super::example_inputs;
use super::file_structure::ExampleFileInfo;

/// p1 as the model wrote it eight times: the deck input is also used to read a workbook tab.
const P1: &str = include_str!("loop1_fixtures/p1-loop1.yaml");

fn workbook(name: &str, sheets: &[&str]) -> ExampleFileInfo {
    ExampleFileInfo {
        name: name.into(),
        sheets: sheets.iter().map(|sheet| (*sheet).to_owned()).collect(),
        ..ExampleFileInfo::default()
    }
}

fn p1_files() -> Vec<ExampleFileInfo> {
    vec![
        workbook(
            "template-detail-report.xlsx",
            &["summary not welcom", "New Vs Existing", "Uplift", "campaign_detail", "campaign_wa"],
        ),
        workbook("monthly-segment-campaign.xlsx", &["Segment Summary Collab", "Uplift Summary"]),
        ExampleFileInfo { name: "raw-transactions.csv".into(), ..ExampleFileInfo::default() },
        ExampleFileInfo { name: "sku-2026-10.parquet".into(), ..ExampleFileInfo::default() },
        ExampleFileInfo { name: "aurora-mbr-2026-09.pptx".into(), ..ExampleFileInfo::default() },
    ]
}

fn start_inputs(flow: &str) -> Vec<String> {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["type"] == "start")
        .flat_map(|node| node["variables"].as_array().unwrap().clone())
        .filter(|variable| variable["type"] == "file")
        .map(|variable| variable["variable"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_a_deck_input_that_also_read_a_workbook_tab_stays_the_deck_input() {
    assert_eq!(start_inputs(P1).len(), 5);
    let merged = example_inputs::merge_inputs_of_one_workbook(P1.to_owned(), &p1_files());

    let inputs = start_inputs(&merged);
    assert_eq!(inputs.len(), 5, "one file input per attached file is kept: {inputs:?}");
    assert!(inputs.contains(&"last_deck".to_owned()));
    assert!(
        merged.contains("template: \"uploads/{{#start.last_deck#}}\"")
            || merged.contains("uploads/{{#start.last_deck#}}")
    );
    // The tab of the template workbook is read through the workbook's own input now.
    let document: Json = serde_saphyr::from_str(&merged).unwrap();
    let step =
        document["graph"]["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "read_template_summary").unwrap();
    assert_eq!(step["input"], "uploads/{{#start.crm_summary_file#}}");
    // The attached files all have an input, so nothing is sent back for a missing one.
    let problem = example_inputs::example_inputs_problem(&merged, &p1_files()).unwrap_or_default();
    assert!(!problem.contains("example files"), "{problem}");
}

/// p2 of the second round after the merge: two inputs read sheets of one workbook and became one,
/// and nothing reads the other workbook.
const P2_MERGED: &str = include_str!("loop1_fixtures/p2-loop2-merged.yaml");

#[test]
fn a_workbook_no_input_reads_is_named_when_the_attached_files_outnumber_the_inputs() {
    let problem = example_inputs::example_inputs_problem(P2_MERGED, &p1_files()).unwrap();

    assert!(problem.contains("has 4 `type: file` inputs"), "{problem}");
    assert!(
        problem.contains("no step reads a sheet of `template-detail-report.xlsx` through an input of its own yet"),
        "{problem}"
    );
}

/// p1 of the second round: the facts come from a named query of a step with `queries`.
const P1_ROUND2: &str = include_str!("loop1_fixtures/p1-loop2.yaml");

#[test]
fn a_check_of_two_totals_of_one_table_is_found_when_the_facts_come_from_a_named_query() {
    let problem = super::cross_source::rule_compares_one_source(P1_ROUND2).unwrap();

    assert!(problem.contains("`mismatch_email_wa`"), "{problem}");
    assert!(problem.contains("alone"), "{problem}");
}

/// p1 of the third round: segment numbers with no country key, told under each country.
const P1_ROUND3: &str = include_str!("loop1_fixtures/p1-loop3.yaml");

#[test]
fn segments_with_no_country_key_told_under_each_country_go_back_even_through_a_named_query() {
    let problem = super::entity_grain::fact_without_the_entry_key(P1_ROUND3).unwrap();

    assert!(problem.contains("`segments` has no `country` key"), "{problem}");
    assert!(!problem.contains("`countries` has no"), "{problem}");
}
