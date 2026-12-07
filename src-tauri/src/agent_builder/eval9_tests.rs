//! The p1 and p2 drafts of the ninth retest (gpt-5.4-mini as the builder), replayed through what
//! the app does for what they got wrong. No model is called: each reply is a document the builder
//! wrote, or the same one again.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;
use super::language::Language;
use super::project_tests::PublishedCatalog;
use super::*;

/// p1 as the model wrote it four times: a second model step's summary is an `end` output.
const P1: &str = include_str!("eval9_fixtures/p1-eval9.yaml");
/// p2 as the model wrote it six times: `transactions` is a table and also a column of its results.
const P2: &str = include_str!("eval9_fixtures/p2-eval9.yaml");

fn table(name: &str, columns: &[&str]) -> ExampleFileInfo {
    ExampleFileInfo {
        name: name.into(),
        columns: columns.iter().map(|column| (*column).to_owned()).collect(),
        ..ExampleFileInfo::default()
    }
}

fn p2_files() -> Vec<ExampleFileInfo> {
    vec![table(
        "raw-transactions.csv",
        &[
            "ordertime",
            "customer_email",
            "customer_firstname",
            "customer_lastname",
            "increment_id",
            "telephone",
            "GMV",
            "Country",
            "Email_delivered",
            "Email_open",
            "WA_camp_delivered",
            "WA_camp_read",
            "QTY",
            "CRM",
        ],
    )]
}

fn builder_replaying(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

#[test]
fn a_a_result_named_like_the_table_is_not_the_table_used_as_a_column() {
    let problem = sql_checks::sql_columns_problem(P2, &p2_files()).unwrap_or_default();
    assert!(!problem.contains("is read as a column"), "{problem}");
}

#[test]
fn a_a_table_read_as_a_column_is_still_found_and_the_message_says_where() {
    // Without the result column named `transactions`, `list(transactions)` has no column to be.
    let bad = P2
        .replace("count(*) AS transactions", "count(*) AS n")
        .replace("t.transactions,", "t.n,")
        .replace("'transactions': transactions,", "'transactions': list(transactions),");
    let problem = sql_checks::sql_columns_problem(&bad, &p2_files()).unwrap();
    assert!(problem.contains("step `facts`, its closing `sql`: `transactions` is read as a column"), "{problem}");
    assert!(problem.contains("`FROM transactions`"), "{problem}");
}

#[test]
fn b_an_output_of_a_step_that_reads_no_tab_is_taken_out_of_the_result() {
    let (mended, dropped) = end_outputs::drop_outputs_of_other_steps(P1).unwrap();
    assert_eq!(
        dropped,
        vec![end_outputs::Dropped { variable: "findings_summary".into(), step: "findings_report".into() }]
    );
    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    let end = document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["type"] == "end").unwrap().clone();
    let variables: Vec<&str> =
        end["outputs"].as_array().unwrap().iter().filter_map(|output| output["variable"].as_str()).collect();
    assert_eq!(variables, ["summary", "items", "countries_found", "deck"]);
    // The step stays, and the check no longer has anything to say about the outputs.
    assert!(mended.contains("findings_report"));
    let remaining = block_checks::block_facts_not_in_the_narrative(&mended).unwrap_or_default();
    assert!(!remaining.contains("reads none of the block steps"), "{remaining}");
    // A second round changes nothing.
    assert_eq!(end_outputs::drop_outputs_of_other_steps(&mended), None);
}

#[test]
fn b_the_note_says_which_output_and_why() {
    let dropped = end_outputs::Dropped { variable: "findings_summary".into(), step: "findings_report".into() };
    let id = end_outputs::note(&dropped, Language::Indonesian);
    assert!(id.starts_with("Keluaran \"findings_summary\" tidak saya pasang di hasil akhir"), "{id}");
    assert!(id.contains("`findings_report`"), "{id}");
    let en = end_outputs::note(&dropped, Language::English);
    assert!(en.contains("left the output \"findings_summary\" out of the final result"), "{en}");
}

