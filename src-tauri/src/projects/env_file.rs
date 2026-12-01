//! "Use this file": with the person's explicit go-ahead, the app reads the project's env file
//! once and keeps the values the project needs where it keeps every credential (the
//! keychain; the Azure endpoint, which is not secret, in settings). Nothing else of the file
//! is kept, the file is never copied, and no value is logged, returned or shown.
//!
//! Like `graphrt run`, a file other users can read or change is refused (`chmod 600`).

use std::path::Path;

use serde::Serialize;

use super::needs::{CredentialNeed, NeedKind};
use crate::credentials::{CredentialStore, ModelProvider};
use crate::error::{AppError, AppResult};
use crate::storage::Database;

/// Largest env file read.
const MAX_ENV_FILE_BYTES: u64 = 256 * 1024;

/// What "Use this file" did, by variable name only.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvFileResult {
    /// Variables kept in the app.
    pub saved: Vec<String>,
    /// Variables the project needs that the file does not have.
    pub missing: Vec<String>,
    /// The check of the Azure OpenAI connection when it did not pass (nothing of it was kept);
    /// the page words it like the Connect button of Connections does.
    pub azure_check: Option<crate::azure_openai::AzureCheck>,
}

/// The values of an env file as `name -> value`, after the privacy check.
///
/// # Errors
/// `InvalidInput` in plain words: no file, a file others can read, too large or unreadable.
pub fn read_private(path: &Path, written: &str) -> AppResult<Vec<(String, String)>> {
    let metadata = std::fs::metadata(path)
        .map_err(|_| AppError::InvalidInput(format!("the credential file {written} is not on this computer")))?;
    if !metadata.is_file() {
        return Err(AppError::InvalidInput(format!("{written} is not a file")));
    }
    check_private(&metadata, written)?;
    if metadata.len() > MAX_ENV_FILE_BYTES {
        return Err(AppError::InvalidInput(format!("{written} is larger than 256 KB, which no credential file is")));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| AppError::InvalidInput(format!("{written} could not be read ({})", error.kind())))?;
    Ok(parse(&text))
}

#[cfg(unix)]
fn check_private(metadata: &std::fs::Metadata, written: &str) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = metadata.permissions().mode() & 0o777;
    if mode & 0o077 != 0 {
        return Err(AppError::InvalidInput(format!(
            "other people on this computer can read or change {written}; make it private first (chmod 600 {written}) \
             and try again"
        )));
    }
    Ok(())
}

/// Windows has no mode bits; its folder permissions are left to the person.
#[cfg(not(unix))]
fn check_private(_metadata: &std::fs::Metadata, _written: &str) -> AppResult<()> {
    Ok(())
}

/// `KEY=VALUE` lines, `#` comments, an optional `export ` and optional quotes (graphrt's rules).
fn parse(text: &str) -> Vec<(String, String)> {
    let mut values = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let value = value.trim();
        let unquoted = strip_quotes(value, '"').or_else(|| strip_quotes(value, '\'')).unwrap_or(value);
        values.push((key.to_owned(), unquoted.to_owned()));
    }
    values
}

fn strip_quotes(value: &str, quote: char) -> Option<&str> {
    value.strip_prefix(quote).and_then(|inner| inner.strip_suffix(quote))
}

/// The value of `name` in `values` (the last one wins, as in a shell), when not blank.
fn value_of<'a>(values: &'a [(String, String)], name: &str) -> Option<&'a str> {
    values.iter().rev().find(|(key, _)| key == name).map(|(_, value)| value.as_str()).filter(|v| !v.trim().is_empty())
}

/// Keeps what `needs` ask for from `values`. Azure OpenAI is checked with Azure first, like the
/// Connect button does (`azure_deployments` are the deployments the project's workflows use),
/// and only kept when it answers.
///
/// # Errors
/// Keychain and settings failures; `InvalidInput` for an Azure endpoint that is not an address.
pub async fn apply(
    values: &[(String, String)],
    needs: &[CredentialNeed],
    azure_deployments: &[String],
    credentials: &CredentialStore,
    db: &Database,
) -> AppResult<EnvFileResult> {
    let mut result = EnvFileResult::default();
    for need in needs {
        match need.kind {
            NeedKind::WorkflowSecret => match value_of(values, &need.id) {
                Some(value) => {
                    credentials.set_workflow_secret(&need.id, value)?;
                    result.saved.push(need.id.clone());
                }
                None => result.missing.push(need.id.clone()),
            },
            NeedKind::ModelProvider => {
                let provider: ModelProvider = serde_json::from_value(serde_json::Value::String(need.id.clone()))?;
                let missing: Vec<String> =
                    need.env_names.iter().filter(|name| value_of(values, name).is_none()).cloned().collect();
                if !missing.is_empty() {
                    result.missing.extend(missing);
                    continue;
                }
                if provider == ModelProvider::AzureOpenai {
                    apply_azure(values, azure_deployments, credentials, db, &mut result).await?;
                    continue;
                }
                let Some(key) = need.env_names.first().and_then(|name| value_of(values, name)) else { continue };
                credentials.set_api_key(provider, key)?;
                result.saved.extend(need.env_names.iter().cloned());
            }
        }
    }
    Ok(result)
}

