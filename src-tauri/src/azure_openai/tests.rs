use serde_json::json;

use super::*;
use crate::conversations::channels::fake_http::{FakeRequest, FakeResponse, FakeServer};
use crate::credentials::{self, CredentialStore, ModelProvider};

const KEY: &str = "azure-test-key-0123456789abcdef";

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn settings_for(server: &FakeServer, deployments: &[&str]) -> AzureOpenAiSettings {
    AzureOpenAiSettings::from_input(&server.base_url, &names(deployments), None, None).unwrap()
}

#[test]
fn the_endpoint_becomes_the_resource_root_whatever_people_paste() {
    for (pasted, root) in [
        ("https://acme.openai.azure.com/", "https://acme.openai.azure.com"),
        ("  https://Acme.openai.azure.com  ", "https://acme.openai.azure.com"),
        ("https://acme.openai.azure.com/openai/v1/", "https://acme.openai.azure.com"),
        (
            "https://acme.openai.azure.com/openai/deployments/gpt-4o/chat/completions?api-version=2024-06-01",
            "https://acme.openai.azure.com",
        ),
        ("https://acme.cognitiveservices.azure.com/", "https://acme.cognitiveservices.azure.com"),
    ] {
        let settings = AzureOpenAiSettings::from_input(pasted, &names(&["gpt-4o"]), None, None).unwrap();
        assert_eq!(settings.endpoint, root, "{pasted}");
        assert_eq!(settings.base_url(), format!("{root}/openai/v1"));
    }
    for pasted in ["", "acme.openai.azure.com", "http://acme.openai.azure.com", "https://"] {
        let result = AzureOpenAiSettings::from_input(pasted, &names(&["gpt-4o"]), None, None);
        assert!(matches!(result, Err(AppError::InvalidInput(_))), "{pasted:?} accepted");
    }
}

#[test]
fn deployments_are_trimmed_kept_once_in_order_and_checked() {
    let settings = AzureOpenAiSettings::from_input(
        "https://acme.openai.azure.com",
        &names(&[" gpt-4o-prod ", "", "o4-mini.eu_2", "gpt-4o-prod"]),
        Some("  "),
        None,
    )
    .unwrap();
    assert_eq!(settings.deployments, ["gpt-4o-prod", "o4-mini.eu_2"]);
    assert_eq!(settings.api_version, None);
    assert_eq!(settings.first_deployment(), Some("gpt-4o-prod"));
    for bad in [names(&[]), names(&["  "]), names(&["gpt 4o"]), names(&["gpt/4o"]), vec!["x".repeat(65)]] {
        let result = AzureOpenAiSettings::from_input("https://acme.openai.azure.com", &bad, None, None);
        assert!(matches!(result, Err(AppError::InvalidInput(_))), "{bad:?} accepted");
    }
    let too_many: Vec<String> = (0..=MAX_DEPLOYMENTS).map(|index| format!("d{index}")).collect();
    assert!(AzureOpenAiSettings::from_input("https://acme.openai.azure.com", &too_many, None, None).is_err());
    let preview =
        AzureOpenAiSettings::from_input("https://acme.openai.azure.com", &names(&["d"]), Some(" preview "), None);
    assert_eq!(preview.unwrap().api_version.as_deref(), Some("preview"));
    for bad in ["2024 06", "x&y=1", "preview?"] {
        let result = AzureOpenAiSettings::from_input("https://acme.openai.azure.com", &names(&["d"]), Some(bad), None);
        assert!(matches!(result, Err(AppError::InvalidInput(_))), "{bad:?} accepted");
    }
}

