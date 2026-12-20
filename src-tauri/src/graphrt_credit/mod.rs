//! Graphrt Credit: models paid with credit from the Graphrt router instead of the person's own
//! key (the other choice, "your own key", stays as it is and never goes through the router).
//!
//! The router speaks the OpenAI chat format, so the model is an [`OpenAiModel`] pointed at the
//! router (the DeepSeek pattern) whose requests carry a token and a few headers:
//!
//! | Header | What |
//! | --- | --- |
//! | `Authorization: Bearer` | the Graphrt token (`graphrt` key in the credential store): a person's collab access token (`gca1.`), or a team server's service token |
//! | `x-graphrt-team` | the team wallet to charge (Graphrt Studio, or a person who picked a team); with a service token it needs `x-graphrt-actor` |
//! | `x-graphrt-actor` | who pressed the button (Studio sets it with [`with_actor`]); service token only |
//! | `x-graphrt-user` | the account of the personal wallet, service token only: for a person's own token the router knows the account from collab and the header is not sent |
//! | `x-graphrt-task` | a routing hint word (`extract` for a structured answer), so the router picks a cheap tier |
//! | `x-graphrt-session` | one conversation: all calls of one build carry the same id, and the changes made to one agent one after the other share the conversation of that agent ([`SessionModel`]), so the router keeps one tier for them; the tier is never pinned from here |
//! | `x-graphrt-run-id` | the same id as the session: one build is one run, so the router asks the person to confirm an expensive step **once** for the build (the token flow below is unchanged; the router remembers the confirmation for this wallet, member and run, for a limited time and total) |
//! | `x-graphrt-pin-tier` | `standard`, only inside [`with_pinned_tier`] (the repair rounds after the first draft): the router answers with that tier instead of the one it scored; the first draft is left to the router |
//! | `x-graphrt-fit-output` | `balance`, only inside [`with_fit_output`] (a small repair of a draft): when the balance cannot hold the whole output limit the router holds less and the reply may stop short; a first draft never sends it |
//! | `x-graphrt-confirm` | the `confirm_token` of a `confirm_required` (or `true` while the router has none), once, after the person confirmed |
//!
//! Nothing here is active without a token: no token, no `graphrt` provider in the registry and
//! `is_configured` is false. The app never moves from credit to a key (or back) by itself: a
//! refused request ([`CreditRefusal`]) is shown to the person, who chooses.
//!
//! What the router answers is described in `docs/graphrt-credit.md` (checked against the router's
//! `docs/router-api.openapi.yaml`); [`balance`] reads the wallet (which also checks the
//! token), and [`refusal`] recognizes the 402 answers by their code word.

pub mod account;
pub mod balance;
pub mod refusal;
#[cfg(test)]
mod tests;
pub mod topup;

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
/// Setting: the account whose personal wallet to charge when no team is set (`x-graphrt-user`).
pub const SETTING_USER_ID: &str = "graphrt_router_user_id";
/// Environment variable read when the setting is not set (Graphrt Studio's configuration).
pub const ENV_ROUTER_URL: &str = "GRAPHRT_ROUTER_URL";
/// Environment variable read when the setting is not set (Graphrt Studio's configuration).
pub const ENV_TEAM_ID: &str = "GRAPHRT_ROUTER_TEAM_ID";
/// Environment variable read when the setting is not set.
pub const ENV_USER_ID: &str = "GRAPHRT_ROUTER_USER_ID";

/// A person's own token is their collab access token; the router reads the account and the roles
/// from collab, so owner headers other than the team are not sent with it.
const ACCOUNT_TOKEN_PREFIX: &str = "gca1.";

