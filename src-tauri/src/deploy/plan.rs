//! Which keys an online copy of an agent needs ("Keys that will be copied"), by friendly name.
//!
//! Each becomes one `--secret NAME` of `graphrt deploy`; its value travels only as the
//! environment variable `NAME` of the graphrt process (see `cli.rs`), read here from the
//! keychain at deploy time and never stored anywhere else.

use serde::{Deserialize, Serialize};

use crate::azure_openai::AzureOpenAiSettings;
use crate::bedrock::BedrockSettings;
use crate::credentials::{CredentialStore, ModelProvider};
use crate::error::AppResult;
use crate::flow::FlowEnvVar;

/// Where a key's value is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    ProviderKey(ModelProvider),
    WorkflowSecret(String),
    PluginConfig {
        plugin: String,
        variable: String,
    },
    /// A chatbot channel credential (`CredentialStore::set_channel_secret`), by its name.
    ChannelSecret(String),
    /// A setting that is not secret but that the online copy reads from its environment all the
    /// same (Azure OpenAI's endpoint and API version), with its value.
    Setting(String),
    /// The team's service token of the Graphrt router (Graphrt Credit online). A person's own account token is
    /// never copied: it reads as missing.
    RouterServiceToken,
}

/// One key to copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyToCopy {
    /// The environment variable the online agent reads, e.g. `OPENAI_API_KEY`.
    pub env_name: String,
    pub friendly_name: String,
    /// Why the agent needs it, e.g. "So it can write answers".
    pub purpose: String,
    pub source: KeySource,
    pub is_saved: bool,
}

/// What the Review screen lists (no values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyToCopyView {
    pub friendly_name: String,
    pub purpose: String,
    pub is_saved: bool,
    /// For developers (Advanced): the variable name.
    pub env_name: String,
}

impl KeyToCopy {
    /// A channel credential the online copy reads as `env_name` (WhatsApp Business).
    pub fn channel_secret(env_name: &str, credential_name: &str) -> Self {
        Self::named_channel_secret(
            env_name,
            credential_name,
            "WhatsApp Business",
            "So it can answer customers on WhatsApp",
        )
    }

    /// A channel credential of another app (Telegram, Slack), listed under its own name.
    pub fn named_channel_secret(env_name: &str, credential_name: &str, friendly_name: &str, purpose: &str) -> Self {
        Self {
            env_name: env_name.to_owned(),
            friendly_name: friendly_name.to_owned(),
            purpose: purpose.to_owned(),
            source: KeySource::ChannelSecret(credential_name.to_owned()),
            is_saved: true,
        }
    }

    pub fn view(&self) -> KeyToCopyView {
        KeyToCopyView {
            friendly_name: self.friendly_name.clone(),
            purpose: self.purpose.clone(),
            is_saved: self.is_saved,
            env_name: self.env_name.clone(),
        }
    }
}

/// The variable graphrt reads an API provider's key from; `None` for local providers.
pub fn provider_key_env_name(provider: ModelProvider) -> Option<&'static str> {
    match provider {
        ModelProvider::Openai => Some("OPENAI_API_KEY"),
        ModelProvider::Anthropic => Some("ANTHROPIC_API_KEY"),
        ModelProvider::Gemini => Some("GEMINI_API_KEY"),
        ModelProvider::Deepseek => Some("DEEPSEEK_API_KEY"),
        ModelProvider::AzureOpenai => Some(crate::azure_openai::API_KEY_ENV),
        ModelProvider::Bedrock => Some(crate::bedrock::SECRET_ACCESS_KEY_ENV),
        _ => None,
    }
}

/// "OPENAI_API_KEY" → "Openai api key": a readable fallback name.
pub fn humanize_env_name(name: &str) -> String {
    let lower = name.replace('_', " ").to_lowercase();
    let mut characters = lower.chars();
    characters.next().map_or_else(String::new, |first| first.to_uppercase().chain(characters).collect())
}

/// A plugin the agent uses and the settings it reads (`permissions.env`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSettings {
    pub name: String,
    pub display_name: String,
    pub variables: Vec<String>,
}

