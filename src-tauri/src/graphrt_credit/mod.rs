//! Graphrt Credit: models paid with credit from the Graphrt router instead of the person's own
//! key (the other choice, "your own key", stays as it is and never goes through the router).
//!
//! The router speaks the OpenAI chat format, so the model is an [`OpenAiModel`] pointed at the
//! router (the DeepSeek pattern) whose requests carry a token and a few headers:
//!
//! | Header | What |
//! | --- | --- |
//! | `Authorization: Bearer` | the Graphrt token (`graphrt` key in the credential store) |
//! | `x-graphrt-team-id` | the team wallet to charge (Graphrt Studio); none = the personal wallet |
//! | `x-graphrt-actor` | who pressed the button (Studio sets it with [`with_actor`]) |
//! | `x-graphrt-task-hint` | `text`, `tools` or `structured`, so the router picks a cheap or strong model |
//! | `x-graphrt-confirm` | `1` once the person agreed to a step the router flagged as expensive |
//!
//! Nothing here is active without a token: no token, no `graphrt` provider in the registry and
//! `is_configured` is false. The app never moves from credit to a key (or back) by itself: a
//! refused request ([`CreditRefusal`]) is shown to the person, who chooses.
//!
//! What the router answers is described in `docs/graphrt-credit.md`; [`balance`] reads the
//! wallet and [`refusal`] recognizes the two 402 answers.

pub mod balance;
pub mod refusal;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use graphrt_llm::credentials::{require_secure_endpoint, Credential, CredentialSource};
use graphrt_llm::openai::{OpenAiConfig, OpenAiModel};
use graphrt_llm::{ChatModel, ChatRequest, ChatStream, LlmError};

pub use refusal::{CreditRefusal, RefusalKind};

use crate::error::{AppError, AppResult};
use crate::storage::Database;

/// Setting: the router's base URL (e.g. a staging router). Without it [`DEFAULT_ROUTER_URL`].
pub const SETTING_ROUTER_URL: &str = "graphrt_router_url";
/// Setting: the team wallet to charge. Without it the token's own (personal) wallet.
pub const SETTING_TEAM_ID: &str = "graphrt_router_team_id";
/// Environment variable read when the setting is not set (Graphrt Studio's configuration).
pub const ENV_ROUTER_URL: &str = "GRAPHRT_ROUTER_URL";
/// Environment variable read when the setting is not set (Graphrt Studio's configuration).
pub const ENV_TEAM_ID: &str = "GRAPHRT_ROUTER_TEAM_ID";

/// The public router. Only used once a token is stored.
pub const DEFAULT_ROUTER_URL: &str = "https://api.graphrt.com/v1";

/// The one model name people see: the router picks the real model from the task hint.
pub const AUTO_MODEL: &str = "graphrt-auto";

const MAX_TEAM_ID_LEN: usize = 64;
const MAX_ACTOR_LEN: usize = 128;

/// Where the router is and which wallet to charge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterConfig {
    /// The OpenAI-compatible root, without a trailing slash (`https://api.graphrt.com/v1`).
    pub base_url: String,
    /// The team wallet (Graphrt Studio); `None` charges the token's personal wallet.
    pub team_id: Option<String>,
}

impl RouterConfig {
    /// The configuration: settings first, then the environment, then the public router.
    ///
    /// # Errors
    /// `InvalidInput` for a URL that is not `https://` (plain http only to this computer) or a
    /// team id with characters a header cannot carry.
    pub fn load(db: &Database) -> AppResult<Self> {
        Self::load_with(db, |name| std::env::var(name).ok())
    }

    pub(crate) fn load_with(db: &Database, env: impl Fn(&str) -> Option<String>) -> AppResult<Self> {
        let setting = |key: &str, env_name: &str| {
            let stored = db.get_setting(key).ok().flatten();
            let value = stored.or_else(|| env(env_name));
            value.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
        };
        let base_url = setting(SETTING_ROUTER_URL, ENV_ROUTER_URL).unwrap_or_else(|| DEFAULT_ROUTER_URL.to_owned());
        let team_id = setting(SETTING_TEAM_ID, ENV_TEAM_ID);
        Self::new(&base_url, team_id.as_deref())
    }

    /// A checked configuration.
    pub fn new(base_url: &str, team_id: Option<&str>) -> AppResult<Self> {
        let base_url = base_url.trim().trim_end_matches('/').to_owned();
        require_secure_endpoint(&base_url, "the Graphrt router address")
            .map_err(|error| AppError::InvalidInput(error.to_string()))?;
        let team_id = team_id.map(str::trim).filter(|team| !team.is_empty());
        if let Some(team) = team_id {
            let valid = team.len() <= MAX_TEAM_ID_LEN
                && team.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_:.".contains(&byte));
            if !valid {
                return Err(AppError::InvalidInput("the team id can only have letters, digits and - _ : .".into()));
            }
        }
        Ok(Self { base_url, team_id: team_id.map(str::to_owned) })
    }
}

tokio::task_local! {
    static ACTOR: String;
    static TASK_HINT: &'static str;
}