#[test]
fn settings_round_trip_through_the_database_and_clear() {
    let db = Database::open_in_memory().unwrap();
    assert_eq!(load(&db), None);
    let settings = AzureOpenAiSettings {
        endpoint: "https://acme.openai.azure.com".into(),
        deployments: names(&["gpt-4o-prod", "o4-mini"]),
        api_version: Some("preview".into()),
        embedding_deployment: Some("embed-small".into()),
    };
    save(&db, &settings).unwrap();
    assert_eq!(load(&db), Some(settings.clone()));
    // The frontend gets them in camelCase, without any key.
    let sent = serde_json::to_value(&settings).unwrap();
    assert_eq!(
        sent,
        json!({"endpoint": "https://acme.openai.azure.com", "deployments": ["gpt-4o-prod", "o4-mini"], "apiVersion": "preview", "embeddingDeployment": "embed-small"})
    );
    clear(&db).unwrap();
    assert_eq!(load(&db), None);
    // Unreadable deployments count as not connected.
    db.set_setting(SETTING_ENDPOINT, "https://acme.openai.azure.com").unwrap();
    db.set_setting(SETTING_DEPLOYMENTS, "not json").unwrap();
    assert_eq!(load(&db), None);
}

#[test]
fn problems_serialize_with_their_kind_for_the_card() {
    let problems = vec![
        AzureProblem::KeyRejected,
        AzureProblem::DeploymentNotFound { deployment: "gpt-4o".into() },
        AzureProblem::Unexpected { status: 500, message: "boom".into(), deployment: None },
    ];
    assert_eq!(
        serde_json::to_value(&problems).unwrap(),
        json!([
            {"kind": "key_rejected"},
            {"kind": "deployment_not_found", "deployment": "gpt-4o"},
            {"kind": "unexpected", "status": 500, "message": "boom", "deployment": null}
        ])
    );
}

#[test]
fn azure_answers_map_to_problems_people_can_fix() {
    let reply = |status: u16, body: serde_json::Value| Some(Reply { status, body });
    let error = |code: &str| json!({"error": {"code": code, "message": format!("{code} message")}});
    assert_eq!(classify_list(None), Some(AzureProblem::EndpointUnreachable));
    assert_eq!(classify_list(reply(200, json!({"data": []}))), None);
    assert_eq!(classify_list(reply(200, json!("<html>"))), Some(AzureProblem::NotAzureOpenAi));
    assert_eq!(classify_list(reply(404, json!(null))), Some(AzureProblem::NotAzureOpenAi));
    assert_eq!(classify_list(reply(401, error("401"))), Some(AzureProblem::KeyRejected));
    assert_eq!(classify_list(reply(403, error("403"))), Some(AzureProblem::KeyRejected));
    assert_eq!(
        classify_list(reply(500, error("InternalServerError"))),
        Some(AzureProblem::Unexpected { status: 500, message: "InternalServerError message".into(), deployment: None })
    );

    let deployment = |name: &str| name.to_owned();
    assert_eq!(classify_chat("d", None), Some(AzureProblem::EndpointUnreachable));
    assert_eq!(classify_chat("d", reply(200, json!({}))), None);
    assert_eq!(classify_chat("d", reply(429, error("429"))), None, "busy still proves the deployment exists");
    assert_eq!(classify_chat("d", reply(401, error("401"))), Some(AzureProblem::KeyRejected));
    assert_eq!(
        classify_chat("d", reply(404, error("DeploymentNotFound"))),
        Some(AzureProblem::DeploymentNotFound { deployment: deployment("d") })
    );
    assert_eq!(
        classify_chat("d", reply(400, error("model_not_found"))),
        Some(AzureProblem::DeploymentNotFound { deployment: deployment("d") })
    );
    assert_eq!(
        classify_chat("emb", reply(400, error("OperationNotSupported"))),
        Some(AzureProblem::NotAChatDeployment { deployment: deployment("emb") })
    );
    let long = json!({"error": {"code": "x", "message": "m".repeat(1000)}});
    match classify_chat("d", reply(400, long)) {
        Some(AzureProblem::Unexpected { status: 400, message, deployment: Some(name) }) => {
            assert_eq!(message.chars().count(), MAX_MESSAGE_CHARS);
            assert_eq!(name, "d");
        }
        other => panic!("{other:?}"),
    }
}

