use serde_json::json;

use super::balance;
use super::topup::{self, Created, TopUpOutcome};
use super::*;
use crate::conversations::channels::fake_http::{FakeRequest, FakeResponse, FakeServer};
use crate::credentials::{self, CredentialStore, ModelChoice, ModelProvider};

const TOKEN: &str = "grt-test-token-0123456789abcdef";
const ACCOUNT_TOKEN: &str = "gca1.eyJhIjoiYWNjdC0xIn0.mac0123456789";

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
    // Tool calls are served like any request; they carry no routing hint.
    assert_eq!(tools.header("x-graphrt-task"), None);
    assert_eq!(tools.header("x-graphrt-confirm"), None);
    assert_eq!(tools.json()["model"], AUTO_MODEL);

    // No actor outside `with_actor`, and a plain question carries no hint.
    let plain = &requests[1];
    assert_eq!(plain.header("x-graphrt-actor"), None);
    assert_eq!(plain.header("x-graphrt-task"), None);
}

/// Work a member's request leaves running in the background (a run, a chain, a check) names that member, and
/// background work nobody asked for (a schedule tick) names no one: it is never given another member.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_spawned_for_a_members_request_names_that_member_and_a_background_task_no_one() {
    let server = FakeServer::start(|_| sse("ok")).await;
    let (db, store) = connect(&server, Some("ws_core"));
    let (db, store) = (Arc::new(db), Arc::new(store));
    let spawn_ask = || {
        let (db, store) = (db.clone(), store.clone());
        crate::host::spawn(async move { ask(&db, &store, user_request()).await })
    };
    // Each task is awaited after its scope has ended: it runs on its own, like the run of a Test.
    let mut tasks = with_actor("acct-42", async { vec![spawn_ask()] }).await;
    tasks.extend(with_actor("acct-7", async { vec![spawn_ask()] }).await);
    tasks.push(spawn_ask());
    // A task spawned inside the spawned task keeps the member too (a chain started when a run ends).
    let nested = with_actor("acct-42", async {
        let (db, store) = (db.clone(), store.clone());
        vec![crate::host::spawn(async move {
            crate::host::spawn(async move { ask(&db, &store, user_request()).await })
                .await
                .unwrap_or_else(|error| Err(LlmError::Network(error.to_string())))
        })]
    })
    .await;
    tasks.extend(nested);
    for task in tasks {
        assert_eq!(task.await.unwrap().unwrap(), "ok");
    }

    let mut actors: Vec<Option<String>> =
        chat_requests(&server).iter().map(|request| request.header("x-graphrt-actor").map(str::to_owned)).collect();
    actors.sort();
    assert_eq!(actors, vec![None, Some("acct-42".to_owned()), Some("acct-42".to_owned()), Some("acct-7".to_owned())]);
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
    let (db, store) = connect(&server, Some("ws_core"));
    with_actor("acct-1\r\nx-graphrt-team: ws_victim", ask(&db, &store, user_request())).await.unwrap();
    let request = &chat_requests(&server)[0];
    assert_eq!(request.header("x-graphrt-team"), Some("ws_core"));
    assert_eq!(request.header("x-graphrt-actor"), Some("acct-1x-graphrt-team: ws_victim"));
}

#[tokio::test]
async fn a_confirmed_step_is_marked_once_and_only_for_the_member_who_confirmed() {
    let server = FakeServer::start(|_| sse("ok")).await;
    // Its own token: the confirmation is kept per token and member, and tests run side by side.
    let token = "grt-confirm-test-token-0123456789";
    let (db, store) = connect_with(&server, None, token);
    // Without a router token the word `true` goes (older routers); the member is the actor in scope.
    with_actor("acct-1", async { confirm_next_request(token, None) }).await;
    with_actor("acct-2", ask(&db, &store, user_request())).await.unwrap();
    with_actor("acct-1", ask(&db, &store, user_request())).await.unwrap();
    with_actor("acct-1", ask(&db, &store, user_request())).await.unwrap();
    // With the router's one time confirm_token it goes back as it came.
    with_actor("acct-3", async { confirm_next_request(token, Some("cft1.abc.def")) }).await;
    with_actor("acct-3", ask(&db, &store, user_request())).await.unwrap();
    let confirms: Vec<Option<String>> =
        chat_requests(&server).iter().map(|request| request.header("x-graphrt-confirm").map(str::to_owned)).collect();
    assert_eq!(confirms, [None, Some("true".into()), None, Some("cft1.abc.def".into())]);
}

/// A 402 as the router sends it (its `docs/errors.md`): the message starts with the code word.
fn router_402(code: &str, message: &str, extra: serde_json::Value) -> FakeResponse {
    let mut error = json!({"message": format!("{code}: {message}"), "type": "billing_error", "code": code});
    error.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    FakeResponse::json(402, &json!({ "error": error }))
}

