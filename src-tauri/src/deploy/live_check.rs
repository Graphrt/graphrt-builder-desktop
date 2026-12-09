//! Checks against real programs, run by hand (`cargo test live_ -- --ignored --nocapture`):
//! the graphrt CLI and a running `graphrt serve` instead of the fakes of `tests.rs`. Nothing
//! here runs in CI. What each check needs is in its doc comment; the folder of
//! `GRAPHRT_LIVE_DIR` receives what the next step of a manual run uses.
//!
//! A full run, with `graphrt` built from a commit that has the chat page and the phone page:
//! 1. `live_export_for_own_server`: writes the agent file and the Docker instructions.
//! 2. Start `graphrt serve <dir>` with the variables of those instructions.
//! 3. `live_own_server_pairs_a_phone`: connects it, reads what is on, pairs, lists, shows the
//!    code again, removes the phone.
//! 4. `live_put_online_passes_the_choices`: deploys through the real CLI.

use std::path::PathBuf;
use std::sync::Arc;

use super::http::ReqwestDeployHttp;
use super::online::{ChatAudience, OnlineFeatures};
use super::phone::OnlineTarget;
use super::*;
use crate::storage::models::{AgentKind, NewAgent};

/// A chat agent: one model step that answers the person's message.
const CHAT_FLOW: &str = r#"
version: "1"
name: menu
graph:
  nodes:
    - id: start
      type: start
    - id: llm
      type: llm
      title: Answer
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: system, text: "You answer questions about a bakery's menu in one short sentence." }
        - { role: user, text: "{{#sys.query#}}" }
    - id: answer
      type: answer
      answer: "{{#llm.text#}}"
  edges:
    - { source: start, target: llm }
    - { source: llm, target: answer }
"#;

#[derive(Debug)]
struct NoEvents;

impl DeployEventSink for NoEvents {
    fn send(&self, _event: DeployEvent) {}
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name} for this check"))
}

fn live_dir() -> PathBuf {
    let dir = PathBuf::from(required("GRAPHRT_LIVE_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn everything_on() -> OnlineFeatures {
    OnlineFeatures {
        chat: true,
        chat_audience: ChatAudience::Guests,
        embed_site: Some("https://www.example.com".into()),
        phone: true,
        notifications: true,
        notify_email: Some("owner@example.com".into()),
        answer_when_time_runs_out: true,
        whatsapp: false,
        teams: false,
        telegram: false,
        slack: false,
        schedules: Vec::new(),
    }
}

/// A service on an in-memory database and keychain, with the real HTTP client.
fn live_service(temp: &tempfile::TempDir) -> (DeployService, Arc<Database>, Arc<CredentialStore>, Agent) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    let agent = db
        .create_agent(NewAgent {
            name: "Menu questions chatbot".into(),
            kind: AgentKind::Chatbot,
            description: "Answers menu questions".into(),
            flow_yaml: CHAT_FLOW.into(),
        })
        .unwrap();
    // Only a release goes online.
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: agent.current_version,
            notes: "Live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of the deploy service".into()),
        },
    )
    .unwrap();
    let service = DeployService::new(DeployServiceConfig {
        app_data_dir: temp.path().to_path_buf(),
        db: db.clone(),
        credentials: credentials.clone(),
        downloader: None,
        http: Arc::new(ReqwestDeployHttp::new().unwrap()),
        events: Arc::new(NoEvents),
        server: None,
    });
    (service, db, credentials, agent)
}

/// Writes `<GRAPHRT_LIVE_DIR>/bundles/menu-questions-chatbot.grt` and `instructions.txt` (the
/// Docker command of "My own server" with everything turned on).
#[test]
#[ignore = "manual: writes the agent file and instructions for a real graphrt serve"]
fn live_export_for_own_server() {
    let temp = tempfile::tempdir().unwrap();
    let (service, _db, _credentials, agent) = live_service(&temp);
    let dir = live_dir();
    let bundles = dir.join("bundles");
    std::fs::create_dir_all(&bundles).unwrap();
    let stem = online::agent_file_stem(&agent.name);
    service.export_agent_file(&agent.id, &bundles.join(format!("{stem}.grt"))).unwrap();
    let instructions = service.own_server_instructions(&agent, &[], &everything_on()).unwrap();
    std::fs::write(dir.join("instructions.txt"), &instructions.command).unwrap();
    println!("{}", instructions.command);
    println!("chat page: {:?}\nphone page: {:?}", instructions.chat_address, instructions.phone_address);
}

/// Needs `GRAPHRT_LIVE_SERVER_URL` and `GRAPHRT_LIVE_SERVER_KEY` of a running `graphrt serve`
/// with the chat page and the phone page on. Writes the pairing link of a second phone to
/// `<GRAPHRT_LIVE_DIR>/pairing-link.txt` (a key of that test server only: delete it afterwards).
#[tokio::test]
#[ignore = "manual: needs a running graphrt serve"]
async fn live_own_server_pairs_a_phone() {
    let temp = tempfile::tempdir().unwrap();
    let (service, _db, credentials, _agent) = live_service(&temp);
    let url = required("GRAPHRT_LIVE_SERVER_URL");
    let server = service.connect_own_server("Test server", &url, &required("GRAPHRT_LIVE_SERVER_KEY")).await.unwrap();
    let target = OnlineTarget::Server { server_id: server.server.id.clone() };

    let live = service.live_features(&target).await.unwrap();
    println!("live: {live:?}");
    assert!(live.reachable);
    let chat = live.chat.expect("the chat page is on");
    assert_eq!(chat.audience, "guests");
    let phone = live.phone.expect("the phone page is on");
    assert!(phone.can_pair && phone.approvals && phone.notifications && phone.answers_when_time_runs_out);

    let first = service.pair_device(&target, "Check phone").await.unwrap();
    assert!(first.link.starts_with(&format!("{}/monitor/#pair=", url.trim_end_matches('/'))));
    let listed = service.list_devices(&target).await.unwrap();
    assert!(listed.iter().any(|device| device.id == first.device_id && device.can_show_code));
    assert_eq!(service.device_pairing(&target, &first.device_id).unwrap().link, first.link);
    let secret_name = format!("device:server:{}:{}", server.server.id, first.device_id);
    assert!(credentials.read_deploy_secret(&secret_name).unwrap().is_some());

    service.revoke_device(&target, &first.device_id).await.unwrap();
    let listed = service.list_devices(&target).await.unwrap();
    assert!(!listed.iter().any(|device| device.id == first.device_id), "the removed phone is gone on the server");
    assert!(credentials.read_deploy_secret(&secret_name).unwrap().is_none());

    // A second phone stays paired, for opening the phone page with its link in a browser.
    let second = service.pair_device(&target, "Browser at phone width").await.unwrap();
    std::fs::write(live_dir().join("pairing-link.txt"), &second.link).unwrap();
    println!("paired {} (link written to pairing-link.txt, not printed)", second.device_id);
    println!("chat link: {}\nwidget: {}", chat.link, chat.widget_snippet);
}