/// Whether `token` is a signed in account's access token (`gca1.`), as opposed to a service token or an API key.
pub fn is_account_token(token: &str) -> bool {
    token.starts_with(ACCOUNT_TOKEN_PREFIX)
}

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
    /// The team wallet (Graphrt Studio); `None` charges a personal wallet.
    pub team_id: Option<String>,
    /// The account of the personal wallet (`x-graphrt-user`); not used when a team is set.
    pub user_id: Option<String>,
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
        let user_id = setting(SETTING_USER_ID, ENV_USER_ID);
        Self::new(&base_url, team_id.as_deref())?.with_user(user_id.as_deref())
    }

    /// A checked configuration.
    pub fn new(base_url: &str, team_id: Option<&str>) -> AppResult<Self> {
        let base_url = base_url.trim().trim_end_matches('/').to_owned();
        require_secure_endpoint(&base_url, "the Graphrt router address")
            .map_err(|error| AppError::InvalidInput(error.to_string()))?;
        let team_id = team_id.map(str::trim).filter(|team| !team.is_empty());
        if let Some(team) = team_id {
            if !is_valid_owner_id(team) {
                return Err(AppError::InvalidInput("the team id can only have letters, digits and - _ : .".into()));
            }
        }
        Ok(Self { base_url, team_id: team_id.map(str::to_owned), user_id: None })
    }

    /// The same configuration charging the personal wallet of `user_id` (ignored with a team).
    ///
    /// # Errors
    /// `InvalidInput` for an id with characters a header cannot carry.
    pub fn with_user(mut self, user_id: Option<&str>) -> AppResult<Self> {
        let user_id = user_id.map(str::trim).filter(|user| !user.is_empty());
        if let Some(user) = user_id {
            if !is_valid_owner_id(user) {
                return Err(AppError::InvalidInput("the account id can only have letters, digits and - _ : .".into()));
            }
        }
        self.user_id = user_id.map(str::to_owned);
        Ok(self)
    }
}

fn is_valid_owner_id(id: &str) -> bool {
    id.len() <= MAX_TEAM_ID_LEN && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_:.".contains(&byte))
}

tokio::task_local! {
    static ACTOR: String;
    static TASK_HINT: Option<&'static str>;
    static SESSION: String;
    static FIT_OUTPUT: ();
    static PINNED_TIER: &'static str;
}

/// Runs `future` so every Graphrt Credit request made inside it names one conversation
/// (`x-graphrt-session`), which the router needs to keep the same tier from the first call of a
/// build to the last repair. A task spawned inside does not inherit it.
pub async fn with_session<F: Future>(session: &str, future: F) -> F::Output {
    SESSION.scope(clean_header_value(session, MAX_ACTOR_LEN), future).await
}

/// Runs `future` so every Graphrt Credit request made inside it asks the router to fit the output limit to the
/// balance (`x-graphrt-fit-output: balance`): a call that would be refused because the balance cannot hold the
/// whole limit is let through with a smaller one, and its reply may stop short (`finish_reason` length). The
/// builder asks for it on small repairs only; a first draft that stops short would be a half workflow.
pub async fn with_fit_output<F: Future>(future: F) -> F::Output {
    FIT_OUTPUT.scope((), future).await
}

/// Runs `future` so every Graphrt Credit request made inside it asks for `tier` (`x-graphrt-pin-tier`) instead of
/// the one the router scored. The builder pins `standard` on the repair rounds that follow the first draft: they are
/// short messages full of error text, which the router scores unsure and raises a tier for, and a repair does not
/// need the first draft's model. The first draft is not wrapped, so the router picks its tier.
pub async fn with_pinned_tier<F: Future>(tier: &'static str, future: F) -> F::Output {
    PINNED_TIER.scope(tier, future).await
}

/// The tier the current call is pinned to (`with_pinned_tier`), for the tests.
#[cfg(test)]
pub(crate) fn current_pinned_tier() -> Option<&'static str> {
    PINNED_TIER.try_with(|tier| *tier).ok()
}

/// The conversation of the current call (`with_session`), if it is inside one.
#[cfg(test)]
pub(crate) fn current_session() -> Option<String> {
    SESSION.try_with(Clone::clone).ok()
}

/// A model whose every call names one conversation: the builder wraps its model once per build or
/// revision, so the draft, the repair rounds and the continuations are one conversation for the
/// router. Only the call itself is scoped, so the build's own future gets no deeper.
#[derive(Debug)]
pub struct SessionModel {
    inner: Arc<dyn ChatModel>,
    session: String,
}

