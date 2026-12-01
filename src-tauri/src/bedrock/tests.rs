use serde_json::json;

use super::*;
use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
use crate::credentials::{self, CredentialStore, ModelProvider};

const KEY_ID: &str = "AKIAEXAMPLE012345678";
const SECRET: &str = "bedrock-test-secret-0123456789abcdefghij";

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn settings(models: &[&str]) -> BedrockSettings {
    BedrockSettings::from_input("us-east-1", KEY_ID, &names(models)).unwrap()
}

#[test]
fn regions_access_key_ids_and_model_ids_are_tidied_and_checked() {
    let tidy = BedrockSettings::from_input(
        " US-East-1 ",
        &format!(" {KEY_ID} "),
        &names(&[
            " us.anthropic.claude-sonnet-4-6 ",
            "",
            "anthropic.claude-haiku-4-5-20251001-v1:0",
            "us.anthropic.claude-sonnet-4-6",
        ]),
    )
    .unwrap();
    assert_eq!(tidy.region, "us-east-1");
    assert_eq!(tidy.access_key_id, KEY_ID);
    assert_eq!(tidy.models, ["us.anthropic.claude-sonnet-4-6", "anthropic.claude-haiku-4-5-20251001-v1:0"]);
    assert_eq!(tidy.first_model(), Some("us.anthropic.claude-sonnet-4-6"));
    // No model named: Claude Haiku 4.5 and Sonnet 4.6.
    assert_eq!(BedrockSettings::from_input("eu-central-2", KEY_ID, &[]).unwrap().models, DEFAULT_MODELS);
    assert!(BedrockSettings::from_input("us-gov-west-1", KEY_ID, &[]).is_ok());
    for region in ["", "us-east", "useast1", "us east 1", "https://bedrock.us-east-1", "u-east-1"] {
        let result = BedrockSettings::from_input(region, KEY_ID, &[]);
        assert!(matches!(result, Err(AppError::InvalidInput(_))), "{region:?} accepted");
    }
    for id in ["", "akiaexample012345678", "AKIA-EXAMPLE-0123456", "AKIA123", "ASIAEXAMPLE012345678"] {
        let result = BedrockSettings::from_input("us-east-1", id, &[]);
        assert!(matches!(result, Err(AppError::InvalidInput(_))), "{id:?} accepted");
    }
    let temporary = BedrockSettings::from_input("us-east-1", "ASIAEXAMPLE012345678", &[]).unwrap_err();
    assert!(temporary.to_string().contains("temporary"), "{temporary}");
    for bad in [names(&["claude haiku"]), names(&["anthropic/claude"]), vec!["x".repeat(201)]] {
        let result = BedrockSettings::from_input("us-east-1", KEY_ID, &bad);
        assert!(matches!(result, Err(AppError::InvalidInput(_))), "{bad:?} accepted");
    }
    let too_many: Vec<String> = (0..=MAX_MODELS).map(|index| format!("m{index}")).collect();
    assert!(BedrockSettings::from_input("us-east-1", KEY_ID, &too_many).is_err());
}

#[test]
fn settings_round_trip_through_the_database_and_clear() {
    let db = Database::open_in_memory().unwrap();
    assert_eq!(load(&db), None);
    let saved = settings(&["us.anthropic.claude-haiku-4-5-20251001-v1:0"]);
    save(&db, &saved).unwrap();
    assert_eq!(load(&db), Some(saved.clone()));
    // The frontend gets them in camelCase, without the secret.
    assert_eq!(
        serde_json::to_value(&saved).unwrap(),
        json!({"region": "us-east-1", "accessKeyId": KEY_ID, "models": ["us.anthropic.claude-haiku-4-5-20251001-v1:0"]})
    );
    clear(&db).unwrap();
    assert_eq!(load(&db), None);
    db.set_setting(SETTING_REGION, "us-east-1").unwrap();
    db.set_setting(SETTING_ACCESS_KEY_ID, KEY_ID).unwrap();
    db.set_setting(SETTING_MODELS, "not json").unwrap();
    assert_eq!(load(&db), None, "unreadable models count as not connected");
}

#[test]
fn problems_serialize_with_their_kind_for_the_card() {
    let problems = vec![
        BedrockProblem::KeyRejected,
        BedrockProblem::NoModelAccess { model: "m".into(), message: "denied".into() },
        BedrockProblem::Unexpected { message: "boom".into(), model: None },
    ];
    assert_eq!(
        serde_json::to_value(&problems).unwrap(),
        json!([
            {"kind": "key_rejected"},
            {"kind": "no_model_access", "model": "m", "message": "denied"},
            {"kind": "unexpected", "message": "boom", "model": null}
        ])
    );
}