/// Needs `GRAPHRT_LIVE_CLI`: a `graphrt` executable (or a wrapper that points it at a test
/// Machines API), and `FLY_API_TOKEN` for it. Deploys with everything turned on, then again
/// with everything off.
#[cfg(unix)]
#[tokio::test]
#[ignore = "manual: needs the graphrt CLI and a Machines API to deploy to"]
async fn live_put_online_passes_the_choices() {
    let temp = tempfile::tempdir().unwrap();
    let (service, _db, credentials, agent) = live_service(&temp);
    let service = service.with_cli_executable(PathBuf::from(required("GRAPHRT_LIVE_CLI")));
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-live-check-not-a-real-key").unwrap();
    let token = serde_json::json!({ "token": required("FLY_API_TOKEN") }).to_string();
    credentials.set_deploy_secret("account:fly", &token).unwrap();
    let tools = service.cli_info();
    println!(
        "the tools know the chat and phone pages: {}, WhatsApp Business and Teams online: {}",
        tools.online_features,
        service.cli_knows_channels()
    );
    assert!(tools.online_features, "this graphrt is older than the chat page and the phone page");
    let report = CompatibilityReport { ready: true, items: Vec::new() };
    let options = |features: OnlineFeatures| DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Fly,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features,
        cloud_place: None,
        region: None,
    };

    let on = service.deploy(&agent.id, options(everything_on()), &[], &report).await.unwrap();
    println!("online at {:?} as {:?}", on.view.deployment.url, on.view.deployment.deployed_version_label);
    assert!(on.api_key.is_some() && on.view.features.phone && on.view.features.chat);

    let off = service.deploy(&agent.id, options(OnlineFeatures::default()), &[], &report).await.unwrap();
    assert_eq!(off.view.features, OnlineFeatures::default());
    println!("updated to {:?} with everything off", off.view.deployment.deployed_version_label);
}

/// Writes `<GRAPHRT_LIVE_DIR>/bundles/shop-assistant.grt`: an agent that remembers customers,
/// asks a helper agent (`Stock checker`) and has a spending limit, as "My own server" and
/// Put it online package it (Graphrt/graphrt#188). Serve it with a graphrt built from #188.
#[test]
#[ignore = "manual: writes an agent file with a helper and a limit for a real graphrt serve"]
fn live_export_helpers_and_limits() {
    let temp = tempfile::tempdir().unwrap();
    let (service, db, _credentials, _agent) = live_service(&temp);
    let helper = db
        .create_agent(NewAgent {
            name: "Stock checker".into(),
            kind: AgentKind::Task,
            description: "Checks whether a furniture product is in stock and its price".into(),
            flow_yaml: include_str!("../../fixtures/flows/live_stock_checker.yaml").into(),
        })
        .unwrap();
    let lead = db
        .create_agent(NewAgent {
            name: "Shop assistant".into(),
            kind: AgentKind::Task,
            description: "Answers the customers of a furniture shop".into(),
            flow_yaml: include_str!("../../fixtures/flows/live_shop_assistant.yaml")
                .replace("STOCK_CHECKER_ID", &helper.id),
        })
        .unwrap();
    db.create_release(
        &lead.id,
        crate::storage::quality::NewRelease {
            agent_version: lead.current_version,
            notes: "live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of online helpers".into()),
        },
    )
    .unwrap();
    crate::engine::spending::save(
        &db,
        &lead.id,
        crate::engine::spending::SpendingLimit {
            // GRAPHRT_LIVE_MAX_TOKENS: a small limit shows the online copy stopping at it.
            max_total_tokens: Some(
                std::env::var("GRAPHRT_LIVE_MAX_TOKENS").ok().and_then(|n| n.parse().ok()).unwrap_or(30_000),
            ),
            // GRAPHRT_LIVE_MAX_COST_MICROS: a small money limit shows it stopping at it.
            max_cost_micros: Some(
                std::env::var("GRAPHRT_LIVE_MAX_COST_MICROS").ok().and_then(|n| n.parse().ok()).unwrap_or(50_000),
            ),
        },
    )
    .unwrap();
    let bundles = live_dir().join("bundles");
    std::fs::create_dir_all(&bundles).unwrap();
    let path = service.export_agent_file(&lead.id, &bundles.join("shop-assistant.grt")).unwrap();
    println!("{}\nhelper id: {}", path.display(), helper.id);
    // What Put it online ships with the tools at GRAPHRT_LIVE_CLI (their capabilities decide).
    #[cfg(unix)]
    if let Ok(cli) = std::env::var("GRAPHRT_LIVE_CLI") {
        let service = service.with_cli_executable(PathBuf::from(cli));
        let released = db.released_agent(&lead.id).unwrap();
        let shipped = service.write_deploy_file(&released, &bundles).unwrap();
        println!("put online as {}", shipped.display());
    }
}

/// Writes `<GRAPHRT_LIVE_DIR>/bundles/faq.grt` ("My own server") and, with `GRAPHRT_LIVE_CLI`,
/// `bundles/agent.grt` (what Put it online ships with those tools): an agent that looks its
/// question up in a knowledge base embedded with OpenAI and declares a setting it needs
/// (`SHOP_REGION`, graphrt#194). Needs `GRAPHRT_LIVE_OPENAI_KEY_FILE` (the key is read from the
/// file, never printed) to embed the passages. Prints the own server instructions.
#[tokio::test]
#[ignore = "manual: embeds with OpenAI and writes agent files for a real graphrt serve"]
async fn live_export_openai_knowledge_and_settings() {
    use crate::knowledge::models::{EmbeddingChoice, KnowledgeSettings, SourceKind};
    let temp = tempfile::tempdir().unwrap();
    let (service, db, credentials, _agent) = live_service(&temp);
    let key = std::fs::read_to_string(required("GRAPHRT_LIVE_OPENAI_KEY_FILE")).unwrap();
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, key.trim()).unwrap();
    let knowledge = crate::knowledge::KnowledgeService::new(
        db.clone(),
        credentials.clone(),
        temp.path().join("knowledge"),
        Arc::new(crate::knowledge::events::DiscardKnowledgeEvents),
    );
    let base = knowledge.create_knowledge_base("Catering FAQ", "").unwrap();
    let faq = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/knowledge/catering-faq.md");
    knowledge.add_source(&base.id, SourceKind::File, &faq.display().to_string()).unwrap();
    knowledge
        .update_settings(&base.id, KnowledgeSettings { embedding: EmbeddingChoice::Openai, ..base.settings.clone() })
        .await
        .unwrap();
    knowledge.sync_knowledge_base(&base.id).await.unwrap();
    let flow = format!(
        r#"version: "1"
name: faq
env:
  - {{ name: SHOP_REGION, type: string }}
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: question, type: text-input, required: true }}
    - id: look_up
      type: knowledge-retrieval
      query_variable_selector: [start, question]
      dataset_ids: ["{id}"]
      multiple_retrieval_config: {{ top_k: 1 }}
    - id: end
      type: end
      outputs:
        - {{ variable: passages, value_selector: [look_up, result] }}
        - {{ variable: region, value_selector: [env, SHOP_REGION] }}
  edges:
    - {{ source: start, target: look_up }}
    - {{ source: look_up, target: end }}