/// A fake Azure OpenAI resource: `gpt-4o-prod` and `o4-mini` chat, `embed-small` is an
/// embeddings deployment, anything else does not exist; only [`KEY`] is accepted.
fn fake_azure(request: &FakeRequest) -> FakeResponse {
    if request.header("api-key") != Some(KEY) {
        return FakeResponse::json(
            401,
            &json!({"error": {"code": "401", "message": "Access denied due to invalid subscription key or wrong API endpoint."}}),
        );
    }
    let path = request.path.split('?').next().unwrap_or_default();
    match (request.method.as_str(), path) {
        ("POST", "/openai/v1/embeddings") => match request.json()["model"].as_str() {
            Some("embed-small" | "embed-large") => {
                let count = request.json()["input"].as_array().map_or(1, Vec::len);
                let data: Vec<_> = (0..count)
                    .map(|index| json!({"index": index, "embedding": [0.1, 0.2, 0.3, index as f32]}))
                    .collect();
                FakeResponse::json(200, &json!({"data": data}))
            }
            Some("gpt-4o-prod" | "o4-mini") => FakeResponse::json(
                400,
                &json!({"error": {"code": "OperationNotSupported", "message": "The embeddings operation does not work with the specified model."}}),
            ),
            _ => FakeResponse::json(
                404,
                &json!({"error": {"code": "DeploymentNotFound", "message": "The API deployment for this resource does not exist."}}),
            ),
        },
        ("GET", "/openai/v1/models") => FakeResponse::json(200, &json!({"object": "list", "data": [{"id": "gpt-4o"}]})),
        ("POST", "/openai/v1/chat/completions") => match request.json()["model"].as_str() {
            Some("gpt-4o-prod" | "o4-mini") => FakeResponse::json(
                200,
                &json!({"choices": [{"index": 0, "message": {"role": "assistant", "content": "OK"}, "finish_reason": "stop"}]}),
            ),
            Some("embed-small" | "embed-large") => FakeResponse::json(
                400,
                &json!({"error": {"code": "OperationNotSupported", "message": "The chatCompletion operation does not work with the specified model."}}),
            ),
            _ => FakeResponse::json(
                404,
                &json!({"error": {"code": "DeploymentNotFound", "message": "The API deployment for this resource does not exist."}}),
            ),
        },
        _ => FakeResponse::json(404, &json!({"error": {"code": "404", "message": "Resource not found"}})),
    }
}

#[tokio::test]
async fn the_check_sends_the_key_as_api_key_and_each_deployment_as_the_model() {
    let server = FakeServer::start(fake_azure).await;
    let check = check(&settings_for(&server, &["gpt-4o-prod", "o4-mini"]), KEY).await;
    assert!(check.ok, "{check:?}");
    assert_eq!(check.reachable_deployments, ["gpt-4o-prod", "o4-mini"]);
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!((requests[0].method.as_str(), requests[0].path.as_str()), ("GET", "/openai/v1/models"));
    for (request, deployment) in requests[1..].iter().zip(["gpt-4o-prod", "o4-mini"]) {
        assert_eq!(request.path, "/openai/v1/chat/completions", "no api-version unless set");
        assert_eq!(request.header("api-key"), Some(KEY));
        assert_eq!(request.header("authorization"), None);
        assert_eq!(request.json()["model"], deployment);
        assert_eq!(request.json()["max_completion_tokens"], 16);
    }
}

#[tokio::test]
async fn the_check_sends_the_api_version_people_set() {
    let server = FakeServer::start(fake_azure).await;
    let settings =
        AzureOpenAiSettings::from_input(&server.base_url, &names(&["gpt-4o-prod"]), Some("preview"), None).unwrap();
    assert!(check(&settings, KEY).await.ok);
    for request in server.requests() {
        assert!(request.path.ends_with("?api-version=preview"), "{}", request.path);
    }
}

#[tokio::test]
async fn the_check_names_a_wrong_key_once_and_stops() {
    let server = FakeServer::start(fake_azure).await;
    let check = check(&settings_for(&server, &["gpt-4o-prod", "o4-mini"]), "wrong-key").await;
    assert_eq!(
        check,
        AzureCheck { ok: false, problems: vec![AzureProblem::KeyRejected], reachable_deployments: vec![] }
    );
    assert_eq!(server.requests().len(), 1, "no deployment is tried with a rejected key");
}