async fn apply_azure(
    values: &[(String, String)],
    azure_deployments: &[String],
    credentials: &CredentialStore,
    db: &Database,
    result: &mut EnvFileResult,
) -> AppResult<()> {
    use crate::azure_openai::{API_KEY_ENV, API_VERSION_ENV, ENDPOINT_ENV};
    let (Some(endpoint), Some(key)) = (value_of(values, ENDPOINT_ENV), value_of(values, API_KEY_ENV)) else {
        return Ok(());
    };
    // Deployments connected before stay, the project's are added.
    let mut deployments: Vec<String> = crate::azure_openai::load(db).map(|saved| saved.deployments).unwrap_or_default();
    for deployment in azure_deployments {
        if !deployments.contains(deployment) {
            deployments.push(deployment.clone());
        }
    }
    let embedding = crate::azure_openai::load(db).and_then(|saved| saved.embedding_deployment);
    let settings = crate::azure_openai::AzureOpenAiSettings::from_input(
        endpoint,
        &deployments,
        value_of(values, API_VERSION_ENV),
        embedding.as_deref(),
    )?;
    let check = crate::azure_openai::check(&settings, key).await;
    if !check.ok {
        result.azure_check = Some(check);
        return Ok(());
    }
    credentials.set_api_key(ModelProvider::AzureOpenai, key)?;
    crate::azure_openai::save(db, &settings)?;
    result.saved.extend([ENDPOINT_ENV.to_owned(), API_KEY_ENV.to_owned()]);
    if value_of(values, API_VERSION_ENV).is_some() {
        result.saved.push(API_VERSION_ENV.to_owned());
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_like_graphrt() {
        let values = parse("# shop\nexport SHOP_API_KEY=\"abc\"\nEMPTY=\n  OTHER = 'x y'  \nnot a line\n");
        assert_eq!(
            values,
            [
                ("SHOP_API_KEY".to_owned(), "abc".to_owned()),
                ("EMPTY".to_owned(), String::new()),
                ("OTHER".to_owned(), "x y".to_owned())
            ]
        );
        assert_eq!(value_of(&values, "EMPTY"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_others_can_read_is_refused_and_says_how_to_fix_it() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shop.env");
        std::fs::write(&path, "SHOP_API_KEY=abc\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let error = read_private(&path, "~/shop.env").unwrap_err().to_string();
        assert!(error.contains("chmod 600 ~/shop.env"), "{error}");
        assert!(!error.contains("abc"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_private(&path, "~/shop.env").unwrap().len(), 1);
    }

    #[test]
    fn a_missing_file_is_named_as_written() {
        let error = read_private(Path::new("/nowhere/shop.env"), "~/shop.env").unwrap_err().to_string();
        assert!(error.contains("~/shop.env is not on this computer"), "{error}");
    }

    #[tokio::test]
    async fn keeps_only_what_the_project_needs_in_the_keychain() {
        let db = Database::open_in_memory().unwrap();
        let credentials = CredentialStore::in_memory();
        let needs = vec![
            CredentialNeed {
                kind: NeedKind::WorkflowSecret,
                id: "SHOP_API_KEY".into(),
                env_names: vec!["SHOP_API_KEY".into()],
                ready: false,
            },
            CredentialNeed {
                kind: NeedKind::WorkflowSecret,
                id: "SHOP_TOKEN".into(),
                env_names: vec!["SHOP_TOKEN".into()],
                ready: false,
            },
            CredentialNeed {
                kind: NeedKind::ModelProvider,
                id: "openai".into(),
                env_names: vec!["OPENAI_API_KEY".into()],
                ready: false,
            },
        ];
        let values = parse("SHOP_API_KEY=abc\nOPENAI_API_KEY=sk-test\nUNRELATED=keep-out\n");
        let result = apply(&values, &needs, &[], &credentials, &db).await.unwrap();
        assert_eq!(result.saved, ["SHOP_API_KEY", "OPENAI_API_KEY"]);
        assert_eq!(result.missing, ["SHOP_TOKEN"]);
        assert_eq!(credentials.read_workflow_secret("SHOP_API_KEY").unwrap().as_deref(), Some("abc"));
        assert!(!credentials.has_workflow_secret("UNRELATED").unwrap());
        assert!(crate::credentials::is_provider_ready(&credentials, &db, ModelProvider::Openai).unwrap());
    }
}