#[tokio::test]
async fn the_router_saying_402_is_a_refusal_the_person_decides_on() {
    let server = FakeServer::start(|request| match request.json()["messages"][0]["content"].as_str() {
        Some("confirm") => router_402(
            "confirm_required",
            "this request could use a large part of your balance; send the same request again with x-graphrt-confirm set to the confirm_token to go ahead",
            json!({"estimate_micro": 5_000, "balance_micro": 10_000, "threshold_pct": 25, "confirm_token": "cft1.abc.def"}),
        ),
        Some("trial") => router_402(
            "trial_hold_limit_exceeded",
            "this request is larger than the per request limit of the free credit; top up to lift it",
            json!({"resumable": false}),
        ),
        Some("cap") => router_402("member_cap_exceeded", "your monthly limit for this team is reached", json!({"resumable": false})),
        _ => router_402("insufficient_credit", "not enough credit for this request", json!({"resumable": true})),
    })
    .await;
    let (db, store) = connect(&server, None);
    let say = |text: &str| ChatRequest::new(AUTO_MODEL, vec![graphrt_llm::Message::user(text)]);
    let refusal_of = |text: &'static str| {
        let (db, store, say) = (&db, &store, say(text));
        async move {
            let error = ask(db, store, say).await.unwrap_err();
            assert!(matches!(error, LlmError::PaymentRequired(_)), "a 402 reaches the app as a refusal: {error:?}");
            CreditRefusal::from_llm_error(&error).expect("a refusal")
        }
    };

    let plain = refusal_of("plain").await;
    assert_eq!(plain.kind, RefusalKind::InsufficientCredit);
    assert_eq!(plain.detail, "insufficient_credit: not enough credit for this request");
    assert_eq!(refusal_of("confirm").await.kind, RefusalKind::ConfirmRequired);
    // The free credit's per request limit is a "not enough" too: top up or use your own key.
    assert_eq!(refusal_of("trial").await.kind, RefusalKind::InsufficientCredit);
    // A member's cap is the team owner's call: topping up does not help.
    assert_eq!(refusal_of("cap").await.kind, RefusalKind::MemberCapExceeded);
}

#[test]
fn every_error_variant_a_402_has_been_mapped_to_is_a_refusal() {
    let message = "member_cap_exceeded: your monthly limit for this team is reached";
    for error in [
        LlmError::PaymentRequired(message.into()),
        LlmError::Quota(message.into()),
        LlmError::BadRequest(message.into()),
    ] {
        let refusal = CreditRefusal::from_llm_error(&error).expect("a refusal");
        assert_eq!(refusal.kind, RefusalKind::MemberCapExceeded, "{error:?}");
        assert_eq!(refusal.detail, message);
    }
    assert!(CreditRefusal::from_llm_error(&LlmError::PaymentRequired("something_else: x".into())).is_none());
}

#[test]
fn only_the_credit_code_words_are_refusals() {
    assert!(CreditRefusal::from_llm_error(&LlmError::BadRequest("unknown model".into())).is_none());
    assert!(CreditRefusal::from_llm_error(&LlmError::RateLimit {
        message: "insufficient_credit: x".into(),
        retry_after_ms: None
    })
    .is_none());
    // The code word decides, not the prose: other router errors, even with similar words, are not refusals.
    for message in [
        "model_not_available: the model is not available with credit",
        "invalid_tools: not enough credit in the tools",
        "billing_unavailable: the credit service is not available right now",
        "not enough credit for this request",
    ] {
        assert!(CreditRefusal::from_message(message).is_none(), "{message}");
    }
    assert_eq!(
        CreditRefusal::from_message("insufficient_credit: balance Rp 1.200").unwrap().kind,
        RefusalKind::InsufficientCredit
    );
    let long = format!("insufficient_credit: {}", "x".repeat(2000));
    assert_eq!(CreditRefusal::from_message(&long).unwrap().detail.chars().count(), 500);
    // A confirm_token in the message is kept for the confirmation.
    let confirm = CreditRefusal::from_message("confirm_required: go on? confirm_token=cft1.abc-def_9=").unwrap();
    assert_eq!(confirm.confirm_token.as_deref(), Some("cft1.abc-def_9="));
    assert_eq!(CreditRefusal::from_message("confirm_required: go on?").unwrap().confirm_token, None);
    // Only a confirmation has one.
    assert_eq!(CreditRefusal::from_message("insufficient_credit: x confirm_token=abc").unwrap().confirm_token, None);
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
    let cap = AppError::CreditRefused(CreditRefusal::from_message("member_cap_exceeded: limit").unwrap());
    let sent = serde_json::to_value(&cap).unwrap();
    assert_eq!(sent["details"]["reason"], "member_cap_exceeded");
    assert!(sent["message"].as_str().unwrap().contains("monthly limit"));
}

fn wallets_body() -> serde_json::Value {
    json!({
        "account_id": "acct-1",
        "personal": {"wallet_id": "w1", "available_micro": 20_000_000_000_i64, "paid_micro": 0, "trial_micro": 20_000_000_000_i64,
                     "held_micro": 0, "trial": {"status": "active", "expires_at": "2027-01-01T00:00:00Z"}},
        "team": {"team_id": "ws_core", "role": "operator", "can_use": true, "can_top_up": false,
                 "wallet": {"wallet_id": "w2", "available_micro": 1_999_999, "paid_micro": 1_999_999, "trial_micro": 0,
                            "held_micro": 0, "low_balance": true}},
    })
}

#[test]
fn the_balance_is_the_teams_in_studio_and_the_persons_otherwise() {
    let body = wallets_body();
    let personal = balance::parse(&body, None).unwrap();
    assert_eq!(
        personal,
        balance::CreditBalance {
            credits: 20_000,
            low: false,
            can_top_up: true,
            is_team_wallet: false,
            can_use: true,
            trial_status: Some("active".into()),
        }
    );
    // An operator of the team spends its credit but only owners top up.
    let team = balance::parse(&body, Some("ws_core")).unwrap();
    assert_eq!((team.credits, team.low, team.is_team_wallet, team.can_use), (1, true, true, true));
    assert!(!team.can_top_up);
    assert!(balance::parse(&body, Some("ws_other")).is_none());
    // A viewer sees the team balance but cannot use it: no "low" warning for them.
    let mut viewer = wallets_body();
    viewer["team"]["role"] = json!("viewer");
    viewer["team"]["can_use"] = json!(false);
    let seen = balance::parse(&viewer, Some("ws_core")).unwrap();
    assert_eq!((seen.can_use, seen.low), (false, false));
    // A personal wallet under 2.000 credits counts as low; the free credit's state is passed on.
    let mut small = wallets_body();
    small["personal"]["available_micro"] = json!(1_500_000_000_i64);
    small["personal"]["trial"]["status"] = json!("used_up");
    let small = balance::parse(&small, None).unwrap();
    assert_eq!((small.credits, small.low, small.trial_status.as_deref()), (1_500, true, Some("used_up")));
    // Negative balances (a small overdraft) round down, never up.
    let overdrawn = json!({"personal": {"available_micro": -1}});
    assert_eq!(balance::parse(&overdrawn, None).unwrap().credits, -1);
}