impl SessionModel {
    /// `inner` with a fresh conversation id.
    #[must_use]
    pub fn new_conversation(inner: Arc<dyn ChatModel>) -> Arc<dyn ChatModel> {
        Arc::new(Self { inner, session: uuid::Uuid::new_v4().to_string() })
    }

    /// `inner` in the conversation named by `key`: every call made with it, in any change to the same agent, is
    /// one conversation for the router (the prompt cache and the tier it remembers are the conversation's).
    #[must_use]
    pub fn conversation_of(inner: Arc<dyn ChatModel>, key: &str) -> Arc<dyn ChatModel> {
        Arc::new(Self { inner, session: clean_header_value(&format!("agent-{key}"), MAX_ACTOR_LEN) })
    }
}

impl ChatModel for SessionModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        Box::pin(with_session(&self.session, self.inner.chat(request)))
    }
}

/// Runs `future` so every Graphrt Credit request made inside it names `actor` (the member who
/// pressed the button), for the team wallet's usage list. Graphrt Studio wraps each member's
/// request in it; the desktop app has no use for it. A task started inside with
/// [`crate::host::spawn`] (the run a Test starts, a chain, a check) keeps naming the member
/// ([`carry_actor`]); a plain `tokio::spawn` does not.
pub async fn with_actor<F: Future>(actor: &str, future: F) -> F::Output {
    ACTOR.scope(clean_header_value(actor, MAX_ACTOR_LEN), future).await
}

/// `future` inside the [`with_actor`] scope it is created in, so background work a member's request
/// starts names that member when it reaches the router; outside a scope it is `future` as it is (no
/// one is named: work nobody asked for, such as a schedule tick, is never given a member).
pub(crate) fn carry_actor<F: Future>(
    future: F,
) -> futures::future::Either<tokio::task::futures::TaskLocalFuture<String, F>, F> {
    match ACTOR.try_with(Clone::clone) {
        Ok(actor) => futures::future::Either::Left(ACTOR.scope(actor, future)),
        Err(_) => futures::future::Either::Right(future),
    }
}

/// `value` as a header can carry it: printable ASCII only, cut to `max` characters.
fn clean_header_value(value: &str, max: usize) -> String {
    value.chars().filter(|character| character.is_ascii_graphic() || *character == ' ').take(max).collect()
}

/// Confirmations waiting for the next request, by token and member. Per member, so on a team
/// server one person's "yes" never confirms what another member's step costs. The value is the
/// router's `confirm_token` when the refusal carried one.
type Confirmations = std::collections::HashMap<(u64, String), Option<String>>;
static CONFIRMED: Mutex<Option<Confirmations>> = Mutex::new(None);

fn token_fingerprint(token: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    token.hash(&mut hasher);
    hasher.finish()
}

/// The member of the current request (`with_actor`), or empty for the desktop app.
pub(crate) fn current_actor() -> String {
    ACTOR.try_with(Clone::clone).unwrap_or_default()
}

/// What an online copy of an agent needs to write with Graphrt Credit (graphrt's `graphrt` provider, from
/// `GRAPHRT_ROUTER_URL`, `GRAPHRT_ROUTER_TOKEN`, `GRAPHRT_ROUTER_TEAM` and `GRAPHRT_ROUTER_ACTOR`): the router, the
/// team whose wallet pays, and the member who put it online, whom the router records for every call. The token is
/// read when the deploy copies it (`deploy::plan::KeySource::RouterServiceToken`), never kept here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineCredit {
    pub url: String,
    pub team_id: String,
    pub actor: String,
}

/// The environment variables of an online copy's `graphrt` provider.
pub mod online_env {
    pub const URL: &str = "GRAPHRT_ROUTER_URL";
    pub const TOKEN: &str = "GRAPHRT_ROUTER_TOKEN";
    pub const TEAM: &str = "GRAPHRT_ROUTER_TEAM";
    pub const ACTOR: &str = "GRAPHRT_ROUTER_ACTOR";
}

