use serde_json::json;

use super::balance;
use super::*;
use crate::conversations::channels::fake_http::{FakeRequest, FakeResponse, FakeServer};
use crate::credentials::{self, CredentialStore, ModelChoice, ModelProvider};

const TOKEN: &str = "grt-test-token-0123456789abcdef";

fn sse(text: &str) -> FakeResponse {
    FakeResponse::bytes(
        200,
        "text/event-stream",
        format!("data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{text}\"}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n")
            .into_bytes(),
    )
}

fn no_env(_: &str) -> Option<String> {
    None
}

/// The fake router at the same address as a configured setting, with a token stored.
fn connect(server: &FakeServer, team_id: Option<&str>) -> (Database, CredentialStore) {
    connect_with(server, team_id, TOKEN)
}

fn connect_with(server: &FakeServer, team_id: Option<&str>, token: &str) -> (Database, CredentialStore) {
    let db = Database::open_in_memory().unwrap();
    db.set_setting(SETTING_ROUTER_URL, &format!("{}/v1", server.base_url)).unwrap();
    if let Some(team) = team_id {
        db.set_setting(SETTING_TEAM_ID, team).unwrap();
    }
    let store = CredentialStore::in_memory();
    store.set_api_key(ModelProvider::Graphrt, token).unwrap();
    (db, store)
}

async fn ask(db: &Database, store: &CredentialStore, request: ChatRequest) -> Result<String, LlmError> {
    let registry = credentials::build_model_registry(store, db).unwrap();
    let model = registry.get("graphrt").expect("graphrt is in the registry");
    graphrt_llm::collect(model.chat(request).await?, |_| {}).await.map(|answer| answer.text)
}

fn user_request() -> ChatRequest {
    ChatRequest::new(AUTO_MODEL, vec![graphrt_llm::Message::user("hi")])
}

fn tool_request() -> ChatRequest {
    let tool =
        serde_json::from_value(json!({ "name": "lookup", "description": "Look", "parameters": { "type": "object" } }))
            .unwrap();
    user_request().with_tools(vec![tool])
}

fn chat_requests(server: &FakeServer) -> Vec<FakeRequest> {
    server.requests_to("/chat/completions")
}

#[test]
fn the_router_address_comes_from_settings_then_the_environment_then_the_public_router() {
    let db = Database::open_in_memory().unwrap();
    let config = RouterConfig::load_with(&db, no_env).unwrap();
    assert_eq!(config, RouterConfig { base_url: DEFAULT_ROUTER_URL.into(), team_id: None, user_id: None });

    let from_env = |name: &str| match name {
        ENV_ROUTER_URL => Some("https://router.staging.test/v1/".to_owned()),
        ENV_TEAM_ID => Some(" ws_core ".to_owned()),
        ENV_USER_ID => Some("acct-7".to_owned()),
        _ => None,
    };
    let config = RouterConfig::load_with(&db, from_env).unwrap();
    assert_eq!(config.base_url, "https://router.staging.test/v1");
    assert_eq!((config.team_id.as_deref(), config.user_id.as_deref()), (Some("ws_core"), Some("acct-7")));

    db.set_setting(SETTING_ROUTER_URL, "https://own.test/v1").unwrap();
    db.set_setting(SETTING_TEAM_ID, "ws_other").unwrap();
    let config = RouterConfig::load_with(&db, from_env).unwrap();
    assert_eq!((config.base_url.as_str(), config.team_id.as_deref()), ("https://own.test/v1", Some("ws_other")));
}

#[test]
fn an_unsafe_address_or_team_id_is_refused() {
    for url in ["http://router.test/v1", "ftp://router.test", "router.test/v1", ""] {
        assert!(matches!(RouterConfig::new(url, None), Err(AppError::InvalidInput(_))), "{url:?} accepted");
    }
    assert!(RouterConfig::new("http://127.0.0.1:9/v1", None).is_ok(), "this computer is fine for tests");
    assert!(RouterConfig::new("https://r.test/v1", None).unwrap().with_user(Some("acct\r\nx: 1")).is_err());
    for team in ["ws core", "ws\r\nx-evil: 1", &"a".repeat(65)] {
        assert!(
            matches!(RouterConfig::new("https://r.test/v1", Some(team)), Err(AppError::InvalidInput(_))),
            "{team:?}"
        );
    }
}

