//! Azure OpenAI: the resource endpoint and deployment names people connect (settings, not
//! secret), the chat client built from them, and the connection check of the Connect button.
//!
//! The app talks to the resource's v1 API (`<endpoint>/openai/v1`, graphrt's
//! [`OpenAiConfig::azure`]): a step's model name is a deployment name, so one connection
//! serves every deployment and steps of one flow can use different ones. The v1 API takes no
//! `api-version`; one is sent only when people set it (preview features). The key lives in the
//! keychain like every provider key (`CredentialStore::set_api_key`), never in settings, logs
//! or check results.
//!
//! Online, a deployed `graphrt serve` builds the same provider from `AZURE_OPENAI_ENDPOINT`,
//! `AZURE_OPENAI_API_KEY` and, when set, `AZURE_OPENAI_API_VERSION` (graphrt#219), copied as
//! deploy secrets (`deploy::plan`).

use std::sync::{Arc, Once};
use std::time::Duration;

use graphrt_llm::openai::{OpenAiConfig, OpenAiModel};
use graphrt_llm::ChatModel;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

use crate::error::{AppError, AppResult};
use crate::storage::Database;

/// Setting keys in `storage::settings`.
pub const SETTING_ENDPOINT: &str = "azure_openai_endpoint";
pub const SETTING_DEPLOYMENTS: &str = "azure_openai_deployments";
pub const SETTING_API_VERSION: &str = "azure_openai_api_version";
pub const SETTING_EMBEDDING_DEPLOYMENT: &str = "azure_openai_embedding_deployment";

/// The variables a deployed `graphrt serve` reads Azure OpenAI from.
pub const ENDPOINT_ENV: &str = "AZURE_OPENAI_ENDPOINT";
pub const API_KEY_ENV: &str = "AZURE_OPENAI_API_KEY";
pub const API_VERSION_ENV: &str = "AZURE_OPENAI_API_VERSION";

/// The v1 API's path under the resource endpoint.
const V1_PATH: &str = "/openai/v1";
/// Most deployments one connection lists (a picker, not an inventory).
pub const MAX_DEPLOYMENTS: usize = 50;
/// Azure caps deployment names at 64 characters.
const MAX_DEPLOYMENT_NAME_CHARS: usize = 64;
/// Longest `api-version` accepted (`2025-04-01-preview` is 18).
const MAX_API_VERSION_CHARS: usize = 32;
/// Longest Azure error message a check passes on.
const MAX_MESSAGE_CHARS: usize = 300;
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// What people connected, as stored: the resource endpoint (`https://<resource>.openai.azure.com`,
/// no path), the deployment names in their order, and an optional `api-version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureOpenAiSettings {
    pub endpoint: String,
    pub deployments: Vec<String>,
    pub api_version: Option<String>,
    /// The deployment of an embedding model knowledge bases can use (`EmbeddingChoice::AzureOpenai`).
    #[serde(default)]
    pub embedding_deployment: Option<String>,
}

