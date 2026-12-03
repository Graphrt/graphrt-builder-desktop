//! Builds the same job written in Indonesian and in English with a real model and prints
//! what the person sees: the builder's reply in the chat, the agent's name, its steps (with
//! the approval texts and the model prompts), what it needs, its schedule, and the reply to
//! a follow-up change written in the same language.
//!
//! ```sh
//! OPENAI_API_KEY=... GRAPHRT_EVAL_PROVIDER=openai GRAPHRT_EVAL_MODEL=gpt-4o-mini \
//!   cargo test --lib agent_builder::live_eval::language::live_eval_language -- --ignored --exact --nocapture
//! ```
//!
//! `GRAPHRT_EVAL_REQUESTS=0` picks some jobs, `GRAPHRT_EVAL_ATTEMPTS=N` builds each N times,
//! `GRAPHRT_EVAL_PATH=guided|full` forces a path, `GRAPHRT_EVAL_SHOW=1` prints the documents.
//! Judging is by reading: the report holds everything a person would read.

use std::sync::Arc;
use std::time::Instant;

use super::{env_or, eval_setup, first_line, force_path_from_env, EvalSetup, PrintLogger, QuietSink};
use crate::agent_builder::{build_agent_with_model, revise_agent_with_model, BuildProgress, BuildRequest};
use crate::flow;
use crate::plugins::download::HttpsDownloader;
use crate::plugins::{PluginService, PluginServiceConfig};
use crate::storage::models::{Agent, AgentKind};
use crate::storage::Database;

/// The owner's job as typed in the app, its English translation, and a follow-up change in
/// the same language.
const JOBS: &[(&str, &str, &str)] = &[
    (
        "id",
        "Setiap jam 10 pagi tolong scrape 10 bisnis di bandar lampung yang sekira nya butuh digitalisasi mulai \
         dari landing page, chatbot dll. Lalu kamu bikin sapaan yang soft dan warm dan bukan ai slop untuk promote \
         secara halus jasa catalsytlabs, web nya https://catalystlabs.id Setiap hari harus berbeda beda ya jadi \
         tidak sama",
        "Tambahkan juga nomor telepon bisnisnya di hasil akhir.",
    ),
    (
        "en",
        "Every day at 10 am please scrape 10 businesses in Bandar Lampung that probably need digitalization, from \
         a landing page to a chatbot and so on. Then write a soft, warm greeting that is not AI slop to gently \
         promote the services of catalsytlabs, their website is https://catalystlabs.id. It must be different \
         every day, never the same.",
        "Also add the business phone number to the final result.",
    ),
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model (Ollama or OPENAI_API_KEY)"]
async fn live_eval_language() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Debug));
    force_path_from_env();
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "gpt-4o-mini");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "1").parse().unwrap();
    let EvalSetup { builder, ollama_base_url, credentials, .. } = eval_setup(&model_name);
    // The live plugin catalog, nothing installed: the builder offers its plugins as the app does.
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
    let catalog = plugins.catalog(true).await.unwrap();
    println!("catalog: {} plugins", catalog.plugins.len());
    plugins.activate();
    let channels = crate::agent_builder::channels::available_channels();
    println!(
        "sending channels: {}",
        channels.iter().map(|channel| channel.name.as_str()).collect::<Vec<_>>().join(", ")
    );
    let chosen: Vec<usize> = match std::env::var("GRAPHRT_EVAL_REQUESTS") {
        Ok(list) => list.split(',').map(|index| index.trim().parse().unwrap()).collect(),
        Err(_) => (0..JOBS.len()).collect(),
    };
    for index in chosen {
        let (language, description, change) = JOBS[index];
        for attempt in 1..=attempts {
            let db = Database::open_in_memory().unwrap();
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
            let started = Instant::now();
            let on_progress = |_progress: BuildProgress| {};
            let request =
                BuildRequest { description: description.into(), kind: Some(AgentKind::Task), ..Default::default() };
            let agent = match build_agent_with_model(&db, &builder, request, &on_progress).await {
                Ok(agent) => agent,
                Err(error) => {
                    println!("[{model_name}] {language} a{attempt} BUILD-FAIL {}", first_line(&error.to_string()));
                    continue;
                }
            };
            println!("\n===== [{model_name}] {language} a{attempt} built in {}s =====", started.elapsed().as_secs());
            print_agent(&db, &agent);
            let revised = revise_agent_with_model(&db, &builder, &agent.id, change, &on_progress).await;
            match revised {
                Ok(revision) => {
                    println!("--- follow-up: {change}");
                    println!("REPLY: {}", revision.explanation);
                    println!("SUMMARY: {}", revision.summary);
                    print_steps(&revision.agent.flow_yaml);
                    if std::env::var("GRAPHRT_EVAL_SHOW").is_ok() {
                        println!("{}", revision.agent.flow_yaml);
                    }
                }
                Err(error) => println!("--- follow-up FAILED: {}", first_line(&error.to_string())),
            }
        }
    }
}

pub(super) fn print_agent(db: &Database, agent: &Agent) {
    let reply = db
        .list_builder_messages(&agent.id)
        .unwrap()
        .last()
        .and_then(|message| message.explanation.clone())
        .unwrap_or_default();
    println!("REPLY: {reply}");
    println!("NAME: {}", agent.name);
    for trigger in db.list_triggers(Some(&agent.id)).unwrap() {
        println!("SCHEDULE: {} ({}, enabled {})", trigger.cron_expression, trigger.timezone, trigger.enabled);
    }
    print_steps(&agent.flow_yaml);
    if std::env::var("GRAPHRT_EVAL_SHOW").is_ok() {
        println!("{}", agent.flow_yaml);
    }
}

/// Steps, approval texts, model prompts, inputs and needs, as the Steps tab and Needs box show them.
pub(super) fn print_steps(flow_yaml: &str) {
    let Ok(summary) = flow::summarize_flow(flow_yaml) else {
        println!("(the document does not compile)");
        return;
    };
    for step in &summary.steps {
        let approval = if step.needs_approval { " [APPROVAL]" } else { "" };
        println!("STEP {} ({}){approval}: {}", step.title, step.node_type, step.detail);
    }
    for input in &summary.inputs {
        println!("INPUT {}: {:?}", input.name, input);
    }
    for variable in &summary.env {
        println!(
            "NEEDS {} secret={} has_default={} ({})",
            variable.name,
            variable.is_secret,
            variable.has_default,
            variable.description.clone().unwrap_or_default()
        );
    }
    let Ok(document) = serde_saphyr::from_str::<serde_json::Value>(flow_yaml) else { return };
    let nodes = document.pointer("/graph/nodes").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    for node in nodes {
        let kind = node.get("type").and_then(serde_json::Value::as_str).unwrap_or_default();
        let id = node.get("id").and_then(serde_json::Value::as_str).unwrap_or_default();
        let data = node.get("data").unwrap_or(&node);
        match kind {
            "human-input" => println!("APPROVAL TEXT {id}: {}", compact(data)),
            "llm" | "agent" => {
                let prompts = data.get("prompt_template").or_else(|| data.get("instruction")).unwrap_or(data);
                println!("PROMPT {id}: {}", compact(prompts));
            }
            _ => {}
        }
    }
}

fn compact(value: &serde_json::Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 600 {
        format!("{}…", text.chars().take(600).collect::<String>())
    } else {
        text
    }
}
