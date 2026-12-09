use super::*;

fn transactions() -> ExampleFileInfo {
    ExampleFileInfo {
        name: "transactions.csv".into(),
        columns: ["increment_id", "DF", "Country", "created_at", "GMV"].map(String::from).to_vec(),
        value_columns: vec![
            ValueColumn {
                column: "DF".into(),
                kind: ValueColumnKind::Scope,
                values: ["AuroraRun.id", "Pinewood.id", "AuroraRun.ph", "Tidewater.ph"].map(String::from).to_vec(),
            },
            ValueColumn {
                column: "Country".into(),
                kind: ValueColumnKind::Market,
                values: ["ID", "PH"].map(String::from).to_vec(),
            },
        ],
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
        - {{ variable: month, type: text-input, label: Month }}
    - id: numbers
      type: duckdb.query
      params: {{ month: '{{{{#start.month#}}}}' }}
      tables:
        transactions: {{ path: 'uploads/{{{{#start.transactions#}}}}' }}
      queries:
        - name: per_country
          sql: |
            {sql}
"#
    )
}

const UNFILTERED: &str = "SELECT Country, count(*) AS orders FROM transactions GROUP BY Country";

#[test]
fn a_query_without_the_month_of_the_report_goes_back() {
    let problem = period_problem(&flow(UNFILTERED), &[transactions()]).unwrap();

    assert!(problem.contains("query `per_country` of step `numbers` reads `transactions`"), "{problem}");
    assert!(problem.contains("`created_at`") && problem.contains("`$month`"), "{problem}");
    assert!(problem.contains("no month filter, so every query adds up every month"), "{problem}");
}

#[test]
fn the_param_in_a_where_passes_and_so_does_a_comparison_of_the_date_column() {
    let by_param = "SELECT Country, count(*) AS orders FROM transactions WHERE strftime(created_at, '%Y-%m') = $month GROUP BY Country";
    let by_range =
        "SELECT Country, count(*) AS orders FROM transactions WHERE created_at >= DATE '2026-10-01' GROUP BY Country";

    assert_eq!(period_problem(&flow(by_param), &[transactions()]), None);
    assert_eq!(period_problem(&flow(by_range), &[transactions()]), None);
}

#[test]
fn the_month_in_the_select_list_or_a_string_is_no_filter() {
    let in_select = "SELECT $month AS month, Country, count(*) FROM transactions GROUP BY Country";
    let in_literal = "SELECT Country, '$month' AS note, count(*) FROM transactions GROUP BY Country";

    assert!(period_problem(&flow(in_select), &[transactions()]).is_some());
    assert!(period_problem(&flow(in_literal), &[transactions()]).is_some());
}

#[test]
fn a_flow_with_no_month_or_a_file_with_no_date_is_left_alone() {
    let no_month = flow(UNFILTERED).replace("variable: month", "variable: brand").replace("month: '", "x: '");
    let mut undated = transactions();
    undated.columns.retain(|column| column != "created_at");

    assert_eq!(period_problem(&no_month, &[transactions()]), None);
    assert_eq!(period_problem(&flow(UNFILTERED), &[undated]), None);
    assert_eq!(period_problem("not: [yaml", &[transactions()]), None);
}

#[test]
fn a_query_that_reads_no_attached_file_is_not_a_file_read() {
    let other = flow(UNFILTERED).replace("uploads/{{#start.transactions#}}", "uploads/other.csv");

    assert_eq!(period_problem(&other, &[transactions()]), None);
}

#[test]
fn brands_left_out_of_a_query_go_back_with_how_many_there_are() {
    let problem = scope_problem(&flow(UNFILTERED), &[transactions()]).unwrap();

    assert!(problem.contains("reads `transactions` and leaves out `DF`"), "{problem}");
    assert!(problem.contains("`DF` has 4 values"), "{problem}");
    assert!(!problem.contains("Pinewood"), "the model never reads the values: {problem}");
    assert!(problem.contains("the file holds the numbers of several brands or stores"), "{problem}");
}

#[test]
fn a_filter_or_a_group_by_the_brand_column_passes() {
    let filtered =
        "SELECT Country, count(*) FROM transactions WHERE DF IN ('AuroraRun.id', 'AuroraRun.ph') GROUP BY Country";
    let by_param = "SELECT Country, count(*) FROM transactions WHERE DF = $brand GROUP BY Country";
    let grouped = "SELECT DF, Country, count(*) FROM transactions GROUP BY DF, Country";
    let word_in_a_literal = "SELECT Country, count(*) FROM transactions WHERE Country = 'DF' GROUP BY Country";

    for sql in [filtered, by_param, grouped] {
        assert_eq!(scope_problem(&flow(sql), &[transactions()]), None, "{sql}");
    }
    assert!(scope_problem(&flow(word_in_a_literal), &[transactions()]).is_some());
}

#[test]
fn the_question_lists_the_values_from_the_file_unless_the_request_names_one() {
    let asked = questions(&flow(UNFILTERED), &[transactions()], "monthly CRM report", Language::English);

    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("`DF` in `transactions.csv` has 4 values (AuroraRun.id, Pinewood.id"), "{asked:?}");
    assert!(questions(&flow(UNFILTERED), &[transactions()], "report for Pinewood.id", Language::English).is_empty());
    let filtered = UNFILTERED.replace("FROM transactions", "FROM transactions WHERE DF = $brand");
    assert!(questions(&flow(&filtered), &[transactions()], "report", Language::English).is_empty());
}