impl AzureOpenAiSettings {
    /// Checks and tidies what the Connect form sent: the endpoint becomes the resource root,
    /// deployment names are trimmed and kept once, a blank `api-version` is none.
    ///
    /// # Errors
    /// `InvalidInput` in plain words for an endpoint that is not an `https` address, no
    /// deployment, a deployment name Azure would not accept, or an odd `api-version`.
    pub fn from_input(
        endpoint: &str,
        deployments: &[String],
        api_version: Option<&str>,
        embedding_deployment: Option<&str>,
    ) -> AppResult<Self> {
        let embedding_deployment = match embedding_deployment.map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) if is_valid_deployment_name(name) => Some(name.to_owned()),
            Some(name) => {
                return Err(AppError::InvalidInput(format!(
                    "\"{name}\" is not a deployment name: use the name from Azure AI Foundry › Deployments (letters, \
                     digits, - _ and .)"
                )))
            }
            None => None,
        };
        Ok(Self {
            endpoint: normalize_endpoint(endpoint)?,
            deployments: normalize_deployments(deployments)?,
            api_version: normalize_api_version(api_version)?,
            embedding_deployment,
        })
    }

    /// The embeddings client of `embedding_deployment` for knowledge bases: the v1 API, the key
    /// in the `api-key` header (graphrt-rag's OpenAI-protocol embedder). `None` without one.
    pub fn embedder_config(&self, api_key: graphrt_rag::Secret) -> Option<graphrt_rag::OpenAiEmbedderConfig> {
        let deployment = self.embedding_deployment.as_deref()?;
        let mut config = graphrt_rag::OpenAiEmbedderConfig::new(self.base_url(), deployment);
        config.http.api_key = api_key;
        config.http.api_key_header = Some("api-key".to_owned());
        Some(config)
    }

    /// The v1 API root, e.g. `https://acme.openai.azure.com/openai/v1`.
    pub fn base_url(&self) -> String {
        format!("{}{V1_PATH}", self.endpoint)
    }

    /// The client of one key: the key in the `api-key` header, `max_completion_tokens`, and
    /// `api-version` in the query when set.
    ///
    /// # Errors
    /// `Model` when graphrt refuses the endpoint (it is checked on save, so only for settings
    /// edited by hand).
    pub fn chat_model(&self, api_key: String) -> AppResult<Arc<dyn ChatModel>> {
        let model_error = |error: graphrt_llm::LlmError| {
            AppError::Model(format!("could not set up the Azure OpenAI client: {error}"))
        };
        let mut config = OpenAiConfig::azure(&self.endpoint, api_key).map_err(model_error)?;
        if let Some(version) = &self.api_version {
            config.query.push(("api-version".to_owned(), version.clone()));
        }
        Ok(Arc::new(OpenAiModel::new(config).map_err(model_error)?))
    }

    /// The model new agents use when Azure OpenAI is the default: the first deployment.
    pub fn first_deployment(&self) -> Option<&str> {
        self.deployments.first().map(String::as_str)
    }
}

/// `https://<host>` of what people pasted (the portal's endpoint, a deployment URL...):
/// graphrt's rule for the v1 root, without the path.
fn normalize_endpoint(endpoint: &str) -> AppResult<String> {
    if endpoint.trim().is_empty() {
        return Err(AppError::InvalidInput("Paste the endpoint of your Azure OpenAI resource".into()));
    }
    let root = graphrt_llm::openai::azure_openai_v1_base_url(endpoint).map_err(|_| {
        AppError::InvalidInput(
            "The endpoint should look like https://your-resource.openai.azure.com (Azure portal › your resource › \
             Keys and Endpoint)"
                .into(),
        )
    })?;
    Ok(root.trim_end_matches(V1_PATH).to_owned())
}

/// Azure deployment names: letters, digits, `-`, `_` and `.`, at most 64 characters.
fn is_valid_deployment_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_DEPLOYMENT_NAME_CHARS
        && name.chars().all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
}

fn normalize_deployments(deployments: &[String]) -> AppResult<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for name in deployments.iter().map(|name| name.trim()).filter(|name| !name.is_empty()) {
        if !is_valid_deployment_name(name) {
            return Err(AppError::InvalidInput(format!(
                "\"{name}\" is not a deployment name: use the name from Azure AI Foundry › Deployments (letters, \
                 digits, - _ and .)"
            )));
        }
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    if names.is_empty() {
        return Err(AppError::InvalidInput("Add the name of at least one deployment".into()));
    }
    if names.len() > MAX_DEPLOYMENTS {
        return Err(AppError::InvalidInput(format!("Add at most {MAX_DEPLOYMENTS} deployments")));
    }
    Ok(names)
}

fn normalize_api_version(api_version: Option<&str>) -> AppResult<Option<String>> {
    let Some(version) = api_version.map(str::trim).filter(|version| !version.is_empty()) else {
        return Ok(None);
    };
    let valid = version.len() <= MAX_API_VERSION_CHARS
        && version.chars().all(|character| character.is_ascii_alphanumeric() || character == '-');
    if !valid {
        return Err(AppError::InvalidInput(format!("\"{version}\" is not an API version (for example: preview)")));
    }
    Ok(Some(version.to_owned()))
}

