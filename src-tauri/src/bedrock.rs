//! Amazon Bedrock: Claude (and the other Bedrock models) through the company's own AWS
//! account. People connect an AWS region, an access key and the model ids they use (settings,
//! not secret); the secret access key lives in the keychain like every provider key
//! (`CredentialStore::set_api_key`), never in settings, logs or check results.
//!
//! The app calls Bedrock's Converse API through graphrt's `bedrock` provider (SigV4 signed).
//! A step's model name is a Bedrock model id or inference profile id, e.g.
//! `us.anthropic.claude-haiku-4-5-20251001-v1:0`: newer Claude models only answer through an
//! inference profile, so the defaults are the `us.` profiles.
//!
//! Online, a deployed `graphrt serve` builds the same provider from `AWS_REGION`,
//! `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`, copied as deploy secrets (`deploy::plan`)
//! when the installed tools list `bedrock` (graphrt `deploy capabilities`, `model_providers`).
//! AWS Lambda refuses `AWS_*` secrets, so a Bedrock model does not go online there.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use graphrt_llm::bedrock::{AwsCredentials, BedrockAuth, BedrockConfig, BedrockModel};
use graphrt_llm::{ChatModel, ChatRequest, LlmError, Message};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::storage::Database;

/// Setting keys in `storage::settings`.
pub const SETTING_REGION: &str = "bedrock_region";
pub const SETTING_ACCESS_KEY_ID: &str = "bedrock_access_key_id";
pub const SETTING_MODELS: &str = "bedrock_models";

/// The variables a deployed `graphrt serve` reads Bedrock from.
pub const REGION_ENV: &str = "AWS_REGION";
pub const ACCESS_KEY_ID_ENV: &str = "AWS_ACCESS_KEY_ID";
pub const SECRET_ACCESS_KEY_ENV: &str = "AWS_SECRET_ACCESS_KEY";

/// The models offered when people connect without naming any: Claude Haiku 4.5 (small, the
/// recommended one) and Claude Sonnet 4.6, through their `us.` inference profiles.
pub const DEFAULT_MODELS: [&str; 2] = ["us.anthropic.claude-haiku-4-5-20251001-v1:0", "us.anthropic.claude-sonnet-4-6"];
/// The region offered by default (the `us.` profiles start there).
pub const DEFAULT_REGION: &str = "us-east-1";

/// Most models one connection lists (a picker, not an inventory).
pub const MAX_MODELS: usize = 50;
/// Bedrock model and inference profile ids are at most 2048 characters; real ones are short.
const MAX_MODEL_ID_CHARS: usize = 200;
/// Longest Bedrock error message a check passes on.
const MAX_MESSAGE_CHARS: usize = 300;
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// What people connected, as stored: the AWS region, the access key id (it names the key, the
/// secret part is in the keychain) and the model ids in their order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedrockSettings {
    pub region: String,
    pub access_key_id: String,
    pub models: Vec<String>,
}

impl BedrockSettings {
    /// Checks and tidies what the Connect form sent: a region like `us-east-1`, an access key id
    /// like `AKIA...`, model ids trimmed and kept once (the defaults when none is given).
    ///
    /// # Errors
    /// `InvalidInput` in plain words for a region, access key id or model id AWS would not accept.
    pub fn from_input(region: &str, access_key_id: &str, models: &[String]) -> AppResult<Self> {
        Ok(Self {
            region: normalize_region(region)?,
            access_key_id: normalize_access_key_id(access_key_id)?,
            models: normalize_models(models)?,
        })
    }

    /// The client of one secret access key.
    ///
    /// # Errors
    /// `Model` when graphrt refuses the region (it is checked on save, so only for settings
    /// edited by hand).
    pub fn chat_model(&self, secret_access_key: String) -> AppResult<Arc<dyn ChatModel>> {
        Ok(Arc::new(self.bedrock_model(secret_access_key, None)?))
    }

    fn bedrock_model(&self, secret_access_key: String, endpoint: Option<&str>) -> AppResult<BedrockModel> {
        let credentials =
            AwsCredentials { access_key_id: self.access_key_id.clone(), secret_access_key, session_token: None };
        let mut config = BedrockConfig::new(&self.region, BedrockAuth::SigV4(credentials));
        config.endpoint = endpoint.map(str::to_owned);
        BedrockModel::new(config)
            .map_err(|error| AppError::Model(format!("could not set up the Amazon Bedrock client: {error}")))
    }

