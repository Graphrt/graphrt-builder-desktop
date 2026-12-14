//! Item 378's rerun 10, uc07: five products, two of them "failed" in an iteration that goes on, and the run `succeeded`.
//! The saved document (`<round>/raw/uc07/.../flow.yaml`) is run to its end with a scripted model, the shops' pages from the
//! stand-in (`GRAPHRT_MOCK_SERVICES=1`) and the approvals clicked, and what the run's events say about it is read with
//! [`crate::run_summary::partial_failures`]: the same events the app's screens, its notifications and the builder's checks
//! read. No model of any provider is called.

use std::path::PathBuf;
use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use serde_json::json;

use super::fixture_run::Quiet;
use super::report::{plugin_service, shellexpand_home, APP_DATA};
use crate::credentials::CredentialStore;
use crate::storage::models::{AgentKind, NewAgent};

/// The prices a page gave for one product: the same as last week's for the shops of the CSV (`last`), or a change.
fn extraction(prices: [u64; 3]) -> String {
    let shop = |price: u64| json!({ "price": price, "status": "available" });
    json!({ "tokotekno": shop(prices[0]), "gadgetbarat": shop(prices[1]), "elektromart": shop(prices[2]) }).to_string()
}

/// Serves one scripted model as `openai`, the provider the document's model is moved to below.
#[derive(Debug)]
struct AsOpenai(Arc<dyn graphrt_llm::ChatModel>);

impl crate::engine::ModelRegistrySource for AsOpenai {
    fn build_registry(
        &self,
        _credentials: &CredentialStore,
        _db: &crate::storage::Database,
    ) -> crate::error::AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new().with("openai", self.0.clone()))
    }
}

/// `GRAPHRT_MOCK_SERVICES=1 GRAPHRT_RCA_ROUND=<rerun10> GRAPHRT_UC_DATA=<folder> cargo test --lib
/// agent_builder::live_eval::rca_partial::rca_two_of_five -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files, node and the network to the plugin catalog; no model"]
async fn rca_two_of_five() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    std::env::set_var("GRAPHRT_MOCK_SERVICES", "1");
    let flow = std::fs::read_to_string(round.join("raw/uc07/graphrt-auto/uc07-a1/flow.yaml"))
        .expect("the saved flow of uc07")
        .replace("provider: graphrt", "provider: openai")
        .replace("name: graphrt-auto", "name: gpt-4o-mini");
    let files: Vec<String> = [
        "uc07/harga-kami-dan-minggu-lalu.csv",
        "uc07/kompetitor-tokotekno.html",
        "uc07/kompetitor-gadgetbarat.html",
        "uc07/kompetitor-elektromart.html",
    ]
    .iter()
    .map(|name| data.join(name).display().to_string())
    .collect();
    let port = super::mock_services::services().await.expect("the page stand-in").port;
    let folder = tempfile::tempdir().unwrap();
    let made = super::mock_pages::prepare_run_files(&files, folder.path(), port).await;

    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let db = Arc::new(crate::storage::Database::open_in_memory().unwrap());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials.clone()).await;
    let names: Vec<String> = ["duckdb", "excel-csv", "slack", "email"].map(str::to_owned).to_vec();
    super::report::install_needed(&plugins, &names, &data, &data.join("out")).await.expect("plugins");

    // The prices the pages give, product by product in the order of the CSV: three products changed and two (Aero, Lumo) are
    // the same as last week's, which the document's `compare_prices` answers without `our_price`, a field it declares.
    let answers = [
        extraction([599_000, 639_000, 659_000]),
        extraction([1_349_000, 1_199_000, 1_299_000]),
        extraction([389_000, 399_000, 379_000]),
        extraction([259_000, 249_000, 269_000]),
        extraction([479_000, 469_000, 459_000]),
    ];
    let model = Arc::new(MockModel::new(answers.iter().cycle().take(20).map(|text| MockModel::text(text)).collect()));
    let files_folder = tempfile::tempdir().unwrap();
    let runs = crate::engine::RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(AsOpenai(model)))
        .with_agent_files(Arc::new(crate::agent_files::AgentFiles::new(files_folder.path())));
    let agent = db
        .create_agent(NewAgent { name: "uc07".into(), kind: AgentKind::Task, description: "t".into(), flow_yaml: flow })
        .unwrap();
    if let Some(csv) = crate::agent_builder::settings_table::completed(&agent.flow_yaml, None)
        .or_else(|| crate::agent_builder::settings_table::skeleton(&agent.flow_yaml))
    {
        crate::projects::built::save_settings(&db, &agent.id, &csv).unwrap();
    }
    let inputs = json!({ "price_csv": made[0] });
    let out = tempfile::tempdir().unwrap();
    let (run_id, outcome) =
        super::report::run_report(&db, &runs, &plugins, &agent, inputs, &data, out.path()).await.expect("the run");
    let events: Vec<serde_json::Value> =
        db.list_run_events(&run_id).unwrap().into_iter().map(|record| record.event).collect();
    let partial = crate::run_summary::partial_failures(&events);
    println!("RCA10 uc07: run {}; partial {:?}", outcome.status, partial);
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    assert_eq!(partial.len(), 1, "{partial:?}");
    assert_eq!((partial[0].failed, partial[0].total), (2, 5), "{partial:?}");
}
