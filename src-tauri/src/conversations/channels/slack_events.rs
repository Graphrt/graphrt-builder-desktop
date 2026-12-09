//! Slack for a chatbot that runs online, by the Events API.
//!
//! The desktop app's own Slack ([`super::slack`]) is Socket Mode: the app connects out to
//! Slack, so it works only while the app runs. A chatbot published from Graphrt Studio runs
//! on AWS Lambda, which keeps nothing open between two messages. There Slack calls the
//! chatbot's address (`graphrt serve --channel slack` with `SLACK_SIGNING_SECRET`, which
//! checks the signature of every delivery) and the chatbot answers with its bot token.
//!
//! The app's part, as for Teams ([`super::teams_online`]):
//! - the setup step keeps the two values in the credential store
//!   (`slack_events:<agent id>:<part>`) and checks the bot token with Slack (`auth.test`);
//! - "Put it online" copies them as secrets of the online copy ([`deploy_secrets`]);
//! - once online, the step shows the Request URL to enter in the Slack app.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::channel_http_client;
use super::whatsapp_online::OnlineChatbots;
use crate::credentials::CredentialStore;
use crate::deploy::http::join_url;
use crate::error::{AppError, AppResult};
use crate::storage::Database;

/// The variables `graphrt serve --channel slack` reads in Events API mode, in the order the setup step asks.
pub const SECRET_ENV_NAMES: [&str; 2] = ["SLACK_BOT_TOKEN", "SLACK_SIGNING_SECRET"];
/// `agent_settings` key: the bot token was checked with Slack.
pub const CHECKED_SETTING_KEY: &str = "slack_events_checked";
/// Where Slack's Web API is.
const API_BASE: &str = "https://slack.com/api";

fn credential_name(agent_id: &str, env_name: &str) -> String {
    let part = env_name.trim_start_matches("SLACK_").to_ascii_lowercase();
    format!("slack_events:{agent_id}:{part}")
}

/// The two values as `(variable, credential name, value)`, for "Put it online".
///
/// # Errors
/// `MissingCredentials` when the Slack step was not finished; credential store errors.
pub fn deploy_secrets(credentials: &CredentialStore, agent_id: &str) -> AppResult<Vec<(&'static str, String, String)>> {
    SECRET_ENV_NAMES
        .iter()
        .map(|env_name| {
            let name = credential_name(agent_id, env_name);
            let value = credentials
                .read_channel_secret(&name)?
                .ok_or_else(|| AppError::MissingCredentials("Slack (finish the Slack step of this chatbot)".into()))?;
            Ok((*env_name, name, value))
        })
        .collect()
}

/// What the owner pastes in the Slack step. Keep `src/api/channelTypes.ts` in sync.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlackEventsInput {
    pub bot_token: String,
    pub signing_secret: String,
}

impl std::fmt::Debug for SlackEventsInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlackEventsInput").finish_non_exhaustive()
    }
}

/// The Slack step of an online chatbot. Keep `src/api/channelTypes.ts` in sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlackEventsSetup {
    pub agent_id: String,
    /// The two values are saved and Slack accepted the bot token.
    pub saved: bool,
    /// The chatbot runs online with Slack turned on.
    pub online: bool,
    /// The Request URL to enter in the Slack app (Event Subscriptions and Interactivity), once the chatbot is online.
    pub request_url: Option<String>,
    /// The installed graphrt tools can put Slack online.
    pub tools_ready: bool,
}

/// Slack's Events API step of the chatbots that run online.
#[derive(Debug)]
pub struct SlackEventsService {
    db: Arc<Database>,
    credentials: Arc<CredentialStore>,
    online: Arc<dyn OnlineChatbots>,
    http: reqwest::Client,
    api_base: String,
}

