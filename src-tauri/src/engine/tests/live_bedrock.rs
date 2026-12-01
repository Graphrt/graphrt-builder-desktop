//! Live, manual only: Amazon Bedrock through the app's own code paths. The Connect check, then
//! an agent on OpenAI whose backup model is Claude Haiku 4.5 on Bedrock, run as the app runs
//! agents while OpenAI is down: OpenAI is a local stand-in that passes the first request to
//! OpenAI (the agent's call of its helper) and answers 503 afterwards. Ignored, so `cargo test`
//! and CI never run it.
//!
//! Reads `OPENAI_API_KEY`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_REGION`
//! (default `us-east-1`) from the environment. Nothing printed names a key.
//!
//! ```sh
//! cargo test --manifest-path src-tauri/Cargo.toml --lib live_bedrock -- --ignored --nocapture
//! ```

use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::bedrock::{self, BedrockSettings};

const LIVE_WAIT: Duration = Duration::from_secs(180);

fn required(name: &str) -> String {
    std::env::var(name).ok().filter(|value| !value.trim().is_empty()).unwrap_or_else(|| panic!("set {name}"))
}

fn scrubbed(message: impl std::fmt::Display) -> String {
    let mut text = message.to_string();
    for name in ["OPENAI_API_KEY", "AWS_SECRET_ACCESS_KEY", "AWS_ACCESS_KEY_ID"] {
        text = text.replace(&required(name), "<key>");
    }
    text
}

/// A local OpenAI stand-in: the first `pass` requests go to OpenAI, the rest answer 503.
async fn flaky_openai(pass: usize) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let counter = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 65536];
                let header_end = loop {
                    let read = socket.read(&mut tmp).await.unwrap_or(0);
                    if read == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..read]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..header_end]).to_ascii_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().to_owned()))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                while buf.len() < header_end + len {
                    let read = socket.read(&mut tmp).await.unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..read]);
                }
                let (status, content_type, body) = if n < pass {
                    let response = reqwest::Client::new()
                        .post("https://api.openai.com/v1/chat/completions")
                        .bearer_auth(required("OPENAI_API_KEY"))
                        .header("content-type", "application/json")
                        .body(buf[header_end..].to_vec())
                        .send()
                        .await
                        .unwrap();
                    let status = response.status().as_u16();
                    let content_type = response
                        .headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("application/json")
                        .to_owned();
                    (status, content_type, response.bytes().await.unwrap().to_vec())
                } else {
                    (503, "application/json".to_owned(), br#"{"error":{"message":"simulated outage"}}"#.to_vec())
                };
                let head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (format!("http://{addr}/v1"), seen)
}

/// The app's own registry (Bedrock from its connection), with `openai` at the stand-in.
#[derive(Debug)]
struct OutageSource {
    openai_base: String,
}

impl ModelRegistrySource for OutageSource {
    fn build_registry(&self, credentials: &CredentialStore, db: &Database) -> AppResult<ModelRegistry> {
        let mut registry = crate::credentials::build_model_registry(credentials, db)?;
        let config = graphrt_llm::openai::OpenAiConfig::new(&self.openai_base, Some(required("OPENAI_API_KEY")));
        registry.add("openai", Arc::new(graphrt_llm::openai::OpenAiModel::new(config).unwrap()));
        Ok(registry)
    }
}

const STOCK_LIST: &str = r#"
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

const SHOP: &str = r#"
version: "1"
name: shop-assistant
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
        completion_params: { temperature: 0 }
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