/// The stored connection, or `None` when no endpoint or no deployment is saved. Unreadable
/// settings count as none (logged).
pub fn load(db: &Database) -> Option<AzureOpenAiSettings> {
    let read = |key: &str| match db.get_setting(key) {
        Ok(value) => value.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()),
        Err(error) => {
            log::warn!("could not read setting `{key}`: {error}");
            None
        }
    };
    let endpoint = read(SETTING_ENDPOINT)?;
    let deployments: Vec<String> = match serde_json::from_str(&read(SETTING_DEPLOYMENTS)?) {
        Ok(deployments) => deployments,
        Err(error) => {
            log::warn!("ignoring unreadable Azure OpenAI deployments: {error}");
            return None;
        }
    };
    if deployments.is_empty() {
        return None;
    }
    Some(AzureOpenAiSettings {
        endpoint,
        deployments,
        api_version: read(SETTING_API_VERSION),
        embedding_deployment: read(SETTING_EMBEDDING_DEPLOYMENT),
    })
}

/// Saves the connection (not the key).
///
/// # Errors
/// Settings failures.
pub fn save(db: &Database, settings: &AzureOpenAiSettings) -> AppResult<()> {
    db.set_setting(SETTING_ENDPOINT, &settings.endpoint)?;
    db.set_setting(SETTING_DEPLOYMENTS, &serde_json::to_string(&settings.deployments)?)?;
    db.set_setting(SETTING_API_VERSION, settings.api_version.as_deref().unwrap_or_default())?;
    db.set_setting(SETTING_EMBEDDING_DEPLOYMENT, settings.embedding_deployment.as_deref().unwrap_or_default())?;
    Ok(())
}

/// Forgets the connection (the key is removed separately).
///
/// # Errors
/// Settings failures.
pub fn clear(db: &Database) -> AppResult<()> {
    for key in [SETTING_ENDPOINT, SETTING_DEPLOYMENTS, SETTING_API_VERSION, SETTING_EMBEDDING_DEPLOYMENT] {
        db.set_setting(key, "")?;
    }
    Ok(())
}

/// Why a connection check failed, for people who run a business: the UI words each kind
/// (`connections.azureProblems`), so nothing here is shown as is but `message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum AzureProblem {
    /// Nothing answered at the endpoint (a typo in the address, no network, a private resource).
    EndpointUnreachable,
    /// Something answered, but not an Azure OpenAI resource's v1 API.
    NotAzureOpenAi,
    /// Azure refused the key (wrong key, or the key of another resource).
    KeyRejected,
    /// The resource has no deployment of that name.
    DeploymentNotFound { deployment: String },
    /// The deployment exists but cannot chat (an embeddings or image model).
    NotAChatDeployment { deployment: String },
    /// The embedding deployment exists but cannot make embeddings (a chat or image model).
    NotAnEmbeddingDeployment { deployment: String },
    /// Azure answered something else; `message` is Azure's own (never the key).
    Unexpected { status: u16, message: String, deployment: Option<String> },
}

/// What the Connect button found. Saved only when `ok`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureCheck {
    pub ok: bool,
    pub problems: Vec<AzureProblem>,
    /// Deployments that answered (or exist but were busy).
    pub reachable_deployments: Vec<String>,
}

/// One HTTP exchange of the check; the app uses reqwest, tests a fake Azure server.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Json,
}

/// Asks Azure, lightly: the model list (no tokens) proves the endpoint and the key, then one
/// tiny chat request per deployment (16 output tokens at most) proves each deployment exists
/// and can chat. Stops at the first endpoint or key problem: every deployment would fail the same.
pub async fn check(settings: &AzureOpenAiSettings, api_key: &str) -> AzureCheck {
    let client = match http_client() {
        Ok(client) => client,
        Err(error) => {
            return AzureCheck {
                ok: false,
                problems: vec![AzureProblem::Unexpected { status: 0, message: error.to_string(), deployment: None }],
                reachable_deployments: Vec::new(),
            }
        }
    };
    let mut problems = Vec::new();
    let list = send(&client, settings, api_key, "models", None).await;
    if let Some(problem) = classify_list(list) {
        return AzureCheck { ok: false, problems: vec![problem], reachable_deployments: Vec::new() };
    }
    let mut reachable = Vec::new();
    for deployment in &settings.deployments {
        let body = json!({
            "model": deployment,
            "messages": [{ "role": "user", "content": "Reply with OK." }],
            "max_completion_tokens": 16,
        });
        let reply = send(&client, settings, api_key, "chat/completions", Some(&body)).await;
        match classify_chat(deployment, reply) {
            None => reachable.push(deployment.clone()),
            Some(problem @ (AzureProblem::KeyRejected | AzureProblem::EndpointUnreachable)) => {
                return AzureCheck { ok: false, problems: vec![problem], reachable_deployments: reachable };
            }
            Some(problem) => problems.push(problem),
        }
    }
    if let Some(deployment) = &settings.embedding_deployment {
        let body = json!({ "model": deployment, "input": ["OK"] });
        let reply = send(&client, settings, api_key, "embeddings", Some(&body)).await;
        match classify_embedding(deployment, reply) {
            None => reachable.push(deployment.clone()),
            Some(problem) => problems.push(problem),
        }
    }
    AzureCheck { ok: problems.is_empty(), problems, reachable_deployments: reachable }
}

