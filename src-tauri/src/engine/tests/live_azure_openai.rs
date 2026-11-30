//! Live, manual only: a real Azure OpenAI resource through the app's own code paths, the
//! Connect check, one chat per deployment, knowledge embeddings, and an agent whose two steps
//! use two different deployments. Ignored, so `cargo test` and CI never run it.
//!
//! The endpoint, key and deployment names are read at run time from a local env file that
//! is never committed (`AZURE_OPENAI_ENDPOINT`, `AZURE_OPENAI_API_KEY`,
//! `AZURE_OPENAI_CHAT_DEPLOYMENT`, `AZURE_OPENAI_RESPONSES_MODELS` as a comma list of more
//! chat deployments, `AZURE_OPENAI_EMBEDDING_DEPLOYMENT`). Nothing printed names the endpoint
//! or the key. Every request is tiny (a few words in, at most 48 tokens out).
//!
//! ```sh
//! GRAPHRT_LIVE_AZURE_ENV_FILE=~/.config/graphrt-secrets/azure.env \
//!   cargo test --manifest-path src-tauri/Cargo.toml --lib live_azure_openai -- --ignored --nocapture
//! ```

use std::collections::HashMap;

use super::*;
use crate::azure_openai::{self, AzureOpenAiSettings};
use crate::knowledge::models::EmbeddingChoice;
use crate::knowledge::stores::EmbeddingKeys;

const LIVE_WAIT: Duration = Duration::from_secs(120);

/// The variables of the env file named by `GRAPHRT_LIVE_AZURE_ENV_FILE`.
fn live_env() -> HashMap<String, String> {
    let path = std::env::var("GRAPHRT_LIVE_AZURE_ENV_FILE").expect("set GRAPHRT_LIVE_AZURE_ENV_FILE to the env file");
    let text = std::fs::read_to_string(&path).expect("the Azure env file is readable");
    text.lines()
        .filter_map(|line| line.trim().split_once('='))
        .filter(|(name, _)| !name.starts_with('#'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().trim_matches(['"', '\'']).to_owned()))
        .collect()
}

/// Panics with `message`, the key and the endpoint's host taken out.
fn scrubbed(message: impl std::fmt::Display, env: &HashMap<String, String>) -> String {
    let host =
        env["AZURE_OPENAI_ENDPOINT"].split("://").nth(1).unwrap_or_default().split('/').next().unwrap_or_default();
    message.to_string().replace(&env["AZURE_OPENAI_API_KEY"], "<key>").replace(host, "<host>")
}