/// A fake Bedrock runtime: answers each model id's Converse request as the real one refuses it.
async fn fake_bedrock() -> FakeServer {
    FakeServer::start(|request| {
        // Bedrock's error body; its kind travels in a header graphrt does not need.
        let refuse = |status: u16, message: &str| FakeResponse::json(status, &json!({ "message": message }));
        if request.header("authorization").is_none_or(|auth| !auth.contains(KEY_ID)) {
            return refuse(403, "The security token included in the request is invalid.");
        }
        let path = request.path.as_str();
        if path.contains("wrong-secret") {
            return refuse(403, "The request signature we calculated does not match the signature you provided.");
        }
        if path.contains("denied") {
            return refuse(
                403,
                "User: arn:aws:iam::123456789012:user/shop is not authorized to perform: \
                 bedrock:InvokeModelWithResponseStream",
            );
        }
        if path.contains("busy") {
            return refuse(429, "Too many requests, please wait before trying again.");
        }
        if path.contains("needs-profile") {
            return refuse(
                400,
                "Invocation of model ID anthropic.needs-profile with on-demand throughput isn’t supported. Retry your \
                 request with the ID or ARN of an inference profile that contains this model.",
            );
        }
        refuse(400, "The provided model identifier is invalid.")
    })
    .await
}

#[tokio::test]
async fn bedrock_answers_map_to_problems_people_can_fix() {
    let server = fake_bedrock().await;
    let endpoint = Some(server.base_url.as_str());
    let check = check_at(&settings(&["busy", "denied", "needs-profile", "unknown"]), SECRET, endpoint).await;
    assert!(!check.ok);
    assert_eq!(check.reachable_models, ["busy"], "a busy model still answers this key");
    let kinds: Vec<String> = check
        .problems
        .iter()
        .map(|problem| serde_json::to_value(problem).unwrap()["kind"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(kinds, ["no_model_access", "model_not_found", "model_not_found"]);
    let text = format!("{check:?}");
    assert!(!text.contains(SECRET), "the secret is never in a check result");

    // A wrong key stops at the first model: every model would fail the same.
    let wrong = BedrockSettings { access_key_id: "AKIAOTHERKEY01234567".into(), ..settings(&["a", "b"]) };
    let check = check_at(&wrong, SECRET, endpoint).await;
    assert_eq!(check.problems, [BedrockProblem::KeyRejected]);
    let check = check_at(&settings(&["wrong-secret"]), SECRET, endpoint).await;
    assert_eq!(check.problems, [BedrockProblem::KeyRejected]);

    // Nothing listens: unreachable.
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let check = check_at(&settings(&["a"]), SECRET, Some(&dead)).await;
    assert_eq!(check.problems, [BedrockProblem::Unreachable]);
}

#[test]
fn a_connected_bedrock_is_a_provider_with_its_models_and_default() {
    let db = Database::open_in_memory().unwrap();
    let store = CredentialStore::in_memory();
    store.set_api_key(ModelProvider::Bedrock, SECRET).unwrap();
    // A secret alone is not a connection: the region, the key id and a model are needed too.
    assert!(!credentials::is_provider_ready(&store, &db, ModelProvider::Bedrock).unwrap());
    assert!(credentials::default_model(&store, &db).is_err());
    save(&db, &settings(&[])).unwrap();
    assert!(credentials::is_provider_ready(&store, &db, ModelProvider::Bedrock).unwrap());
    let registry = credentials::build_model_registry(&store, &db).unwrap();
    assert!(registry.get("bedrock").is_ok());
    assert!(!format!("{:?}", registry.get("bedrock").unwrap()).contains(SECRET));
    let choice = credentials::default_model(&store, &db).unwrap();
    assert_eq!((choice.provider, choice.name.as_str()), (ModelProvider::Bedrock, DEFAULT_MODELS[0]));
    assert_eq!(credentials::recommended_model(&db, ModelProvider::Bedrock).as_deref(), Some(DEFAULT_MODELS[0]));
    let statuses = store.provider_statuses(&db).unwrap();
    let status = statuses.iter().find(|status| status.provider == ModelProvider::Bedrock).unwrap();
    assert!(status.configured);
    assert_eq!(status.bedrock.as_ref().map(|settings| settings.region.as_str()), Some("us-east-1"));
}