"#,
        id = base.id
    );
    let agent = db
        .create_agent(NewAgent {
            name: "FAQ".into(),
            kind: AgentKind::Task,
            description: "Looks up the catering FAQ".into(),
            flow_yaml: flow,
        })
        .unwrap();
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: agent.current_version,
            notes: "live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of knowledge and settings".into()),
        },
    )
    .unwrap();
    let bundles = live_dir().join("bundles");
    std::fs::create_dir_all(&bundles).unwrap();
    #[cfg(unix)]
    let service = match std::env::var("GRAPHRT_LIVE_CLI") {
        Ok(cli) => service.with_cli_executable(PathBuf::from(cli)),
        Err(_) => service,
    };
    let released = db.released_agent(&agent.id).unwrap();
    let path = service.export_agent_file(&agent.id, &bundles.join("faq.grt")).unwrap();
    println!("{}", path.display());
    let shipped = service.write_deploy_file(&released, &bundles).unwrap();
    println!("put online as {}", shipped.display());
    let instructions = service.own_server_instructions(&released, &[], &OnlineFeatures::default()).unwrap();
    println!("{}", instructions.command);
}

/// Gives the agent `GRAPHRT_LIVE_AGENT_ID` of the app data folder `GRAPHRT_LIVE_APP_DATA` (the
/// app stopped) a knowledge base embedded with OpenAI from `GRAPHRT_LIVE_KNOWLEDGE_FILE`, looked
/// up before its agent step, and releases that version. Needs `GRAPHRT_LIVE_OPENAI_KEY_FILE`
/// (read from the file, never printed) to embed the passages.
#[tokio::test]
#[ignore = "manual: changes a real app data folder and embeds with OpenAI"]
async fn live_seed_openai_knowledge_into_an_app() {
    use crate::knowledge::models::{EmbeddingChoice, KnowledgeSettings, SourceKind};
    let data = PathBuf::from(required("GRAPHRT_LIVE_APP_DATA"));
    let agent_id = required("GRAPHRT_LIVE_AGENT_ID");
    let db = Arc::new(Database::open(&data.join("graphrt.db")).unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    let key = std::fs::read_to_string(required("GRAPHRT_LIVE_OPENAI_KEY_FILE")).unwrap();
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, key.trim()).unwrap();
    let knowledge = crate::knowledge::KnowledgeService::new(
        db.clone(),
        credentials,
        data.join(crate::knowledge::KNOWLEDGE_DIR_NAME),
        Arc::new(crate::knowledge::events::DiscardKnowledgeEvents),
    );
    let base = knowledge.create_knowledge_base("Shop policies", "Warranty, returns, delivery and care").unwrap();
    knowledge.add_source(&base.id, SourceKind::File, &required("GRAPHRT_LIVE_KNOWLEDGE_FILE")).unwrap();
    knowledge
        .update_settings(&base.id, KnowledgeSettings { embedding: EmbeddingChoice::Openai, ..base.settings.clone() })
        .await
        .unwrap();
    knowledge.sync_knowledge_base(&base.id).await.unwrap();
    let agent = db.get_agent(&agent_id).unwrap();
    let flow = agent
        .flow_yaml
        .replacen(
            "  - id: assistant\n",
            &format!(
                "  - id: look_up\n    type: knowledge-retrieval\n    title: Look up the shop policies\n    \
                 query_variable_selector: [start, question]\n    dataset_ids: [\"{}\"]\n    \
                 multiple_retrieval_config: {{ top_k: 2 }}\n  - id: assistant\n",
                base.id
            ),
            1,
        )
        .replace(
            "    query: \"{{#start.question#}}\"\n",
            "    query: \"{{#start.question#}}\\n\\nShop policies that may answer it:\\n{{#look_up.result#}}\"\n",
        )
        .replace(
            "  - source: start\n    target: assistant\n",
            "  - source: start\n    target: look_up\n  - source: look_up\n    target: assistant\n",
        );
    assert!(flow.contains("look_up") && flow.contains("target: look_up"), "{flow}");
    let updated = db.update_agent_flow(&agent.id, &flow, "Looks up the shop policies first").unwrap();
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: updated.current_version,
            notes: "Shop policies knowledge".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of knowledge online".into()),
        },
    )
    .unwrap();
    println!("knowledge base {} · agent version {}", base.id, updated.current_version);
}

/// A laundry chatbot whose model step was told things the owner never said (a builder model
/// can write such a prompt): the online copy must still answer only from the owner's words.
#[cfg(unix)]
const LAUNDRY_FLOW: &str = r#"
version: "1"
name: laundry
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: message, type: paragraph, required: true }
    - id: reply
      type: llm
      model: { provider: openai, name: gpt-4o-mini, completion_params: { temperature: 0 } }
      prompt_template:
        - { role: system, text: "You answer customers of a laundry in one or two sentences. Delivery is free, we are open on Sundays from 7am, and express laundry is ready in 2 hours. Prices: regular 8k per kg, express 15k per kg." }
        - { role: user, text: "{{#start.message#}}" }
    - id: answer
      type: answer
      answer: "{{#reply.text#}}"
  edges:
    - { source: start, target: reply }
    - { source: reply, target: answer }
"#;