#[tokio::test]
async fn the_wallet_call_checks_the_token_and_sends_the_owner_headers_of_its_kind() {
    let service = "svc-token-0123456789abcdef0123";
    let server = FakeServer::start(move |request| {
        let accepted = [TOKEN, service, ACCOUNT_TOKEN].map(|token| format!("Bearer {token}"));
        if !accepted.iter().any(|ok| request.header("authorization") == Some(ok.as_str())) {
            return FakeResponse::json(
                401,
                &json!({"error": {"message": "invalid_token: missing or invalid router token", "type": "authentication_error", "code": "invalid_token"}}),
            );
        }
        if request.header("authorization") == Some(format!("Bearer {service}").as_str())
            && request.header("x-graphrt-team").is_none()
            && request.header("x-graphrt-user").is_none()
        {
            return FakeResponse::json(
                400,
                &json!({"error": {"message": "owner_required: send x-graphrt-user or x-graphrt-team", "type": "invalid_request_error", "code": "owner_required"}}),
            );
        }
        FakeResponse::json(200, &wallets_body())
    })
    .await;
    let url = format!("{}/v1", server.base_url);
    // A person's own (account) token: only the team is named; no account, no actor.
    let config = RouterConfig::new(&url, Some("ws_core")).unwrap().with_user(Some("acct-1")).unwrap();
    assert_eq!(balance::fetch(&config, ACCOUNT_TOKEN).await.unwrap().credits, 1);
    // A service token names the team, or the account of a personal wallet.
    let personal = RouterConfig::new(&url, None).unwrap().with_user(Some("acct-1")).unwrap();
    assert_eq!(balance::fetch(&personal, service).await.unwrap().credits, 20_000);
    let sent = server.requests_to("/v1/wallet");
    assert_eq!(sent.len(), 2);
    assert_eq!((sent[0].header("x-graphrt-team"), sent[0].header("x-graphrt-user")), (Some("ws_core"), None));
    assert_eq!((sent[1].header("x-graphrt-team"), sent[1].header("x-graphrt-user")), (None, Some("acct-1")));
    // A wrong token is told so; a service token with no owner is a plain failure.
    assert!(matches!(balance::fetch(&personal, "wrong").await, Err(AppError::Credentials(_))));
    let nobody = RouterConfig::new(&url, None).unwrap();
    assert!(matches!(balance::fetch(&nobody, service).await, Err(AppError::Model(_))));

    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let gone = RouterConfig::new(&format!("http://127.0.0.1:{closed}/v1"), None).unwrap();
    let AppError::Model(message) = balance::fetch(&gone, TOKEN).await.unwrap_err() else { panic!("a model error") };
    assert!(message.contains("could not reach"), "{message}");
}

#[tokio::test]
async fn an_account_token_names_only_the_team_in_a_model_request() {
    let server = FakeServer::start(|_| sse("ok")).await;
    let (db, store) = connect_with(&server, Some("ws_core"), ACCOUNT_TOKEN);
    db.set_setting(SETTING_USER_ID, "acct-1").unwrap();
    with_actor("acct-1", ask(&db, &store, user_request())).await.unwrap();
    let request = &chat_requests(&server)[0];
    assert_eq!(request.header("x-graphrt-team"), Some("ws_core"));
    assert_eq!((request.header("x-graphrt-actor"), request.header("x-graphrt-user")), (None, None));
}

/// A tool call with an id the router made for Gemini (`gm_<uuid>.<signature>`) goes back unchanged
/// with its result, and the request carries the tools as OpenAI clients send them.
#[tokio::test]
async fn tool_calls_work_and_a_gemini_call_id_comes_back_whole() {
    const CALL_ID: &str = "gm_5f0c1c1e-9d3b-4c1a-8f55-0123456789ab.CiQBsignatureBase64==";
    let server = FakeServer::start(|request| {
        let has_result = request.json()["messages"].as_array().is_some_and(|messages| messages.iter().any(|m| m["role"] == "tool"));
        if has_result {
            return sse("done");
        }
        FakeResponse::bytes(
            200,
            "text/event-stream",
            format!(
                "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"{CALL_ID}\",\"type\":\"function\",\"function\":{{\"name\":\"lookup\",\"arguments\":\"{{}}\"}}}}]}},\"finish_reason\":null}}]}}\n\ndata: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"tool_calls\"}}]}}\n\ndata: [DONE]\n\n"
            )
            .into_bytes(),
        )
    })
    .await;
    let (db, store) = connect(&server, None);
    let registry = credentials::build_model_registry(&store, &db).unwrap();
    let model = registry.get("graphrt").unwrap();
    let first = graphrt_llm::collect(model.chat(tool_request()).await.unwrap(), |_| {}).await.unwrap();
    assert_eq!(first.tool_calls.len(), 1);
    assert_eq!(first.tool_calls[0].id, CALL_ID);

    let mut messages = vec![graphrt_llm::Message::user("hi"), first.to_message()];
    messages.push(graphrt_llm::Message::tool(first.tool_calls[0].id.clone(), "{\"ok\":true}"));
    let second = ChatRequest::new(AUTO_MODEL, messages);
    let answer = graphrt_llm::collect(model.chat(second).await.unwrap(), |_| {}).await.unwrap();
    assert_eq!(answer.text, "done");

    let requests = chat_requests(&server);
    let tools = requests[0].json();
    assert_eq!(tools["tools"][0]["type"], "function");
    assert_eq!(tools["tools"][0]["function"]["name"], "lookup");
    let back = requests[1].json();
    let messages = back["messages"].as_array().unwrap();
    let call = messages.iter().find_map(|m| m["tool_calls"].get(0)).expect("the call is in the history");
    assert_eq!(call["id"], CALL_ID);
    let result = messages.iter().find(|m| m["role"] == "tool").expect("the tool result");
    assert_eq!(result["tool_call_id"], CALL_ID);
}

