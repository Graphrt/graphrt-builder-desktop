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
