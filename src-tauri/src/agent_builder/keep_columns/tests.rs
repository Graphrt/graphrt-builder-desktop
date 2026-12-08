use super::*;

fn wide_file() -> ExampleFileInfo {
    ExampleFileInfo {
        name: "sku.parquet".into(),
        columns: ["sku_code", "category", "qty", "customer_name", "customer_address", "note", "brand"]
            .map(String::from)
            .to_vec(),
        ..ExampleFileInfo::default()
    }
}

fn flow(sql: &str, extra: &str) -> String {
    format!(
        r"graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: sku_file, type: file, label: SKU (Parquet) }}
    - id: numbers
      type: duckdb.query
      tables:
        sku: {{ path: 'uploads/{{{{#start.sku_file#}}}}'{extra} }}
      queries:
        - name: top
          sql: {sql}
"
    )
}

const SQL: &str = "SELECT category, sum(qty) AS units FROM sku GROUP BY category";

async fn with_catalog<T>(work: impl std::future::Future<Output = T>) -> T {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
    let result = work.await;
    crate::plugins::active::publish_catalog(None);
    result
}

#[tokio::test]
async fn a_parquet_table_keeps_only_the_columns_its_sql_reads() {
    let mended = with_catalog(async { add_keep_columns(flow(SQL, ""), &[wide_file()]) }).await;

    assert!(mended.contains("keep_columns"), "{mended}");
    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    let kept = &document["graph"]["nodes"][1]["tables"]["sku"]["keep_columns"];
    assert_eq!(kept, &json!(["category", "qty"]), "{mended}");
}

#[tokio::test]
async fn a_hashed_column_stays_in_the_allowlist_and_a_dropped_one_never_does() {
    let extra = ", hash_columns: [customer_name], drop_columns: [note]";
    let sql = "SELECT category, note, count(DISTINCT customer_name) AS customers FROM sku GROUP BY ALL";
    let mended = with_catalog(async { add_keep_columns(flow(sql, extra), &[wide_file()]) }).await;

    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    assert_eq!(document["graph"]["nodes"][1]["tables"]["sku"]["keep_columns"], json!(["category", "customer_name"]));
}

#[tokio::test]
async fn select_star_an_existing_allowlist_a_small_csv_and_an_old_catalog_leave_it_alone() {
    let star = flow("SELECT * FROM sku", "");
    assert_eq!(with_catalog(async { add_keep_columns(star.clone(), &[wide_file()]) }).await, star);
    let own = flow(SQL, ", keep_columns: [category, qty, brand]");
    assert_eq!(with_catalog(async { add_keep_columns(own.clone(), &[wide_file()]) }).await, own);
    let small = ExampleFileInfo {
        name: "sku.csv".into(),
        columns: vec!["category".into(), "qty".into(), "x".into()],
        ..wide_file()
    };
    let plain = flow(SQL, "");
    assert_eq!(with_catalog(async { add_keep_columns(plain.clone(), &[small]) }).await, plain);
    // No catalog: the plugin's version is not known, the field may be refused.
    assert_eq!(add_keep_columns(plain.clone(), &[wide_file()]), plain);
}