#[test]
fn the_question_is_asked_in_the_language_of_the_person() {
    let asked = questions(&flow(UNFILTERED), &[transactions()], "laporan bulanan", Language::Indonesian);

    assert!(asked[0].starts_with("Kolom `DF` di `transactions.csv` berisi 4 nilai"), "{asked:?}");
}

#[test]
fn a_brand_filter_with_a_text_the_column_never_holds_goes_back_with_some_of_its_values() {
    let wrong = "SELECT Country, count(*) AS orders FROM transactions WHERE DF IN ('Aurora Run') GROUP BY Country";
    let problem = scope_values_problem(&flow(wrong), &[transactions()]).unwrap();

    assert!(problem.contains("compares `DF` with 'Aurora Run', which is not a value of that column"), "{problem}");
    assert!(problem.contains("it has AuroraRun.id, Pinewood.id"), "{problem}");
    let right =
        "SELECT Country, count(*) FROM transactions WHERE DF IN ('auroraRun.id', 'AuroraRun.ph') GROUP BY Country";
    let param = "SELECT Country, count(*) FROM transactions WHERE DF = $brand GROUP BY Country";
    let single = "SELECT Country, count(*) FROM transactions WHERE DF = 'Nowhere' GROUP BY Country";
    assert_eq!(scope_values_problem(&flow(right), &[transactions()]), None);
    assert_eq!(scope_values_problem(&flow(param), &[transactions()]), None);
    assert!(scope_values_problem(&flow(single), &[transactions()]).unwrap().contains("'Nowhere'"));
}

fn with_two_scopes() -> ExampleFileInfo {
    let mut file = transactions();
    file.value_columns.push(ValueColumn {
        column: "brand".into(),
        kind: ValueColumnKind::Scope,
        values: ["Aurora Run", "Pinewood", "Tidewater"].map(String::from).to_vec(),
    });
    file.columns.push("brand".into());
    file
}

#[test]
fn a_column_filtered_by_a_typed_value_is_asked_about_with_its_own_values() {
    // Round 19's p2: the query filters `DF = $df` and the only question was about `brand`.
    let by_input = "SELECT Country, count(*) AS orders FROM transactions WHERE DF = $df GROUP BY Country";
    let asked = questions(&flow(by_input), &[with_two_scopes()], "monthly CRM report", Language::English);

    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("`DF` (4 values: AuroraRun.id, Pinewood.id, AuroraRun.ph, Tidewater.ph)"), "{asked:?}");
    assert!(asked[0].contains("`brand` (3 values: Aurora Run, Pinewood, Tidewater)"), "{asked:?}");
    // Every scope column filtered (one by a typed value, one by a literal): nothing left to ask.
    let both =
        "SELECT Country, count(*) AS orders FROM transactions WHERE DF = $df AND brand = 'Aurora Run' GROUP BY Country";
    assert!(questions(&flow(both), &[with_two_scopes()], "monthly CRM report", Language::English).is_empty());
}

#[test]
fn a_column_filtered_by_a_literal_is_not_asked_about() {
    let literal = "SELECT Country, count(*) AS orders FROM transactions WHERE DF = 'AuroraRun.id' GROUP BY Country";
    assert!(questions(&flow(literal), &[transactions()], "report", Language::English).is_empty());
}

#[test]
fn a_query_that_filters_the_store_column_by_the_persons_list_closes_the_brand_filter_too() {
    // Round 24: `list_contains(string_split(replace($brands, ' ', ''), ','), replace(DF, ' ', ''))` was not read as a
    // filter, and `brand` was asked for as well after `DF` was filtered: "Still open: the brand or store filter".
    let by_list = "SELECT Country, count(*) AS orders FROM transactions WHERE strftime(created_at, '%Y-%m') = $month AND list_contains(string_split(replace($brands, ' ', ''), ','), replace(DF, ' ', '')) GROUP BY Country";
    assert_eq!(scope_problem(&flow(by_list), &[with_two_scopes()]), None);
    let by_one = "SELECT Country, count(*) AS orders FROM transactions WHERE DF IN ('AuroraRun.id') GROUP BY Country";
    assert_eq!(scope_problem(&flow(by_one), &[with_two_scopes()]), None, "one of the two columns is enough");
    assert!(scope_problem(&flow(UNFILTERED), &[with_two_scopes()]).is_some(), "no filter at all still goes back");
}

#[test]
fn one_value_of_a_store_column_for_the_markets_of_the_report_goes_back() {
    // Round 23's p1: `DF = $brand` for five countries, DF holds a value for each of them.
    let one = "SELECT Country, count(*) AS orders FROM transactions WHERE DF = $brand GROUP BY Country";
    let problem = single_value_for_markets_problem(&flow(one), &[transactions()]).unwrap();
    assert!(problem.contains("keeps one value of `DF`") && problem.contains("a value for each market"), "{problem}");
    let several = "SELECT Country, count(*) AS orders FROM transactions WHERE DF IN ('AuroraRun.id', 'AuroraRun.ph') GROUP BY Country";
    assert_eq!(single_value_for_markets_problem(&flow(several), &[transactions()]), None);
    let literal = "SELECT Country, count(*) AS orders FROM transactions WHERE DF = 'AuroraRun.id' GROUP BY Country";
    assert_eq!(single_value_for_markets_problem(&flow(literal), &[transactions()]), None, "a literal is a choice");
}