/// The keys to copy, without duplicates (a workflow secret wins over a plugin setting of the
/// same name). Plugins that cannot run online (`skip_plugins`) bring none.
///
/// # Errors
/// `Credentials` when the keychain cannot be read.
pub fn keys_to_copy(
    credentials: &CredentialStore,
    model_providers: &[String],
    env: &[FlowEnvVar],
    plugins: &[PluginSettings],
    azure_openai: Option<&AzureOpenAiSettings>,
    bedrock: Option<&BedrockSettings>,
) -> AppResult<Vec<KeyToCopy>> {
    let mut keys: Vec<KeyToCopy> = Vec::new();
    let mut push = |key: KeyToCopy| {
        if !keys.iter().any(|known| known.env_name == key.env_name) {
            keys.push(key);
        }
    };
    for provider_name in model_providers {
        let Ok(provider) = serde_json::from_value::<ModelProvider>(serde_json::Value::String(provider_name.clone()))
        else {
            continue;
        };
        let Some(env_name) = provider_key_env_name(provider) else { continue };
        let friendly_name = if provider == ModelProvider::Bedrock {
            "Your AWS secret access key".to_owned()
        } else {
            format!("Your {} key", super::compatibility::api_provider_display_name(provider))
        };
        push(KeyToCopy {
            env_name: env_name.to_owned(),
            friendly_name,
            purpose: "So it can write answers".into(),
            source: KeySource::ProviderKey(provider),
            is_saved: credentials.read_provider_key_for_deploy(provider)?.is_some(),
        });
        if provider == ModelProvider::AzureOpenai {
            for key in azure_openai_settings_to_copy(azure_openai) {
                push(key);
            }
        }
        if provider == ModelProvider::Bedrock {
            for key in bedrock_settings_to_copy(bedrock) {
                push(key);
            }
        }
    }
    for variable in env {
        let is_saved = credentials.has_workflow_secret(&variable.name)?;
        if variable.has_default && !is_saved {
            continue;
        }
        push(KeyToCopy {
            env_name: variable.name.clone(),
            friendly_name: variable.description.clone().unwrap_or_else(|| humanize_env_name(&variable.name)),
            purpose: "Used by your agent's steps".into(),
            source: KeySource::WorkflowSecret(variable.name.clone()),
            is_saved,
        });
    }
    for plugin in plugins {
        for variable in &plugin.variables {
            push(KeyToCopy {
                env_name: variable.clone(),
                friendly_name: format!(
                    "{} access ({})",
                    plugin.display_name,
                    humanize_env_name(variable).to_lowercase()
                ),
                purpose: format!("So {} works online", plugin.display_name),
                source: KeySource::PluginConfig { plugin: plugin.name.clone(), variable: variable.clone() },
                is_saved: credentials.has_plugin_config(&plugin.name, variable)?,
            });
        }
    }
    Ok(keys)
}

/// Azure OpenAI's endpoint (and API version, when set): the online copy builds the provider from
/// them and the key (`AZURE_OPENAI_*`, graphrt#219). Not secret, but sent the same way.
fn azure_openai_settings_to_copy(settings: Option<&AzureOpenAiSettings>) -> Vec<KeyToCopy> {
    let setting = |env_name: &str, friendly_name: &str, value: Option<&str>| KeyToCopy {
        env_name: env_name.to_owned(),
        friendly_name: friendly_name.to_owned(),
        purpose: "So it can reach your Azure OpenAI deployments".into(),
        source: KeySource::Setting(value.unwrap_or_default().to_owned()),
        is_saved: value.is_some(),
    };
    let mut keys = vec![setting(
        crate::azure_openai::ENDPOINT_ENV,
        "Your Azure OpenAI endpoint",
        settings.map(|settings| settings.endpoint.as_str()),
    )];
    if let Some(version) = settings.and_then(|settings| settings.api_version.as_deref()) {
        keys.push(setting(crate::azure_openai::API_VERSION_ENV, "Your Azure OpenAI API version", Some(version)));
    }
    keys
}

/// Amazon Bedrock's access key id and region: the online copy builds the provider from them and
/// the secret access key (`AWS_*`, graphrt's `bedrock` provider). Not secret, but sent the same way.
fn bedrock_settings_to_copy(settings: Option<&BedrockSettings>) -> Vec<KeyToCopy> {
    let setting = |env_name: &str, friendly_name: &str, value: Option<&str>| KeyToCopy {
        env_name: env_name.to_owned(),
        friendly_name: friendly_name.to_owned(),
        purpose: "So it can reach your Amazon Bedrock models".into(),
        source: KeySource::Setting(value.unwrap_or_default().to_owned()),
        is_saved: value.is_some(),
    };
    vec![
        setting(
            crate::bedrock::ACCESS_KEY_ID_ENV,
            "Your AWS access key ID",
            settings.map(|settings| settings.access_key_id.as_str()),
        ),
        setting(crate::bedrock::REGION_ENV, "Your AWS region", settings.map(|settings| settings.region.as_str())),
    ]
}