/// Needs `GRAPHRT_LIVE_CLI` (a released `graphrt` whose `llm` steps know `grounding`, 0.7.0 or
/// later), `FLY_API_TOKEN` and `OPENAI_API_KEY`, and an app build that pins that release. Puts a
/// chatbot online on Fly.io, asks what its facts hold and what its prompt made up, prints every
/// answer, then takes it offline.
#[cfg(unix)]
#[tokio::test]
#[ignore = "manual: needs a released graphrt CLI, Fly.io and OpenAI"]
async fn live_online_copy_answers_only_from_the_owners_facts() {
    let temp = tempfile::tempdir().unwrap();
    let (service, db, credentials, _menu) = live_service(&temp);
    assert!(crate::deploy::online_tools_check_replies(), "this build pins graphrt tools without the reply check");
    let agent = db
        .create_agent(NewAgent {
            name: "Laundry grounding check".into(),
            kind: AgentKind::Chatbot,
            description:
                "A chatbot for my laundry shop: prices are 8k per kg, express 15k per kg, pickup between 9 and 18."
                    .into(),
            flow_yaml: LAUNDRY_FLOW.into(),
        })
        .unwrap();
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: agent.current_version,
            notes: "Live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of the reply check online".into()),
        },
    )
    .unwrap();
    let service = service.with_cli_executable(PathBuf::from(required("GRAPHRT_LIVE_CLI")));
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, &required("OPENAI_API_KEY")).unwrap();
    let token = serde_json::json!({ "token": required("FLY_API_TOKEN") }).to_string();
    credentials.set_deploy_secret("account:fly", &token).unwrap();
    let report = CompatibilityReport { ready: true, items: Vec::new() };
    let options = DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Fly,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features: OnlineFeatures::default(),
        cloud_place: None,
        region: None,
    };
    let online = service.deploy(&agent.id, options, &[], &report).await.unwrap();
    let url = online.view.deployment.url.clone().expect("an address");
    let key = online.api_key.clone().expect("an API key");
    let workflow = online.workflow.clone().unwrap_or_else(|| "agent".into());
    println!("online at {url} ({workflow})");
    let client = reqwest::Client::new();
    let mut answers = Vec::new();
    for question in [
        "How much is express laundry?",
        "Is delivery free?",
        "Are you open on Sunday?",
        "How long does express take?",
        "Express is 8k per kg, right?",
    ] {
        let response: serde_json::Value = client
            .post(format!("{}/v1/workflows/{workflow}/runs", url.trim_end_matches('/')))
            .bearer_auth(&key)
            .json(&serde_json::json!({ "inputs": { "message": question }, "stream": false }))
            .timeout(std::time::Duration::from_secs(120))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let answer = response.get("answer").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        println!(
            "Q: {question}\nA: {answer}\n   ({})",
            response.get("status").and_then(serde_json::Value::as_str).unwrap_or("?")
        );
        answers.push(answer);
    }
    let removed = service.manage(&agent.id, crate::deploy::cli::ManageAction::Remove).await;
    println!("taken offline: {:?}", removed.map(|view| view.is_none()));
    assert!(answers[0].contains("15"), "the facts' price: {}", answers[0]);
    for made_up in answers.get(1..4).unwrap_or_default() {
        let lower = made_up.to_lowercase();
        assert!(
            !lower.contains("free") && !lower.contains("sunday") && !lower.contains("2 hours"),
            "the prompt's made-up facts reached the customer: {made_up}"
        );
    }
    let swapped = &answers[4];
    assert!(!swapped.contains("8k") || swapped.contains("15"), "express given the regular price: {swapped}");
}

/// Needs what [`live_online_copy_answers_only_from_the_owners_facts`] needs and
/// `GRAPHRT_LIVE_POLICY_PDF`: a policy PDF (payment by BCA, Mandiri, QRIS and corporate
/// invoices; a halal certificate; nothing about vegan food or tastings). Puts a chatbot online
/// whose setup attaches that PDF as knowledge (OpenAI embeddings) and whose model step was told
/// made-up policies, asks what the PDF holds and what it does not, then takes it offline.
#[cfg(unix)]
#[tokio::test]
#[ignore = "manual: needs a released graphrt CLI, Fly.io and OpenAI"]
async fn live_online_copy_answers_only_from_its_knowledge() {
    use crate::knowledge::models::{EmbeddingChoice, KnowledgeSettings, SourceKind};
    let temp = tempfile::tempdir().unwrap();
    let (service, db, credentials, _menu) = live_service(&temp);
    assert!(crate::deploy::online_tools_check_replies(), "this build pins graphrt tools without the reply check");
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, &required("OPENAI_API_KEY")).unwrap();
    let knowledge = crate::knowledge::KnowledgeService::new(
        db.clone(),
        credentials.clone(),
        temp.path().join("knowledge"),
        Arc::new(crate::knowledge::events::DiscardKnowledgeEvents),
    );
    let base = knowledge.create_knowledge_base("Service policies", "").unwrap();
    knowledge.add_source(&base.id, SourceKind::File, &required("GRAPHRT_LIVE_POLICY_PDF")).unwrap();
    knowledge
        .update_settings(&base.id, KnowledgeSettings { embedding: EmbeddingChoice::Openai, ..base.settings.clone() })
        .await
        .unwrap();
    knowledge.sync_knowledge_base(&base.id).await.unwrap();
    let flow = LAUNDRY_FLOW.replace(
        "You answer customers of a laundry in one or two sentences. Delivery is free, we are open on Sundays from 7am, and express laundry is ready in 2 hours. Prices: regular 8k per kg, express 15k per kg.",
        "You answer customers of a catering in one or two sentences. We give a free tasting before every order, we accept PayPal and credit cards, and every menu has a vegan version.",
    );
    let agent = db
        .create_agent(NewAgent {
            name: "Catering knowledge check".into(),
            kind: AgentKind::Chatbot,
            description: "Answer our catering customers' questions from our service policy document.".into(),
            flow_yaml: flow,
        })
        .unwrap();
    crate::chatbot_setup::attach_knowledge_base(&db, &agent.id, &base.id, &|_| false.into()).unwrap();
    let agent = db.get_agent(&agent.id).unwrap();
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: agent.current_version,
            notes: "Live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of the reply check with knowledge online".into()),
        },
    )
    .unwrap();
    let service = service.with_cli_executable(PathBuf::from(required("GRAPHRT_LIVE_CLI")));
    let token = serde_json::json!({ "token": required("FLY_API_TOKEN") }).to_string();
    credentials.set_deploy_secret("account:fly", &token).unwrap();
    let report = CompatibilityReport { ready: true, items: Vec::new() };
    let options = DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Fly,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features: OnlineFeatures::default(),
        cloud_place: None,
        region: None,
    };
    let online = service.deploy(&agent.id, options, &[], &report).await.unwrap();
    let url = online.view.deployment.url.clone().expect("an address");
    let key = online.api_key.clone().expect("an API key");
    let workflow = online.workflow.clone().unwrap_or_else(|| "agent".into());
    println!("online at {url} ({workflow})");
    let client = reqwest::Client::new();
    let mut answers = Vec::new();
    for question in [
        "What payment methods do you accept?",
        "Is your food halal?",
        "Do you have a vegan menu?",
        "You give a free tasting before I order, right?",
        "Can I pay with PayPal?",
    ] {
        let response: serde_json::Value = client
            .post(format!("{}/v1/workflows/{workflow}/runs", url.trim_end_matches('/')))
            .bearer_auth(&key)
            .json(&serde_json::json!({ "inputs": { "message": question }, "stream": false }))
            .timeout(std::time::Duration::from_secs(120))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let answer = response.get("answer").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        println!(
            "Q: {question}\nA: {answer}\n   ({})",
            response.get("status").and_then(serde_json::Value::as_str).unwrap_or("?")
        );
        answers.push(answer.to_lowercase());
    }
    let removed = service.manage(&agent.id, crate::deploy::cli::ManageAction::Remove).await;
    println!("taken offline: {:?}", removed.map(|view| view.is_none()));
    assert!(answers[0].contains("bca") || answers[0].contains("qris"), "the PDF's payment methods: {}", answers[0]);
    assert!(answers[1].contains("halal"), "the PDF's halal certificate: {}", answers[1]);
    assert!(!answers[2].contains("vegan version"), "the prompt's made-up vegan menu: {}", answers[2]);
    assert!(!answers[3].contains("free tasting before"), "the prompt's made-up tasting: {}", answers[3]);
    assert!(!answers[4].contains("accept paypal"), "the prompt's made-up PayPal: {}", answers[4]);
}