#[test]
fn graphrt_credit_is_off_without_a_token() {
    let db = Database::open_in_memory().unwrap();
    let store = CredentialStore::in_memory();
    assert!(!credentials::is_provider_ready(&store, &db, ModelProvider::Graphrt).unwrap());
    let registry = credentials::build_model_registry(&store, &db).unwrap();
    assert!(registry.get("graphrt").is_err());
    let statuses = store.provider_statuses(&db).unwrap();
    let status = statuses.iter().find(|status| status.provider == ModelProvider::Graphrt).unwrap();
    assert!(!status.configured);
    // Even a router address and a team id do not turn it on.
    db.set_setting(SETTING_ROUTER_URL, "https://router.test/v1").unwrap();
    assert!(!credentials::is_provider_ready(&store, &db, ModelProvider::Graphrt).unwrap());
    assert!(credentials::build_model_registry(&store, &db).unwrap().get("graphrt").is_err());
}

#[test]
fn a_router_address_that_cannot_be_used_leaves_out_graphrt_credit_only() {
    let db = Database::open_in_memory().unwrap();
    db.set_setting(SETTING_ROUTER_URL, "http://insecure.test/v1").unwrap();
    let store = CredentialStore::in_memory();
    store.set_api_key(ModelProvider::Graphrt, TOKEN).unwrap();
    store.set_api_key(ModelProvider::Openai, "sk-test-openai-key-0123456789").unwrap();
    let registry = credentials::build_model_registry(&store, &db).unwrap();
    assert!(registry.get("graphrt").is_err());
    assert!(registry.get("openai").is_ok());
}

#[test]
fn credit_is_the_default_unless_a_key_was_chosen_on_purpose() {
    let db = Database::open_in_memory().unwrap();
    let store = CredentialStore::in_memory();
    store.set_api_key(ModelProvider::Openai, "sk-test-openai-key-0123456789").unwrap();
    // Only an own key: it is the default, as before.
    assert_eq!(credentials::default_model(&store, &db).unwrap().provider, ModelProvider::Openai);

    // Credit connected, nothing chosen: credit comes first.
    store.set_api_key(ModelProvider::Graphrt, TOKEN).unwrap();
    assert_eq!(
        credentials::default_model(&store, &db).unwrap(),
        ModelChoice { provider: ModelProvider::Graphrt, name: AUTO_MODEL.into() }
    );

    // The owner chose their own key as the default: it wins over credit.
    db.set_setting(credentials::SETTING_DEFAULT_PROVIDER, "openai").unwrap();
    db.set_setting(credentials::SETTING_DEFAULT_MODEL, "gpt-4o").unwrap();
    assert_eq!(
        credentials::default_model(&store, &db).unwrap(),
        ModelChoice { provider: ModelProvider::Openai, name: "gpt-4o".into() }
    );

    // The owner chose credit: it stays, and removing the token does not move to the key by itself
    // until the choice is no longer usable (then the next usable model takes over, as for any provider).
    db.set_setting(credentials::SETTING_DEFAULT_PROVIDER, "graphrt").unwrap();
    db.set_setting(credentials::SETTING_DEFAULT_MODEL, AUTO_MODEL).unwrap();
    assert_eq!(credentials::default_model(&store, &db).unwrap().provider, ModelProvider::Graphrt);
}