#[tokio::test(flavor = "multi_thread")]
#[ignore = "live: needs OpenAI and Amazon Bedrock credentials"]
async fn live_bedrock() {
    let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".into());
    let secret = required("AWS_SECRET_ACCESS_KEY");
    let claude = bedrock::DEFAULT_MODELS[0];

    // 1. The Connect check: one tiny question to Claude Haiku 4.5; a wrong secret and a typo
    //    in a model id are named as such.
    let settings = BedrockSettings::from_input(&region, &required("AWS_ACCESS_KEY_ID"), &[claude.to_owned()]).unwrap();
    let check = bedrock::check(&settings, &secret).await;
    println!(
        "connect check: ok={} reachable={:?} problems={}",
        check.ok,
        check.reachable_models,
        scrubbed(format!("{:?}", check.problems))
    );
    assert!(check.ok);
    let wrong = bedrock::check(&settings, "not-the-secret-0123456789").await;
    assert_eq!(wrong.problems, [bedrock::BedrockProblem::KeyRejected]);
    let typo = BedrockSettings { models: vec!["us.anthropic.no-such-model-v1:0".into()], ..settings.clone() };
    let typo = bedrock::check(&typo, &secret).await;
    println!("typo check: {}", scrubbed(format!("{:?}", typo.problems)));
    assert!(matches!(typo.problems.as_slice(), [bedrock::BedrockProblem::ModelNotFound { .. }]), "{:?}", typo.problems);

    // 2. An agent on OpenAI with Claude as its backup, run as the app runs agents.
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(ModelProvider::Openai, &required("OPENAI_API_KEY")).unwrap();
    credentials.set_api_key(ModelProvider::Bedrock, &secret).unwrap();
    bedrock::save(&db, &settings).unwrap();
    let (openai_base, seen) = flaky_openai(1).await;
    let sink = Arc::new(CollectingSink::default());
    let runs = RunManager::new(db.clone(), credentials.clone(), sink.clone())
        .with_model_registry_source(Arc::new(OutageSource { openai_base }));
    let helper = db
        .create_agent(NewAgent {
            name: "Stock list".into(),
            kind: AgentKind::Task,
            description: "What is in stock".into(),
            flow_yaml: STOCK_LIST.into(),
        })
        .unwrap();
    let agent = create_agent(&db, &SHOP.replace("STOCK_LIST_ID", &helper.id).replace("__CLAUDE__", claude));
    let run = runs
        .start_run(&agent.id, RunTrigger::Manual, json!({"question": "Is the rattan chair in stock?"}))
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + LIVE_WAIT;
    let finished = loop {
        let current = db.get_run(&run.id).unwrap();
        if !matches!(current.status, RunStatus::Running) {
            break current;
        }
        assert!(tokio::time::Instant::now() < deadline, "the run did not finish");
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let events: Vec<serde_json::Value> =
        db.list_run_events(&run.id).unwrap().into_iter().map(|record| record.event).collect();
    let failovers: Vec<&serde_json::Value> =
        events.iter().filter(|event| event["type"] == "node_progress" && event["name"] == "model_failover").collect();
    let helper_runs = events.iter().filter(|event| event["name"] == "subagent_finished").count();
    println!(
        "run: {:?} {}\n  openai calls: {}, helper runs: {helper_runs}",
        finished.status,
        scrubbed(serde_json::to_string(&finished.outputs).unwrap_or_default()),
        seen.load(Ordering::SeqCst)
    );
    for failover in &failovers {
        println!("  failover: {}", failover["data"]);
    }
    assert_eq!(finished.status, RunStatus::Succeeded, "{}", scrubbed(format!("{:?}", finished.error_message)));
    let outputs = finished.outputs.unwrap();
    let answer = outputs["answer"].as_str().unwrap_or_default().to_lowercase();
    assert!(answer.contains("12") || answer.contains("december"), "{answer}");
    assert_eq!(outputs["facts"]["back_day"], 12, "{outputs}");
    assert!(helper_runs >= 1, "OpenAI asked the helper");
    assert_eq!(failovers.len(), 2, "the agent's turn after the tool call and the facts step");
    assert!(failovers.iter().all(|failover| failover["data"]["provider"] == "bedrock"));

    // 3. The Run result screen counts the Claude calls at Claude's price.
    let summary = crate::run_summary::get_run_summary(&db, &run.id).unwrap();
    let budget = summary.budget.unwrap();
    println!("cost estimate: {:?} micro-dollars for {} tokens", budget.estimated_cost_micros, budget.tokens_used);
    let cost = budget.estimated_cost_micros.expect("every model has a price");
    // The facts step alone (Claude, about 60 in and 25 out) costs more than 100 at Claude's price.
    assert!(cost > 100, "{cost}");
}
