use super::*;

fn transactions() -> ExampleFileInfo {
    ExampleFileInfo {
        name: "transactions.csv".into(),
        columns: ["increment_id", "Country", "created_at", "GMV", "sale_price", "QTY"].map(String::from).to_vec(),
        value_columns: vec![ValueColumn {
            column: "Country".into(),
            kind: ValueColumnKind::Market,
            values: ["ID", "PH", "MY"].map(String::from).to_vec(),
        }],
        ..ExampleFileInfo::default()
    }
}

fn flow(sql: &str) -> String {
    format!(
        r#"graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: transactions, type: file, label: Transactions (CSV) }}
    - id: numbers
      type: duckdb.query
      tables:
        transactions: {{ path: 'uploads/{{{{#start.transactions#}}}}' }}
      queries:
        - name: totals
          sql: |
            {sql}
"#
    )
}

#[test]
fn money_added_over_every_market_goes_back() {
    let sql = "SELECT sum(GMV) AS gmv_total FROM transactions";

    let problem = summed_across_markets_problem(&flow(sql), &[transactions()]).unwrap();

    assert!(problem.contains("adds up `GMV` of `transactions` over every `Country` in one number"), "{problem}");
    assert!(problem.contains("the markets of the file use different currencies"), "{problem}");
}

#[test]
fn money_grouped_by_the_market_or_converted_passes() {
    let grouped = "SELECT Country, sum(GMV) AS gmv_local FROM transactions GROUP BY Country";
    let converted =
        "SELECT sum(t.GMV / r.rate_to_usd) AS gmv_usd FROM transactions t JOIN fx_rates r ON r.country = t.Country";
    let counted = "SELECT count(*) AS orders, sum(QTY) AS units FROM transactions";

    for sql in [grouped, converted, counted] {
        assert_eq!(summed_across_markets_problem(&flow(sql), &[transactions()]), None, "{sql}");
    }
}

#[test]
fn a_file_with_one_market_is_not_mixed_money() {
    let mut one_market = transactions();
    one_market.value_columns.clear();

    assert_eq!(summed_across_markets_problem(&flow("SELECT sum(GMV) AS gmv FROM transactions"), &[one_market]), None);
}

#[test]
fn an_amount_named_with_no_currency_goes_back_and_a_named_one_passes() {
    let bare = "SELECT Country, sum(GMV) AS gmv, sum(sale_price) AS sales, count(*) AS orders FROM transactions GROUP BY Country";
    let named = "SELECT Country, sum(GMV) AS gmv_local, sum(sale_price) AS sales_usd, avg(QTY) AS avg_qty FROM transactions GROUP BY Country";

    let problem = unlabelled_money_problem(&flow(bare), &[transactions()]).unwrap();

    assert!(problem.contains("step `numbers` has `gmv`, `sales` with no currency in the name"), "{problem}");
    assert!(!problem.contains("`orders`"), "a count is not money: {problem}");
    assert_eq!(unlabelled_money_problem(&flow(named), &[transactions()]), None);
}

#[test]
fn ratios_and_shares_of_money_are_not_amounts() {
    let ratios = "SELECT Country, sum(GMV) / count(*) AS gmv_per_order, 0.5 AS sales_share, 1.2 AS roas FROM transactions GROUP BY Country";

    assert_eq!(unlabelled_money_problem(&flow(ratios), &[transactions()]), None);
}

#[test]
fn a_struct_key_of_the_facts_is_a_name_too() {
    let facts = "SELECT {'gmv': (SELECT sum(GMV) FROM transactions GROUP BY Country LIMIT 1)} AS facts";

    let problem = unlabelled_money_problem(&flow(facts), &[transactions()]).unwrap();

    assert!(problem.contains("`gmv`"), "{problem}");
}

#[test]
fn the_question_asks_for_the_money_of_each_market_unless_the_flow_names_a_rate() {
    let asked = question(&flow("SELECT 1 FROM transactions"), &[transactions()], Language::English).unwrap();

    assert!(asked.contains("`GMV`, `sale_price`") && asked.contains("(ID, PH, MY)"), "{asked}");
    let with_rate = flow("SELECT 1 FROM transactions").replace("name: totals", "name: usd_rate_per_market");
    assert_eq!(question(&with_rate, &[transactions()], Language::English), None);
    assert!(question(&flow("SELECT 1"), &[], Language::English).is_none());
    let id = question(&flow("SELECT 1 FROM transactions"), &[transactions()], Language::Indonesian).unwrap();
    assert!(id.starts_with("Uang di `transactions.csv`"), "{id}");
}