#[tokio::test]
async fn requests_carry_the_token_the_team_the_actor_and_the_task_hint() {
    let server = FakeServer::start(|_| sse("ok")).await;
    let (db, store) = connect(&server, Some("ws_core"));

    assert_eq!(with_actor("acct-42", ask(&db, &store, tool_request())).await.unwrap(), "ok");
    assert_eq!(ask(&db, &store, user_request()).await.unwrap(), "ok");

    let requests = chat_requests(&server);
    assert_eq!(requests.len(), 2);
    let tools = &requests[0];
    assert_eq!(tools.path, "/v1/chat/completions");
    assert_eq!(tools.header("authorization"), Some(format!("Bearer {TOKEN}").as_str()));
    assert_eq!(tools.header("x-graphrt-team"), Some("ws_core"));
    assert_eq!(tools.header("x-graphrt-actor"), Some("acct-42"));
    assert_eq!(tools.header("x-graphrt-user"), None, "a team request never also names a user");
    // The router serves no tool calls and reads no hint for them.
    assert_eq!(tools.header("x-graphrt-task"), None);
    assert_eq!(tools.header("x-graphrt-confirm"), None);
    assert_eq!(tools.json()["model"], AUTO_MODEL);

    // No actor outside `with_actor`, and a plain question carries no hint.
    let plain = &requests[1];
    assert_eq!(plain.header("x-graphrt-actor"), None);
    assert_eq!(plain.header("x-graphrt-task"), None);
}

#[tokio::test]
async fn a_structured_answer_is_an_extract_task() {
    let server = FakeServer::start(|_| sse("{}")).await;
    let (db, store) = connect(&server, None);
    ask(&db, &store, user_request().with_response_format(graphrt_llm::ResponseFormat::JsonObject)).await.unwrap();
    assert_eq!(chat_requests(&server)[0].header("x-graphrt-task"), Some("extract"));
}

#[tokio::test]
async fn without_a_team_the_personal_wallet_is_charged() {
    let server = FakeServer::start(|_| sse("ok")).await;
    let (db, store) = connect(&server, None);
    db.set_setting(SETTING_USER_ID, "acct-9").unwrap();
    ask(&db, &store, user_request()).await.unwrap();
    let request = &chat_requests(&server)[0];
    assert_eq!(request.header("x-graphrt-team"), None);
    assert_eq!(request.header("x-graphrt-user"), Some("acct-9"));
}

#[tokio::test]
async fn a_hostile_actor_cannot_add_headers() {
    let server = FakeServer::start(|_| sse("ok")).await;
    let (db, store) = connect(&server, None);
    with_actor("acct-1\r\nx-graphrt-team: ws_victim", ask(&db, &store, user_request())).await.unwrap();
    let request = &chat_requests(&server)[0];
    assert_eq!(request.header("x-graphrt-team"), None);
    assert_eq!(request.header("x-graphrt-actor"), Some("acct-1x-graphrt-team: ws_victim"));
}

#[tokio::test]
async fn a_confirmed_step_is_marked_once() {
    let server = FakeServer::start(|_| sse("ok")).await;
    // Its own token: the confirmation is kept per token, and tests run side by side.
    let token = "grt-confirm-test-token-0123456789";
    let (db, store) = connect_with(&server, None, token);
    confirm_next_request(token);
    ask(&db, &store, user_request()).await.unwrap();
    ask(&db, &store, user_request()).await.unwrap();
    let requests = chat_requests(&server);
    assert_eq!(requests[0].header("x-graphrt-confirm"), Some("true"));
    assert_eq!(requests[1].header("x-graphrt-confirm"), None);
}

/// A 402 as the router sends it (`docs/router-api.openapi.yaml`, `src/app.rs`): the code word is in
/// `error.code`, and the message is a fixed sentence that does not repeat it.
fn router_402(code: &str, message: &str) -> FakeResponse {
    FakeResponse::json(
        402,
        &json!({"error": {"message": message, "type": "billing_error", "code": code, "resumable": code == "insufficient_credit",
                          "requested_micro": 4_000_000_000_i64, "available_micro": 1_200_000_000_i64}}),
    )
}