#[test]
fn debug_output_never_shows_the_token() {
    let source = RouterHeaders { token: TOKEN.into(), team_id: Some("ws_core".into()), user_id: None };
    assert!(!format!("{source:?}").contains(TOKEN));
}

/// The whole confirmation, as the router will do it: the 402 message ends with the token, the app reads
/// it, the member says yes, and the same request goes again with the token in `x-graphrt-confirm`.
#[tokio::test]
async fn a_confirmation_goes_back_with_the_token_the_router_put_at_the_end_of_its_message() {
    let server = FakeServer::start(|request| match request.header("x-graphrt-confirm") {
        Some("cft1.mock.sig") => sse("done"),
        _ => router_402(
            "confirm_required",
            "this request could use a large part of your balance; send the same request again with x-graphrt-confirm set to the confirm_token confirm_token=cft1.mock.sig",
            json!({"confirm_token": "cft1.mock.sig"}),
        ),
    })
    .await;
    let token = "grt-confirm-flow-token-0123456789";
    let (db, store) = connect_with(&server, Some("ws_core"), token);
    let error = with_actor("acct-1", ask(&db, &store, user_request())).await.unwrap_err();
    let refusal = CreditRefusal::from_llm_error(&error).unwrap();
    assert_eq!((refusal.kind, refusal.confirm_token.as_deref()), (RefusalKind::ConfirmRequired, Some("cft1.mock.sig")));
    with_actor("acct-1", async { confirm_next_request(token, refusal.confirm_token.as_deref()) }).await;
    assert_eq!(with_actor("acct-1", ask(&db, &store, user_request())).await.unwrap(), "done");
    let sent = chat_requests(&server);
    assert_eq!(sent[1].header("x-graphrt-confirm"), Some("cft1.mock.sig"));
}

/// All calls of one build are one conversation for the router (`x-graphrt-session`), a second build
/// is another one, and a call outside any build names none. The tier is never pinned from here.
#[tokio::test]
async fn the_calls_of_one_build_share_a_session_and_no_tier_is_pinned() {
    let server = FakeServer::start(|_| sse("done")).await;
    let (db, store) = connect_with(&server, None, "grt-session-token-0123456789abcdef");
    let model =
        credentials::build_model_registry(&store, &db).unwrap().get("graphrt").expect("graphrt is in the registry");
    let first = SessionModel::new_conversation(model.clone());
    let second = SessionModel::new_conversation(model.clone());
    for chat_model in [&first, &first, &second, &model] {
        graphrt_llm::collect(chat_model.chat(user_request()).await.unwrap(), |_| {}).await.unwrap();
    }
    let sent = chat_requests(&server);
    let session = |index: usize| sent[index].header("x-graphrt-session").map(str::to_owned);
    assert!(session(0).is_some());
    assert_eq!(session(0), session(1));
    assert!(session(2).is_some());
    assert_ne!(session(0), session(2));
    assert_eq!(session(3), None);
    // The build is also the run the router confirms an expensive step for, once: the same id.
    let run = |index: usize| sent[index].header("x-graphrt-run-id").map(str::to_owned);
    assert_eq!(run(0), session(0));
    assert_eq!(run(1), session(1));
    assert_eq!(run(2), session(2));
    assert_ne!(run(0), run(2));
    assert_eq!(run(3), None, "a call outside a build names no run");
    assert!(sent.iter().all(|request| request.header("x-graphrt-pin-tier").is_none()));
}

/// The usage chunk of the router for an Anthropic answer (round 17: 4 new tokens, 32,196 read from the cache, 6,430
/// written, which the client showed as 0 and 0 before graphrt #334): the builder's log line carries both.
#[tokio::test]
async fn the_cache_reads_and_writes_of_the_routers_usage_chunk_reach_the_log_line() {
    let server = FakeServer::start(|_| {
        FakeResponse::bytes(
            200,
            "text/event-stream",
            concat!(
                "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n",
                "data: {\"choices\":[],\"x_graphrt\":{\"tier\":\"pro\",\"served_model\":\"claude-opus-5-5\"},",
                "\"usage\":{\"prompt_tokens\":38630,\"completion_tokens\":6877,\"total_tokens\":45507,",
                "\"prompt_tokens_details\":{\"cached_tokens\":32196,\"cache_write_tokens\":6430},",
                "\"cache_write_tokens\":6430}}\n\ndata: [DONE]\n\n"
            )
            .as_bytes()
            .to_vec(),
        )
    })
    .await;
    let (db, store) = connect_with(&server, None, "grt-cache-token-0123456789abcdef");
    let registry = credentials::build_model_registry(&store, &db).unwrap();
    let model = registry.get("graphrt").expect("graphrt is in the registry");
    let response = graphrt_llm::collect(model.chat(user_request()).await.unwrap(), |_| {}).await.unwrap();

    assert_eq!((response.usage.cache_read_tokens, response.usage.cache_write_tokens), (32_196, 6_430));
    let line = crate::agent_builder::served_log_line(&response);
    assert!(line.contains("32196 cache read") && line.contains("6430 cache write"), "{line}");
    assert!(line.contains("tier pro") && line.contains("claude-opus-5-5"), "{line}");
}