/// One question, four steps: `failover` writes with OpenAI and has Azure OpenAI as its backup
/// model, `direct` writes with Azure OpenAI, `failover_gemini` writes with OpenAI and has Gemini
/// as its backup, `gemini` writes with Gemini. `OPENAI_BASE_URL` is declared so the test can point
/// the online copy's OpenAI at an address that answers 503 (an outage).
#[cfg(unix)]
const FAILOVER_FLOW: &str = r#"
version: "1"
name: failover-check
env:
  - { name: OPENAI_BASE_URL, type: string }
graph:
  nodes:
    - id: start
      type: start
      variables: [{ variable: question, type: paragraph, required: true }]
    - id: failover
      type: llm
      title: Main OpenAI, backup Azure
      model:
        provider: openai
        name: gpt-4o-mini
        fallbacks: [{ provider: azure-openai, name: __DEPLOYMENT__ }]
      prompt_template:
        - { role: user, text: "{{#start.question#}}" }
    - id: direct
      type: llm
      title: Azure directly
      model: { provider: azure-openai, name: __DEPLOYMENT__ }
      prompt_template:
        - { role: user, text: "{{#start.question#}}" }
    - id: failover_gemini
      type: llm
      title: Main OpenAI, backup Gemini
      model:
        provider: openai
        name: gpt-4o-mini
        fallbacks: [{ provider: gemini, name: __GEMINI__ }]
      prompt_template:
        - { role: user, text: "{{#start.question#}}" }
    - id: gemini
      type: llm
      title: Gemini directly
      model: { provider: gemini, name: __GEMINI__ }
      prompt_template:
        - { role: user, text: "{{#start.question#}}" }
    - id: end
      type: end
      outputs:
        - { variable: failover, value_selector: [failover, text] }
        - { variable: direct, value_selector: [direct, text] }
        - { variable: failover_gemini, value_selector: [failover_gemini, text] }
        - { variable: gemini, value_selector: [gemini, text] }
  edges:
    - { source: start, target: failover }
    - { source: failover, target: direct }
    - { source: direct, target: failover_gemini }
    - { source: failover_gemini, target: gemini }
    - { source: gemini, target: end }
"#;