impl SlackEventsService {
    /// # Errors
    /// `Internal` when the HTTP client cannot be built.
    pub fn new(
        db: Arc<Database>,
        credentials: Arc<CredentialStore>,
        online: Arc<dyn OnlineChatbots>,
    ) -> AppResult<Self> {
        Ok(Self { db, credentials, online, http: channel_http_client()?, api_base: API_BASE.to_owned() })
    }

    /// Asks another Slack API server (a fake in tests).
    pub fn with_api_base(mut self, api_base: &str) -> Self {
        self.api_base = api_base.trim_end_matches('/').to_owned();
        self
    }

    /// The step's state for `agent_id`.
    ///
    /// # Errors
    /// Storage errors.
    pub fn setup(&self, agent_id: &str, tools_ready: bool) -> AppResult<SlackEventsSetup> {
        self.db.get_agent(agent_id)?;
        let saved = deploy_secrets(&self.credentials, agent_id).is_ok()
            && self.db.get_agent_setting(agent_id, CHECKED_SETTING_KEY)?.is_some();
        let online = self.online.slack_agents().iter().any(|agent| agent == agent_id);
        let request_url = if online {
            self.online.access(agent_id).ok().map(|(url, _)| join_url(&url, "v1/channels/slack/webhook"))
        } else {
            None
        };
        Ok(SlackEventsSetup { agent_id: agent_id.to_owned(), saved, online, request_url, tools_ready })
    }

