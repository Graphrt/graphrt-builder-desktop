//! The drafts of the seventh retest (gpt-5.4-mini as the builder), replayed through the checks that
//! were added for what they got wrong. No model is called: each document is the one the builder
//! wrote, so these show what the app now does with it.

use serde_json::Value as Json;

use super::file_structure::{ExampleFileInfo, SheetColumns};
use super::*;

/// p1 after the app's first repair rounds: two inputs read sheets of one workbook.
const P1: &str = include_str!("eval7_fixtures/p1-eval7.yaml");

fn workbook(name: &str, sheets: &[&str]) -> ExampleFileInfo {
    ExampleFileInfo {
        name: name.into(),
        sheets: sheets.iter().map(|sheet| (*sheet).to_owned()).collect(),
        sheet_columns: sheets
            .iter()
            .map(|sheet| SheetColumns { sheet: (*sheet).to_owned(), columns: Vec::new() })
            .collect(),
        ..ExampleFileInfo::default()
    }
}

/// The five files p1 attached (structure only).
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
        .map(|variable| variable["variable"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_a_draft_with_two_inputs_for_one_workbook_is_the_problem_the_model_could_not_mend() {
    let problem = example_inputs::example_inputs_problem(P1, &p1_files()).unwrap();

    assert!(
        problem.contains("inputs `template_workbook` and `crm_summary_file` read sheets of the same workbook"),
        "{problem}"
    );
    // The words now say which input stays, which one goes and where the sheets are read.
    assert!(problem.contains("keep `template_workbook`"), "{problem}");
    assert!(problem.contains("delete the input `crm_summary_file`"), "{problem}");
}

#[test]
fn a_the_two_inputs_become_one_without_asking_the_model() {
    let merged = example_inputs::merge_inputs_of_one_workbook(P1.to_owned(), &p1_files());

    let inputs = start_inputs(&merged);
    assert!(inputs.contains(&"template_workbook".to_owned()), "{inputs:?}");
    assert!(!inputs.contains(&"crm_summary_file".to_owned()), "{inputs:?}");
    assert!(!merged.contains("start.crm_summary_file"), "every read of the dropped input moved");
    assert_eq!(merged.matches("start.template_workbook").count(), 6, "five tabs plus the summary block step");
    // What is left no longer reads one workbook through two inputs.
    let problem = example_inputs::example_inputs_problem(&merged, &p1_files()).unwrap_or_default();
    assert!(!problem.contains("same workbook"), "{problem}");
    // A second round changes nothing.
    assert_eq!(example_inputs::merge_inputs_of_one_workbook(merged.clone(), &p1_files()), merged);
}

#[test]
fn a_a_draft_with_one_input_per_workbook_is_left_alone() {
    let single = P1.replace("start.crm_summary_file", "start.template_workbook");
    let single = single.replace("        - { variable: crm_summary_file, type: file, required: true, label: File Excel ringkasan CRM per negara }\n", "");
    assert_eq!(example_inputs::merge_inputs_of_one_workbook(single.clone(), &p1_files()), single);
}

const P2_T3: &str = include_str!("eval7_fixtures/p2-eval7-t3.yaml");
const P2_T4: &str = include_str!("eval7_fixtures/p2-eval7-t4.yaml");

fn step_of(flow: &str, id: &str) -> Json {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone()
}

fn user_text(flow: &str, id: &str) -> String {
    step_of(flow, id)["prompt_template"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["role"] == "user")
        .map(|message| message["text"].as_str().unwrap_or_default().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

const P2_REQUEST: &str = "I want a monthly report on how our CRM channels performed. We have an Excel file with the \
                          numbers per country. Also use the raw transactions CSV to count customers per segment.";

#[test]
fn d_the_title_is_one_rule_in_words_with_the_country_spelled_out() {
    // The prompt of the report step in turn 4 told the model a title "that matches the block name" and
    // then, three times, a title in words: the model followed the first and wrote `AuroraRun.id`.
    let before = user_text(P2_T4, "write_report");
    assert!(before.contains("a title that matches the block name"), "{before}");

    let mended = narrative_lines::add_entry_lines(P2_T4.to_owned(), P2_REQUEST, language::Language::English);
    let text = user_text(&mended, "write_report");

    assert!(!text.contains("matches the block name"), "{text}");
    assert!(text.contains("a title in words (the country or segment spelled out, never the block name)"), "{text}");
    // The title is told once: the sentence the model wrote with "in words" counts, none is stacked on it.
    assert_eq!(text.matches("never a code or a label").count(), 2, "{text}");
    let twice = narrative_lines::add_entry_lines(mended.clone(), P2_REQUEST, language::Language::English);
    assert_eq!(twice, mended);
}

#[test]
fn c_a_report_per_country_is_told_to_leave_out_the_blocks_of_another_brand() {
    let mended = narrative_lines::add_entry_lines(P2_T4.to_owned(), P2_REQUEST, language::Language::English);
    let text = user_text(&mended, "write_report");

    assert!(
        text.contains("blocks of another brand: write an entry only for a name that is a country of the facts"),
        "{text}"
    );
    assert!(text.contains("count the countries from the facts"), "{text}");
    // Segments of a country follow that country's entry.
    assert!(text.contains("right after that country's entry"), "{text}");
}

#[test]
fn e_a_style_rule_of_the_request_is_a_check_of_the_report_step() {
    let request = "Write it in English, no semicolons, and every number has to come from the data.";
    assert!(!P2_T4.contains("forbid:\n        - name: semicolon") && !P2_T4.contains("text: \";\""));

    let mended = style_checks::add_style_checks(P2_T4.to_owned(), request, language::Language::English);

    let step = step_of(&mended, "write_report");
    assert_eq!(step["revise"]["checks"]["forbid"][0]["text"], ";");
    assert!(step_of(&mended, "fill_deck").get("revise").is_none());
}

#[test]
fn f_the_deck_check_the_model_reworded_is_as_the_app_wrote_it() {
    // Turn 3 has the app's check; turn 4 came back with its message shortened, and the change listed it.
    let before = step_of(P2_T3, "fill_deck_deck_check");
    let reworded = step_of(P2_T4, "fill_deck_deck_check");
    assert_ne!(before, reworded);

    let mended = deck_places::keep_guards(P2_T4.to_owned(), Some(P2_T3));

    assert_eq!(step_of(&mended, "fill_deck_deck_check"), before);
    // The rest of the document is the model's.
    assert_eq!(step_of(&mended, "write_report"), step_of(P2_T4, "write_report"));
    // Nothing to keep for a new agent, or when the check is the same.
    assert_eq!(deck_places::keep_guards(P2_T4.to_owned(), None), P2_T4);
    assert_eq!(deck_places::keep_guards(mended.clone(), Some(P2_T3)), mended);
}