#[tokio::test]
async fn the_router_saying_402_is_a_refusal_the_person_decides_on() {
    let server = FakeServer::start(|request| match request.json()["messages"][0]["content"].as_str() {
        Some("confirm") => router_402(
            "confirm_required",
            "this request could use a large part of your balance; send it again with x-graphrt-confirm: true to go ahead",
        ),
        Some("trial") => router_402(
            "trial_hold_limit_exceeded",
            "this request is larger than the per request limit of the free credit; shorten the input, pick a smaller model or top up",
        ),
        _ => router_402("insufficient_credit", "not enough credit for this request"),
    })
    .await;
    let (db, store) = connect(&server, None);
    let say = |text: &str| ChatRequest::new(AUTO_MODEL, vec![graphrt_llm::Message::user(text)]);

    let error = ask(&db, &store, say("plain")).await.unwrap_err();
    assert!(matches!(error, LlmError::BadRequest(_)), "a 402 reaches the app as a bad request: {error:?}");
    let refusal = CreditRefusal::from_llm_error(&error).expect("a refusal");
    assert_eq!(refusal.kind, RefusalKind::InsufficientCredit);
    assert_eq!(refusal.detail, "not enough credit for this request");

    let error = ask(&db, &store, say("confirm")).await.unwrap_err();
    assert_eq!(CreditRefusal::from_llm_error(&error).unwrap().kind, RefusalKind::ConfirmRequired);

    // The free credit's per request limit is a "not enough" too: top up or use your own key.
    let error = ask(&db, &store, say("trial")).await.unwrap_err();
    assert_eq!(CreditRefusal::from_llm_error(&error).unwrap().kind, RefusalKind::InsufficientCredit);
}

#[test]
fn only_the_two_router_codes_are_refusals() {
    assert!(CreditRefusal::from_llm_error(&LlmError::BadRequest("unknown model".into())).is_none());
    assert!(CreditRefusal::from_llm_error(&LlmError::RateLimit {
        message: "insufficient_credit".into(),
        retry_after_ms: None
    })
    .is_none());
    // Router errors that are not about credit are not refusals either.
    for message in ["tool calling is not supported yet", "the model does not exist or is not served by this router"] {
        assert!(CreditRefusal::from_message(message).is_none(), "{message}");
    }
    // A router that starts its message with the code word is understood too.
    assert_eq!(
        CreditRefusal::from_message("insufficient_credit: balance Rp 1.200").unwrap().kind,
        RefusalKind::InsufficientCredit
    );
    let long = format!("insufficient_credit {}", "x".repeat(2000));
    assert_eq!(CreditRefusal::from_message(&long).unwrap().detail.chars().count(), 500);
}

#[test]
fn a_refusal_reaches_the_screens_with_its_reason_in_plain_words() {
    let error = AppError::CreditRefused(CreditRefusal::from_message("insufficient_credit: balance Rp 0").unwrap());
    let sent = serde_json::to_value(&error).unwrap();
    assert_eq!(sent["code"], "credit_required");
    assert_eq!(sent["details"]["reason"], "insufficient_credit");
    assert!(sent["details"]["detail"].as_str().unwrap().contains("Rp 0"));
    let message = sent["message"].as_str().unwrap();
    assert!(message.contains("Top up") && message.contains("own AI key"), "{message}");
    assert!(!message.contains("insufficient_credit"), "the headline has no code word: {message}");
    let confirm = AppError::CreditRefused(CreditRefusal::from_message("confirm_required").unwrap());
    assert_eq!(serde_json::to_value(&confirm).unwrap()["details"]["reason"], "confirm_required");
}

