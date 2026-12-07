//! The p2 draft of the eighth retest (gpt-5.4-mini as the builder), replayed through the checks that
//! were added for what its SQL got wrong. No model is called: the document is the one the builder
//! wrote, and the run on it failed in DuckDB three seconds in.

use super::file_structure::ExampleFileInfo;
use super::*;

const P2: &str = include_str!("eval8_fixtures/p2-eval8.yaml");

/// The files p2 attached, as far as the SQL of the draft reads them.
fn p2_files() -> Vec<ExampleFileInfo> {
    let table = |name: &str, columns: &[&str]| ExampleFileInfo {
        name: name.into(),
        columns: columns.iter().map(|column| (*column).to_owned()).collect(),
        ..ExampleFileInfo::default()
    };
    vec![
        table(
            "raw-transactions.csv",
            &[
                "ordertime",
                "customer_email",
                "customer_firstname",
                "customer_lastname",
                "increment_id",
                "telephone",
                "GMV",
                "DF",
                "Country",
                "Email_open",
                "WA_camp_read",
                "QTY",
                "CRM",
                "brand",
            ],
        ),
        table("sku-2026-10.parquet", &["country", "gmv", "qty"]),
    ]
}

#[test]
fn b_the_segment_query_named_after_a_column_it_does_not_have_is_sent_back_before_the_run() {
    let problem = sql_checks::sql_bind_problem(P2, &p2_files()).unwrap();

    assert!(
        problem.contains("query `segment_customers`: the result `segment` is computed from a column `segment`"),
        "{problem}"
    );
    // The tables the query reads are listed, so the model can see that the column is `DF`.
    assert!(problem.contains("\"df\""), "{problem}");
    assert!(problem.contains("Alias with name"), "{problem}");
}

#[test]
fn b_a_draft_that_reads_the_column_the_file_has_is_not_sent_back() {
    let mended = P2.replace("NULLIF(segment, '')", "NULLIF(df, '')");
    assert_ne!(mended, P2);
    let problem = sql_checks::sql_bind_problem(&mended, &p2_files()).unwrap_or_default();
    assert!(!problem.contains("the result `segment`"), "{problem}");
}

#[test]
fn c_the_report_query_that_crosses_countries_with_segments_is_sent_back() {
    let problem = sql_cross_join::cross_joined_groups(P2).unwrap();

    assert!(problem.contains("`tx_country` and `segment_customers`"), "{problem}");
    assert!(problem.contains("each country is listed once per segment"), "{problem}");
    assert!(problem.contains("`country` in the `GROUP BY` of `segment_customers`"), "{problem}");
}

/// The p1 draft after seven rounds: the report query joins countries, segments and campaigns with
/// `ON 1 = 1`, the same product as a `CROSS JOIN`.
const P1: &str = include_str!("eval8_fixtures/p1-eval8.yaml");

#[test]
fn c_a_join_that_is_always_true_is_the_same_product() {
    let problem = sql_cross_join::cross_joined_groups(P1).unwrap();

    assert!(problem.contains("`raw_country` and `seg_country`"), "{problem}");
    assert!(problem.contains("`raw_country` and `uplift_campaign`"), "{problem}");
}