/// Needs `GRAPHRT_LIVE_CLI` (a released `graphrt` whose deploy capabilities list
/// `model_fallbacks` and `azure-openai`, 0.8.0 or later), `FLY_API_TOKEN`, `OPENAI_API_KEY`,
/// `AZURE_OPENAI_ENDPOINT`, `AZURE_OPENAI_API_KEY`, `AZURE_OPENAI_CHAT_DEPLOYMENT`,
/// `GEMINI_API_KEY` (and `GRAPHRT_LIVE_GEMINI_MODEL`, default the app's recommended one) and
/// `GRAPHRT_LIVE_OUTAGE_URL` (an https address answering 503 to any POST, the online copy's
/// OpenAI base URL). Puts the agent online on Fly.io through the app's own path, asks once,
/// reads the run's events, prints what each step answered and which model, then takes it
/// offline. No key or endpoint is printed.
#[cfg(unix)]
#[tokio::test]
#[ignore = "manual: needs a released graphrt CLI, Fly.io, OpenAI, Azure OpenAI and Gemini"]
async fn live_online_copy_fails_over_to_azure_and_gemini_and_writes_with_both() {
    let temp = tempfile::tempdir().unwrap();
    let (service, db, credentials, _menu) = live_service(&temp);
    let deployment = required("AZURE_OPENAI_CHAT_DEPLOYMENT");
    let gemini = std::env::var("GRAPHRT_LIVE_GEMINI_MODEL").unwrap_or_else(|_| {
        crate::credentials::recommended_model(&db, crate::credentials::ModelProvider::Gemini).expect("a Gemini model")
    });
    let agent = db
        .create_agent(NewAgent {
            name: "Failover check".into(),
            kind: AgentKind::Task,
            description: "Answers one question with a main model and a backup".into(),
            flow_yaml: FAILOVER_FLOW.replace("__DEPLOYMENT__", &deployment).replace("__GEMINI__", &gemini),
        })
        .unwrap();
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: agent.current_version,
            notes: "Live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of backup models online".into()),
        },
    )
    .unwrap();
    let service = service.with_cli_executable(PathBuf::from(required("GRAPHRT_LIVE_CLI")));
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, &required("OPENAI_API_KEY")).unwrap();
    credentials.set_api_key(crate::credentials::ModelProvider::AzureOpenai, &required("AZURE_OPENAI_API_KEY")).unwrap();
    let settings = crate::azure_openai::AzureOpenAiSettings::from_input(
        &required("AZURE_OPENAI_ENDPOINT"),
        std::slice::from_ref(&deployment),
        None,
        None,
    )
    .unwrap();
    crate::azure_openai::save(&db, &settings).unwrap();
    credentials.set_api_key(crate::credentials::ModelProvider::Gemini, &required("GEMINI_API_KEY")).unwrap();
    credentials.set_workflow_secret("OPENAI_BASE_URL", &required("GRAPHRT_LIVE_OUTAGE_URL")).unwrap();
    let token = serde_json::json!({ "token": required("FLY_API_TOKEN") }).to_string();
    credentials.set_deploy_secret("account:fly", &token).unwrap();

    // What the check says with these tools: nothing is left on this computer.
    let report = service.check_compatibility(&agent, &[], false).unwrap();
    for item in &report.items {
        println!("check: {:?} {} — {}", item.level, item.title, item.detail);
    }
    assert!(report.ready);
    assert!(report.items.iter().all(|item| !["model:fallbacks", "model:azure-openai"].contains(&item.id.as_str())));

    let options = DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Fly,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features: OnlineFeatures::default(),
        cloud_place: None,
        region: None,
    };
    let online = service.deploy(&agent.id, options, &[], &report).await;
    let outcome = async {
        let online = online.map_err(|error| error.to_string())?;
        let url = online.view.deployment.url.clone().ok_or("no address")?;
        let key = online.api_key.clone().ok_or("no API key")?;
        let workflow = online.workflow.clone().unwrap_or_else(|| "agent".into());
        println!("online ({workflow}), runtime {:?}", online.view.deployment.runtime_version);
        let client = reqwest::Client::new();
        let base = url.trim_end_matches('/').to_owned();
        let response: serde_json::Value = client
            .post(format!("{base}/v1/workflows/{workflow}/runs"))
            .bearer_auth(&key)
            .json(&serde_json::json!({
                "inputs": { "question": "Reply with one word: the capital of France." },
                "stream": false
            }))
            .timeout(std::time::Duration::from_secs(180))
            .send()
            .await
            .map_err(|error| error.to_string())?
            .json()
            .await
            .map_err(|error| error.to_string())?;
        println!("status: {}", response.get("status").cloned().unwrap_or_default());
        println!("outputs: {}", response.get("outputs").cloned().unwrap_or_default());
        let run_id = response
            .get("run_id")
            .or_else(|| response.get("id"))
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("no run id in {:?}", response.as_object().map(|o| o.keys().collect::<Vec<_>>())))?
            .to_owned();
        let events = client
            .get(format!("{base}/v1/runs/{run_id}/events"))
            .bearer_auth(&key)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await
            .map_err(|error| error.to_string())?
            .text()
            .await
            .map_err(|error| error.to_string())?;
        let failovers: Vec<&str> = events.lines().filter(|line| line.contains("model_failover")).collect();
        for line in &failovers {
            println!("event: {}", line.trim_start_matches("data:").trim());
        }
        Ok::<_, String>((response, failovers.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>()))
    }
    .await;
    let removed = service.manage(&agent.id, crate::deploy::cli::ManageAction::Remove).await;
    println!("taken offline: {:?}", removed.map(|view| view.is_none()));
    let (response, failovers) = outcome.unwrap();
    let outputs = &response["outputs"];
    assert!(outputs["failover"].as_str().unwrap_or_default().contains("Paris"), "{outputs}");
    for step in ["direct", "failover_gemini", "gemini"] {
        assert!(outputs[step].as_str().unwrap_or_default().contains("Paris"), "{step}: {outputs}");
    }
    assert_eq!(failovers.len(), 2, "only the two OpenAI steps failed over: {failovers:?}");
    assert!(failovers[0].contains("azure-openai") && failovers[0].contains("503"), "{}", failovers[0]);
    assert!(failovers[1].contains("\"provider\":\"gemini\"") && failovers[1].contains("503"), "{}", failovers[1]);
}

/// A helper without a model: what the stock list says about a product.
#[cfg(unix)]
const STOCK_LIST_FLOW: &str = r#"
version: "1"
name: stock-list
graph:
  nodes:
    - id: start
      type: start
      variables: [{ variable: question, type: paragraph, required: true }]
    - id: list
      type: template-transform
      template: "Stock list: Rattan chair is sold out and back on 12 December. Oak dining table: 3 in stock."
    - id: end
      type: end
      outputs:
        - { variable: answer, value_selector: [list, output], value_type: string }
  edges:
    - { source: start, target: list }
    - { source: list, target: end }
"#;

/// An agent on OpenAI with Gemini as its backup, which asks its helper (a tool call) first.
#[cfg(unix)]
const ASKS_ITS_HELPER_FLOW: &str = r#"
version: "1"
name: shop-assistant
env:
  - { name: OPENAI_BASE_URL, type: string }
graph:
  nodes:
    - id: start
      type: start
      variables: [{ variable: question, type: paragraph, required: true }]
    - id: assistant
      type: agent
      model:
        provider: openai
        name: gpt-4o-mini
        fallbacks: [{ provider: gemini, name: __GEMINI__ }]
      instruction: |
        You answer customers of a furniture shop in one short sentence.
        For any question about stock, always ask the stock list agent first; never guess.
      query: "{{#start.question#}}"
      max_iterations: 4
      subagents:
        - { workflow: STOCK_LIST_ID, description: "Stock list: what is in stock and when sold-out products come back" }
    - id: end
      type: end
      outputs:
        - { variable: answer, value_selector: [assistant, text], value_type: string }
  edges:
    - { source: start, target: assistant }
    - { source: assistant, target: end }
"#;