#[tokio::test]
#[ignore = "live: needs a real Azure OpenAI resource (GRAPHRT_LIVE_AZURE_ENV_FILE)"]
async fn live_azure_openai() {
    let env = live_env();
    let mut chat: Vec<String> = vec![env["AZURE_OPENAI_CHAT_DEPLOYMENT"].clone()];
    chat.extend(
        env.get("AZURE_OPENAI_RESPONSES_MODELS")
            .into_iter()
            .flat_map(|names| names.split(','))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
    );
    let embedding = env["AZURE_OPENAI_EMBEDDING_DEPLOYMENT"].clone();
    let key = env["AZURE_OPENAI_API_KEY"].clone();

    // 1. The Connect check: model list, one tiny chat per deployment, one embedding.
    let settings =
        AzureOpenAiSettings::from_input(&env["AZURE_OPENAI_ENDPOINT"], &chat, None, Some(&embedding)).unwrap();
    let check = azure_openai::check(&settings, &key).await;
    println!(
        "connect check: ok={} reachable={:?} problems={}",
        check.ok,
        check.reachable_deployments,
        scrubbed(format!("{:?}", check.problems), &env)
    );
    assert!(check.ok);
    // A wrong key is named as such, and a typo in a deployment name too.
    let wrong_key = azure_openai::check(&settings, "not-the-key").await;
    assert_eq!(wrong_key.problems, [azure_openai::AzureProblem::KeyRejected]);
    let typo = AzureOpenAiSettings::from_input(
        &env["AZURE_OPENAI_ENDPOINT"],
        &["no-such-deployment-x".to_owned()],
        None,
        None,
    )
    .unwrap();
    let typo = azure_openai::check(&typo, &key).await;
    println!("typo check: {}", scrubbed(format!("{:?}", typo.problems), &env));
    assert_eq!(
        typo.problems,
        [azure_openai::AzureProblem::DeploymentNotFound { deployment: "no-such-deployment-x".into() }]
    );

    // 2. One chat per deployment through the registry the app builds.
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(ModelProvider::AzureOpenai, &key).unwrap();
    azure_openai::save(&db, &settings).unwrap();
    let registry = crate::credentials::build_model_registry(&credentials, &db).unwrap();
    let model = registry.get("azure-openai").unwrap();
    for deployment in &chat {
        let request = ChatRequest::new(deployment.clone(), vec![graphrt_llm::Message::user("Reply with the word OK.")])
            .with_max_tokens(48);
        let stream = model.chat(request).await.unwrap_or_else(|error| panic!("{}", scrubbed(error, &env)));
        let answer =
            graphrt_llm::collect(stream, |_| {}).await.unwrap_or_else(|error| panic!("{}", scrubbed(error, &env)));
        println!("chat {deployment}: {:?} ({} tokens)", answer.text, answer.usage.total_tokens);
        assert!(answer.text.to_lowercase().contains("ok"), "{deployment}: {}", answer.text);
    }

    // 3. Knowledge embeddings as a knowledge base embeds and searches.
    let keys = EmbeddingKeys::load(&credentials, &db, [EmbeddingChoice::AzureOpenai]).unwrap();
    let embedder = keys.setup_for(EmbeddingChoice::AzureOpenai).unwrap().embedder.unwrap();
    let vectors = embedder
        .embed_documents(&["We open at nine.".to_owned()])
        .await
        .unwrap_or_else(|error| panic!("{}", scrubbed(error, &env)));
    println!("embeddings {embedding}: {} dimensions", vectors[0].len());
    assert!(!vectors[0].is_empty());

    // 4. An agent whose two steps use two different deployments, run as the app runs agents.
    let (first, second) = (&chat[0], chat.last().unwrap());
    let flow = format!(
        r#"
version: "1"
name: two-deployments
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: city, type: text-input, required: true }}
    - id: draft
      type: llm
      model: {{ provider: azure-openai, name: {first}, completion_params: {{ max_tokens: 40 }} }}
      prompt_template:
        - {{ role: user, text: "Name one famous landmark in {{{{#start.city#}}}}. Reply with the name only." }}
    - id: polish
      type: llm
      model: {{ provider: azure-openai, name: {second}, completion_params: {{ max_tokens: 48 }} }}
      prompt_template:
        - {{ role: user, text: "Write one short sentence inviting a visitor to {{{{#draft.text#}}}}." }}
    - id: end
      type: end
      outputs:
        - {{ variable: landmark, value_selector: [draft, text] }}
        - {{ variable: invite, value_selector: [polish, text] }}
  edges:
    - {{ source: start, target: draft }}
    - {{ source: draft, target: polish }}
    - {{ source: polish, target: end }}
"#
    );
    let sink = Arc::new(CollectingSink::default());
    let runs = RunManager::new(db.clone(), credentials.clone(), sink.clone());
    let agent = create_agent(&db, &flow);
    let run = runs.start_run(&agent.id, RunTrigger::Manual, json!({"city": "Oslo"})).await.unwrap();
    let deadline = tokio::time::Instant::now() + LIVE_WAIT;
    let finished = loop {
        let current = db.get_run(&run.id).unwrap();
        if !matches!(current.status, RunStatus::Running) {
            break current;
        }
        assert!(tokio::time::Instant::now() < deadline, "the run did not finish");
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    println!(
        "two-step run ({first} then {second}): {:?} {}",
        finished.status,
        scrubbed(serde_json::to_string(&finished.outputs).unwrap_or_default(), &env)
    );
    assert_eq!(finished.status, RunStatus::Succeeded, "{}", scrubbed(format!("{:?}", finished.error_message), &env));
    let outputs = finished.outputs.unwrap();
    assert!(!outputs["landmark"].as_str().unwrap_or_default().is_empty());
    assert!(!outputs["invite"].as_str().unwrap_or_default().is_empty());
}
