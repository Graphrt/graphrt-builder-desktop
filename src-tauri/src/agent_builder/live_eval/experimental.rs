//! Builds the app's "Maps to WhatsApp" template with a real model against the live marketplace
//! and prints what the person sees. The template names two experimental plugins
//! (`google-maps-scraper`, `whatsapp-web`); the builder used to answer that they are not in its
//! list and quietly built with the official APIs instead (a business number, not the person's
//! own WhatsApp). Then the owner's follow-up is sent as typed.
//!
//! ```sh
//! set -a; . ~/.config/graphrt-secrets/anthropic-test.env; set +a
//! GRAPHRT_EVAL_PROVIDER=anthropic GRAPHRT_EVAL_MODEL=claude-haiku-5-5 \
//!   cargo test --lib agent_builder::live_eval::experimental::live_eval_experimental_plugins -- --ignored --exact --nocapture
//! ```
//!
//! It checks that the agent uses both plugins and neither official replacement, and that the
//! reply says they are experimental; the number of model calls is printed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use futures::future::BoxFuture;
use graphrt_llm::{ChatModel, ChatRequest, ChatStream, LlmError};

use super::language::print_agent;
use super::{env_or, eval_setup, first_line, EvalSetup, PrintLogger, QuietSink};
use crate::agent_builder::{
    build_agent_with_model, revise_agent_with_model, BuildProgress, BuildRequest, BuilderModel,
};
use crate::plugins::download::HttpsDownloader;
use crate::plugins::{PluginService, PluginServiceConfig};
use crate::storage::models::AgentKind;
use crate::storage::Database;

/// The owner's follow-up, as typed.
const FOLLOW_UP: &str = "pake google maps scraping dan whatsapp desktop browser";

/// Counts the calls made to the model it wraps.
#[derive(Debug)]
struct Counting {
    inner: Arc<dyn ChatModel>,
    calls: AtomicUsize,
}

impl ChatModel for Counting {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.chat(request)
    }

    fn default_max_tokens(&self) -> Option<u32> {
        self.inner.default_max_tokens()
    }

    fn param_dialect(&self) -> Option<graphrt_llm::params::ParamDialect> {
        self.inner.param_dialect()
    }
}