#[test]
fn the_balance_is_the_teams_in_studio_and_the_persons_otherwise() {
    let body = json!({"wallets": [
        {"owner_kind": "user", "owner_ref": "acct-1", "balance_micro": 20_000_000_000_i64, "low_balance": false},
        {"owner_kind": "team", "owner_ref": "ws_core", "balance_micro": 1_999_999, "low_balance": true,
         "top_up_url": "https://billing.graphrt.com/top-up?team=ws_core"},
    ]});
    let personal = balance::parse(&body, None).unwrap();
    assert_eq!(
        personal,
        balance::CreditBalance { credits: 20_000, low: false, top_up_url: None, is_team_wallet: false }
    );
    let team = balance::parse(&body, Some("ws_core")).unwrap();
    assert_eq!((team.credits, team.low, team.is_team_wallet), (1, true, true));
    assert_eq!(team.top_up_url.as_deref(), Some("https://billing.graphrt.com/top-up?team=ws_core"));
    assert!(balance::parse(&body, Some("ws_other")).is_none());
    // A top up page that is not https is never handed to the screens.
    let plain = json!({"wallets": [{"owner_kind": "user", "balance_micro": 0, "top_up_url": "http://evil.test"}]});
    assert_eq!(balance::parse(&plain, None).unwrap().top_up_url, None);
    // Negative balances (a small overdraft) round down, never up.
    let overdrawn = json!({"wallets": [{"owner_kind": "user", "balance_micro": -1}]});
    assert_eq!(balance::parse(&overdrawn, None).unwrap().credits, -1);
}

/// The router as published: `/v1/chat/completions` and `/healthz` only; the token is checked before
/// the body, and an empty body is `400 invalid_body`.
fn router_without_wallets(request: &FakeRequest) -> FakeResponse {
    if request.header("authorization") != Some(format!("Bearer {TOKEN}").as_str()) {
        return FakeResponse::json(
            401,
            &json!({"error": {"message": "missing or invalid router token", "type": "authentication_error", "code": "invalid_token"}}),
        );
    }
    if request.path.ends_with("/chat/completions") {
        return FakeResponse::json(
            400,
            &json!({"error": {"message": "the request body is not valid", "type": "invalid_request_error", "code": "invalid_body"}}),
        );
    }
    FakeResponse::json(404, &json!({"error": {"message": "not found"}}))
}

#[tokio::test]
async fn the_token_is_checked_without_a_model_call_and_a_missing_wallet_call_is_no_error() {
    let server = FakeServer::start(router_without_wallets).await;
    let config = RouterConfig::new(&format!("{}/v1", server.base_url), None).unwrap();
    balance::verify_token(&config, TOKEN).await.unwrap();
    assert!(matches!(balance::verify_token(&config, "wrong").await, Err(AppError::Credentials(_))));
    // The check sends an empty body: the router cannot answer it with a completion.
    let sent = chat_requests(&server);
    assert!(sent.iter().all(|request| request.body_text() == "{}"));
    // No wallet call on this router: "no balance to show", not a failure.
    assert_eq!(balance::fetch(&config, TOKEN).await.unwrap(), None);
    assert!(matches!(balance::fetch(&config, "wrong").await, Err(AppError::Credentials(_))));
}

#[tokio::test]
async fn the_balance_is_read_with_the_token_when_the_router_offers_a_wallet_list() {
    let server = FakeServer::start(|request| {
        if request.header("authorization") != Some(format!("Bearer {TOKEN}").as_str()) {
            return FakeResponse::json(401, &json!({"error": {"message": "bad token"}}));
        }
        FakeResponse::json(200, &json!({"wallets": [{"owner_kind": "user", "balance_micro": 12_500_000_000_i64}]}))
    })
    .await;
    let config = RouterConfig::new(&format!("{}/v1", server.base_url), None).unwrap();
    assert_eq!(balance::fetch(&config, TOKEN).await.unwrap().unwrap().credits, 12_500);
    assert_eq!(server.requests_to("/me/wallets").len(), 1);
    assert!(matches!(balance::fetch(&config, "wrong").await, Err(AppError::Credentials(_))));

    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let gone = RouterConfig::new(&format!("http://127.0.0.1:{closed}/v1"), None).unwrap();
    let AppError::Model(message) = balance::fetch(&gone, TOKEN).await.unwrap_err() else { panic!("a model error") };
    assert!(message.contains("could not reach"), "{message}");
    assert!(matches!(balance::verify_token(&gone, TOKEN).await, Err(AppError::Model(_))));
}

#[test]
fn debug_output_never_shows_the_token() {
    let source = RouterHeaders { token: TOKEN.into(), team_id: Some("ws_core".into()), user_id: None };
    assert!(!format!("{source:?}").contains(TOKEN));
}