#[test]
fn b_nothing_is_taken_out_when_no_output_reads_the_tabs() {
    let flow = P1
        .replace("[write_report, structured_output, summary]", "[findings_report, structured_output, summary]")
        .replace("[write_report, structured_output, items]", "[findings_report, structured_output, items]")
        .replace(
            "[write_report, structured_output, countries_found]",
            "[findings_report, structured_output, countries_found]",
        );
    assert_eq!(end_outputs::drop_outputs_of_other_steps(&flow), None);
}

#[test]
fn d_the_p1_check_between_sources_and_the_columns_both_hashed_and_dropped() {
    // The Email + WA check of the draft: say what the app makes of it.
    let problem = cross_source::rule_compares_one_source(P1);
    let problem = problem.expect("the draft compares one table with itself and the app must say so");
    assert!(problem.contains("check_email_wa_total"), "{problem}");
    assert!(problem.contains("`facts.country_totals.email_total + facts.country_totals.wa_total`"), "{problem}");
    assert!(problem.contains("the table `raw`"), "{problem}");
    // The columns both hashed and dropped are mended by the app, not sent back.
    let tidy = plugin_steps::tidy(P1.to_owned());
    let document: Json = serde_saphyr::from_str(&tidy).unwrap();
    let step = document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "compute_numbers")
        .unwrap()
        .clone();
    let table = &step["tables"]["raw"];
    for column in table["hash_columns"].as_array().unwrap_or(&Vec::new()) {
        assert!(!table["drop_columns"].as_array().unwrap().contains(column), "{column} both hashed and dropped");
    }
}

/// A draft that crosses two grouped queries: the check sends it back, the model writes it again.
const CROSSED: &str = r#"version: "1"
name: crossed
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: sales, type: file, required: true, label: Sales }
    - id: facts
      type: duckdb.query
      tables:
        tx: { path: "uploads/{{#start.sales#}}" }
      queries:
        - { name: per_country, sql: "SELECT country, count(*) AS n FROM tx GROUP BY country" }
        - { name: per_segment, sql: "SELECT segment, count(*) AS m FROM tx GROUP BY segment" }
      sql: "SELECT {'countries': list(c.country)} AS value FROM per_country c CROSS JOIN per_segment s"
    - { id: end, type: end, outputs: [ { variable: value, value_selector: [facts, data, value] } ] }
  edges:
    - { source: start, target: facts }
    - { source: facts, target: end }
"#;

fn crossed_draft() -> String {
    CROSSED.to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn c_a_check_the_model_keeps_failing_is_given_up_and_the_person_is_told() {
    let _catalog = PublishedCatalog::publish().await;
    let db = Database::open_in_memory().unwrap();
    let reply = format!("Saya buat alurnya.\nAgent name: Laporan silang\n```yaml\n{}```\n", crossed_draft());
    let (mock, builder) = builder_replaying(vec![reply.clone(); 8]);
    let request = BuildRequest {
        description: "Tiap bulan buat laporan jumlah transaksi per negara dan per segmen.".into(),
        kind: Some(AgentKind::Task),
        ..Default::default()
    };
    let result = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    let agent = match result {
        Ok(agent) => agent,
        Err(error) => panic!("the build must not end on a check the model cannot pass: {error:?}"),
    };
    // Told once, the same document came back, and the app went on: three calls at most, not eight.
    assert!(mock.requests().len() <= 3, "{} calls", mock.requests().len());
    assert!(agent.flow_yaml.contains("CROSS JOIN"));
    let reply = db.list_builder_messages(&agent.id).unwrap().into_iter().find_map(|message| message.explanation);
    let reply = reply.unwrap_or_default();
    assert!(reply.contains("Satu pemeriksaan tidak bisa saya lolosi di langkah `facts`"), "{reply}");
}

#[test]
fn b_the_failure_text_names_the_cause_the_problem_gives() {
    let request = prompt::failure_explanation_request(
        "ringkasan temuan sebagai berkas",
        "the `end` outputs come from the model step `findings_report`, which reads none of the block steps",
        Language::Indonesian,
        &[],
    );
    assert!(request.contains("when it names a step, an output or a check, say that one in plain words"), "{request}");
    assert!(request.contains("never blame data, files or settings it does not mention"), "{request}");
}