/// Graphrt Credit for an online copy, or `None` when this host cannot give it: only a team server (Graphrt
/// Studio) can, with a team in settings, a service token (a person's own account token lives ten minutes and stays
/// on this computer) and a member in scope ([`with_actor`]: who presses Publish). The desktop app has no member.
///
/// # Errors
/// Settings or credential store failures.
pub fn online_credit(
    db: &Database,
    credentials: &crate::credentials::CredentialStore,
) -> AppResult<Option<OnlineCredit>> {
    let Ok(config) = RouterConfig::load(db) else { return Ok(None) };
    let Some(team_id) = config.team_id else { return Ok(None) };
    let service = credentials
        .read_api_key(crate::credentials::ModelProvider::Graphrt)?
        .is_some_and(|token| !token.trim().is_empty() && !is_account_token(&token));
    let actor = current_actor();
    if !service || actor.is_empty() {
        return Ok(None);
    }
    Ok(Some(OnlineCredit { url: config.base_url, team_id, actor }))
}

/// The person agreed to the step the router asked to confirm: the next request made with `token`
/// (by the member of the current [`with_actor`] scope) says so in `x-graphrt-confirm`, once, with
/// `confirm_token` when the router gave one (it is bound to the member and the request) and
/// `true` otherwise.
pub fn confirm_next_request(token: &str, confirm_token: Option<&str>) {
    let confirm_token = confirm_token.map(str::trim).filter(|value| !value.is_empty() && value.len() <= 512);
    if let Ok(mut confirmed) = CONFIRMED.lock() {
        confirmed
            .get_or_insert_with(Confirmations::new)
            .insert((token_fingerprint(token), current_actor()), confirm_token.map(str::to_owned));
    }
}

/// Whether the person agreed (for the member of the current [`with_actor`] scope) to a step that waits for
/// it, without using the confirmation up: the request that goes again does that.
fn is_confirmed_for_current_actor() -> bool {
    let actor = current_actor();
    CONFIRMED
        .lock()
        .ok()
        .and_then(|confirmed| confirmed.as_ref().map(|map| map.keys().any(|(_, member)| *member == actor)))
        .unwrap_or(false)
}

