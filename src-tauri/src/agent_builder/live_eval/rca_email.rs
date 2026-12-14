//! Item 378's rerun 9, uc03 and uc04, on the mail stand-in. See `docs/rounds/run-fail/`.

use std::path::PathBuf;
use std::sync::Arc;

use super::report::{plugin_service, shellexpand_home, APP_DATA};
use crate::credentials::CredentialStore;

const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");

/// Item 378's rerun 9, uc03 and uc04: the saved agent stopped at its first email step (`No email password`). Runs the check
/// on the saved agents of a recorded round with the mail stand-in (`GRAPHRT_MOCK_SERVICES=1`, off by default) and prints how
/// each case's run ended. No model. `GRAPHRT_MOCK_SERVICES=1 GRAPHRT_RCA_ROUND=<round> GRAPHRT_UC_DATA=<folder>
/// GRAPHRT_RCA_ONLY=uc03,uc04 cargo test --lib agent_builder::live_eval::rca_email::rca_email_steps -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files, node, openssl and the network to the plugin catalog; no model"]
async fn rca_email_steps() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    let only: Vec<String> = std::env::var("GRAPHRT_RCA_ONLY")
        .map(|list| list.split(',').map(|id| id.trim().to_owned()).collect())
        .unwrap_or_default();
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials).await;
    let names: Vec<String> =
        ["duckdb", "excel-csv", "local-files", "pptx-template", "email", "slack"].map(str::to_owned).to_vec();
    super::report::install_needed(&plugins, &names, &data, &data.join("out")).await.expect("plugins");
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        if !only.is_empty() && !only.iter().any(|wanted| wanted == id) {
            continue;
        }
        let dir = round.join("raw").join(id).join("graphrt-auto").join(format!("{id}-a1"));
        let (Ok(flow), Ok(check)) =
            (std::fs::read_to_string(dir.join("flow.yaml")), std::fs::read_to_string(dir.join("brief-check.json")))
        else {
            continue;
        };
        let check: serde_json::Value = serde_json::from_str(&check).expect("brief-check.json");
        let paths: Vec<String> = case["example_files"]
            .as_array()
            .map(|names| {
                names
                    .iter()
                    .filter_map(|name| name.as_str())
                    .map(|name| data.join(name).display().to_string())
                    .collect()
            })
            .unwrap_or_default();
        if paths.is_empty() {
            continue;
        }
        let replay = super::check_replay::Case {
            name: Box::leak(id.to_owned().into_boxed_str()),
            request: Box::leak(case["turns"][0].as_str().unwrap_or_default().to_owned().into_boxed_str()),
            flow: Box::leak(flow.into_boxed_str()),
            checklist: Box::leak(
                serde_json::json!({ "items": check["checklist"]["items"].as_array().map(|items| {
                    items.iter().filter(|item| {
                        let id = item["id"].as_str().unwrap_or_default();
                        id != "run" && !id.starts_with("app_")
                    }).cloned().collect::<Vec<_>>()
                }) })
                .to_string()
                .into_boxed_str(),
            ),
            caught: &[],
            passed: &[],
            not_sent: &[],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 0,
            after: None,
            answered_before: false,
            before: None,
        };
        let (result, _) = super::check_replay::replay_with(&replay, paths).await;
        let run_line = result.summary.lines().find(|line| line.contains("runs on the example files")).unwrap_or("?");
        println!("RCA9E {id}: {run_line}");
    }
}

/// Item 378's rerun 10, uc08: the saved agent asks the person to approve "Kirim Email ke Peserta" and has no step that sends.
/// The saved document is run to its end with a scripted model for its agent step and the approval clicked, on the mail
/// stand-in, and what the stand-in's SMTP server accepted is counted: the ground truth that the email the reply promised was
/// never sent. The check that finds the button is `approval_send`; this only shows the finding is right. No model of any
/// provider is called. `GRAPHRT_MOCK_SERVICES=1 GRAPHRT_RCA_ROUND=<rerun10> GRAPHRT_UC_DATA=<folder> cargo test --lib
/// agent_builder::live_eval::rca_email::rca_unsent_email -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files, node and openssl; no model"]
async fn rca_unsent_email() {
    use crate::agent_builder::live_eval::fixture_run::Quiet;
    use crate::storage::models::{AgentKind, NewAgent};

    /// Serves one scripted model as `openai`, the provider the document's model is moved to below.
    #[derive(Debug)]
    struct AsGraphrt(Arc<dyn graphrt_llm::ChatModel>);
    impl crate::engine::ModelRegistrySource for AsGraphrt {
        fn build_registry(
            &self,
            _credentials: &CredentialStore,
            _db: &crate::storage::Database,
        ) -> crate::error::AppResult<graphrt_llm::ModelRegistry> {
            Ok(graphrt_llm::ModelRegistry::new().with("openai", self.0.clone()))
        }
    }

    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    std::env::set_var("GRAPHRT_MOCK_SERVICES", "1");
    // The saved agent asks the router for a model; the run is given the scripted model as `openai` and a made-up key.
    let flow = std::fs::read_to_string(round.join("raw/uc08/graphrt-auto/uc08-a1/flow.yaml"))
        .expect("the saved flow of uc08")
        .replace("provider: graphrt", "provider: openai")
        .replace("name: graphrt-auto", "name: gpt-4o-mini");
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let db = Arc::new(crate::storage::Database::open_in_memory().unwrap());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials.clone()).await;
    let model = Arc::new(graphrt_llm::mock::MockModel::new(
        (0..4)
            .map(|_| graphrt_llm::mock::MockModel::text("Notulen rapat produk: tiga keputusan, lima tugas."))
            .collect(),
    ));
    let files = tempfile::tempdir().unwrap();
    let runs = crate::engine::RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(AsGraphrt(model)))
        .with_agent_files(Arc::new(crate::agent_files::AgentFiles::new(files.path())));
    let agent = db
        .create_agent(NewAgent { name: "uc08".into(), kind: AgentKind::Task, description: "t".into(), flow_yaml: flow })
        .unwrap();
    let transcript = data.join("uc08/rapat-produk-2026-12-03.txt");
    let inputs = serde_json::json!({ "transcript_file": transcript.display().to_string() });
    let email = super::mock_services::email_server().await.expect("the mail stand-in");
    let before = email.sent().len();
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) =
        super::report::run_report(&db, &runs, &plugins, &agent, inputs, &data, out.path()).await.expect("the run");
    let accepted = email.sent().len() - before;
    let smtp: Vec<String> = email.commands().into_iter().filter(|command| command.starts_with("SMTP")).collect();
    println!(
        "RCA10 uc08: run {}; approvals clicked {:?}; messages the SMTP stand-in accepted: {accepted}; SMTP commands: {smtp:?}",
        outcome.status, outcome.questions
    );
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    assert!(
        outcome.questions.iter().any(|question| !question.is_empty()),
        "the approval was asked: {:?}",
        outcome.questions
    );
    assert_eq!(accepted, 0, "the document has no step that sends, so nothing reaches the stand-in");
}