    /// The model new agents use when Bedrock is the default: the first model.
    pub fn first_model(&self) -> Option<&str> {
        self.models.first().map(String::as_str)
    }
}

/// AWS regions: two lower case letters, words and a number, e.g. `us-east-1`, `eu-central-2`,
/// `us-gov-west-1`.
fn normalize_region(region: &str) -> AppResult<String> {
    let region = region.trim().to_ascii_lowercase();
    let parts: Vec<&str> = region.split('-').collect();
    let valid = parts.len() >= 3
        && parts.first().is_some_and(|area| area.len() == 2 && area.chars().all(|c| c.is_ascii_lowercase()))
        && parts.last().is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
        && parts.iter().all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric()));
    if !valid {
        return Err(AppError::InvalidInput(format!(
            "\"{region}\" is not an AWS region: use one like {DEFAULT_REGION} (AWS console › the region menu)"
        )));
    }
    Ok(region)
}

/// Access key ids: 16 to 128 upper case letters and digits, `AKIA...` for an IAM user.
fn normalize_access_key_id(access_key_id: &str) -> AppResult<String> {
    let id = access_key_id.trim();
    if id.is_empty() {
        return Err(AppError::InvalidInput("Paste the access key ID of your AWS access key".into()));
    }
    let valid = (16..=128).contains(&id.len()) && id.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    if !valid {
        return Err(AppError::InvalidInput(
            "The access key ID should look like AKIA followed by 16 letters and digits (AWS console › IAM › Users › \
             Security credentials)"
                .into(),
        ));
    }
    if id.starts_with("ASIA") {
        return Err(AppError::InvalidInput(
            "This is a temporary access key, which stops working within hours: create an access key of an IAM user \
             (it starts with AKIA)"
                .into(),
        ));
    }
    Ok(id.to_owned())
}

/// Bedrock model and inference profile ids: letters, digits and `. : _ -`, e.g.
/// `anthropic.claude-haiku-4-5-20251001-v1:0` or `us.anthropic.claude-sonnet-4-6`.
fn is_valid_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_MODEL_ID_CHARS
        && id.chars().all(|c| c.is_ascii_alphanumeric() || ".:_-".contains(c))
}

fn normalize_models(models: &[String]) -> AppResult<Vec<String>> {
    let mut ids: Vec<String> = Vec::new();
    for id in models.iter().map(|id| id.trim()).filter(|id| !id.is_empty()) {
        if !is_valid_model_id(id) {
            return Err(AppError::InvalidInput(format!(
                "\"{id}\" is not a Bedrock model ID: use the ID from Amazon Bedrock › Model catalog or Cross-region \
                 inference (for example {})",
                DEFAULT_MODELS[0]
            )));
        }
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_owned());
        }
    }
    if ids.is_empty() {
        ids = DEFAULT_MODELS.iter().map(|id| (*id).to_owned()).collect();
    }
    if ids.len() > MAX_MODELS {
        return Err(AppError::InvalidInput(format!("Add at most {MAX_MODELS} models")));
    }
    Ok(ids)
}

/// The stored connection, or `None` when no region, access key id or model is saved.
/// Unreadable settings count as none (logged).
pub fn load(db: &Database) -> Option<BedrockSettings> {
    let read = |key: &str| match db.get_setting(key) {
        Ok(value) => value.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()),
        Err(error) => {
            log::warn!("could not read setting `{key}`: {error}");
            None
        }
    };
    let region = read(SETTING_REGION)?;
    let access_key_id = read(SETTING_ACCESS_KEY_ID)?;
    let models: Vec<String> = match serde_json::from_str(&read(SETTING_MODELS)?) {
        Ok(models) => models,
        Err(error) => {
            log::warn!("ignoring unreadable Amazon Bedrock models: {error}");
            return None;
        }
    };
    if models.is_empty() {
        return None;
    }
    Some(BedrockSettings { region, access_key_id, models })
}

/// Saves the connection (not the secret access key).
///
/// # Errors
/// Settings failures.
pub fn save(db: &Database, settings: &BedrockSettings) -> AppResult<()> {
    db.set_setting(SETTING_REGION, &settings.region)?;
    db.set_setting(SETTING_ACCESS_KEY_ID, &settings.access_key_id)?;
    db.set_setting(SETTING_MODELS, &serde_json::to_string(&settings.models)?)?;
    Ok(())
}

/// Forgets the connection (the secret access key is removed separately).
///
/// # Errors
/// Settings failures.
pub fn clear(db: &Database) -> AppResult<()> {
    for key in [SETTING_REGION, SETTING_ACCESS_KEY_ID, SETTING_MODELS] {
        db.set_setting(key, "")?;
    }
    Ok(())
}