#[tokio::test]
async fn the_check_names_each_deployment_that_is_missing_or_cannot_chat() {
    let server = FakeServer::start(fake_azure).await;
    let check = check(&settings_for(&server, &["gpt-4o-prod", "gpt-5-typo", "embed-small"]), KEY).await;
    assert!(!check.ok);
    assert_eq!(
        check.problems,
        [
            AzureProblem::DeploymentNotFound { deployment: "gpt-5-typo".into() },
            AzureProblem::NotAChatDeployment { deployment: "embed-small".into() },
        ]
    );
    assert_eq!(check.reachable_deployments, ["gpt-4o-prod"]);
    assert!(!format!("{check:?}").contains(KEY));
}

#[tokio::test]
async fn the_check_tells_a_wrong_or_silent_endpoint_apart() {
    // Something answers, but not Azure OpenAI's v1 API.
    let other = FakeServer::start(|_| FakeResponse::bytes(404, "text/html", b"<html>Not found</html>".to_vec())).await;
    let result = check(&settings_for(&other, &["gpt-4o-prod"]), KEY).await;
    assert_eq!(result.problems, [AzureProblem::NotAzureOpenAi]);
    // Nothing answers at all.
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let settings =
        AzureOpenAiSettings::from_input(&format!("http://127.0.0.1:{closed}"), &names(&["gpt-4o-prod"]), None, None)
            .unwrap();
    assert_eq!(check(&settings, KEY).await.problems, [AzureProblem::EndpointUnreachable]);
}

#[tokio::test]
async fn a_connected_resource_runs_steps_on_different_deployments() {
    let server = FakeServer::start(|request| {
        FakeResponse::bytes(
            200,
            "text/event-stream",
            format!(
                "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"from {}\"}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n",
                request.json()["model"].as_str().unwrap_or_default()
            )
            .into_bytes(),
        )
    })
    .await;
    let db = Database::open_in_memory().unwrap();
    let store = CredentialStore::in_memory();
    store.set_api_key(ModelProvider::AzureOpenai, KEY).unwrap();
    // A key alone is not a connection: the endpoint and a deployment are needed too.
    assert!(!credentials::is_provider_ready(&store, &db, ModelProvider::AzureOpenai).unwrap());
    save(&db, &settings_for(&server, &["gpt-4o-prod", "o4-mini"])).unwrap();
    assert!(credentials::is_provider_ready(&store, &db, ModelProvider::AzureOpenai).unwrap());

    let registry = credentials::build_model_registry(&store, &db).unwrap();
    let model = registry.get("azure-openai").unwrap();
    for deployment in ["gpt-4o-prod", "o4-mini"] {
        let request = graphrt_llm::ChatRequest::new(deployment, vec![graphrt_llm::Message::user("hi")]);
        let answer = graphrt_llm::collect(model.chat(request).await.unwrap(), |_| {}).await.unwrap();
        assert_eq!(answer.text, format!("from {deployment}"));
    }
    for request in server.requests() {
        assert_eq!(request.path, "/openai/v1/chat/completions");
        assert_eq!(request.header("api-key"), Some(KEY));
    }
}

#[test]
fn azure_openai_is_the_default_with_its_first_deployment_when_nothing_else_is_connected() {
    let db = Database::open_in_memory().unwrap();
    let store = CredentialStore::in_memory();
    store.set_api_key(ModelProvider::AzureOpenai, KEY).unwrap();
    assert!(credentials::default_model(&store, &db).is_err(), "no endpoint yet");
    let settings = AzureOpenAiSettings::from_input(
        "https://acme.openai.azure.com",
        &names(&["gpt-4o-prod", "o4-mini"]),
        None,
        None,
    )
    .unwrap();
    save(&db, &settings).unwrap();
    let choice = credentials::default_model(&store, &db).unwrap();
    assert_eq!((choice.provider, choice.name.as_str()), (ModelProvider::AzureOpenai, "gpt-4o-prod"));
    assert_eq!(credentials::recommended_model(&db, ModelProvider::AzureOpenai).as_deref(), Some("gpt-4o-prod"));

    // A chosen deployment stays the default while it is connected...
    db.set_setting(credentials::SETTING_DEFAULT_PROVIDER, "azure-openai").unwrap();
    db.set_setting(credentials::SETTING_DEFAULT_MODEL, "o4-mini").unwrap();
    assert_eq!(credentials::default_model(&store, &db).unwrap().name, "o4-mini");
    // ... and not once it was taken off the connection.
    save(&db, &AzureOpenAiSettings { deployments: names(&["gpt-4o-prod"]), ..settings }).unwrap();
    assert_eq!(credentials::default_model(&store, &db).unwrap().name, "gpt-4o-prod");

    let statuses = store.provider_statuses(&db).unwrap();
    let azure = statuses.iter().find(|status| status.provider == ModelProvider::AzureOpenai).unwrap();
    assert!(azure.configured);
    assert_eq!(azure.azure_openai.as_ref().map(|settings| settings.deployments.clone()), Some(names(&["gpt-4o-prod"])));
    assert!(!serde_json::to_string(&statuses).unwrap().contains(KEY));
}