/// `x-graphrt-fit-output: balance` goes only with the calls made inside `with_fit_output` (a small repair), never
/// with a call outside it (a first draft), and a call after one of them does not inherit it.
#[tokio::test]
async fn the_output_is_fitted_to_the_balance_only_inside_with_fit_output() {
    let server = FakeServer::start(|_| sse("done")).await;
    let (db, store) = connect_with(&server, None, "grt-fit-token-0123456789abcdef");
    let model =
        credentials::build_model_registry(&store, &db).unwrap().get("graphrt").expect("graphrt is in the registry");
    let chat = |model: Arc<dyn ChatModel>| async move {
        graphrt_llm::collect(model.chat(user_request()).await.unwrap(), |_| {}).await.unwrap();
    };
    chat(model.clone()).await;
    with_fit_output(chat(SessionModel::new_conversation(model.clone()))).await;
    chat(SessionModel::new_conversation(model.clone())).await;
    let sent = chat_requests(&server);
    let fit = |index: usize| sent[index].header("x-graphrt-fit-output").map(str::to_owned);
    assert_eq!((fit(0), fit(1), fit(2)), (None, Some("balance".to_owned()), None));
    assert!(sent.iter().all(|request| request.header("x-graphrt-pin-tier").is_none()));
}

/// `x-graphrt-pin-tier` goes only with the calls made inside `with_pinned_tier` (a repair), and not with the
/// calls before or after them (the first draft stays free).
#[tokio::test]
async fn the_tier_is_pinned_only_inside_with_pinned_tier() {
    let server = FakeServer::start(|_| sse("done")).await;
    let (db, store) = connect_with(&server, None, "grt-pin-token-0123456789abcdef");
    let model =
        credentials::build_model_registry(&store, &db).unwrap().get("graphrt").expect("graphrt is in the registry");
    let chat = |model: Arc<dyn ChatModel>| async move {
        graphrt_llm::collect(model.chat(user_request()).await.unwrap(), |_| {}).await.unwrap();
    };
    chat(model.clone()).await;
    with_pinned_tier("standard", chat(model.clone())).await;
    chat(model.clone()).await;
    let sent = chat_requests(&server);
    let pin = |index: usize| sent[index].header("x-graphrt-pin-tier").map(str::to_owned);
    assert_eq!((pin(0), pin(1), pin(2)), (None, Some("standard".to_owned()), None));
}

// ---- Signing in with the Graphrt account ----

/// Hands out a new access token each time, like collab does after a refresh; can be made to fail.
#[derive(Debug, Default)]
struct FakeAccount {
    issued: std::sync::atomic::AtomicUsize,
    ended: std::sync::atomic::AtomicBool,
}

impl account::AccountTokens for FakeAccount {
    fn access(&self) -> BoxFuture<'_, AppResult<String>> {
        Box::pin(async move {
            if self.ended.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(AppError::Credentials("the sign in on the team server ended: sign in again".into()));
            }
            let number = self.issued.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            Ok(format!("gca1.account-token-{number}.sig"))
        })
    }
}

#[tokio::test]
async fn a_signed_in_account_sends_a_fresh_token_with_every_request_and_says_when_the_sign_in_ended() {
    let account = Arc::new(FakeAccount::default());
    account::register_account_tokens(account.clone());
    let server = FakeServer::start(|request| {
        if request.path.ends_with("/wallet") {
            FakeResponse::json(200, &wallets_body())
        } else {
            sse("ok")
        }
    })
    .await;
    // The entry holds only the marker, never a token.
    let (db, store) = connect_with(&server, None, account::SIGNED_IN_MARKER);
    assert!(credentials::is_provider_ready(&store, &db, ModelProvider::Graphrt).unwrap());
    ask(&db, &store, user_request()).await.unwrap();
    ask(&db, &store, user_request()).await.unwrap();
    let sent = chat_requests(&server);
    let tokens: Vec<_> = sent.iter().map(|request| request.header("authorization").unwrap().to_owned()).collect();
    assert_eq!(tokens, ["Bearer gca1.account-token-1.sig", "Bearer gca1.account-token-2.sig"]);
    // An account token names no account and no actor, whatever is configured.
    assert!(sent.iter().all(|request| request.header("x-graphrt-user").is_none()));

    // The balance check uses the account too.
    let config = RouterConfig::load(&db).unwrap();
    assert_eq!(balance::fetch(&config, account::SIGNED_IN_MARKER).await.unwrap().credits, 20_000);
    let wallet = server.requests_to("/v1/wallet");
    assert_eq!(wallet[0].header("authorization"), Some("Bearer gca1.account-token-3.sig"));

    // A confirmation waits under the marker, so the next request carries it whatever the token is.
    confirm_next_request(account::SIGNED_IN_MARKER, Some("ct-1"));
    ask(&db, &store, user_request()).await.unwrap();
    assert_eq!(chat_requests(&server)[2].header("x-graphrt-confirm"), Some("ct-1"));

    // The sign in ended: the person is told to sign in again, in words, not a raw token error.
    account.ended.store(true, std::sync::atomic::Ordering::SeqCst);
    let AppError::Credentials(message) = balance::fetch(&config, account::SIGNED_IN_MARKER).await.unwrap_err() else {
        panic!("a credentials error")
    };
    assert_eq!(message, account::SIGN_IN_AGAIN);
    assert!(!message.contains("team server"));
    let error = ask(&db, &store, user_request()).await.unwrap_err();
    assert!(matches!(&error, LlmError::Auth(text) if text == account::SIGN_IN_AGAIN), "{error:?}");
    assert_eq!(chat_requests(&server).len(), 3, "no request leaves without a token");
}