/// Runs `future` so every Graphrt Credit request made inside it names `actor` (the member who
/// pressed the button), for the team wallet's usage list. Graphrt Studio wraps each member's
/// request in it; the desktop app has no use for it. A task spawned inside does not inherit it.
pub async fn with_actor<F: Future>(actor: &str, future: F) -> F::Output {
    ACTOR.scope(clean_header_value(actor, MAX_ACTOR_LEN), future).await
}

/// `value` as a header can carry it: printable ASCII only, cut to `max` characters.
fn clean_header_value(value: &str, max: usize) -> String {
    value.chars().filter(|character| character.is_ascii_graphic() || *character == ' ').take(max).collect()
}

/// Tokens whose next request the person confirmed (as hashes: the token itself is not kept here).
static CONFIRMED: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

fn token_fingerprint(token: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    token.hash(&mut hasher);
    hasher.finish()
}

/// The person agreed to the step the router asked to confirm: the next request made with
/// `token` says so (`x-graphrt-confirm: 1`), once.
pub fn confirm_next_request(token: &str) {
    if let Ok(mut confirmed) = CONFIRMED.lock() {
        confirmed.get_or_insert_with(HashSet::new).insert(token_fingerprint(token));
    }
}

/// Whether the next request with `token` is confirmed; asking uses the confirmation up.
fn take_confirmation(token: &str) -> bool {
    CONFIRMED
        .lock()
        .ok()
        .and_then(|mut confirmed| confirmed.as_mut().map(|set| set.remove(&token_fingerprint(token))))
        .unwrap_or(false)
}

/// What kind of work a request is, said to the router so it can choose a model.
pub fn task_hint(request: &ChatRequest) -> &'static str {
    if !request.tools.is_empty() {
        "tools"
    } else if request.response_format.is_some() {
        "structured"
    } else {
        "text"
    }
}

/// The token and the headers of every request, asked right before it is sent.
struct RouterHeaders {
    token: String,
    team_id: Option<String>,
}

impl fmt::Debug for RouterHeaders {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("RouterHeaders").field("token", &"<redacted>").field("team_id", &self.team_id).finish()
    }
}

impl CredentialSource for RouterHeaders {
    fn credential<'a>(&'a self, _provider: &'a str) -> BoxFuture<'a, Result<Credential, LlmError>> {
        let mut credential = Credential::new(self.token.clone());
        if let Some(team) = &self.team_id {
            credential = credential.header("x-graphrt-team-id", team.clone());
        }
        if let Ok(actor) = ACTOR.try_with(Clone::clone) {
            if !actor.is_empty() {
                credential = credential.header("x-graphrt-actor", actor);
            }
        }
        if let Ok(hint) = TASK_HINT.try_with(|hint| *hint) {
            credential = credential.header("x-graphrt-task-hint", hint);
        }
        if take_confirmation(&self.token) {
            credential = credential.header("x-graphrt-confirm", "1");
        }
        Box::pin(futures::future::ready(Ok(credential)))
    }
}

/// The router as a model: an OpenAI client that sends the task hint with each request.
#[derive(Debug)]
struct RouterModel {
    inner: OpenAiModel,
}

impl ChatModel for RouterModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        let hint = task_hint(&request);
        Box::pin(TASK_HINT.scope(hint, self.inner.chat(request)))
    }
}

/// The Graphrt Credit model for `config`, authenticated with `token`.
///
/// # Errors
/// `Model` when the HTTP client cannot be set up.
pub(crate) fn build_model(config: &RouterConfig, token: String) -> AppResult<Arc<dyn ChatModel>> {
    let mut openai = OpenAiConfig::new(config.base_url.clone(), None);
    openai.credentials = Some(Arc::new(RouterHeaders { token, team_id: config.team_id.clone() }));
    openai.credential_name = "graphrt".to_owned();
    let inner = OpenAiModel::new(openai)
        .map_err(|error| AppError::Model(format!("could not set up the Graphrt Credit client: {error}")))?;
    Ok(Arc::new(RouterModel { inner }))
}

/// Saves the router address the person gave (`None` goes back to the public router).
///
/// # Errors
/// `InvalidInput` for an address that is not https; settings failures.
pub fn save_router_url(db: &Database, url: Option<&str>) -> AppResult<()> {
    let value = match url {
        Some(url) => RouterConfig::new(url, None)?.base_url,
        None => String::new(),
    };
    db.set_setting(SETTING_ROUTER_URL, &value)?;
    Ok(())
}

/// Forgets what the person set for Graphrt Credit (its address) and a default that chose it,
/// after the token was removed.
///
/// # Errors
/// Settings failures.
pub fn forget_settings(db: &Database) -> AppResult<()> {
    db.set_setting(SETTING_ROUTER_URL, "")?;
    let default_is_credit = db
        .get_setting(crate::credentials::SETTING_DEFAULT_PROVIDER)?
        .is_some_and(|provider| provider.trim() == crate::credentials::ModelProvider::Graphrt.registry_name());
    if default_is_credit {
        db.set_setting(crate::credentials::SETTING_DEFAULT_PROVIDER, "")?;
        db.set_setting(crate::credentials::SETTING_DEFAULT_MODEL, "")?;
    }
    Ok(())
}