/// Waits up to `timeout` for the person's "yes" to a step Graphrt Credit asked to confirm (the dialog calls
/// [`confirm_next_request`]); `true` as soon as it is there. A build that stops at a `confirm_required` waits
/// here and goes on with the same request, instead of failing after the calls it already paid.
pub async fn wait_for_confirmation(timeout: std::time::Duration) -> bool {
    let started = std::time::Instant::now();
    loop {
        if is_confirmed_for_current_actor() {
            return true;
        }
        if started.elapsed() >= timeout {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

/// What to send in `x-graphrt-confirm` for the next request with `token`, if it is confirmed;
/// asking uses the confirmation up.
pub(crate) fn take_confirmation(token: &str) -> Option<String> {
    let mut confirmed = CONFIRMED.lock().ok()?;
    let waiting = confirmed.as_mut()?.remove(&(token_fingerprint(token), current_actor()))?;
    Some(waiting.unwrap_or_else(|| "true".to_owned()))
}

/// The routing hint word for a request, when it has a fitting one. The router reads
/// `x-graphrt-task` only for the routed model and knows words such as `extract`, `summarize` and
/// `analyze`; a structured (JSON) answer is an extraction, a free text one is left to the router's
/// own scoring (tool calls are served like any other request).
pub fn task_hint(request: &ChatRequest) -> Option<&'static str> {
    if request.response_format.is_some() {
        Some("extract")
    } else {
        None
    }
}

/// The headers that say whose credit a request spends. A person's own token (an account token)
/// names no account and no actor: the router takes them from collab, and only the team can be
/// chosen. A service token names the team with the member, or the account of a personal wallet.
pub(crate) fn owner_headers(
    token: &str,
    team_id: Option<&str>,
    user_id: Option<&str>,
    actor: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    let service = !is_account_token(token);
    if let Some(team) = team_id {
        headers.push(("x-graphrt-team", team.to_owned()));
        if let Some(actor) = actor.filter(|actor| service && !actor.is_empty()) {
            headers.push(("x-graphrt-actor", actor.to_owned()));
        }
    } else if let Some(user) = user_id.filter(|_| service) {
        headers.push(("x-graphrt-user", user.to_owned()));
    }
    headers
}

/// The token and the headers of every request, asked right before it is sent.
struct RouterHeaders {
    token: String,
    team_id: Option<String>,
    user_id: Option<String>,
}

impl fmt::Debug for RouterHeaders {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RouterHeaders")
            .field("token", &"<redacted>")
            .field("team_id", &self.team_id)
            .field("user_id", &self.user_id)
            .finish()
    }
}

impl CredentialSource for RouterHeaders {
    fn credential<'a>(&'a self, _provider: &'a str) -> BoxFuture<'a, Result<Credential, LlmError>> {
        Box::pin(async move {
            // A signed in account has a new access token every few minutes: asked per request.
            let token = account::resolve_token(&self.token).await.map_err(|error| match error {
                AppError::Credentials(message) => LlmError::Auth(message),
                other => LlmError::Network(other.to_string()),
            })?;
            let mut credential = Credential::new(token.clone());
            let actor = current_actor();
            for (name, value) in owner_headers(&token, self.team_id.as_deref(), self.user_id.as_deref(), Some(&actor)) {
                credential = credential.header(name, value);
            }
            if let Ok(session) = SESSION.try_with(Clone::clone) {
                if !session.is_empty() {
                    credential = credential.header("x-graphrt-run-id", session.clone());
                    credential = credential.header("x-graphrt-session", session);
                }
            }
            if let Ok(tier) = PINNED_TIER.try_with(|tier| *tier) {
                credential = credential.header("x-graphrt-pin-tier", tier);
            }
            if FIT_OUTPUT.try_with(|()| ()).is_ok() {
                credential = credential.header("x-graphrt-fit-output", "balance");
            }
            if let Ok(Some(hint)) = TASK_HINT.try_with(|hint| *hint) {
                credential = credential.header("x-graphrt-task", hint);
            }
            // Keyed by what is stored (the marker stays the same as the access token changes).
            if let Some(confirm) = take_confirmation(&self.token) {
                credential = credential.header("x-graphrt-confirm", confirm);
            }
            Ok(credential)
        })
    }
}

/// The ids of the models the router serves and prices (`GET /v1/models`), for the build modes that name models
/// (`build_modes.yaml`): a mode is offered only once the router lists its models.
///
/// # Errors
/// `Credentials` when the router rejects the token; `Model` when it cannot be reached or answers something else.
pub async fn served_models(config: &RouterConfig, token: &str) -> AppResult<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Listed {
        id: String,
    }
    #[derive(serde::Deserialize)]
    struct Models {
        data: Vec<Listed>,
    }
    let token = &account::resolve_token(token).await?;
    let client = crate::conversations::channels::channel_http_client()?;
    let mut request = client
        .get(format!("{}/models", config.base_url))
        .bearer_auth(token)
        .timeout(std::time::Duration::from_secs(10));
    for (name, value) in owner_headers(token, config.team_id.as_deref(), config.user_id.as_deref(), None) {
        request = request.header(name, value);
    }
    let response = request
        .send()
        .await
        .map_err(|_| AppError::Model("could not reach Graphrt Credit; check the internet connection".into()))?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(AppError::Credentials("Graphrt Credit did not accept this token".into()));
    }
    if !status.is_success() {
        return Err(AppError::Model(format!("Graphrt Credit answered {status} for its models")));
    }
    let models: Models = response.json().await.map_err(|_| {
        AppError::Model("Graphrt Credit listed its models in a form this app does not understand".into())
    })?;
    Ok(models.data.into_iter().map(|model| model.id).collect())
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
    openai.credentials =
        Some(Arc::new(RouterHeaders { token, team_id: config.team_id.clone(), user_id: config.user_id.clone() }));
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