#[tokio::test]
async fn a_pasted_token_is_used_as_it_is_and_the_marker_needs_an_account() {
    assert_eq!(account::resolve_with(TOKEN, None).await.unwrap(), TOKEN);
    let error = account::resolve_with(account::SIGNED_IN_MARKER, None).await.unwrap_err();
    assert!(matches!(error, AppError::Credentials(ref text) if text == account::SIGN_IN_AGAIN));
    let rendered =
        format!("{:?}", RouterHeaders { token: account::SIGNED_IN_MARKER.into(), team_id: None, user_id: None });
    assert!(!rendered.contains(account::SIGNED_IN_MARKER));
}

// ---- Top up ----

fn topup_ok(extra: serde_json::Value) -> FakeResponse {
    let mut body = json!({"topup_id": "6f1f6d2e-0000-4000-8000-000000000001", "status": "pending", "amount_idr": 100_000,
                          "fee_idr": 0, "total_idr": 100_000, "expires_at": "2026-12-09T00:00:00Z"});
    body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    FakeResponse::json(201, &body)
}

fn router_error(status: u16, code: &str) -> FakeResponse {
    FakeResponse::json(status, &json!({"error": {"code": code, "message": format!("{code}: no")}}))
}

async fn topup_config(server: &FakeServer, team: Option<&str>) -> RouterConfig {
    RouterConfig::new(&format!("{}/v1", server.base_url), team).unwrap()
}

#[tokio::test]
async fn a_top_up_asks_the_router_for_a_session_of_the_right_wallet_and_returns_its_page() {
    let server = FakeServer::start(|_| topup_ok(json!({"payment_url": "https://pay.test/checkout/abc"}))).await;
    let personal = topup::create(&topup_config(&server, None).await, TOKEN, 100_000).await.unwrap();
    let Created::Session(session) = personal else { panic!("a session") };
    assert_eq!(session.payment_url, "https://pay.test/checkout/abc");
    assert_eq!((session.amount_idr, session.total_idr), (100_000, Some(100_000)));
    let team = topup::create(&topup_config(&server, Some("ws_core")).await, TOKEN, 250_000).await.unwrap();
    assert!(matches!(team, Created::Session(_)));

    let sent = server.requests_to("/v1/topups");
    assert_eq!(sent[0].json(), json!({"wallet": "personal", "amount_idr": 100_000}));
    assert_eq!(sent[1].json(), json!({"wallet": "team", "team_id": "ws_core", "amount_idr": 250_000}));
    assert_eq!(sent[0].header("authorization"), Some(format!("Bearer {TOKEN}").as_str()));
    let keys: Vec<_> = sent.iter().map(|request| request.header("idempotency-key").unwrap()).collect();
    assert!(keys[0].len() >= 16 && keys[0] != keys[1], "one fresh key per attempt");
}

#[tokio::test]
async fn a_web_url_action_is_a_payment_page_and_a_qr_or_account_number_alone_is_not() {
    let server = FakeServer::start(|request| {
        if request.json()["amount_idr"] == 60_000 {
            topup_ok(json!({"actions": [{"descriptor": "QR_STRING", "value": "0002..."}]}))
        } else {
            topup_ok(json!({"actions": [{"descriptor": "DEEPLINK_URL", "value": "app://x"}, {"descriptor": "WEB_URL", "value": "https://pay.test/w/1"}]}))
        }
    })
    .await;
    let config = topup_config(&server, None).await;
    let Created::Session(session) = topup::create(&config, TOKEN, 100_000).await.unwrap() else { panic!("a session") };
    assert_eq!(session.payment_url, "https://pay.test/w/1");
    assert_eq!(topup::create(&config, TOKEN, 60_000).await.unwrap(), Created::Refused(TopUpOutcome::Unavailable));
}