fn http_client() -> AppResult<reqwest::Client> {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _already_installed = rustls::crypto::ring::default_provider().install_default();
    });
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(CHECK_TIMEOUT)
        // The key travels in a header: never follow a redirect elsewhere.
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("graphrt-desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| AppError::Internal(format!("could not set up the Azure OpenAI check: {error}")))
}

/// `GET` (no body) or `POST` `<v1 root>/<path>`; `None` when nothing answered.
async fn send(
    client: &reqwest::Client,
    settings: &AzureOpenAiSettings,
    api_key: &str,
    path: &str,
    body: Option<&Json>,
) -> Option<Reply> {
    // The API version is letters, digits and `-` only (checked on input): safe in a query as is.
    let url = match &settings.api_version {
        Some(version) => format!("{}/{path}?api-version={version}", settings.base_url()),
        None => format!("{}/{path}", settings.base_url()),
    };
    let request = match body {
        Some(body) => client.post(&url).json(body),
        None => client.get(&url),
    }
    .header("api-key", api_key);
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            // reqwest's error names the URL, never the header: fine for the log.
            log::info!("Azure OpenAI check: no answer from {url}: {error}");
            return None;
        }
    };
    let status = response.status().as_u16();
    let body = response.json::<Json>().await.unwrap_or(Json::Null);
    Some(Reply { status, body })
}

/// Azure's error `code` and `message` (`{"error": {"code", "message"}}`).
fn azure_error(body: &Json) -> (String, String) {
    let error = &body["error"];
    let code = error["code"].as_str().unwrap_or_default().to_owned();
    let message: String = error["message"].as_str().unwrap_or_default().chars().take(MAX_MESSAGE_CHARS).collect();
    (code, message)
}

/// The model list: the endpoint and the key.
fn classify_list(reply: Option<Reply>) -> Option<AzureProblem> {
    let Some(reply) = reply else { return Some(AzureProblem::EndpointUnreachable) };
    match reply.status {
        200..=299 if reply.body.get("data").is_some() => None,
        200..=299 | 404 => Some(AzureProblem::NotAzureOpenAi),
        401 | 403 => Some(AzureProblem::KeyRejected),
        status => {
            let (_, message) = azure_error(&reply.body);
            Some(AzureProblem::Unexpected { status, message, deployment: None })
        }
    }
}

/// The embedding deployment's one-word request: a chat model there cannot make embeddings.
fn classify_embedding(deployment: &str, reply: Option<Reply>) -> Option<AzureProblem> {
    match classify_chat(deployment, reply)? {
        AzureProblem::NotAChatDeployment { deployment } => Some(AzureProblem::NotAnEmbeddingDeployment { deployment }),
        other => Some(other),
    }
}

/// One deployment's tiny chat request. Busy (429) still proves the deployment exists.
fn classify_chat(deployment: &str, reply: Option<Reply>) -> Option<AzureProblem> {
    let Some(reply) = reply else { return Some(AzureProblem::EndpointUnreachable) };
    let (code, message) = azure_error(&reply.body);
    let deployment = deployment.to_owned();
    match reply.status {
        200..=299 | 429 => None,
        401 | 403 => Some(AzureProblem::KeyRejected),
        404 => Some(AzureProblem::DeploymentNotFound { deployment }),
        400 if code == "OperationNotSupported" => Some(AzureProblem::NotAChatDeployment { deployment }),
        400 if code == "DeploymentNotFound" || code == "model_not_found" => {
            Some(AzureProblem::DeploymentNotFound { deployment })
        }
        status => Some(AzureProblem::Unexpected { status, message, deployment: Some(deployment) }),
    }
}

#[cfg(test)]
mod tests;
