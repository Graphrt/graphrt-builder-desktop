//! The secrets of an agent online on AWS Lambda, kept in AWS Secrets Manager of the account the
//! agent is online in (graphrt 0.13.0: `--secret NAME=arn:aws:secretsmanager:...`).
//!
//! The online copy reads each value when it starts, with the role of its function, so a value is
//! never in the function's settings. The value goes from this backend to Secrets Manager with the
//! same AWS identity that puts the agent online (keys saved in this app, or the role of the
//! server's container): it never passes a browser.
//!
//! Names are `graphrt/<deployment>/<VARIABLE>`. They are tagged `graphrt:deployment` and deleted
//! with the deployment. Each secret costs US$0.40 a month while it exists.

use std::sync::Arc;

use graphrt_provider_aws::auth::{ChainConfig, Clock, CredentialChain};
use graphrt_provider_aws::rest::{ApiLimits, AwsRestClient, ServiceEndpoint};
use serde_json::{json, Value};

/// Overrides the Secrets Manager address (tests against a fake AWS), as graphrt's deploy does.
pub const ENDPOINT_ENV: &str = "GRAPHRT_AWS_ENDPOINT_URL";

/// Why a secret could not be kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretsError {
    /// The AWS identity may not use Secrets Manager (yet): the caller can send the value the old
    /// way instead.
    Denied(String),
    /// Anything else, in a plain sentence.
    Failed(String),
}

/// `graphrt/<deployment>/<VARIABLE>`.
pub fn secret_name(deployment: &str, variable: &str) -> String {
    format!("graphrt/{deployment}/{variable}")
}

/// `NAME=arn` of a secret kept in Secrets Manager, as `--secret` takes it.
pub fn reference_argument(variable: &str, arn: &str) -> String {
    format!("{variable}={arn}")
}

/// A Secrets Manager client of one region.
pub struct SecretsManager {
    client: AwsRestClient,
}

impl SecretsManager {
    /// @param lookup - the AWS variables of the deploy (keys, or the container role's address)
    /// @param region - the region of the deployment
    /// @param endpoint - overrides the address (tests)
    pub fn new(
        lookup: impl Fn(&str) -> Option<String>,
        region: &str,
        endpoint: Option<&str>,
    ) -> Result<Self, SecretsError> {
        let chain = CredentialChain::new(ChainConfig::from_lookup(lookup), Clock::default())
            .map_err(|error| SecretsError::Failed(error.to_string()))?;
        let mut service = ServiceEndpoint::regional("secretsmanager", region);
        if let Some(endpoint) = endpoint {
            service.base_url = endpoint.trim_end_matches('/').to_owned();
        }
        let client = AwsRestClient::new(Arc::new(chain), service, ApiLimits::default())
            .map_err(|error| SecretsError::Failed(error.message))?;
        Ok(Self { client })
    }

    /// Keeps `value` under `name` (made, or a new version of the secret that exists) and returns
    /// its ARN. The value is never in an error.
    pub async fn put(&self, name: &str, value: &str, deployment: &str) -> Result<String, SecretsError> {
        let create = json!({
            "Name": name,
            "SecretString": value,
            "Description": "graphrt: a secret of an agent put online from Studio",
            "Tags": [{ "Key": "graphrt:deployment", "Value": deployment }],
            "ClientRequestToken": uuid::Uuid::new_v4().to_string(),
        });
        let answer = match self.client.json_11("secretsmanager.CreateSecret", &create).await {
            Ok(answer) => answer,
            Err(error) if error.message.starts_with("ResourceExistsException") => {
                // AWS wants an idempotency token on both calls (the SDKs make a UUID, so does this).
                let put = json!({
                    "SecretId": name,
                    "SecretString": value,
                    "ClientRequestToken": uuid::Uuid::new_v4().to_string(),
                });
                self.client.json_11("secretsmanager.PutSecretValue", &put).await.map_err(|error| explain(&error))?
            }
            Err(error) => return Err(explain(&error)),
        };
        arn_of(&answer).ok_or_else(|| SecretsError::Failed("Secrets Manager did not say where it kept a secret".into()))
    }

