//! The faults of the fourteenth round (gpt-5.4-mini, `/tmp/builder-adv-eval-loop/round-14`) replayed from what the
//! round left: the documents the builder wrote, as fixtures. No model is called.

use super::*;

/// p2 after its second turn: a report whose facts are the `numbers` step's query `deck_tables`.
const P2_T2: &str = include_str!("round14_fixtures/p2-t2.yaml");
/// p1 as built: a SQL that unnests the `rows` of the blocks of a sheet.
const P1: &str = include_str!("round14_fixtures/p1-final.yaml");

#[test]
fn a_list_the_app_made_for_the_deck_tables_asks_nothing_of_the_checks_of_the_report() {
    // The app's `deck_tables` step holds a list of countries the model never wrote and no rule can run over:
    // the check sent the model back for it eight times.
    assert_eq!(qc_pack::entity_qc_problem(P2_T2), None);
}

#[test]
fn the_report_step_of_p2_read_the_first_column_of_the_facts_and_is_sent_back() {
    let problem = value_reads::wide_value_problem(P2_T2).expect("the run told the model `5` as the facts");
    assert!(problem.contains("step `write_report` reads `{{#numbers.data.results.deck_tables.value#}}`"), "{problem}");
    let mended = P2_T2.replace("results.deck_tables.value#", "results.deck_tables.row#");
    assert_eq!(value_reads::wide_value_problem(&mended), None);
}

#[test]
fn the_empty_narrative_of_p2_would_have_stopped_the_run() {
    let made = narrative_check::add_not_empty_checks(P2_T2.to_owned());
    assert!(made.contains("write_report_not_empty") && made.contains("narrative.items | length == 0"), "{made}");
    assert!(!made.contains("source: write_report\n  target: fill_deck"), "the deck is made from a checked text");
}

#[test]
fn the_unnest_that_failed_the_first_run_of_p1_is_found_at_build() {
    let problem = blocks_unnest::unnest_problem(P1).expect("`UNNEST(f.rows)` over the blocks of the CRM sheet");
    assert!(problem.contains("query `crm_country` of step `build_facts`"), "{problem}");
}
