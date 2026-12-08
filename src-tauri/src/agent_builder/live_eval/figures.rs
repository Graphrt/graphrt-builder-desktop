//! Builds jobs that report figures with a real model and checks that the draft names a source for
//! them: a `fact-set` step and a model step whose `grounding.cite` reads its facts.
//!
//! ```sh
//! OPENAI_API_KEY=... GRAPHRT_EVAL_PROVIDER=openai GRAPHRT_EVAL_MODEL=gpt-4o-mini \
//!   cargo test --lib agent_builder::live_eval::figures::live_eval_figures -- --ignored --exact --nocapture
//! ```
//!
//! `GRAPHRT_EVAL_REQUESTS=0` picks some jobs, `GRAPHRT_EVAL_ATTEMPTS=N` builds each N times,
//! `GRAPHRT_EVAL_SHOW=1` prints the documents. One model call per build (plus repairs).

use std::sync::Arc;
use std::time::Instant;

use futures::future::BoxFuture;
use graphrt_llm::{ChatModel, ChatRequest, ChatStream, LlmError};
use serde_json::Value as Json;

use super::{env_or, eval_setup, first_line, force_path_from_env, EvalSetup, PrintLogger, QuietSink};
use crate::agent_builder::{build_agent_with_model, BuildProgress, BuildRequest};
use crate::plugins::download::HttpsDownloader;
use crate::plugins::{PluginService, PluginServiceConfig};
use crate::storage::models::AgentKind;
use crate::storage::Database;

/// Counts the calls to the model, so the cost of a measurement is known.
#[derive(Debug)]
struct CountingModel {
    inner: Arc<dyn ChatModel>,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

impl ChatModel for CountingModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.chat(request)
    }
}

/// Jobs that state figures, in English and Indonesian.
const JOBS: &[(&str, &str)] = &[
    (
        "en",
        "Every Monday I send the sales manager a short summary of last week's CRM deals: how many we won, their \
         total value and the win rate. The deals come in as a list when I start it.",
    ),
    (
        "id",
        "Setiap Senin saya kirim ringkasan singkat deal CRM minggu lalu ke manajer penjualan: berapa yang menang, \
         total nilainya dan win rate-nya. Daftar deal saya masukkan waktu menjalankannya.",
    ),
];

/// What a draft must have to give its figures a source: the ids of its `fact-set` steps and whether
/// a model step cites one of them.
fn describe(flow_yaml: &str) -> (Vec<String>, bool) {
    // (ids of the fact-set steps, whether a model step cites one and lists it in its prompt)
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return (Vec::new(), false) };
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let fact_sets: Vec<String> = nodes
        .iter()
        .filter(|node| node["type"] == "fact-set")
        .filter_map(|node| node["id"].as_str().map(str::to_owned))
        .collect();
    let cites = nodes.iter().any(|node| {
        node["grounding"]["cite"]["facts"][0].as_str().is_some_and(|id| {
            fact_sets.iter().any(|known| known == id)
                && node["prompt_template"].to_string().contains(&format!("{id}.listing"))
        })
    });
    (fact_sets, cites)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model (Ollama or OPENAI_API_KEY)"]
async fn live_eval_figures() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Debug));
    force_path_from_env();
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "gpt-4o-mini");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "1").parse().unwrap();
    let EvalSetup { builder, ollama_base_url, credentials, .. } = eval_setup(&model_name);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let builder = crate::agent_builder::BuilderModel {
        model: Arc::new(CountingModel { inner: builder.model.clone(), calls: calls.clone() }),
        ..builder
    };
    let app_data_dir = tempfile::tempdir().unwrap();
    let plugins = PluginService::new(PluginServiceConfig {
        app_data_dir: app_data_dir.path().to_path_buf(),
        catalog_url: crate::plugins::DEFAULT_CATALOG_URL.to_owned(),
        db: Arc::new(Database::open_in_memory().unwrap()),
        credentials,
        node_runtime: Arc::new(crate::node_runtime::NodeRuntime::new(app_data_dir.path().to_path_buf())),
        downloader: Arc::new(HttpsDownloader::new().unwrap()),
        events: Arc::new(QuietSink),
    });
    plugins.catalog(true).await.unwrap();
    plugins.activate();
    let chosen: Vec<usize> = match std::env::var("GRAPHRT_EVAL_REQUESTS") {
        Ok(list) => list.split(',').map(|index| index.trim().parse().unwrap()).collect(),
        Err(_) => (0..JOBS.len()).collect(),
    };
    let mut with_sources = 0;
    let mut built = 0;
    for index in chosen {
        let (language, description) = JOBS[index];
        for attempt in 1..=attempts {
            let db = Database::open_in_memory().unwrap();
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
            let started = Instant::now();
            let request =
                BuildRequest { description: description.into(), kind: Some(AgentKind::Task), ..Default::default() };
            let on_progress = |_progress: BuildProgress| {};
            match build_agent_with_model(&db, &builder, request, &on_progress).await {
                Ok(agent) => {
                    built += 1;
                    let (fact_sets, cites) = describe(&agent.flow_yaml);
                    let ok = !fact_sets.is_empty() && cites;
                    with_sources += usize::from(ok);
                    println!(
                        "[{model_name}] {language} a{attempt} built in {}s fact-sets {fact_sets:?} cite {cites} => {}",
                        started.elapsed().as_secs(),
                        if ok { "SOURCES" } else { "NO-SOURCES" }
                    );
                    if std::env::var("GRAPHRT_EVAL_SHOW").is_ok() {
                        println!("{}", agent.flow_yaml);
                    }
                }
                Err(error) => {
                    println!("[{model_name}] {language} a{attempt} BUILD-FAIL {}", first_line(&error.to_string()))
                }
            }
        }
    }
    println!(
        "[{model_name}] built {built}, with sources {with_sources}, model calls {}",
        calls.load(std::sync::atomic::Ordering::SeqCst)
    );
}