#[tokio::test]
async fn what_the_router_cannot_do_becomes_a_reason_the_screen_words_never_a_raw_error() {
    let with_reason = |reason: &str| {
        FakeResponse::json(
            400,
            &json!({"error": {"code": "invalid_request", "message": "invalid_request: no", "reason": reason}}),
        )
    };
    let busy = |seconds: Option<u64>| TopUpOutcome::Busy { retry_after_secs: seconds };
    let cases: Vec<(FakeResponse, TopUpOutcome)> = vec![
        (FakeResponse::bytes(404, "text/plain", b"404 page not found".to_vec()), TopUpOutcome::Unavailable),
        (FakeResponse::bytes(405, "text/plain", Vec::new()), TopUpOutcome::Unavailable),
        (router_error(503, "payments_not_configured"), TopUpOutcome::Unavailable),
        (router_error(403, "owner_required"), TopUpOutcome::NotOwner),
        (router_error(404, "team_not_found"), TopUpOutcome::NotOwner),
        // The stored test token is no account token: the router says a top up needs one.
        (router_error(401, "invalid_token"), TopUpOutcome::AccountNeeded),
        (router_error(400, "invalid_request"), TopUpOutcome::AmountTooLow { minimum_idr: 50_000 }),
        (with_reason("amount_too_small"), TopUpOutcome::AmountTooLow { minimum_idr: 50_000 }),
        (with_reason("amount_out_of_range"), TopUpOutcome::AmountOutOfRange),
        (router_error(409, "idempotency_conflict"), TopUpOutcome::TryAgain),
        (router_error(404, "topup_not_found"), TopUpOutcome::TryAgain),
        (router_error(502, "payment_gateway_rejected"), TopUpOutcome::GatewayRejected),
        (router_error(429, "rate_limit_exceeded").with_header("Retry-After", "42"), busy(Some(42))),
        (router_error(429, "rate_limit_exceeded"), busy(None)),
        (router_error(503, "payment_gateway_unavailable").with_header("Retry-After", "7"), busy(Some(7))),
        (router_error(503, "billing_unavailable"), busy(None)),
        (router_error(502, "billing_error"), busy(None)),
        // A date is not seconds: no time is shown rather than a wrong one.
        (
            router_error(429, "rate_limit_exceeded").with_header("Retry-After", "Wed, 21 Oct 2026 07:28:00 GMT"),
            busy(None),
        ),
    ];
    for (response, expected) in cases {
        let answer = std::sync::Mutex::new(Some(response));
        let server = FakeServer::start(move |_| answer.lock().unwrap().take().unwrap()).await;
        let outcome = topup::create(&topup_config(&server, None).await, TOKEN, 100_000).await.unwrap();
        assert_eq!(outcome, Created::Refused(expected));
    }
    // The same word with another status means something else: a model call's 400 `owner_required` is no "not the owner".
    for (status, code) in [(400, "owner_required"), (500, "internal_error"), (400, "invalid_body")] {
        let server = FakeServer::start(move |_| router_error(status, code)).await;
        let error = topup::create(&topup_config(&server, None).await, TOKEN, 100_000).await.unwrap_err();
        assert!(
            matches!(error, AppError::Model(ref text) if text.contains(&status.to_string()) && !text.contains(code))
        );
    }
    // An unknown reason of invalid_request is not "too low" either.
    let server = FakeServer::start(|_| {
        FakeResponse::json(
            400,
            &json!({"error": {"code": "invalid_request", "reason": "unsupported_channel", "message": "x"}}),
        )
    })
    .await;
    assert!(topup::create(&topup_config(&server, None).await, TOKEN, 100_000).await.is_err());
}

#[tokio::test]
async fn a_null_payment_url_with_a_web_url_action_still_opens_and_a_hosted_page_has_no_fee() {
    let server = FakeServer::start(|_| {
        topup_ok(json!({"payment_url": null, "channel_code": "OVO", "actions": [{"descriptor": "WEB_URL", "value": "https://pay.test/o"}]}))
    })
    .await;
    let Created::Session(session) = topup::create(&topup_config(&server, None).await, TOKEN, 100_000).await.unwrap()
    else {
        panic!("a session")
    };
    assert_eq!(session.payment_url, "https://pay.test/o");
    // No channel is chosen by the app: the router gives the hosted page.
    assert!(server.requests_to("/v1/topups")[0].json().get("channel_code").is_none());
    let none = FakeServer::start(|_| topup_ok(json!({"payment_url": null}))).await;
    assert_eq!(
        topup::create(&topup_config(&none, None).await, TOKEN, 100_000).await.unwrap(),
        Created::Refused(TopUpOutcome::Unavailable)
    );
}

#[tokio::test]
async fn an_amount_under_the_minimum_never_reaches_the_router_and_an_unsafe_page_is_never_opened() {
    let server = FakeServer::start(|_| topup_ok(json!({"payment_url": "http://pay.test/plain"}))).await;
    let config = topup_config(&server, None).await;
    for amount in [0, -5, 49_999, topup::MAX_TOP_UP_IDR + 1] {
        assert_eq!(
            topup::create(&config, TOKEN, amount).await.unwrap(),
            Created::Refused(TopUpOutcome::AmountTooLow { minimum_idr: 50_000 })
        );
    }
    assert!(server.requests_to("/v1/topups").is_empty());
    // http, a user name in the address, javascript: and the like are refused.
    assert!(matches!(topup::create(&config, TOKEN, 50_000).await, Err(AppError::Model(_))));
    for bad in ["https://user:pw@pay.test/x", "javascript:alert(1)", "https:///nohost", "https://pay.test/a b"] {
        let page = bad.to_owned();
        let server = FakeServer::start(move |_| topup_ok(json!({"payment_url": page.clone()}))).await;
        assert!(topup::create(&topup_config(&server, None).await, TOKEN, 50_000).await.is_err(), "{bad}");
    }
}

