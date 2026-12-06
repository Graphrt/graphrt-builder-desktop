use super::*;

fn files(columns: &[&str]) -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "transactions.csv".into(),
        columns: columns.iter().map(|column| (*column).to_owned()).collect(),
        ..ExampleFileInfo::default()
    }]
}

fn draft(sql: &str) -> String {
    format!(
        "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: numbers\n      type: duckdb.query\n      sql: |\n{}\n",
        sql.lines().map(|line| format!("        {line}")).collect::<Vec<_>>().join("\n")
    )
}

const BY_ORDER: &str = "SELECT t.rfm AS segment,\n  count(DISTINCT t.increment_id) AS unique_customers,\n  count(DISTINCT CASE WHEN t.CRM THEN t.increment_id END) AS crm_customers\nFROM trx t GROUP BY t.rfm";

#[test]
fn customers_counted_from_an_order_number_go_back_with_the_column_of_the_customer() {
    let attached = files(&["increment_id", "customer_email", "telephone", "rfm"]);

    let problem = customers_counted_by_order(&draft(BY_ORDER), &attached).unwrap();

    assert!(
        problem.contains("`unique_customers` in step `numbers` counts the order number `increment_id`"),
        "{problem}"
    );
    assert!(problem.contains("`crm_customers`"), "the CASE form is read too: {problem}");
    assert!(problem.contains("`customer_email`") && problem.contains("hash_columns"), "{problem}");
    assert!(!problem.contains("`telephone`"), "{problem}");
}

#[test]
fn files_with_only_an_order_number_make_the_number_orders_and_say_so() {
    let problem = customers_counted_by_order(&draft(BY_ORDER), &files(&["increment_id", "rfm"])).unwrap();

    assert!(problem.contains("`unique_orders`") && problem.contains("customers cannot be counted"), "{problem}");
}

#[test]
fn a_count_of_the_customer_column_or_of_orders_passes() {
    let by_email = BY_ORDER.replace("increment_id", "customer_email");
    let orders = BY_ORDER.replace("unique_customers", "orders").replace("crm_customers", "crm_orders");
    let attached = files(&["increment_id", "customer_email"]);

    assert_eq!(customers_counted_by_order(&draft(&by_email), &attached), None);
    assert_eq!(customers_counted_by_order(&draft(&orders), &attached), None);
    assert_eq!(customers_counted_by_order("not: [yaml", &attached), None);
}