/// The plugins whose steps `flow_yaml` uses.
fn plugins_used(flow_yaml: &str) -> Vec<String> {
    let Ok(workflow) = graphrt_core::Workflow::parse(flow_yaml) else { return Vec::new() };
    let mut names: Vec<String> = Vec::new();
    for node in &workflow.graph.nodes {
        if let Some((plugin, _)) = node.kind.split_once('.') {
            if !names.iter().any(|name| name == plugin) {
                names.push(plugin.to_owned());
            }
        }
    }
    names
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model (ANTHROPIC_API_KEY or OPENAI_API_KEY) and the network"]
async fn live_eval_experimental_plugins() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "claude-haiku-5-5");
    let EvalSetup { builder, ollama_base_url, credentials, .. } = eval_setup(&model_name);
    let counting = Arc::new(Counting { inner: builder.model.clone(), calls: AtomicUsize::new(0) });
    let builder = BuilderModel { model: counting.clone(), ..builder };
    // The live marketplace, nothing installed, as a new installation of the app has it.
    let app_data_dir = tempfile::tempdir().unwrap();
    let plugins = PluginService::new(PluginServiceConfig {
        app_data_dir: app_data_dir.path().to_path_buf(),
        catalog_url: crate::plugins::DEFAULT_CATALOG_URL.to_owned(),
        db: Arc::new(Database::open_in_memory().unwrap()),
        credentials,
        node_runtime: Arc::new(crate::node_runtime::NodeRuntime::new(app_data_dir.path().to_path_buf())),
        downloader: Arc::new(HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(QuietSink),
    })
    .with_marketplace(crate::plugins::DEFAULT_MARKETPLACE_URL);
    let catalog = plugins.catalog(true).await.unwrap();
    println!("catalog: {} plugins", catalog.plugins.len());
    let plugins = Arc::new(plugins);
    plugins.activate();
    crate::plugins::active::publish_search(Some(plugins.clone()));

    let template: serde_json::Value =
        serde_json::from_str(include_str!("../../../../src/pages/new-agent/mapsWhatsAppTemplate.json")).unwrap();
    let description = template["prompt"].as_str().unwrap();
    let db = Database::open_in_memory().unwrap();
    db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
    let on_progress = |_progress: BuildProgress| {};
    let request = BuildRequest { description: description.into(), kind: Some(AgentKind::Task), ..Default::default() };
    let agent = build_agent_with_model(&db, &builder, request, &on_progress).await.unwrap();
    println!("\n===== [{model_name}] built, {} model call(s) =====", counting.calls.load(Ordering::SeqCst));
    print_agent(&db, &agent);
    let used = plugins_used(&agent.flow_yaml);
    println!("PLUGINS: {used:?}");
    let reply = db
        .list_builder_messages(&agent.id)
        .unwrap()
        .last()
        .and_then(|message| message.explanation.clone())
        .unwrap_or_default();

    let revised = revise_agent_with_model(&db, &builder, &agent.id, FOLLOW_UP, &on_progress).await;
    println!("\n--- follow-up: {FOLLOW_UP} ({} model call(s) in all)", counting.calls.load(Ordering::SeqCst));
    let after = match revised {
        Ok(revision) => {
            println!("REPLY: {}", revision.explanation);
            println!("SUMMARY: {}", revision.summary);
            plugins_used(&revision.agent.flow_yaml)
        }
        // "No changes were needed" is the right answer when the agent already uses both.
        Err(error) => {
            println!("NOT CHANGED: {}", first_line(&error.to_string()));
            used.clone()
        }
    };
    println!("PLUGINS after the follow-up: {after:?}");
    crate::plugins::active::publish_search(None);

    for used in [&used, &after] {
        for wanted in ["google-maps-scraper", "whatsapp-web"] {
            assert!(used.iter().any(|name| name == wanted), "the agent does not use {wanted}: {used:?}");
        }
        for replaced in ["google-maps-platform", "whatsapp-api"] {
            assert!(!used.iter().any(|name| name == replaced), "{replaced} replaced what was asked: {used:?}");
        }
    }
    let lowered = reply.to_lowercase();
    assert!(lowered.contains("experimental"), "the reply does not say the plugins are experimental: {reply}");
    assert!(!lowered.contains("not in the list") && !lowered.contains("not available"), "{reply}");
}

/// The owner's follow-ups to the outreach agent (2026-12-09), as typed, joined where they asked
/// for the same thing twice.
const OUTREACH_FOLLOW_UPS: &[&str] = &[
    "Pesan nya pake bahasa indonesia ya, bahasa nya jangan AI slop dan harus sopan karna ini promo ke orang yang \
     tidak tau siapa nama nya. pesan nya harus warm dan profesional dong, selalu kasih link website \
     https://catalystlabs.id dan email partnership@catalystlabs.id",
    "saya mau kirim file juga untuk promo nya, dan gambar promo juga. file sama gambar kan beda, ini bikin 2 input \
     aja seharusnya",
    "Nama saya Bima dari Catalyst Labs, harus warm dan menawarkan solusi ya. Jadi better kayak tanya apakah ada \
     proses yang berat dan impact nya besar, biar langsung ada open diskusi. Masih terlalu direct, seperti nya harus \
     analisa dulu juga sih dari sisi bisnis nya. Jadi copywriting nya sesuai kondisi bisnis",
];

