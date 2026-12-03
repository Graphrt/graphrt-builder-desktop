//! Builds jobs that name their input data in three ways with a real model and prints what
//! the person sees: the builder's reply, whether it opens with a source line, whether it
//! still offers a sending channel, the first step and the agent's needs.
//!
//! ```sh
//! OPENAI_API_KEY=... GRAPHRT_EVAL_PROVIDER=openai GRAPHRT_EVAL_MODEL=gpt-4.1-mini \
//!   cargo test --lib agent_builder::live_eval::data_source::live_eval_data_source -- --ignored --exact --nocapture
//! ```
//!
//! `GRAPHRT_EVAL_ATTEMPTS=N` builds each job N times (default 3).

use std::sync::Arc;

use super::language::{print_agent, print_steps};
use super::{env_or, eval_setup, EvalSetup, PrintLogger, QuietSink};
use crate::agent_builder::{build_agent_with_model, revise_agent_with_model, BuildProgress, BuildRequest};
use crate::plugins::download::HttpsDownloader;
use crate::plugins::{PluginService, PluginServiceConfig};
use crate::storage::models::AgentKind;
use crate::storage::Database;

/// The jobs: the owner's billing reminder (pasted, nothing sent), the same without a source,
/// and one that names email as its source.
const JOBS: &[(&str, &str)] = &[
    (
        "paste-explicit",
        "Pengingat tagihan. Di awal setiap run, minta saya menempelkan daftar tagihan dengan kolom nama pelanggan, \
         nomor tagihan, jumlah, tanggal jatuh tempo. Cari yang lewat jatuh tempo, tulis draf pesan pengingat sopan \
         Bahasa Indonesia. Jangan kirim ke mana pun, cukup tampilkan drafnya.",
    ),
    (
        "no-source",
        "Pengingat tagihan. Cek daftar tagihan pelanggan, cari yang lewat jatuh tempo, tulis draf pesan pengingat \
         sopan Bahasa Indonesia. Jangan kirim ke mana pun, cukup tampilkan drafnya.",
    ),
    (
        "email-source",
        "Pengingat tagihan. Ambil daftar tagihan dari email saya, cari yang lewat jatuh tempo, tulis draf pesan \
         pengingat sopan Bahasa Indonesia. Jangan kirim ke mana pun, cukup tampilkan drafnya.",
    ),
];

/// Words that offer or suggest a sending channel in what the model wrote.
const SENDING_OFFERS: &[&str] = &["whatsapp", "smtp", "dikirim lewat", "kirim lewat", "kirim via", "send via"];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs an OpenAI key and the network"]
async fn live_eval_data_source() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Warn));
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "gpt-4.1-mini");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "3").parse().unwrap();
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
    for (label, description) in
        JOBS.iter().filter(|(label, _)| std::env::var("GRAPHRT_EVAL_ONLY").map_or(true, |only| only == *label))
    {
        for attempt in 1..=attempts {
            let db = Database::open_in_memory().unwrap();
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
            let request =
                BuildRequest { description: (*description).into(), kind: Some(AgentKind::Task), ..Default::default() };
            let done = std::sync::Mutex::new(String::new());
            let on_progress = |progress: BuildProgress| *done.lock().unwrap() = progress.message;
            let agent = match build_agent_with_model(&db, &builder, request, &on_progress).await {
                Ok(agent) => agent,
                Err(error) => {
                    println!("\n===== {label} a{attempt} BUILD-FAIL {error}");
                    continue;
                }
            };
            println!("\n===== [{model_name}] {label} a{attempt} =====");
            print_agent(&db, &agent);
            let reply = db
                .list_builder_messages(&agent.id)
                .unwrap()
                .last()
                .and_then(|message| message.explanation.clone())
                .unwrap_or_default();
            // What the model itself wrote: the app's source line (which lists WhatsApp among the
            // sources) is the first paragraph and is not an offer to send.
            let first_line = reply.lines().next().unwrap_or_default();
            let lowered = reply.split_once("\n\n").map_or("", |(_, rest)| rest).to_lowercase();
            let source_line =
                first_line.starts_with("Sumber data:") || first_line.starts_with("Data masukannya dari mana?");
            let offers_sending = SENDING_OFFERS.iter().any(|word| lowered.contains(word));
            println!("DONE-MESSAGE: {}", done.lock().unwrap());
            if *label == "no-source" {
                // The person answers the question in the chat box with one word.
                let on_progress = |_: BuildProgress| {};
                match revise_agent_with_model(&db, &builder, &agent.id, "email", &on_progress).await {
                    Ok(revision) => {
                        println!("--- answer: email\nSUMMARY: {}\nREPLY: {}", revision.summary, revision.explanation);
                        print_steps(&revision.agent.flow_yaml);
                    }
                    Err(error) => println!("--- answer: email FAILED: {error}"),
                }
            }
            println!("CHECK source_line={source_line} offers_sending={offers_sending}");
        }
    }
}