/// Why a connection check failed, for people who run a business: the UI words each kind
/// (`connections.bedrockProblems`), so nothing here is shown as is but `message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum BedrockProblem {
    /// Nothing answered (no network, or a region without Bedrock).
    Unreachable,
    /// AWS refused the access key (a wrong key id or secret, or a deleted key).
    KeyRejected,
    /// The key works but may not use the model (no IAM permission for `bedrock:InvokeModel`, or
    /// the model is not enabled in Bedrock › Model access).
    NoModelAccess { model: String, message: String },
    /// Bedrock does not know the model id in this region, or the model needs an inference profile.
    ModelNotFound { model: String, message: String },
    /// Bedrock answered something else; `message` is its own (never the key).
    Unexpected { message: String, model: Option<String> },
}

/// What the Connect button found. Saved only when `ok`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedrockCheck {
    pub ok: bool,
    pub problems: Vec<BedrockProblem>,
    /// Models that answered (or exist but were busy).
    pub reachable_models: Vec<String>,
}

/// Asks Bedrock, lightly: one tiny request per model (16 output tokens at most) proves the key,
/// the permission and the model. Stops at the first key or network problem: every model would
/// fail the same.
pub async fn check(settings: &BedrockSettings, secret_access_key: &str) -> BedrockCheck {
    check_at(settings, secret_access_key, None).await
}

async fn check_at(settings: &BedrockSettings, secret_access_key: &str, endpoint: Option<&str>) -> BedrockCheck {
    let model = match settings.bedrock_model(secret_access_key.to_owned(), endpoint) {
        Ok(model) => model,
        Err(error) => {
            return BedrockCheck {
                ok: false,
                problems: vec![BedrockProblem::Unexpected { message: error.to_string(), model: None }],
                reachable_models: Vec::new(),
            }
        }
    };
    let mut problems = Vec::new();
    let mut reachable = Vec::new();
    for id in &settings.models {
        let request = ChatRequest::new(id.clone(), vec![Message::user("Reply with OK.")]).with_max_tokens(16);
        let answer = tokio::time::timeout(CHECK_TIMEOUT, ask(&model, request)).await;
        let problem = match answer {
            Err(_) => Some(BedrockProblem::Unreachable),
            Ok(result) => classify(id, result, secret_access_key),
        };
        match problem {
            None => reachable.push(id.clone()),
            Some(problem @ (BedrockProblem::KeyRejected | BedrockProblem::Unreachable)) => {
                return BedrockCheck { ok: false, problems: vec![problem], reachable_models: reachable };
            }
            Some(problem) => problems.push(problem),
        }
    }
    BedrockCheck { ok: problems.is_empty(), problems, reachable_models: reachable }
}

/// The call up to its end, errors of the stream included.
async fn ask(model: &BedrockModel, request: ChatRequest) -> Result<(), LlmError> {
    let mut stream = model.chat(request).await?;
    while let Some(delta) = stream.next().await {
        delta?;
    }
    Ok(())
}

/// One model's tiny request. Busy (429) still proves the model answers this key.
fn classify(model: &str, result: Result<(), LlmError>, secret: &str) -> Option<BedrockProblem> {
    let error = match result {
        Ok(()) | Err(LlmError::RateLimit { .. }) => return None,
        Err(error) => error,
    };
    let message: String =
        graphrt_core::redact::redact_secrets(&error.to_string(), &[secret]).chars().take(MAX_MESSAGE_CHARS).collect();
    let lowered = message.to_ascii_lowercase();
    let model = model.to_owned();
    Some(match error {
        LlmError::Network(_) => BedrockProblem::Unreachable,
        LlmError::Auth(_)
            if lowered.contains("security token")
                || lowered.contains("signature")
                || lowered.contains("unrecognizedclient")
                || lowered.contains("invalidclienttokenid") =>
        {
            BedrockProblem::KeyRejected
        }
        LlmError::Auth(_) => BedrockProblem::NoModelAccess { model, message },
        LlmError::BadRequest(_)
            if lowered.contains("model identifier")
                || lowered.contains("inference profile")
                || lowered.contains("model not found")
                || lowered.contains("on-demand throughput") =>
        {
            BedrockProblem::ModelNotFound { model, message }
        }
        _ => BedrockProblem::Unexpected { message, model: Some(model) },
    })
}

#[cfg(test)]
mod tests;