    /// Deletes the secret at once, without the recovery window. A secret that is gone is fine.
    pub async fn delete(&self, name: &str) -> Result<(), SecretsError> {
        let body = json!({ "SecretId": name, "ForceDeleteWithoutRecovery": true });
        match self.client.json_11("secretsmanager.DeleteSecret", &body).await {
            Ok(_) => Ok(()),
            Err(error) if error.message.starts_with("ResourceNotFoundException") => Ok(()),
            Err(error) => Err(explain(&error)),
        }
    }
}

fn arn_of(answer: &Value) -> Option<String> {
    answer.get("ARN").and_then(Value::as_str).filter(|arn| arn.starts_with("arn:")).map(str::to_owned)
}

fn explain(error: &graphrt_provider_aws::api::ProviderError) -> SecretsError {
    use graphrt_provider_aws::api::ProviderErrorKind;
    if error.kind == ProviderErrorKind::Auth && !error.message.starts_with("aws credentials (") {
        return SecretsError::Denied(
            "this AWS identity may not use Secrets Manager (secretsmanager:CreateSecret, PutSecretValue, \
             DeleteSecret and TagResource on graphrt/*)"
                .into(),
        );
    }
    let code = error.message.split(" (HTTP").next().unwrap_or_default();
    // AWS's own sentence names the problem and never has the value.
    let detail = error.message.split("): ").nth(1).unwrap_or_default();
    SecretsError::Failed(format!("Secrets Manager refused a secret ({code}: {detail})"))
}

