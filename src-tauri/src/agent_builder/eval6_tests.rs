//! The final flow of the sixth retest's p2 (a strong model as the builder), replayed through the
//! checks that were added for what it got wrong. No model is called: the document is the one the
//! builder saved, so these show what the app now catches in it.

use super::*;
use crate::agent_builder::file_structure::ExampleFileInfo;

const P2: &str = include_str!("eval6_fixtures/p2-eval6.yaml");

fn transactions() -> Vec<ExampleFileInfo> {
    let columns = ["ordertime", "customer_email", "increment_id", "telephone", "GMV", "Country", "rfm", "CRM"];
    vec![ExampleFileInfo {
        name: "raw-transactions.csv".into(),
        columns: columns.iter().map(|column| (*column).to_owned()).collect(),
        ..ExampleFileInfo::default()
    }]
}

#[test]
fn the_tile_step_the_engine_refused_is_sent_back_before_it_runs() {
    let problem = plugin_steps::nested_templates_problem(P2).unwrap();

    assert!(problem.contains("`checks_summary_card` (`ui-render.show_stats`)"), "{problem}");
    assert!(problem.contains("items[0].value"), "{problem}");
    assert!(problem.contains("unknown field value_raw"), "{problem}");
}

#[test]
fn the_segment_numbers_told_for_every_country_are_sent_back() {
    let problem = entity_grain::fact_without_the_entry_key(P2).unwrap();

    assert!(problem.contains("`customers_per_segment` has no `country` key"), "{problem}");
    assert!(problem.contains("`write_narrative`"), "{problem}");
    assert!(!problem.contains("`crm_per_country` has no"), "{problem}");
}

#[test]
fn the_customers_counted_from_the_order_number_are_sent_back_with_the_hashed_email() {
    let problem = customer_count::customers_counted_by_order(P2, &transactions()).unwrap();

    assert!(problem.contains("`unique_customers`") && problem.contains("`increment_id`"), "{problem}");
    assert!(problem.contains("`customer_email`") && problem.contains("hash_columns"), "{problem}");
}

#[test]
fn the_whole_sheet_in_the_prompt_reads_the_digest_and_the_names() {
    let mended = block_checks::use_the_digest(P2.to_owned());

    assert_eq!(P2.matches("{{#read_summary.data#}}").count(), 2, "the saved flow reads the sheet whole twice");
    assert!(!mended.contains("{{#read_summary.data#}}"), "{mended}");
    assert!(mended.contains("{{#read_summary.data.digest#}}"), "{mended}");
    assert!(mended.contains("{{#read_summary.data.names#}}"), "{mended}");
}

#[test]
fn the_reply_that_said_the_prompt_reads_the_digest_is_corrected_while_the_document_reads_it_whole() {
    let said = "I updated the user message so it now reads `read_summary.data.digest` and `.names`. Each country has its entry.";
    let facts = reply_claims::ChangeFacts::default().with_document(P2);

    let corrected = reply_claims::explanation_matching(said, &facts, language::Language::English);

    assert!(!corrected.contains("now reads"), "{corrected}");
    assert!(corrected.contains("were not changed"), "{corrected}");
    assert!(corrected.contains("Each country has its entry."), "{corrected}");
}