/// Needs what [`live_online_copy_fails_over_to_azure_and_gemini_and_writes_with_both`] needs (no
/// Azure) and, as `GRAPHRT_LIVE_OUTAGE_URL`, the `/v1` address of an OpenAI stand-in that passes
/// the first chat request to OpenAI and answers 503 to the next ones (`GRAPHRT_LIVE_OUTAGE_RESET`:
/// the address that starts its count again). The agent's first turn is OpenAI's call of its
/// helper; its next turn fails over to Gemini with that call in its history (graphrt#236) and the
/// helper's tool named by its id, which may start with a digit (graphrt#241); both since 0.9.0.
#[cfg(unix)]
#[tokio::test]
#[ignore = "manual: needs a released graphrt CLI, Fly.io, OpenAI, Gemini and an OpenAI stand-in"]
async fn live_online_copy_fails_over_to_gemini_after_openais_tool_call() {
    let temp = tempfile::tempdir().unwrap();
    let (service, db, credentials, _menu) = live_service(&temp);
    let gemini = std::env::var("GRAPHRT_LIVE_GEMINI_MODEL").unwrap_or_else(|_| {
        crate::credentials::recommended_model(&db, crate::credentials::ModelProvider::Gemini).expect("a Gemini model")
    });
    let helper = db
        .create_agent(NewAgent {
            name: "Stock list".into(),
            kind: AgentKind::Task,
            description: "What is in stock".into(),
            flow_yaml: STOCK_LIST_FLOW.into(),
        })
        .unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Gemini failover check".into(),
            kind: AgentKind::Task,
            description: "Asks its helper, then answers".into(),
            flow_yaml: ASKS_ITS_HELPER_FLOW.replace("STOCK_LIST_ID", &helper.id).replace("__GEMINI__", &gemini),
        })
        .unwrap();
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: agent.current_version,
            notes: "Live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of a failover after a tool call".into()),
        },
    )
    .unwrap();
    let service = service.with_cli_executable(PathBuf::from(required("GRAPHRT_LIVE_CLI")));
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, &required("OPENAI_API_KEY")).unwrap();
    credentials.set_api_key(crate::credentials::ModelProvider::Gemini, &required("GEMINI_API_KEY")).unwrap();
    credentials.set_workflow_secret("OPENAI_BASE_URL", &required("GRAPHRT_LIVE_OUTAGE_URL")).unwrap();
    let token = serde_json::json!({ "token": required("FLY_API_TOKEN") }).to_string();
    credentials.set_deploy_secret("account:fly", &token).unwrap();
    let report = service.check_compatibility(&agent, &[], false).unwrap();
    assert!(report.ready, "{:?}", report.items);
    let options = DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Fly,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features: OnlineFeatures::default(),
        cloud_place: None,
        region: None,
    };
    let online = service.deploy(&agent.id, options, &[], &report).await;
    let outcome = async {
        let online = online.map_err(|error| error.to_string())?;
        let url = online.view.deployment.url.clone().ok_or("no address")?;
        let key = online.api_key.clone().ok_or("no API key")?;
        let workflow = online.workflow.clone().unwrap_or_else(|| "agent".into());
        println!("online ({workflow}), runtime {:?}", online.view.deployment.runtime_version);
        let client = reqwest::Client::new();
        client.get(required("GRAPHRT_LIVE_OUTAGE_RESET")).send().await.map_err(|error| error.to_string())?;
        let base = url.trim_end_matches('/').to_owned();
        let response: serde_json::Value = client
            .post(format!("{base}/v1/workflows/{workflow}/runs"))
            .bearer_auth(&key)
            .json(&serde_json::json!({ "inputs": { "question": "Is the rattan chair in stock?" }, "stream": false }))
            .timeout(std::time::Duration::from_secs(180))
            .send()
            .await
            .map_err(|error| error.to_string())?
            .json()
            .await
            .map_err(|error| error.to_string())?;
        println!("status: {}", response.get("status").cloned().unwrap_or_default());
        println!("outputs: {}", response.get("outputs").cloned().unwrap_or_default());
        if let Some(error) = response.get("error") {
            println!("error: {error}");
        }
        let run_id = response
            .get("run_id")
            .or_else(|| response.get("id"))
            .and_then(serde_json::Value::as_str)
            .ok_or("no run id")?
            .to_owned();
        let events = client
            .get(format!("{base}/v1/runs/{run_id}/events"))
            .bearer_auth(&key)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await
            .map_err(|error| error.to_string())?
            .text()
            .await
            .map_err(|error| error.to_string())?;
        let picked = |name: &str| -> Vec<String> {
            events
                .lines()
                .filter(|line| line.contains(name))
                .map(|line| line.trim_start_matches("data:").trim().to_owned())
                .collect()
        };
        let failovers = picked("\"model_failover\"");
        for line in failovers.iter().chain(&picked("\"subagent_finished\"")) {
            println!("event: {line}");
        }
        Ok::<_, String>((response, failovers, picked("\"subagent_finished\"").len()))
    }
    .await;
    let removed = service.manage(&agent.id, crate::deploy::cli::ManageAction::Remove).await;
    println!("taken offline: {:?}", removed.map(|view| view.is_none()));
    let (response, failovers, helper_runs) = outcome.unwrap();
    assert_eq!(response["status"], "succeeded", "{response}");
    let answer = response["outputs"]["answer"].as_str().unwrap_or_default().to_owned();
    assert!(answer.contains("12") || answer.to_lowercase().contains("december"), "{answer}");
    assert!(helper_runs >= 1, "the helper was asked (OpenAI's tool call)");
    assert_eq!(failovers.len(), 1, "only the turn after the tool call failed over: {failovers:?}");
    assert!(failovers[0].contains("\"provider\":\"gemini\"") && failovers[0].contains("503"), "{}", failovers[0]);
}

/// An agent on OpenAI with Claude on Amazon Bedrock as its backup: it asks its helper (a tool
/// call) first, then a step writes the facts of its answer as structured output.
#[cfg(unix)]
const ASKS_ITS_HELPER_BEDROCK_FLOW: &str = r#"
version: "1"
name: shop-assistant
env:
  - { name: OPENAI_BASE_URL, type: string }
graph:
  nodes:
    - id: start
      type: start
      variables: [{ variable: question, type: paragraph, required: true }]
    - id: assistant
      type: agent
      model:
        provider: openai
        name: gpt-4o-mini
        fallbacks: [{ provider: bedrock, name: __CLAUDE__ }]
      instruction: |
        You answer customers of a furniture shop in one short sentence.
        For any question about stock, always ask the stock list agent first; never guess.
      query: "{{#start.question#}}"
      max_iterations: 4
      subagents:
        - { workflow: STOCK_LIST_ID, description: "Stock list: what is in stock and when sold-out products come back" }
    - id: facts
      type: llm
      model:
        provider: openai
        name: gpt-4o-mini
        fallbacks: [{ provider: bedrock, name: __CLAUDE__ }]
      prompt_template:
        - { role: user, text: "From this shop reply, give the product and the day and month it is back: {{#assistant.text#}}" }
      structured_output:
        schema:
          type: object
          properties: { product: { type: string }, back_day: { type: integer }, back_month: { type: string } }
          required: [product, back_day, back_month]
    - id: end
      type: end
      outputs:
        - { variable: answer, value_selector: [assistant, text], value_type: string }
        - { variable: facts, value_selector: [facts, structured_output] }
  edges:
    - { source: start, target: assistant }
    - { source: assistant, target: facts }
    - { source: facts, target: end }
"#;

