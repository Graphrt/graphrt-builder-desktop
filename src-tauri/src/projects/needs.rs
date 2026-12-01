//! The credentials a project needs, by the names `graphrt run` reads them from (the env file
//! of `graphrt.yaml` or the environment), mapped to where the app keeps them: a model
//! provider's key in Connections › AI models, a workflow's own `env` variable in
//! Connections › Secrets. Values never pass through here.

use serde::Serialize;
use serde_json::Value as Json;

use crate::credentials::{CredentialStore, ModelProvider};
use crate::error::AppResult;
use crate::storage::Database;

/// Where a credential goes in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedKind {
    /// A model provider's connection (Connections › AI models).
    ModelProvider,
    /// A value the workflow declares under `env` (Connections › Secrets).
    WorkflowSecret,
}

/// One credential the project needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialNeed {
    pub kind: NeedKind,
    /// The provider (`azure-openai`) or the variable name (`SHOP_API_KEY`).
    pub id: String,
    /// The names `graphrt run` reads it from, e.g. `AZURE_OPENAI_ENDPOINT`, `AZURE_OPENAI_API_KEY`.
    pub env_names: Vec<String>,
    /// Already set up in the app.
    pub ready: bool,
}

/// The variables `graphrt` builds a provider from (graphrt's env provider defaults).
pub fn provider_env_names(provider: ModelProvider) -> &'static [&'static str] {
    match provider {
        ModelProvider::Openai => &["OPENAI_API_KEY"],
        ModelProvider::Anthropic => &["ANTHROPIC_API_KEY"],
        ModelProvider::Gemini => &["GEMINI_API_KEY"],
        ModelProvider::Deepseek => &["DEEPSEEK_API_KEY"],
        ModelProvider::AzureOpenai => &[crate::azure_openai::ENDPOINT_ENV, crate::azure_openai::API_KEY_ENV],
        _ => &[],
    }
}

/// Model providers named by the `model` (and `fallbacks`) of any node of `documents`, sorted
/// by first use. Unknown providers are left out (the workflow check names them).
pub fn providers_used(documents: &[&Json]) -> Vec<ModelProvider> {
    let mut providers = Vec::new();
    for document in documents {
        collect_providers(document, &mut providers);
    }
    providers
}

fn collect_providers(value: &Json, providers: &mut Vec<ModelProvider>) {
    match value {
        Json::Object(map) => {
            if let Some(name) = map.get("model").and_then(|model| model.get("provider")).and_then(Json::as_str) {
                if let Ok(provider) = serde_json::from_value::<ModelProvider>(Json::String(name.to_owned())) {
                    if !providers.contains(&provider) {
                        providers.push(provider);
                    }
                }
            }
            for child in map.values() {
                collect_providers(child, providers);
            }
        }
        Json::Array(items) => items.iter().for_each(|item| collect_providers(item, providers)),
        _ => {}
    }
}

/// The model (deployment) names `documents` use with `provider`, in order of first use.
pub fn models_of(documents: &[&Json], provider: ModelProvider) -> Vec<String> {
    let mut models = Vec::new();
    for document in documents {
        collect_models(document, provider.registry_name(), &mut models);
    }
    models
}

fn collect_models(value: &Json, provider: &str, models: &mut Vec<String>) {
    match value {
        Json::Object(map) => {
            if let Some(model) = map.get("model") {
                // The step's model, then its backup models (`fallbacks`).
                let fallbacks = model.get("fallbacks").and_then(Json::as_array).into_iter().flatten();
                for candidate in std::iter::once(model).chain(fallbacks) {
                    let is_provider = candidate.get("provider").and_then(Json::as_str) == Some(provider);
                    if let (true, Some(name)) = (is_provider, candidate.get("name").and_then(Json::as_str)) {
                        if !models.iter().any(|known| known == name) {
                            models.push(name.to_owned());
                        }
                    }
                }
            }
            map.values().for_each(|child| collect_models(child, provider, models));
        }
        Json::Array(items) => items.iter().for_each(|item| collect_models(item, provider, models)),
        _ => {}
    }
}

