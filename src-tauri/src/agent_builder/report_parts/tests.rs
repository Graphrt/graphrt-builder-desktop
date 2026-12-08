use super::*;

fn file() -> ExampleFileInfo {
    ExampleFileInfo {
        name: "transactions.csv".into(),
        columns: ["order_id", "created_at", "country", "promo_code", "sku", "campaign_name", "gmv"]
            .map(String::from)
            .to_vec(),
        ..ExampleFileInfo::default()
    }
}

fn flow(sql: &str) -> String {
    format!(
        r"graph:
  nodes:
    - id: numbers
      type: duckdb.query
      tables:
        transactions: {{ path: 'uploads/a.csv' }}
      queries:
        - name: per_country
          sql: {sql}
"
    )
}

const PLAIN: &str = "SELECT country, count(DISTINCT order_id) AS orders FROM transactions GROUP BY country";

#[test]
fn the_parts_file_parses_and_every_part_has_its_words() {
    assert!(parts().len() >= 5);
    for part in parts() {
        assert!(!part.columns.is_empty() && !part.in_request.is_empty(), "{}", part.name);
    }
}

#[test]
fn the_parts_the_data_can_give_are_offered_once_in_one_question() {
    let asked = question(&flow(PLAIN), &[file()], "monthly report per country", Language::English).unwrap();

    assert!(asked.contains("comparison with the previous month"), "{asked}");
    assert!(asked.contains("promotions and discounts") && asked.contains("top products"), "{asked}");
    assert!(asked.contains("campaigns, ranked by sales"), "{asked}");
    assert!(!asked.contains("customer segments"), "{asked}");
    let id = question(&flow(PLAIN), &[file()], "laporan bulanan", Language::Indonesian).unwrap();
    assert!(id.starts_with("Data Anda juga punya kolom untuk"), "{id}");
}

#[test]
fn a_part_the_request_names_or_a_query_reads_is_not_offered() {
    let asked =
        question(&flow(PLAIN), &[file()], "report with promo and sku and campaign and mom growth", Language::English);
    assert_eq!(asked, None);
    let reads = "SELECT promo_code, sku, campaign_name, count(*) FROM transactions GROUP BY ALL";
    let asked = question(&flow(reads), &[file()], "report", Language::English).unwrap();
    assert!(!asked.contains("promotions") && !asked.contains("top products"), "{asked}");
}

#[test]
fn a_named_part_no_query_reads_goes_back() {
    let problem = unread_problem(&flow(PLAIN), &[file()], "add a promo section and the sku top 5").unwrap();

    assert!(problem.contains("promotions and discounts (a column of the attached files: `promo_code`)"), "{problem}");
    assert!(problem.contains("top products"), "{problem}");
    assert!(!problem.contains("campaigns"), "{problem}");
}

#[test]
fn a_named_part_that_is_read_or_has_no_column_passes() {
    let reads = "SELECT promo_code, count(*) FROM transactions GROUP BY promo_code";
    assert_eq!(unread_problem(&flow(reads), &[file()], "promo section"), None);
    let no_column = ExampleFileInfo { columns: vec!["order_id".into()], ..file() };
    assert_eq!(unread_problem(&flow(PLAIN), &[no_column], "promo section"), None);
    assert_eq!(unread_problem(&flow(PLAIN), &[file()], "just the totals"), None);
}

#[test]
fn a_comparison_with_the_previous_month_is_read_by_its_words() {
    let compared = "SELECT country, count(*) FROM transactions WHERE strftime(created_at, '%Y-%m') = $previous_month GROUP BY country";
    assert_eq!(unread_problem(&flow(compared), &[file()], "show mom growth"), None);
    assert!(unread_problem(&flow(PLAIN), &[file()], "show mom growth").is_some());
}