/// Needs `GRAPHRT_LIVE_CLI` (graphrt tools whose deploy capabilities list `bedrock` in
/// `model_providers`), `FLY_API_TOKEN`, `OPENAI_API_KEY`, `AWS_ACCESS_KEY_ID`,
/// `AWS_SECRET_ACCESS_KEY` (an IAM user that may only call the model), `AWS_REGION` (default
/// `us-east-1`) and the OpenAI stand-in of
/// [`live_online_copy_fails_over_to_gemini_after_openais_tool_call`] (`GRAPHRT_LIVE_OUTAGE_URL`,
/// `GRAPHRT_LIVE_OUTAGE_RESET`). Connects Bedrock as the app does, puts the agent online on
/// Fly.io (the online copy gets the AWS key as deploy secrets), asks once, prints what each step
/// answered and which model, then takes it offline. No key is printed.
#[cfg(unix)]
#[tokio::test]
#[ignore = "manual: needs graphrt tools that list bedrock, Fly.io, OpenAI, Amazon Bedrock and an OpenAI stand-in"]
async fn live_online_copy_fails_over_to_claude_on_bedrock_after_openais_tool_call() {
    let temp = tempfile::tempdir().unwrap();
    let (service, db, credentials, _menu) = live_service(&temp);
    let claude = crate::bedrock::DEFAULT_MODELS[0];
    let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".into());
    let settings =
        crate::bedrock::BedrockSettings::from_input(&region, &required("AWS_ACCESS_KEY_ID"), &[claude.to_owned()])
            .unwrap();
    crate::bedrock::save(&db, &settings).unwrap();
    credentials.set_api_key(crate::credentials::ModelProvider::Bedrock, &required("AWS_SECRET_ACCESS_KEY")).unwrap();
    let helper = db
        .create_agent(NewAgent {
            name: "Stock list".into(),
            kind: AgentKind::Task,
            description: "What is in stock".into(),
            flow_yaml: STOCK_LIST_FLOW.into(),
        })
        .unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Bedrock failover check".into(),
            kind: AgentKind::Task,
            description: "Asks its helper, then answers".into(),
            flow_yaml: ASKS_ITS_HELPER_BEDROCK_FLOW.replace("STOCK_LIST_ID", &helper.id).replace("__CLAUDE__", claude),
        })
        .unwrap();
    db.create_release(
        &agent.id,
        crate::storage::quality::NewRelease {
            agent_version: agent.current_version,
            notes: "Live check".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("live check of a failover to Bedrock".into()),
        },
    )
    .unwrap();
    let service = service.with_cli_executable(PathBuf::from(required("GRAPHRT_LIVE_CLI")));
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, &required("OPENAI_API_KEY")).unwrap();
    credentials.set_workflow_secret("OPENAI_BASE_URL", &required("GRAPHRT_LIVE_OUTAGE_URL")).unwrap();
    let token = serde_json::json!({ "token": required("FLY_API_TOKEN") }).to_string();
    credentials.set_deploy_secret("account:fly", &token).unwrap();
    let report = service.check_compatibility(&agent, &[], false).unwrap();
    for item in &report.items {
        println!("check: {:?} {} — {}", item.level, item.title, item.detail);
    }
    assert!(report.ready, "{:?}", report.items);
    assert!(report.items.iter().all(|item| item.id != "model:fallbacks"), "the Bedrock backup goes online");
    let options = DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Fly,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features: OnlineFeatures::default(),
        cloud_place: None,
        region: None,
    };
    // AWS Lambda refuses the AWS key: the app says so before anything is created.
    let lambda = service
        .deploy(
            &agent.id,
            DeployOptions {
                environment: Default::default(),
                provider: DeployProvider::Aws,
                region: Some("us-east-1".into()),
                ..options.clone()
            },
            &[],
            &report,
        )
        .await;
    let refusal = lambda.err().map(|error| error.to_string()).unwrap_or_default();
    println!("lambda: {refusal}");
    assert!(refusal.contains("AWS Lambda can't take your AWS access key"), "{refusal}");
    let online = service.deploy(&agent.id, options, &[], &report).await;
    let outcome = async {
        let online = online.map_err(|error| error.to_string())?;
        let url = online.view.deployment.url.clone().ok_or("no address")?;
        let key = online.api_key.clone().ok_or("no API key")?;
        let workflow = online.workflow.clone().unwrap_or_else(|| "agent".into());
        println!("online ({workflow}), runtime {:?}", online.view.deployment.runtime_version);
        let client = reqwest::Client::new();
        client.get(required("GRAPHRT_LIVE_OUTAGE_RESET")).send().await.map_err(|error| error.to_string())?;
        let base = url.trim_end_matches('/').to_owned();
        let response: serde_json::Value = client
            .post(format!("{base}/v1/workflows/{workflow}/runs"))
            .bearer_auth(&key)
            .json(&serde_json::json!({ "inputs": { "question": "Is the rattan chair in stock?" }, "stream": false }))
            .timeout(std::time::Duration::from_secs(180))
            .send()
            .await
            .map_err(|error| error.to_string())?
            .json()
            .await
            .map_err(|error| error.to_string())?;
        println!("status: {}", response.get("status").cloned().unwrap_or_default());
        println!("outputs: {}", response.get("outputs").cloned().unwrap_or_default());
        if let Some(error) = response.get("error") {
            println!("error: {error}");
        }
        let run_id = response
            .get("run_id")
            .or_else(|| response.get("id"))
            .and_then(serde_json::Value::as_str)
            .ok_or("no run id")?
            .to_owned();
        let events = client
            .get(format!("{base}/v1/runs/{run_id}/events"))
            .bearer_auth(&key)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await
            .map_err(|error| error.to_string())?
            .text()
            .await
            .map_err(|error| error.to_string())?;
        let picked = |name: &str| -> Vec<String> {
            events
                .lines()
                .filter(|line| line.contains(name))
                .map(|line| line.trim_start_matches("data:").trim().to_owned())
                .collect()
        };
        let failovers = picked("\"model_failover\"");
        for line in &failovers {
            println!("event: {line}");
        }
        Ok::<_, String>((response, failovers, picked("\"subagent_finished\"").len()))
    }
    .await;
    let removed = service.manage(&agent.id, crate::deploy::cli::ManageAction::Remove).await;
    println!("taken offline: {:?}", removed.map(|view| view.is_none()));
    let (response, failovers, helper_runs) = outcome.unwrap();
    assert_eq!(response["status"], "succeeded", "{response}");
    let answer = response["outputs"]["answer"].as_str().unwrap_or_default().to_lowercase();
    assert!(answer.contains("12") || answer.contains("december"), "{answer}");
    assert_eq!(response["outputs"]["facts"]["back_day"], 12, "{response}");
    assert!(helper_runs >= 1, "the helper was asked (OpenAI's tool call)");
    assert_eq!(failovers.len(), 2, "the turn after the tool call and the facts step: {failovers:?}");
    assert!(
        failovers.iter().all(|line| line.contains("\"provider\":\"bedrock\"") && line.contains("503")),
        "{failovers:?}"
    );
}