/// The same template, then the owner's follow-ups, one after the other; the document after each
/// is written to `GRAPHRT_EVAL_OUT` (a folder) and what the builder answered is printed. Judged by
/// reading, with the checks a document can answer: no model step feeds a number field, every
/// choice and file the run asks for is used, the sender's name, the link and the address are in
/// the document, and the report is not counted by a model.
///
/// ```sh
/// set -a; . ~/.config/graphrt-secrets/anthropic-test.env; set +a
/// GRAPHRT_EVAL_OUT=/tmp/outreach GRAPHRT_EVAL_PROVIDER=anthropic GRAPHRT_EVAL_MODEL=claude-haiku-5-5 \
///   cargo test --lib agent_builder::live_eval::experimental::live_eval_outreach_follow_ups -- --ignored --exact --nocapture
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model (ANTHROPIC_API_KEY or OPENAI_API_KEY) and the network"]
async fn live_eval_outreach_follow_ups() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "claude-haiku-5-5");
    let out_dir =
        std::path::PathBuf::from(std::env::var("GRAPHRT_EVAL_OUT").expect("set GRAPHRT_EVAL_OUT to a folder"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let EvalSetup { builder, ollama_base_url, credentials, .. } = eval_setup(&model_name);
    let counting = Arc::new(Counting { inner: builder.model.clone(), calls: AtomicUsize::new(0) });
    let builder = BuilderModel { model: counting.clone(), ..builder };
    let app_data_dir = tempfile::tempdir().unwrap();
    let plugins = PluginService::new(PluginServiceConfig {
        app_data_dir: app_data_dir.path().to_path_buf(),
        catalog_url: crate::plugins::DEFAULT_CATALOG_URL.to_owned(),
        db: Arc::new(Database::open_in_memory().unwrap()),
        credentials,
        node_runtime: Arc::new(crate::node_runtime::NodeRuntime::new(app_data_dir.path().to_path_buf())),
        downloader: Arc::new(HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(QuietSink),
    })
    .with_marketplace(crate::plugins::DEFAULT_MARKETPLACE_URL);
    plugins.catalog(true).await.unwrap();
    let plugins = Arc::new(plugins);
    plugins.activate();
    crate::plugins::active::publish_search(Some(plugins.clone()));

    let template: serde_json::Value =
        serde_json::from_str(include_str!("../../../../src/pages/new-agent/mapsWhatsAppTemplate.json")).unwrap();
    let db = Database::open_in_memory().unwrap();
    db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, &ollama_base_url).unwrap();
    let on_progress = |_progress: BuildProgress| {};
    let request = BuildRequest {
        description: template["prompt"].as_str().unwrap().into(),
        kind: Some(AgentKind::Task),
        ..Default::default()
    };
    let mut agent = build_agent_with_model(&db, &builder, request, &on_progress).await.unwrap();
    println!("\n===== built, {} model call(s) =====", counting.calls.load(Ordering::SeqCst));
    print_agent(&db, &agent);
    std::fs::write(out_dir.join("0-built.yaml"), &agent.flow_yaml).unwrap();
    for (index, message) in OUTREACH_FOLLOW_UPS.iter().enumerate() {
        match revise_agent_with_model(&db, &builder, &agent.id, message, &on_progress).await {
            Ok(revision) => {
                println!(
                    "\n--- follow-up {}: {message}\nREPLY: {}\nSUMMARY: {}",
                    index + 1,
                    revision.explanation,
                    revision.summary
                );
                assert!(
                    !crate::agent_builder::empty_reply::is_wordless(&revision.explanation),
                    "follow-up {} changed the agent and said nothing",
                    index + 1
                );
                agent = revision.agent;
            }
            Err(error) => {
                println!("\n--- follow-up {}: {message}\nNOT CHANGED: {}", index + 1, first_line(&error.to_string()))
            }
        }
        println!("({} model call(s) in all)", counting.calls.load(Ordering::SeqCst));
        std::fs::write(out_dir.join(format!("{}-after-follow-up.yaml", index + 1)), &agent.flow_yaml).unwrap();
    }
    crate::plugins::active::publish_search(None);

    let document = agent.flow_yaml.clone();
    println!("PLUGINS: {:?}", plugins_used(&document));
    assert_eq!(crate::agent_builder::exact_work::number_fields_fed_text(&document), None);
    assert_eq!(crate::agent_builder::exact_work::unused_inputs(&document), None);
    for value in ["Bima", "https://catalystlabs.id", "partnership@catalystlabs.id"] {
        assert!(document.contains(value), "{value} is not in the document");
    }
    let model_steps = document.matches("type: llm").count();
    println!("MODEL STEPS: {model_steps}");
    // One question per business, a pause the person sets, and the numbers of earlier runs left out.
    let approvals = document.matches("type: human-input").count();
    println!("APPROVALS: {approvals}");
    assert_eq!(crate::agent_builder::repeated_approval::problem(&document), None);
    assert!(document.contains("type: delay"), "no pause between two messages");
    for step in ["state-store.filter_unseen", "state-store.mark_seen"] {
        assert!(document.contains(step), "{step} is not in the document: nothing is remembered between runs");
    }
}