#[tokio::test]
async fn the_check_proves_the_embedding_deployment_can_make_embeddings() {
    let server = FakeServer::start(fake_azure).await;
    let with = |embedding: &str| {
        AzureOpenAiSettings::from_input(&server.base_url, &names(&["gpt-4o-prod"]), None, Some(embedding)).unwrap()
    };
    let good = check(&with("embed-small"), KEY).await;
    assert!(good.ok, "{good:?}");
    assert_eq!(good.reachable_deployments, ["gpt-4o-prod", "embed-small"]);
    let embedding_request = server.requests_to("/openai/v1/embeddings").pop().unwrap();
    assert_eq!(embedding_request.header("api-key"), Some(KEY));
    assert_eq!(embedding_request.json()["model"], "embed-small");

    let chat_model = check(&with("o4-mini"), KEY).await;
    assert_eq!(chat_model.problems, [AzureProblem::NotAnEmbeddingDeployment { deployment: "o4-mini".into() }]);
    let missing = check(&with("embed-typo"), KEY).await;
    assert_eq!(missing.problems, [AzureProblem::DeploymentNotFound { deployment: "embed-typo".into() }]);
    let bad = AzureOpenAiSettings::from_input(&server.base_url, &names(&["d"]), None, Some("embed small"));
    assert!(matches!(bad, Err(AppError::InvalidInput(_))));
}

#[tokio::test]
async fn knowledge_embedded_with_azure_openai_asks_the_embedding_deployment() {
    use crate::knowledge::models::EmbeddingChoice;
    use crate::knowledge::stores::EmbeddingKeys;

    let server = FakeServer::start(fake_azure).await;
    let db = Database::open_in_memory().unwrap();
    let store = CredentialStore::in_memory();
    // Not connected: keyword search, no embedder.
    let keys = EmbeddingKeys::load(&store, &db, [EmbeddingChoice::AzureOpenai]).unwrap();
    assert!(!keys.has_azure_openai());
    assert!(keys.setup_for(EmbeddingChoice::AzureOpenai).unwrap().embedder.is_none());

    store.set_api_key(ModelProvider::AzureOpenai, KEY).unwrap();
    let mut settings = settings_for(&server, &["gpt-4o-prod"]);
    save(&db, &settings).unwrap();
    let keys = EmbeddingKeys::load(&store, &db, [EmbeddingChoice::AzureOpenai]).unwrap();
    assert!(!keys.has_azure_openai(), "no embedding deployment yet");

    settings.embedding_deployment = Some("embed-small".into());
    save(&db, &settings).unwrap();
    let keys = EmbeddingKeys::load(&store, &db, [EmbeddingChoice::AzureOpenai]).unwrap();
    assert!(keys.has_azure_openai());
    assert!(!format!("{keys:?}").contains(KEY));
    let embedder = keys.setup_for(EmbeddingChoice::AzureOpenai).unwrap().embedder.unwrap();
    let vectors = embedder.embed_documents(&["first".to_owned(), "second".to_owned()]).await.unwrap();
    assert_eq!(vectors.len(), 2);
    let request = server.requests_to("/openai/v1/embeddings").pop().unwrap();
    assert_eq!(request.path, "/openai/v1/embeddings");
    assert_eq!(request.header("api-key"), Some(KEY));
    assert_eq!(request.header("authorization"), None);
    assert_eq!(request.json()["model"], "embed-small");
}