    /// Checks the bot token with Slack and saves both values in the credential store.
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence when a value is not one or Slack refuses the token.
    pub async fn save(&self, agent_id: &str, input: &SlackEventsInput) -> AppResult<()> {
        self.db.get_agent(agent_id)?;
        let (token, secret) = (input.bot_token.trim(), input.signing_secret.trim());
        if !token.starts_with("xoxb-") || token.len() < 20 || token.contains(char::is_whitespace) {
            return Err(AppError::InvalidInput(
                "Copy the Bot User OAuth Token from OAuth & Permissions in the Slack app: it starts with xoxb-".into(),
            ));
        }
        if secret.len() < 16 || !secret.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(AppError::InvalidInput(
                "Copy the Signing Secret from Basic Information in the Slack app: it is 32 letters and digits".into(),
            ));
        }
        self.check(token).await?;
        for (env_name, value) in SECRET_ENV_NAMES.iter().zip([token, secret]) {
            self.credentials.set_channel_secret(&credential_name(agent_id, env_name), value)?;
        }
        self.db.set_agent_setting(agent_id, CHECKED_SETTING_KEY, &serde_json::json!(true))
    }

    /// Forgets the two values of `agent_id`.
    ///
    /// # Errors
    /// Credential store or storage errors.
    pub fn forget(&self, agent_id: &str) -> AppResult<()> {
        for env_name in SECRET_ENV_NAMES {
            self.credentials.delete_channel_secret(&credential_name(agent_id, env_name))?;
        }
        self.db.delete_agent_setting(agent_id, CHECKED_SETTING_KEY)
    }

    /// Asks Slack who the token is (`auth.test`): only a live bot token is answered.
    async fn check(&self, token: &str) -> AppResult<()> {
        let response = self
            .http
            .post(format!("{}/auth.test", self.api_base))
            .bearer_auth(token)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|_| {
                AppError::InvalidInput("Slack cannot be reached. Check the internet connection and try again".into())
            })?;
        let answer: Json = response.json().await.unwrap_or(Json::Null);
        if answer["ok"].as_bool() == Some(true) {
            return Ok(());
        }
        let sentence = match answer["error"].as_str().unwrap_or_default() {
            "invalid_auth" | "not_authed" => {
                "Slack does not accept this token. Copy the Bot User OAuth Token again, after installing the app in the workspace"
            }
            "token_revoked" | "account_inactive" => "This Slack token was revoked. Install the app again and copy the new token",
            _ => "Slack did not accept the token. Check it in OAuth & Permissions of the Slack app",
        };
        Err(AppError::InvalidInput(sentence.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
    use crate::storage::models::{AgentKind, NewAgent};
    use serde_json::json;

    /// Written in two pieces so secret scanners do not take a test value for a Slack token.
    const TOKEN: &str = concat!("xo", "xb-1234567890-abcdefghijklmnop");
    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    #[derive(Debug)]
    struct Online {
        agent_id: String,
        url: String,
    }

    impl OnlineChatbots for Online {
        fn whatsapp_agents(&self) -> Vec<String> {
            Vec::new()
        }

        fn slack_agents(&self) -> Vec<String> {
            vec![self.agent_id.clone()]
        }

        fn access(&self, _agent_id: &str) -> AppResult<(String, String)> {
            Ok((self.url.clone(), "key".into()))
        }
    }

    fn input(token: &str, secret: &str) -> SlackEventsInput {
        SlackEventsInput { bot_token: token.into(), signing_secret: secret.into() }
    }

    async fn rig() -> (SlackEventsService, Arc<CredentialStore>, String, FakeServer) {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let agent = db
            .create_agent(NewAgent {
                name: "Slack bot".into(),
                kind: AgentKind::Chatbot,
                description: String::new(),
                flow_yaml: "name: x\n".into(),
            })
            .unwrap();
        let credentials = Arc::new(CredentialStore::in_memory());
        let slack = FakeServer::start(|request| {
            let bearer = request.header("authorization").unwrap_or_default().to_owned();
            if request.path == "/auth.test" && bearer == format!("Bearer {TOKEN}") {
                FakeResponse::json(200, &json!({ "ok": true, "team": "Insignia" }))
            } else {
                FakeResponse::json(200, &json!({ "ok": false, "error": "invalid_auth" }))
            }
        })
        .await;
        let online = Arc::new(Online { agent_id: agent.id.clone(), url: "https://abc.lambda-url.example".into() });
        let service = SlackEventsService::new(db, credentials.clone(), online).unwrap().with_api_base(&slack.base_url);
        (service, credentials, agent.id, slack)
    }

    #[tokio::test]
    async fn the_step_checks_the_token_with_slack_and_keeps_both_values_in_the_credential_store() {
        let (service, credentials, agent_id, _slack) = rig().await;
        assert!(!service.setup(&agent_id, true).unwrap().saved);

        let not_a_token = service.save(&agent_id, &input("hello", SECRET)).await.unwrap_err();
        assert!(not_a_token.to_string().contains("xoxb-"), "{not_a_token}");
        let not_a_secret = service.save(&agent_id, &input(TOKEN, "short")).await.unwrap_err();
        assert!(not_a_secret.to_string().contains("Signing Secret"), "{not_a_secret}");
        let wrong =
            service.save(&agent_id, &input(concat!("xo", "xb-0000000000-wrongwrongwrong"), SECRET)).await.unwrap_err();
        assert!(wrong.to_string().contains("does not accept"), "{wrong}");
        assert!(deploy_secrets(&credentials, &agent_id).is_err(), "nothing is saved after a refusal");

        service.save(&agent_id, &input(&format!(" {TOKEN} "), SECRET)).await.unwrap();
        let secrets = deploy_secrets(&credentials, &agent_id).unwrap();
        assert_eq!(secrets.iter().map(|(name, _, _)| *name).collect::<Vec<_>>(), SECRET_ENV_NAMES);
        assert_eq!(secrets[0].2, TOKEN);
        let setup = service.setup(&agent_id, true).unwrap();
        assert!(setup.saved && setup.online);
        assert_eq!(setup.request_url.as_deref(), Some("https://abc.lambda-url.example/v1/channels/slack/webhook"));
        let shown = serde_json::to_string(&setup).unwrap();
        assert!(!shown.contains(TOKEN) && !shown.contains(SECRET));

        service.forget(&agent_id).unwrap();
        assert!(!service.setup(&agent_id, true).unwrap().saved);
        assert!(deploy_secrets(&credentials, &agent_id).is_err());
    }
}