/// The `env` variables `documents` declare (`env: [{name: ...}]`), each once.
pub fn declared_env(documents: &[&Json]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for document in documents {
        let declared: Vec<String> = match document.get("env") {
            Some(Json::Array(entries)) => entries
                .iter()
                .filter_map(|entry| entry.get("name").or_else(|| entry.get("variable")).and_then(Json::as_str))
                .map(str::to_owned)
                .collect(),
            Some(Json::Object(map)) => map.keys().cloned().collect(),
            _ => Vec::new(),
        };
        for name in declared {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// What `documents` need, with whether the app has each already.
///
/// # Errors
/// Keychain or settings failures while checking what is set up.
pub fn credential_needs(
    documents: &[&Json],
    credentials: &CredentialStore,
    db: &Database,
) -> AppResult<Vec<CredentialNeed>> {
    let mut needs = Vec::new();
    for provider in providers_used(documents) {
        let env_names: Vec<String> = provider_env_names(provider).iter().map(|name| (*name).to_owned()).collect();
        if env_names.is_empty() {
            continue;
        }
        needs.push(CredentialNeed {
            kind: NeedKind::ModelProvider,
            id: provider.registry_name().to_owned(),
            env_names,
            ready: crate::credentials::is_provider_ready(credentials, db, provider)?,
        });
    }
    for name in declared_env(documents) {
        needs.push(CredentialNeed {
            kind: NeedKind::WorkflowSecret,
            ready: credentials.has_workflow_secret(&name)?,
            env_names: vec![name.clone()],
            id: name,
        });
    }
    Ok(needs)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shop_workflow() -> Json {
        json!({
            "env": [{"name": "SHOP_API_KEY", "type": "secret"}],
            "graph": {"nodes": [
                {"id": "write", "type": "llm", "model": {"provider": "azure-openai", "name": "gpt-5.4-mini"}},
                {"id": "check", "data": {"type": "llm", "model": {"provider": "openai", "name": "gpt-5.4-mini",
                    "fallbacks": [{"provider": "azure-openai", "name": "backup"}]}}},
                {"id": "local", "type": "llm", "model": {"provider": "ollama", "name": "llama3"}},
                {"id": "odd", "type": "llm", "model": {"provider": "nobody-knows", "name": "x"}}
            ]}
        })
    }

    #[test]
    fn providers_models_and_env_are_found_everywhere_in_the_document() {
        let document = shop_workflow();
        assert_eq!(
            providers_used(&[&document]),
            [ModelProvider::AzureOpenai, ModelProvider::Openai, ModelProvider::Ollama]
        );
        assert_eq!(models_of(&[&document], ModelProvider::AzureOpenai), ["gpt-5.4-mini", "backup"]);
        assert_eq!(declared_env(&[&document, &document]), ["SHOP_API_KEY"]);
    }

    #[test]
    fn needs_name_the_variables_graphrt_reads_and_what_is_set_up() {
        let document = shop_workflow();
        let db = Database::open_in_memory().unwrap();
        let credentials = CredentialStore::in_memory();
        credentials.set_workflow_secret("SHOP_API_KEY", "set").unwrap();
        let needs = credential_needs(&[&document], &credentials, &db).unwrap();
        let summary: Vec<(&str, Vec<&str>, bool)> = needs
            .iter()
            .map(|need| (need.id.as_str(), need.env_names.iter().map(String::as_str).collect(), need.ready))
            .collect();
        assert_eq!(
            summary,
            [
                ("azure-openai", vec!["AZURE_OPENAI_ENDPOINT", "AZURE_OPENAI_API_KEY"], false),
                ("openai", vec!["OPENAI_API_KEY"], false),
                ("SHOP_API_KEY", vec!["SHOP_API_KEY"], true),
            ]
        );
    }
}