/// Reads one key's value from the keychain (deploy time only).
pub fn read_key_value(credentials: &CredentialStore, key: &KeyToCopy) -> AppResult<Option<String>> {
    match &key.source {
        KeySource::ProviderKey(provider) => credentials.read_provider_key_for_deploy(*provider),
        KeySource::WorkflowSecret(name) => credentials.read_workflow_secret(name),
        KeySource::PluginConfig { plugin, variable } => credentials.read_plugin_config(plugin, variable),
        KeySource::ChannelSecret(name) => credentials.read_channel_secret(name),
        KeySource::Setting(value) => Ok(Some(value.clone()).filter(|value| !value.is_empty())),
        KeySource::RouterServiceToken => Ok(credentials
            .read_api_key(ModelProvider::Graphrt)?
            .filter(|token| !token.trim().is_empty() && !crate::graphrt_credit::is_account_token(token))),
    }
}

/// What an online copy of an agent that writes with Graphrt Credit is given: the team's router token (a secret)
/// and the router, the team and the member who published it (settings, not secret). The online copy's `graphrt`
/// provider reads them; the deploy names none of them for the agent, so its steps cannot read the token.
pub fn credit_keys_to_copy(credit: &crate::graphrt_credit::OnlineCredit) -> Vec<KeyToCopy> {
    use crate::graphrt_credit::online_env;
    let purpose = "So it can write answers with the team's Graphrt Credit";
    let setting = |env_name: &str, friendly_name: &str, value: &str| KeyToCopy {
        env_name: env_name.to_owned(),
        friendly_name: friendly_name.to_owned(),
        purpose: purpose.into(),
        source: KeySource::Setting(value.to_owned()),
        is_saved: !value.is_empty(),
    };
    vec![
        KeyToCopy {
            env_name: online_env::TOKEN.to_owned(),
            friendly_name: "Your team's Graphrt Credit token".into(),
            purpose: purpose.into(),
            source: KeySource::RouterServiceToken,
            is_saved: true,
        },
        setting(online_env::URL, "The Graphrt router address", &credit.url),
        setting(online_env::TEAM, "The team whose credit pays", &credit.team_id),
        setting(online_env::ACTOR, "The member who put it online", &credit.actor),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphrt_credit_goes_online_as_the_team_token_and_three_settings_and_never_as_an_account_token() {
        let credit = crate::graphrt_credit::OnlineCredit {
            url: "https://api.graphrt.com/v1".into(),
            team_id: "ws_core".into(),
            actor: "acct_publisher".into(),
        };
        let keys = credit_keys_to_copy(&credit);
        let names: Vec<&str> = keys.iter().map(|key| key.env_name.as_str()).collect();
        assert_eq!(
            names,
            ["GRAPHRT_ROUTER_TOKEN", "GRAPHRT_ROUTER_URL", "GRAPHRT_ROUTER_TEAM", "GRAPHRT_ROUTER_ACTOR"]
        );
        let credentials = CredentialStore::in_memory();
        credentials.set_api_key(ModelProvider::Graphrt, "grt_team_token").unwrap();
        assert_eq!(read_key_value(&credentials, &keys[0]).unwrap().as_deref(), Some("grt_team_token"));
        assert_eq!(read_key_value(&credentials, &keys[3]).unwrap().as_deref(), Some("acct_publisher"));
        credentials.set_api_key(ModelProvider::Graphrt, "gca1.account.mac").unwrap();
        assert_eq!(read_key_value(&credentials, &keys[0]).unwrap(), None, "an account token stays here");
    }

    fn env(name: &str, has_default: bool) -> FlowEnvVar {
        FlowEnvVar { name: name.into(), description: None, is_secret: true, has_default }
    }

    #[test]
    fn lists_provider_workflow_and_plugin_keys_once_by_friendly_name() {
        let credentials = CredentialStore::in_memory();
        credentials.set_api_key(ModelProvider::Openai, "sk-test").unwrap();
        credentials.set_workflow_secret("SHOP_TOKEN", "t").unwrap();
        let plugins = vec![PluginSettings {
            name: "whatsapp-api".into(),
            display_name: "WhatsApp Business".into(),
            variables: vec!["WHATSAPP_CLOUD_ACCESS_TOKEN".into(), "SHOP_TOKEN".into()],
        }];
        let keys = keys_to_copy(
            &credentials,
            &["openai".into(), "openai".into(), "claude-code-cli".into()],
            &[env("SHOP_TOKEN", false), env("OPTIONAL_FLAG", true)],
            &plugins,
            None,
            None,
        )
        .unwrap();
        let names: Vec<&str> = keys.iter().map(|key| key.env_name.as_str()).collect();
        assert_eq!(names, ["OPENAI_API_KEY", "SHOP_TOKEN", "WHATSAPP_CLOUD_ACCESS_TOKEN"]);
        assert_eq!(keys[0].friendly_name, "Your OpenAI key");
        assert!(keys[0].is_saved && keys[1].is_saved);
        assert!(!keys[2].is_saved, "the plugin setting is not saved yet");
        assert_eq!(keys[1].friendly_name, "Shop token");
        assert_eq!(read_key_value(&credentials, &keys[0]).unwrap().as_deref(), Some("sk-test"));
    }

    #[test]
    fn azure_openai_copies_its_key_and_endpoint_and_the_api_version_when_set() {
        let credentials = CredentialStore::in_memory();
        credentials.set_api_key(ModelProvider::AzureOpenai, "azure-secret").unwrap();
        let mut settings = AzureOpenAiSettings {
            endpoint: "https://acme.openai.azure.com".into(),
            deployments: vec!["gpt-4o-prod".into()],
            api_version: None,
            embedding_deployment: None,
        };
        let keys = keys_to_copy(&credentials, &["azure-openai".into()], &[], &[], Some(&settings), None).unwrap();
        let names: Vec<&str> = keys.iter().map(|key| key.env_name.as_str()).collect();
        assert_eq!(names, ["AZURE_OPENAI_API_KEY", "AZURE_OPENAI_ENDPOINT"]);
        assert_eq!(keys[0].friendly_name, "Your Azure OpenAI key");
        assert!(keys.iter().all(|key| key.is_saved));
        assert_eq!(read_key_value(&credentials, &keys[0]).unwrap().as_deref(), Some("azure-secret"));
        assert_eq!(read_key_value(&credentials, &keys[1]).unwrap().as_deref(), Some("https://acme.openai.azure.com"));
        assert!(!format!("{:?}", keys.iter().map(KeyToCopy::view).collect::<Vec<_>>()).contains("azure-secret"));

        settings.api_version = Some("preview".into());
        let keys = keys_to_copy(&credentials, &["azure-openai".into()], &[], &[], Some(&settings), None).unwrap();
        assert_eq!(keys.last().map(|key| key.env_name.as_str()), Some("AZURE_OPENAI_API_VERSION"));
        assert_eq!(read_key_value(&credentials, &keys[2]).unwrap().as_deref(), Some("preview"));

        // Without a connection the endpoint is missing, so the check blocks.
        let keys = keys_to_copy(&credentials, &["azure-openai".into()], &[], &[], None, None).unwrap();
        assert!(!keys[1].is_saved);
        assert_eq!(read_key_value(&credentials, &keys[1]).unwrap(), None);
    }

    #[test]
    fn bedrock_copies_its_secret_access_key_id_and_region() {
        let credentials = CredentialStore::in_memory();
        credentials.set_api_key(ModelProvider::Bedrock, "aws-secret").unwrap();
        let settings = BedrockSettings::from_input("us-east-1", "AKIAEXAMPLE012345678", &[]).unwrap();
        let keys = keys_to_copy(&credentials, &["bedrock".into()], &[], &[], None, Some(&settings)).unwrap();
        let names: Vec<&str> = keys.iter().map(|key| key.env_name.as_str()).collect();
        assert_eq!(names, ["AWS_SECRET_ACCESS_KEY", "AWS_ACCESS_KEY_ID", "AWS_REGION"]);
        assert_eq!(keys[0].friendly_name, "Your AWS secret access key");
        assert!(keys.iter().all(|key| key.is_saved));
        let values: Vec<Option<String>> = keys.iter().map(|key| read_key_value(&credentials, key).unwrap()).collect();
        assert_eq!(values, [Some("aws-secret".into()), Some("AKIAEXAMPLE012345678".into()), Some("us-east-1".into())]);
        assert!(!format!("{:?}", keys.iter().map(KeyToCopy::view).collect::<Vec<_>>()).contains("aws-secret"));
        // Without a connection the key id and region are missing, so the check blocks.
        let keys = keys_to_copy(&credentials, &["bedrock".into()], &[], &[], None, None).unwrap();
        assert!(!keys[1].is_saved && !keys[2].is_saved);
    }

    #[test]
    fn humanizes_variable_names() {
        assert_eq!(humanize_env_name("WHATSAPP_CLOUD_ACCESS_TOKEN"), "Whatsapp cloud access token");
        assert_eq!(humanize_env_name(""), "");
    }
}