#[cfg(all(test, feature = "phone-access"))]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use axum::Router;

    use super::*;

    type Seen = Arc<Mutex<Vec<(String, Value)>>>;

    async fn handler(State(seen): State<Seen>, headers: HeaderMap, body: Bytes) -> (StatusCode, String) {
        let target = headers.get("x-amz-target").and_then(|value| value.to_str().ok()).unwrap_or_default().to_owned();
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let count = seen.lock().unwrap().iter().filter(|(t, _)| t == "secretsmanager.CreateSecret").count();
        seen.lock().unwrap().push((target.clone(), body.clone()));
        let arn = "arn:aws:secretsmanager:ap-southeast-1:123456789012:secret:graphrt/x/KEY-AbCdEf";
        match (target.as_str(), body["Name"].as_str(), count) {
            ("secretsmanager.CreateSecret", Some("graphrt/denied/KEY"), _) => (
                StatusCode::BAD_REQUEST,
                r#"{"__type":"AccessDeniedException","message":"User: arn:aws:sts::1:assumed-role/t is not authorized to perform: secretsmanager:CreateSecret"}"#.into(),
            ),
            ("secretsmanager.CreateSecret", Some("graphrt/again/KEY"), 1..) => (
                StatusCode::BAD_REQUEST,
                r#"{"__type":"ResourceExistsException","message":"already exists"}"#.into(),
            ),
            ("secretsmanager.DeleteSecret", _, _) if body["SecretId"] == "graphrt/gone/KEY" => (
                StatusCode::BAD_REQUEST,
                r#"{"__type":"ResourceNotFoundException","message":"nothing"}"#.into(),
            ),
            _ => (StatusCode::OK, format!(r#"{{"ARN":"{arn}","Name":"x"}}"#)),
        }
    }

    async fn fake() -> (String, Seen) {
        let seen = Seen::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route("/", post(handler)).with_state(seen.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, seen)
    }

    fn client(url: &str) -> SecretsManager {
        let lookup = |name: &str| match name {
            "AWS_ACCESS_KEY_ID" => Some("AKIAFAKEFAKEFAKE".to_owned()),
            "AWS_SECRET_ACCESS_KEY" => Some("fake-secret".to_owned()),
            _ => None,
        };
        SecretsManager::new(lookup, "ap-southeast-1", Some(url)).unwrap()
    }

    #[test]
    fn names_and_references_follow_graphrt() {
        assert_eq!(secret_name("acme-bot", "OPENAI_API_KEY"), "graphrt/acme-bot/OPENAI_API_KEY");
        assert_eq!(
            reference_argument("K", "arn:aws:secretsmanager:r:1:secret:x"),
            "K=arn:aws:secretsmanager:r:1:secret:x"
        );
    }

    #[tokio::test]
    async fn a_value_is_kept_and_its_arn_comes_back() {
        let (url, seen) = fake().await;
        let arn = client(&url).put("graphrt/x/KEY", "sk-the-value", "x").await.unwrap();
        assert!(arn.starts_with("arn:aws:secretsmanager:ap-southeast-1:"));
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].0, "secretsmanager.CreateSecret");
        assert_eq!(seen[0].1["SecretString"], "sk-the-value");
        assert_eq!(seen[0].1["Tags"][0]["Key"], "graphrt:deployment");
    }

    #[tokio::test]
    async fn a_secret_that_exists_gets_a_new_version() {
        let (url, seen) = fake().await;
        let manager = client(&url);
        manager.put("graphrt/again/KEY", "v1", "again").await.unwrap();
        manager.put("graphrt/again/KEY", "v2", "again").await.unwrap();
        let targets: Vec<String> = seen.lock().unwrap().iter().map(|(target, _)| target.clone()).collect();
        assert_eq!(
            targets,
            ["secretsmanager.CreateSecret", "secretsmanager.CreateSecret", "secretsmanager.PutSecretValue"]
        );
    }

    #[tokio::test]
    async fn a_refusal_is_denied_and_never_has_the_value() {
        let (url, _seen) = fake().await;
        let error = client(&url).put("graphrt/denied/KEY", "sk-secret-value", "denied").await.unwrap_err();
        assert!(matches!(&error, SecretsError::Denied(message) if message.contains("secretsmanager:CreateSecret")));
        assert!(!format!("{error:?}").contains("sk-secret-value"));
    }

    #[tokio::test]
    async fn a_secret_that_is_gone_deletes_fine() {
        let (url, seen) = fake().await;
        let manager = client(&url);
        manager.delete("graphrt/gone/KEY").await.unwrap();
        manager.delete("graphrt/there/KEY").await.unwrap();
        assert_eq!(seen.lock().unwrap()[1].1["ForceDeleteWithoutRecovery"], true);
    }

    /// Against real AWS: `GRAPHRT_LIVE_AWS=1 AWS_ACCESS_KEY_ID=... AWS_SECRET_ACCESS_KEY=... AWS_REGION=...
    /// cargo test live_secrets_manager -- --ignored`. Makes one secret, gives it a second version and
    /// deletes it (a few cents at most).
    #[tokio::test]
    #[ignore = "needs real AWS keys"]
    async fn live_secrets_manager_round_trip() {
        if std::env::var("GRAPHRT_LIVE_AWS").ok().as_deref() != Some("1") {
            return;
        }
        let region = std::env::var("AWS_REGION").unwrap();
        let manager = SecretsManager::new(|name| std::env::var(name).ok(), &region, None).unwrap();
        let name = secret_name("graphrt-test-keys", "LIVE_CHECK");
        let first = manager.put(&name, "value-one", "graphrt-test-keys").await.unwrap();
        let second = manager.put(&name, "value-two", "graphrt-test-keys").await.unwrap();
        assert_eq!(first, second, "a new version keeps the ARN");
        assert!(first.starts_with(&format!("arn:aws:secretsmanager:{region}:")), "{first}");
        manager.delete(&name).await.unwrap();
        manager.delete(&name).await.unwrap();
    }
}