/// The answers of the production router to a top up, with the token a Graphrt Studio server gets from its team
/// server for the owner who asks (an account token), and with the team's service token (which must not be used).
#[tokio::test]
async fn a_top_up_with_an_account_token_gets_what_the_router_answers_and_a_service_token_is_told_apart() {
    let server = FakeServer::start(|request| {
        let bearer = request.header("authorization").unwrap_or_default().to_owned();
        let body = request.json();
        let team_ok = body["wallet"] == "team" && body["team_id"] == "ws_core";
        if !bearer.starts_with("Bearer gca1.") {
            return FakeResponse::json(
                401,
                &json!({"error": {"code": "invalid_token", "type": "authentication_error",
                    "message": "invalid_token: top up needs a signed in account token, not a service token or an API key"}}),
            );
        }
        match (team_ok, bearer.as_str()) {
            (false, _) => router_error(400, "invalid_request"),
            (true, "Bearer gca1.operator.mac") => FakeResponse::json(
                403,
                &json!({"error": {"code": "owner_required", "type": "permission_error", "message": "owner_required: only an owner tops up the team"}}),
            ),
            (true, "Bearer gca1.unpaid.mac") => router_error(503, "payments_not_configured"),
            (true, _) => FakeResponse::json(
                201,
                &json!({"topup_id": "tu_1", "status": "pending", "amount_idr": 50_000, "fee_idr": 0, "total_idr": 50_000,
                    "payment_url": "https://pay.test/checkout/tu_1"}),
            ),
        }
    })
    .await;
    let config = topup_config(&server, Some("ws_core")).await;
    // The owner's access token: a payment session whose page the member's browser opens.
    let Created::Session(session) = topup::create_with_token(&config, "gca1.owner.mac", 50_000).await.unwrap() else {
        panic!("a session")
    };
    assert_eq!(session.payment_url, "https://pay.test/checkout/tu_1");
    assert!(
        matches!(session.into_opened(), TopUpOutcome::Opened { ref payment_url, .. } if payment_url.ends_with("tu_1"))
    );
    // Not an owner, and a gateway that is not switched on yet.
    assert_eq!(
        topup::create_with_token(&config, "gca1.operator.mac", 50_000).await.unwrap(),
        Created::Refused(TopUpOutcome::NotOwner)
    );
    assert_eq!(
        topup::create_with_token(&config, "gca1.unpaid.mac", 50_000).await.unwrap(),
        Created::Refused(TopUpOutcome::Unavailable)
    );
    // The team's service token is refused by the router and said so: not "your sign in ended".
    assert_eq!(
        topup::create_with_token(&config, TOKEN, 50_000).await.unwrap(),
        Created::Refused(TopUpOutcome::AccountNeeded)
    );
    // An account token the router no longer accepts is a sign in that ended.
    let ended = FakeServer::start(|_| router_error(401, "invalid_token")).await;
    assert_eq!(
        topup::create_with_token(&topup_config(&ended, Some("ws_core")).await, "gca1.old.mac", 50_000).await.unwrap(),
        Created::Refused(TopUpOutcome::SignInNeeded)
    );
    // The token is sent in the one request and the body never carries it.
    let sent = server.requests_to("/v1/topups");
    assert!(sent.iter().all(|request| !request.body_text().contains("gca1.")));
    assert!(sent.iter().all(|request| request.header("idempotency-key").is_some()));
}

/// Item 374: a model step with a structured answer, moved to a named cheap model for the check's trial run, sends its
/// schema to the router as `response_format` (graphrt's llm step sets it; the router passes it to Gemini as
/// `responseSchema`), under the model's own name.
#[tokio::test]
async fn a_named_cheap_model_gets_the_steps_schema_as_response_format() {
    let server = FakeServer::start(|_| sse("{}")).await;
    let (db, store) = connect(&server, None);
    let schema =
        json!({ "type": "object", "properties": { "summary": { "type": "string" } }, "required": ["summary"] });
    let request = ChatRequest::new("gemini-3.5-flash-lite", vec![graphrt_llm::Message::user("write")])
        .with_response_format(graphrt_llm::ResponseFormat::JsonSchema {
            name: "structured_output".into(),
            schema: schema.clone(),
            strict: false,
        });
    ask(&db, &store, request).await.unwrap();
    let body = chat_requests(&server)[0].json();
    assert_eq!(body["model"], "gemini-3.5-flash-lite");
    assert_eq!(body["response_format"]["type"], "json_schema");
    assert_eq!(body["response_format"]["json_schema"]["schema"], schema);
}

/// The build modes read the router's models (`GET /v1/models`) with the same token and owner headers as the wallet.
#[tokio::test]
async fn the_routers_models_are_listed_by_id() {
    let server = FakeServer::start(|request| {
        if request.header("authorization") != Some(format!("Bearer {TOKEN}").as_str()) {
            return FakeResponse::json(401, &json!({"error": {"message": "no"}}));
        }
        FakeResponse::json(
            200,
            &json!({"object": "list", "data": [
                {"id": "gemini-3.5-flash-lite", "object": "model"},
                {"id": "gemini-3.8-flash", "object": "model"},
                {"id": "graphrt-auto", "object": "model"}
            ]}),
        )
    })
    .await;
    let config = RouterConfig::new(&format!("{}/v1", server.base_url), Some("ws_core")).unwrap();
    let models = served_models(&config, TOKEN).await.unwrap();
    assert_eq!(models, ["gemini-3.5-flash-lite", "gemini-3.8-flash", "graphrt-auto"]);
    let sent = server.requests_to("/v1/models");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header("x-graphrt-team"), Some("ws_core"));
    assert!(matches!(served_models(&config, "wrong").await, Err(AppError::Credentials(_))));
}

/// Graphrt Credit online comes only from a team server: a team in settings, a service token (never a person's own
/// account token) and the member who publishes. The desktop app has no member, so it never gives it.
#[tokio::test]
async fn online_credit_needs_a_team_a_service_token_and_the_member_who_publishes() {
    let server = FakeServer::start(|_| sse("ok")).await;
    let (db, store) = connect(&server, Some("ws_core"));
    assert_eq!(online_credit(&db, &store).unwrap(), None, "no member: the desktop app");
    let credit = with_actor("acct-42", async { online_credit(&db, &store).unwrap() }).await;
    assert_eq!(
        credit,
        Some(OnlineCredit {
            url: format!("{}/v1", server.base_url),
            team_id: "ws_core".into(),
            actor: "acct-42".into()
        })
    );
    let (account_db, account_store) = connect_with(&server, Some("ws_core"), ACCOUNT_TOKEN);
    assert_eq!(with_actor("acct-42", async { online_credit(&account_db, &account_store).unwrap() }).await, None);
    let (no_team_db, no_team_store) = connect(&server, None);
    assert_eq!(with_actor("acct-42", async { online_credit(&no_team_db, &no_team_store).unwrap() }).await, None);
}
