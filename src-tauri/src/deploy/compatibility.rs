//! "Before it can go online": what in an agent cannot run online, in plain words, with a
//! one-click fix where the app has one. Pure: [`check_compatibility`] only reads the facts the
//! command gathers (`gather` in `mod.rs`), so every rule is unit-tested here.
//!
//! Rules:
//! - AI models that live on this computer (Ollama, Claude Code and the other AI CLIs) block;
//!   the fix switches them to a connected API provider (a normal new version, undoable).
//! - WhatsApp Web (a phone session linked to this computer) blocks; the fix asks the builder to
//!   switch to the WhatsApp Business plugin (`whatsapp-api`) when that plugin is available.
//! - Other plugins that need a browser or a linked session on this computer block, no fix.
//! - Keys the agent needs but that are not saved block (the person adds them in Connections).
//! - Lookup tables kept as files next to the agent (`config/*.csv`) block: the online copy has
//!   no folder to read them from (graphrt `serve` does not unpack the files of an agent file),
//!   so the step would fail. The agent keeps working on this computer.
//! - Knowledge is information only: a copy is taken now. Other plugins and saved keys are fine.
//! - Backup models the online copy cannot ask (on this computer, or tools that do not read
//!   them) are left out of it: information, never a blocker (the main model still answers).

use serde::{Deserialize, Serialize};

use crate::credentials::ModelProvider;

/// The WhatsApp Web plugin: a personal phone linked by QR code to this computer.
pub const WHATSAPP_WEB_PLUGIN: &str = "whatsapp-web";
/// The official WhatsApp Business (Cloud API) plugin that works online.
pub const WHATSAPP_CLOUD_PLUGIN: &str = "whatsapp-api";

/// A plugin the agent uses, as the plugin requirements describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginFacts {
    pub name: String,
    pub display_name: String,
    pub needs_browser: bool,
    pub needs_session: bool,
}

/// One key that would be copied to the provider (see `plan.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFacts {
    pub friendly_name: String,
    pub is_saved: bool,
}

/// Everything the rules look at, gathered from the agent and the app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompatibilityFacts {
    /// Provider names of the agent's model steps, e.g. `openai`, `claude-code-cli`.
    pub model_providers: Vec<String>,
    pub plugins: Vec<PluginFacts>,
    pub uses_knowledge: bool,
    /// Lookup tables (`config/*.csv`) the agent and the helpers it takes along read as files.
    pub config_files: Vec<String>,
    pub keys: Vec<KeyFacts>,
    /// API providers with a saved key, best first (the switch target is the first).
    pub connected_api_providers: Vec<ModelProvider>,
    /// The WhatsApp Business plugin is installed or in the catalog.
    pub whatsapp_cloud_available: bool,
    /// The agent's abilities (`agent_graph::abilities`) that online servers must support.
    pub abilities: AbilitiesInUse,
    /// What the graphrt tools that put the agent online carry and run, from
    /// `graphrt deploy capabilities` (never from a version number).
    pub online: OnlineSupport,
    /// Helper agents of this agent that use knowledge: an online copy carries only the
    /// agent's own knowledge.
    pub helpers_with_knowledge: Vec<String>,
    /// Why the helper agents cannot be put in the agent file (one was deleted, one asks the
    /// agent back); `None` when they can.
    pub helpers_problem: Option<String>,
    /// `(helper name, provider)` of the helpers' models that only exist on this computer.
    pub helper_local_models: Vec<(String, String)>,
    /// With a money limit: the paid models (`provider/model`) of the agent and its helpers
    /// that have no price, which the online limit cannot count.
    pub unpriced_models: Vec<String>,
    /// The agent or a helper it takes along writes with Azure OpenAI.
    pub uses_azure_openai: bool,
    /// The agent or a helper it takes along writes with DeepSeek.
    pub uses_deepseek: bool,
    /// The agent or a helper it takes along writes with Amazon Bedrock (a main model).
    pub uses_bedrock: bool,
    /// The online copy keeps a backup model on Amazon Bedrock.
    pub bedrock_backups_online: bool,
    /// A knowledge base the agent uses is embedded with Azure OpenAI.
    pub uses_azure_openai_embeddings: bool,
    /// Backup models (`provider/model`) of the agent and its helpers that the online copy
    /// leaves out ([`fallback_runs_online`]).
    pub fallbacks_left_here: Vec<String>,
    /// Settings of the agent's and its helpers' steps that the online copy sends fitted to their models, or that a
    /// model refuses and could not be fitted ([`describe_fit_change`], one line each).
    pub settings_fitted_online: Vec<String>,
    /// Steps of the agent and its helpers whose model online refuses what the step asks and nothing can fit
    /// ([`fails_online`], one sentence each, with what to do).
    pub steps_failing_online: Vec<String>,
    /// Graphrt Credit can go online: the tools build the `graphrt` provider (`OnlineSupport::graphrt_credit`) and
    /// this host can give it (a Graphrt Studio team with its router token and the member who publishes).
    pub graphrt_credit_online: bool,
}

/// What the online copy of an agent can do, as the installed graphrt tools declare it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OnlineSupport {
    /// The agent file brings the helper agents' workflows and the online copy runs them.
    pub helpers: bool,
    /// The agent file brings the spending limit of its runs.
    pub limits: bool,
    /// The agent file can bring the prices a money limit counts with, and only them.
    pub prices: bool,
    /// Whether each place keeps long term memory (unknown for older tools).
    pub memory: crate::deploy::cli::TargetMemory,
    /// The tools did not say what they carry (their answer could not be read): nothing about
    /// the abilities can be told, which is not the same as older tools.
    pub unread: bool,
    /// The answer is in a newer schema than this app reads (with `unread`): updating the app helps.
    pub newer: bool,
    /// No graphrt tools are downloaded yet: what they carry is known after Review downloads
    /// them, and the deploy checks it again.
    pub tools_missing: bool,
    /// The online copy builds Azure OpenAI from the keys it is given (`model_providers` lists
    /// `azure-openai`, graphrt#219).
    pub azure_openai: bool,
    /// The online copy builds DeepSeek from `DEEPSEEK_API_KEY` (`model_providers` lists
    /// `deepseek`, graphrt#221). Older tools read no such key, so a DeepSeek agent had no model.
    pub deepseek: bool,
    /// The online copy builds Amazon Bedrock from the keys it is given (`model_providers` lists
    /// `bedrock`), on Fly.io and Google Cloud Run (AWS Lambda refuses `AWS_*` keys).
    pub bedrock: bool,
    /// The online copy fills an Azure OpenAI embedder of the agent's knowledge from its own
    /// Azure resource (`host_embedders` lists `azure-openai`, graphrt#221).
    pub azure_openai_embedder: bool,
    /// The online copy asks a model step's backup models when its provider is down
    /// (`model_fallbacks`, graphrt#223).
    pub model_fallbacks: bool,
    /// The online copy builds Graphrt Credit's `graphrt` provider from the router settings it is given
    /// (`model_providers` lists `graphrt`, graphrt#442).
    pub graphrt_credit: bool,
}

/// Whether the online copy keeps a backup model on `provider`: the tools read backups, the
/// model is not on this computer, and the tools build its provider.
pub fn fallback_runs_online(provider: &str, online: OnlineSupport) -> bool {
    if !online.model_fallbacks || is_local_model_provider(provider) {
        return false;
    }
    match provider {
        p if p == ModelProvider::AzureOpenai.registry_name() => online.azure_openai,
        p if p == ModelProvider::Deepseek.registry_name() => online.deepseek,
        p if p == ModelProvider::Bedrock.registry_name() => online.bedrock,
        _ => true,
    }
}

impl OnlineSupport {
    /// Tools new enough to run the agent's abilities online (graphrt#188 and later), which
    /// also handle long conversations as this app does.
    fn runs_abilities(&self) -> bool {
        self.helpers || self.limits || self.memory.is_known()
    }

    /// The money part of a spending limit goes online: limits and prices alone both go.
    pub fn money_limit_goes(&self) -> bool {
        self.limits && self.prices
    }
}

/// Which of the agent's abilities it uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AbilitiesInUse {
    pub memory: bool,
    /// The stored spending limit cannot be read: runs here are refused until it is set again.
    pub spending_unreadable: bool,
    pub helpers: bool,
    /// Long conversations are handled otherwise than graphrt's default.
    pub custom_long_conversations: bool,
    pub spending_limit: bool,
    /// The spending limit has a money part (not only tokens).
    pub money_limit: bool,
    /// The spending limit has a token part.
    pub token_limit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityLevel {
    /// Must change before going online.
    Blocker,
    /// Fine, but worth knowing.
    Info,
    /// Fine.
    Ok,
}

/// A one-click fix the app can apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum CompatibilityFix {
    /// Rewrites the model steps using `from_provider` to `to_provider` (its recommended model).
    SwitchModel { from_provider: String, to_provider: ModelProvider, to_provider_name: String },
    /// Prefills the builder with a request to use WhatsApp Business instead of WhatsApp Web.
    SwitchWhatsAppToCloud,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityItem {
    /// Stable id, e.g. `model:claude-code-cli`, `plugin:whatsapp-web`, `knowledge`.
    pub id: String,
    pub level: CompatibilityLevel,
    pub title: String,
    pub detail: String,
    pub fix: Option<CompatibilityFix>,
    /// Label of the fix button, e.g. "Use OpenAI (already connected)".
    pub fix_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityReport {
    /// No blocker left: the agent can go online.
    pub ready: bool,
    /// Blockers first, then information, then what is fine.
    pub items: Vec<CompatibilityItem>,
}

/// What people call an API provider.
pub fn api_provider_display_name(provider: ModelProvider) -> &'static str {
    match provider {
        ModelProvider::Openai => "OpenAI",
        ModelProvider::Anthropic => "Anthropic (Claude API)",
        ModelProvider::Gemini => "Google Gemini",
        ModelProvider::Deepseek => "DeepSeek",
        ModelProvider::AzureOpenai => "Azure OpenAI",
        ModelProvider::Bedrock => "Amazon Bedrock",
        _ => provider.registry_name(),
    }
}

/// A model provider that only works on this computer: Ollama, an AI CLI, or Graphrt Credit (its
/// token belongs to the person or team, and an online copy would need a token of its own).
pub fn is_local_model_provider(provider_name: &str) -> bool {
    provider_name == ModelProvider::Ollama.registry_name()
        || provider_name == ModelProvider::Graphrt.registry_name()
        || crate::local_cli::LocalCli::from_provider_name(provider_name).is_some()
}

fn local_provider_display_name(provider_name: &str) -> String {
    if provider_name == ModelProvider::Ollama.registry_name() {
        return "Ollama".into();
    }
    if provider_name == ModelProvider::Graphrt.registry_name() {
        return "Graphrt Credit".into();
    }
    crate::local_cli::LocalCli::from_provider_name(provider_name)
        .map_or_else(|| provider_name.to_owned(), |cli| cli.display_name().to_owned())
}

fn model_item(provider_name: &str, connected: &[ModelProvider]) -> CompatibilityItem {
    let local_name = local_provider_display_name(provider_name);
    let id = format!("model:{provider_name}");
    match connected.first() {
        Some(&target) => {
            let target_name = api_provider_display_name(target);
            CompatibilityItem {
                id,
                level: CompatibilityLevel::Blocker,
                title: format!("{local_name} only works on this computer — use {target_name} instead"),
                detail: if provider_name == ModelProvider::Graphrt.registry_name() {
                    "Your agent writes with Graphrt Credit, which only works here for now. Online, it needs an AI service with your own key.".to_owned()
                } else {
                    format!("Your agent writes with {local_name}, which is installed here. Online, it needs an AI service you've connected.")
                },
                fix: Some(CompatibilityFix::SwitchModel {
                    from_provider: provider_name.to_owned(),
                    to_provider: target,
                    to_provider_name: target_name.to_owned(),
                }),
                fix_label: Some(format!("Use {target_name} (already connected)")),
            }
        }
        None => CompatibilityItem {
            id,
            level: CompatibilityLevel::Blocker,
            title: format!("{local_name} only works on this computer — connect an AI service first"),
            detail: "Online, your agent needs an AI service such as OpenAI. Add its key in Connections › AI models, then check again.".into(),
            fix: None,
            fix_label: None,
        },
    }
}

fn plugin_item(plugin: &PluginFacts, whatsapp_cloud_available: bool) -> CompatibilityItem {
    let id = format!("plugin:{}", plugin.name);
    if plugin.name == WHATSAPP_WEB_PLUGIN {
        return CompatibilityItem {
            id,
            level: CompatibilityLevel::Blocker,
            title: "WhatsApp on your phone can't be used online — switch to WhatsApp Business (official)".into(),
            detail: "Your personal WhatsApp is linked to this computer. Online agents use the official WhatsApp Business connection. You'll need a WhatsApp Business account.".into(),
            fix: whatsapp_cloud_available.then_some(CompatibilityFix::SwitchWhatsAppToCloud),
            fix_label: whatsapp_cloud_available.then(|| "Switch to WhatsApp Business".to_owned()),
        };
    }
    if plugin.needs_browser || plugin.needs_session {
        let reason =
            if plugin.needs_browser { "a browser on this computer" } else { "a sign-in linked to this computer" };
        return CompatibilityItem {
            id,
            level: CompatibilityLevel::Blocker,
            title: format!("{} needs {reason}, so it can't run online", plugin.display_name),
            detail: "Keep this agent on this computer, or ask the builder to do this step another way.".into(),
            fix: None,
            fix_label: None,
        };
    }
    CompatibilityItem {
        id,
        level: CompatibilityLevel::Ok,
        title: format!("{} goes with it", plugin.display_name),
        detail: "Its settings are copied safely with your keys.".into(),
        fix: None,
        fix_label: None,
    }
}

fn key_item(key: &KeyFacts) -> CompatibilityItem {
    if key.is_saved {
        return CompatibilityItem {
            id: format!("key:{}", key.friendly_name),
            level: CompatibilityLevel::Ok,
            title: format!("{} can be copied safely", key.friendly_name),
            detail: "It goes straight to the provider's safe storage.".into(),
            fix: None,
            fix_label: None,
        };
    }
    CompatibilityItem {
        id: format!("key:{}", key.friendly_name),
        level: CompatibilityLevel::Blocker,
        title: format!("{} is missing", key.friendly_name),
        detail: "Add it in Connections first, then check again.".into(),
        fix: None,
        fix_label: None,
    }
}

/// Whether models of `provider` stay on this computer for this deploy: [`is_local_model_provider`], except Graphrt
/// Credit when it can go online (`graphrt_credit_online`).
pub fn model_stays_here(provider: &str, graphrt_credit_online: bool) -> bool {
    is_local_model_provider(provider) && !(graphrt_credit_online && provider == ModelProvider::Graphrt.registry_name())
}

/// Graphrt Credit online: the team's credit pays and the member who publishes is named for every call.
fn graphrt_credit_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    let graphrt = ModelProvider::Graphrt.registry_name();
    let uses = facts.model_providers.iter().any(|provider| provider == graphrt)
        || facts.helper_local_models.iter().any(|(_, provider)| provider == graphrt);
    if !uses || !facts.graphrt_credit_online {
        return None;
    }
    let unpriced: Vec<&str> = facts
        .unpriced_models
        .iter()
        .filter(|model| model.starts_with(&format!("{graphrt}/")))
        .map(String::as_str)
        .collect();
    if !unpriced.is_empty() {
        // The money limit would not count these models online: graphrt refuses a model without a price under a
        // money limit, so the app would drop the limit. A team's limit must hold, so this blocks.
        return Some(CompatibilityItem {
            id: "model:graphrt-prices".into(),
            level: CompatibilityLevel::Blocker,
            title: "The Graphrt router did not give the price of every model".into(),
            detail: format!(
                "The spending limit per run can't count {} online without its price. Check again in a moment, or                  choose a model the router prices.",
                unpriced.join(", ")
            ),
            fix: None,
            fix_label: None,
        });
    }
    Some(CompatibilityItem {
        id: "model:graphrt-online".into(),
        level: CompatibilityLevel::Info,
        title: "Graphrt Credit works online".into(),
        detail: "The online copy pays from your team's Graphrt Credit, and every call is recorded under the member                  who puts it online."
            .into(),
        fix: None,
        fix_label: None,
    })
}

/// The checklist for one agent. Each model provider and plugin is listed once.
pub fn check_compatibility(facts: &CompatibilityFacts) -> CompatibilityReport {
    let mut items = Vec::new();
    let mut seen_models: Vec<&str> = Vec::new();
    for provider_name in &facts.model_providers {
        if model_stays_here(provider_name, facts.graphrt_credit_online)
            && !seen_models.contains(&provider_name.as_str())
        {
            seen_models.push(provider_name);
            items.push(model_item(provider_name, &facts.connected_api_providers));
        }
    }
    for plugin in &facts.plugins {
        items.push(plugin_item(plugin, facts.whatsapp_cloud_available));
    }
    if facts.uses_knowledge {
        items.push(CompatibilityItem {
            id: "knowledge".into(),
            level: CompatibilityLevel::Info,
            title: "Your knowledge will go with it".into(),
            detail: "A copy is taken now. If you edit it later, update the online version.".into(),
            fix: None,
            fix_label: None,
        });
    }
    items.extend(config_files_item(&facts.config_files));
    items.extend(facts.keys.iter().map(key_item));
    items.extend(azure_openai_item(facts));
    items.extend(deepseek_item(facts));
    items.extend(bedrock_item(facts));
    items.extend(azure_openai_embeddings_item(facts));
    items.extend(fallbacks_item(facts));
    items.extend(settings_item(facts));
    items.extend(failing_steps_item(facts));
    items.extend(graphrt_credit_item(facts));
    items.extend(ability_items(facts));
    if let (true, Some(problem)) = (facts.abilities.helpers, &facts.helpers_problem) {
        items.push(CompatibilityItem {
            id: "ability:helpers-file".into(),
            level: CompatibilityLevel::Blocker,
            title: "Its helper agents can't go with it".into(),
            detail: sentence(problem),
            fix: None,
            fix_label: None,
        });
    }
    items.sort_by_key(|item| match item.level {
        CompatibilityLevel::Blocker => 0,
        CompatibilityLevel::Info => 1,
        CompatibilityLevel::Ok => 2,
    });
    let ready = items.iter().all(|item| item.level != CompatibilityLevel::Blocker);
    CompatibilityReport { ready, items }
}

/// What a person is told when the agent reads lookup tables kept as files: what cannot go
/// online, and what still works.
pub fn config_files_sentence(files: &[String]) -> String {
    format!(
        "This agent reads a lookup table kept as a file ({}). An online copy can't take such files along yet, so it \
         would stop at that step. The agent works as before on this computer: you can keep testing and running it here.",
        files.join(", ")
    )
}

/// Lookup tables kept as files block going online (see the module docs).
fn config_files_item(files: &[String]) -> Option<CompatibilityItem> {
    if files.is_empty() {
        return None;
    }
    Some(CompatibilityItem {
        id: "config-files".into(),
        level: CompatibilityLevel::Blocker,
        title: "A lookup table kept as a file can't go online yet".into(),
        detail: config_files_sentence(files),
        fix: None,
        fix_label: None,
    })
}

/// Azure OpenAI online: only with tools that build it from the keys they are given. Without
/// downloaded tools it is checked again after the download (and the deploy refuses then).
fn azure_openai_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    let online = facts.online;
    if !facts.uses_azure_openai || online.azure_openai {
        return None;
    }
    let (level, title, detail) = if online.tools_missing {
        (
            CompatibilityLevel::Info,
            "Whether Azure OpenAI works online is checked once the graphrt tools are downloaded",
            "The next step downloads them. If they can't use Azure OpenAI yet, Graphrt says so before anything is created.",
        )
    } else {
        (
            CompatibilityLevel::Blocker,
            "Azure OpenAI only works on this computer for now",
            "The installed graphrt tools can't use Azure OpenAI online yet. Keep this agent on this computer, or switch \
             its AI steps to another AI service you've connected.",
        )
    };
    Some(CompatibilityItem {
        id: "model:azure-openai".into(),
        level,
        title: title.into(),
        detail: detail.into(),
        fix: None,
        fix_label: None,
    })
}

/// A blocker (or, before the tools are downloaded, information) for something the installed
/// graphrt tools cannot run online.
fn needs_newer_tools_item(
    id: &str,
    online: OnlineSupport,
    title: &str,
    detail: &str,
    later: &str,
) -> CompatibilityItem {
    let (level, title, detail) = if online.tools_missing {
        (
            CompatibilityLevel::Info,
            later,
            "The next step downloads them. If they can't yet, Graphrt says so before anything is created.",
        )
    } else {
        (CompatibilityLevel::Blocker, title, detail)
    };
    CompatibilityItem { id: id.into(), level, title: title.into(), detail: detail.into(), fix: None, fix_label: None }
}

/// DeepSeek online: only with tools that build it from `DEEPSEEK_API_KEY`.
fn deepseek_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    (facts.uses_deepseek && !facts.online.deepseek).then(|| {
        needs_newer_tools_item(
            "model:deepseek",
            facts.online,
            "DeepSeek only works on this computer for now",
            "The installed graphrt tools can't use DeepSeek online yet. Keep this agent on this computer, or switch its \
             AI steps to another AI service you've connected.",
            "Whether DeepSeek works online is checked once the graphrt tools are downloaded",
        )
    })
}

/// Amazon Bedrock online: only with tools that build it from the keys they are given, and not on
/// AWS Lambda (which refuses `AWS_*` keys), which the deploy refuses with its own words.
fn bedrock_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    if facts.online.bedrock && (facts.uses_bedrock || facts.bedrock_backups_online) {
        return Some(CompatibilityItem {
            id: "model:bedrock".into(),
            level: CompatibilityLevel::Info,
            title: "Amazon Bedrock works online on Fly.io and Google Cloud".into(),
            detail: "AWS Lambda can't take your AWS access key, so choose Fly.io or Google Cloud to put this agent \
                     online."
                .into(),
            fix: None,
            fix_label: None,
        });
    }
    if !facts.uses_bedrock || facts.online.bedrock {
        return None;
    }
    Some(needs_newer_tools_item(
        "model:bedrock",
        facts.online,
        "Amazon Bedrock only works on this computer for now",
        "The installed graphrt tools can't use Amazon Bedrock online yet. Keep this agent on this computer, or switch \
         its AI steps to another AI service you've connected.",
        "Whether Amazon Bedrock works online is checked once the graphrt tools are downloaded",
    ))
}

/// Backup models left on this computer: the online copy answers with its main models only.
fn fallbacks_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    if facts.fallbacks_left_here.is_empty() {
        return None;
    }
    let models = facts.fallbacks_left_here.join(", ");
    let detail = if facts.online.model_fallbacks {
        format!("{models} only work on this computer. Online, your agent uses its other models.")
    } else {
        format!(
            "The installed graphrt tools can't switch to backup models online yet ({models}). Online, your agent \
             uses its main model only."
        )
    };
    Some(CompatibilityItem {
        id: "model:fallbacks".into(),
        level: CompatibilityLevel::Info,
        title: "Some backup models stay on this computer".into(),
        detail,
        fix: None,
        fix_label: None,
    })
}

/// One line about a setting the online copy fits to its model, or one a model online refuses
/// ([`crate::agent_graph::model_fit`]). `helper`: the name of the helper agent whose step it is.
pub fn describe_fit_change(helper: Option<&str>, change: &crate::agent_graph::model_fit::FitChange) -> String {
    use crate::agent_graph::closing_models::ModelPlace;
    use crate::model_rules::Fix;
    let step = change.step_title.as_deref().unwrap_or(&change.step_id);
    let step = match helper {
        Some(helper) => format!("{helper}, {step}"),
        None => step.to_owned(),
    };
    let model = &change.model;
    // A backup is never changed: say what it does not take, not what is done.
    if change.place == ModelPlace::Backup {
        let refused = match &change.fix {
            Fix::RemoveSampling { setting } => setting.clone(),
            Fix::RemoveThinkingBudget => "a fixed thinking budget".to_owned(),
            Fix::RemoveThinkingOff => "thinking turned off".to_owned(),
            Fix::NoForcedTool => "a forced tool call".to_owned(),
            Fix::SetEffort { .. } | Fix::RemoveEffort { .. } => "the step's reasoning level".to_owned(),
            Fix::EndsWithAssistant => "a prompt that ends with an Assistant message".to_owned(),
            Fix::TurnThinkingOff { .. } => "tools while it thinks".to_owned(),
            Fix::JsonSchemaAsJsonObject => "a structured answer with a JSON schema".to_owned(),
            Fix::ThinkingCountsInMaxTokens { .. } | Fix::BackupThinks => return String::new(),
        };
        return format!("{step}: the backup model {model} does not take {refused}, so online it may refuse the call.");
    }
    let what = match &change.fix {
        Fix::RemoveSampling { setting } => format!("{setting} is left out"),
        Fix::RemoveThinkingBudget => "the thinking budget is left out".to_owned(),
        Fix::RemoveThinkingOff => "\"thinking off\" is left out".to_owned(),
        Fix::NoForcedTool => "the answer is read from text, not from a forced tool call".to_owned(),
        Fix::SetEffort { to, .. } => format!("the reasoning level is set to {to}"),
        Fix::RemoveEffort { from, .. } => format!("the reasoning level {from} is left out"),
        Fix::TurnThinkingOff { .. } => "thinking is turned off".to_owned(),
        Fix::JsonSchemaAsJsonObject => {
            return format!(
                "{step}: {model} takes no JSON schema for a structured answer, so this step fails online. On this \
                 computer the app asks for JSON with the schema in the prompt."
            )
        }
        Fix::EndsWithAssistant => {
            return format!(
                "{step}: {model} refuses a prompt that ends with an Assistant message, so this step fails online. \
                 End the prompt with a User message."
            )
        }
        Fix::ThinkingCountsInMaxTokens { .. } | Fix::BackupThinks => return String::new(),
    };
    match change.place {
        ModelPlace::Memory => format!("{step}, memory model {model}: {what}."),
        ModelPlace::Summary => format!("{step}, summary model {model}: {what}."),
        ModelPlace::Step | ModelPlace::Backup => format!("{step} ({model}): {what}."),
    }
}

/// Whether `change` makes its step fail on every online run: the step's own model takes no JSON schema for its
/// structured answer (DeepSeek). On this computer the request is fitted; online nothing can fit it. A prompt that
/// ends with an Assistant message is not counted: a chatbot with memory can still answer.
pub fn fails_online(change: &crate::agent_graph::model_fit::FitChange) -> bool {
    change.place == crate::agent_graph::closing_models::ModelPlace::Step
        && change.fix == crate::model_rules::Fix::JsonSchemaAsJsonObject
}

/// What to do about a step that [`fails_online`], in one sentence. `helper`: the helper agent whose step it is.
pub fn failing_online_sentence(helper: Option<&str>, change: &crate::agent_graph::model_fit::FitChange) -> String {
    let step = change.step_title.as_deref().unwrap_or(&change.step_id);
    let step = match helper {
        Some(helper) => format!("{helper}, {step}"),
        None => step.to_owned(),
    };
    format!(
        "{step} asks {model} for a structured answer, and online {model} refuses its JSON schema. Pick another model \
         for that step, or keep the agent on this computer.",
        model = change.model
    )
}

/// The steps that cannot run online on their model ([`fails_online`]).
fn failing_steps_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    (!facts.steps_failing_online.is_empty()).then(|| CompatibilityItem {
        id: "model:fails-online".into(),
        level: CompatibilityLevel::Blocker,
        title: "A step can't run online on this model".into(),
        detail: facts.steps_failing_online.join(" "),
        fix: None,
        fix_label: None,
    })
}

/// The settings the online copy fits to its models, and those a model online refuses that nothing could fit.
fn settings_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    let lines: Vec<&str> =
        facts.settings_fitted_online.iter().map(String::as_str).filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    Some(CompatibilityItem {
        id: "model:settings".into(),
        level: CompatibilityLevel::Info,
        title: "Some step settings go online changed, or a model there may refuse them".into(),
        detail: lines.join(" "),
        fix: None,
        fix_label: None,
    })
}

/// Knowledge embedded with Azure OpenAI online: only with tools that fill that embedder.
fn azure_openai_embeddings_item(facts: &CompatibilityFacts) -> Option<CompatibilityItem> {
    (facts.uses_azure_openai_embeddings && !facts.online.azure_openai_embedder).then(|| {
        needs_newer_tools_item(
            "knowledge:azure-openai",
            facts.online,
            "Knowledge searched with Azure OpenAI only works on this computer for now",
            "The installed graphrt tools can't search knowledge with Azure OpenAI online yet. Keep this agent on this \
             computer, or switch the knowledge base to OpenAI or local search in its settings.",
            "Whether its Azure OpenAI knowledge search works online is checked once the graphrt tools are downloaded",
        )
    })
}

/// What the online version cannot do (yet) of the agent's abilities, as the installed tools
/// declare it: helpers block when the agent file cannot carry them, the rest is information.
fn ability_items(facts: &CompatibilityFacts) -> Vec<CompatibilityItem> {
    let (abilities, online, helpers_with_knowledge) = (facts.abilities, facts.online, &facts.helpers_with_knowledge);
    let item = |id: &str, level, title: String, detail: String| CompatibilityItem {
        id: id.to_owned(),
        level,
        title,
        detail,
        fix: None,
        fix_label: None,
    };
    let mut items = Vec::new();
    if abilities.spending_unreadable {
        items.push(item(
            "ability:spending-unreadable",
            CompatibilityLevel::Blocker,
            "Its spending limit per run can't be read".into(),
            "Set the limit again in the agent's abilities, then check again.".into(),
        ));
    }
    let uses_abilities =
        abilities.helpers || abilities.memory || abilities.spending_limit || abilities.custom_long_conversations;
    if online.unread && uses_abilities {
        items.push(item(
            "ability:tools-unread",
            CompatibilityLevel::Blocker,
            "The graphrt tools didn't say what they can put online".into(),
            if online.newer {
                "They are newer than this app reads, so it can't be told whether its helpers, spending limit and \
                 memory go with it. Update the app, then check again."
                    .into()
            } else {
                "So it can't be told whether its helpers, spending limit and memory go with it. Check again in a \
                 moment, or download the graphrt tools again in Settings."
                    .into()
            },
        ));
        return items;
    }
    if abilities.helpers && !online.helpers && !online.tools_missing {
        items.push(item(
            "ability:helpers",
            CompatibilityLevel::Blocker,
            "Asking other agents for help only works on this computer for now".into(),
            "The online version of Graphrt cannot start helper agents yet. Turn off \"Ask other agents for help\" in \
             the agent's abilities to put it online, or keep it on this computer."
                .into(),
        ));
    }
    // Without downloaded tools, helpers are judged as tools that carry them would: what they
    // bring that cannot go online blocks now, not after the download.
    let helpers_go = online.helpers || online.tools_missing;
    for (position, (helper, provider)) in facts.helper_local_models.iter().enumerate().filter(|_| helpers_go) {
        let local_name = local_provider_display_name(provider);
        items.push(item(
            &format!("ability:helper-model:{position}"),
            CompatibilityLevel::Blocker,
            format!("{helper} writes with {local_name}, which only works on this computer"),
            format!(
                "Helpers run in the online copy too. Open {helper} and choose an AI service you've connected for it, \
                 or take it off \"Ask other agents for help\"."
            ),
        ));
    }
    if abilities.helpers && helpers_go && !helpers_with_knowledge.is_empty() {
        items.push(item(
            "ability:helper-knowledge",
            CompatibilityLevel::Blocker,
            match helpers_with_knowledge.as_slice() {
                [one] => format!("{one} uses knowledge, which helpers can't take online yet"),
                many => format!("{} use knowledge, which helpers can't take online yet", people_list(many)),
            },
            format!(
                "Online, only this agent's own knowledge goes with it. Take {} off \"Ask other agents for help\", or \
                 give the knowledge to this agent instead.",
                if helpers_with_knowledge.len() == 1 { "that helper" } else { "them" }
            ),
        ));
    }
    if online.tools_missing && uses_abilities {
        items.push(item(
            "ability:tools-later",
            CompatibilityLevel::Info,
            "What goes online with it is checked once the graphrt tools are downloaded".into(),
            "The next step downloads them. The Review then says what goes online with it, and Graphrt says what \
             can't before anything is created."
                .into(),
        ));
        return items;
    }
    if abilities.memory {
        let places_without_memory = places_without_memory(online.memory);
        let places_not_saying = places_not_saying(online.memory);
        if !online.memory.is_known() {
            items.push(item(
                "ability:memory",
                CompatibilityLevel::Info,
                "It will not remember customers online yet".into(),
                "Online, it answers without what it remembers here. What it remembers on this computer stays here."
                    .into(),
            ));
        } else if !places_without_memory.is_empty() {
            items.push(item(
                "ability:memory",
                CompatibilityLevel::Info,
                format!("{} can't keep what it remembers", places_without_memory.join(" and ")),
                "Choose another place to put it online if it should remember customers there. Online it starts its own \
                 memory: what it remembers on this computer stays here."
                    .into(),
            ));
        } else if !places_not_saying.is_empty() {
            items.push(item(
                "ability:memory",
                CompatibilityLevel::Info,
                format!("It's not known whether {} keeps what it remembers", either_list(&places_not_saying)),
                "The graphrt tools don't say. Online it starts its own memory: what it remembers on this computer \
                 stays here."
                    .into(),
            ));
        } else {
            items.push(item(
                "ability:memory",
                CompatibilityLevel::Ok,
                "It remembers customers online too".into(),
                "Online it starts its own memory, kept with the online copy. What it remembers on this computer stays here."
                    .into(),
            ));
        }
    }
    if abilities.spending_limit && !online.limits {
        items.push(item(
            "ability:spending",
            CompatibilityLevel::Info,
            "The spending limit per run applies on this computer only for now".into(),
            "Online runs are not stopped at the limit yet. Your AI provider's own limits still apply.".into(),
        ));
    }
    // What stops online runs when the money part stays here.
    let token_cap = if abilities.token_limit {
        "Online runs stop at its token limit."
    } else {
        "Online runs are not stopped by the money limit yet: set a token limit under Advanced in its spending \
         limit to cap them too."
    };
    if abilities.money_limit && online.limits && !online.prices {
        items.push(item(
            "ability:spending-money",
            CompatibilityLevel::Info,
            "The money limit applies on this computer only for now".into(),
            format!("{token_cap} Your AI provider's own limits still apply."),
        ));
    }
    if abilities.money_limit && online.money_limit_goes() && !facts.unpriced_models.is_empty() {
        items.push(item(
            "ability:spending-unpriced",
            CompatibilityLevel::Info,
            format!("The money limit can't count {}", facts.unpriced_models.join(", ")),
            format!(
                "The app has no price for these models, so the money limit stays on this computer. {token_cap} \
                 Choose models the app knows the price of to keep the money limit online too."
            ),
        ));
    }
    if abilities.custom_long_conversations && !online.runs_abilities() {
        items.push(item(
            "ability:context",
            CompatibilityLevel::Info,
            "Long conversations are handled the standard way online".into(),
            "Your choice for long conversations applies on this computer only for now.".into(),
        ));
    }
    items
}

/// `text` as a sentence: a capital first letter and a full stop.
fn sentence(text: &str) -> String {
    let mut characters = text.trim().chars();
    let mut sentence: String = match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    };
    if !sentence.ends_with('.') {
        sentence.push('.');
    }
    sentence
}

/// The places (in people's words) whose tools say nothing about memory, while others do.
fn places_not_saying(memory: crate::deploy::cli::TargetMemory) -> Vec<&'static str> {
    if !memory.is_known() {
        return Vec::new();
    }
    [(memory.fly, "Fly.io"), (memory.cloud_run, "Google Cloud"), (memory.lambda, "AWS Lambda")]
        .into_iter()
        .filter_map(|(kept, place)| kept.is_none().then_some(place))
        .collect()
}

/// "A, B or C".
fn either_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// "A, B and C".
fn people_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The places (in people's words) that say they cannot keep memory.
fn places_without_memory(memory: crate::deploy::cli::TargetMemory) -> Vec<&'static str> {
    [(memory.fly, "Fly.io"), (memory.cloud_run, "Google Cloud"), (memory.lambda, "AWS Lambda")]
        .into_iter()
        .filter_map(|(kept, place)| (kept == Some(false)).then_some(place))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Graphrt Credit: here only, unless the tools build it online and this host gives it (Graphrt Studio); then it
    /// goes, says who is recorded, and blocks while the router has not priced a model under a money limit.
    #[test]
    fn graphrt_credit_goes_online_only_where_it_can_and_never_without_its_prices() {
        let uses = |online: bool, unpriced: &[&str]| CompatibilityFacts {
            model_providers: vec!["graphrt".into()],
            graphrt_credit_online: online,
            unpriced_models: unpriced.iter().map(|model| (*model).to_owned()).collect(),
            ..CompatibilityFacts::default()
        };
        let ids = |facts: &CompatibilityFacts| -> Vec<(String, CompatibilityLevel)> {
            check_compatibility(facts).items.into_iter().map(|item| (item.id, item.level)).collect()
        };
        assert!(ids(&uses(false, &[])).contains(&("model:graphrt".to_owned(), CompatibilityLevel::Blocker)));
        let online = ids(&uses(true, &[]));
        assert!(!online.iter().any(|(id, _)| id == "model:graphrt"), "{online:?}");
        assert!(online.contains(&("model:graphrt-online".to_owned(), CompatibilityLevel::Info)), "{online:?}");
        let unpriced = ids(&uses(true, &["graphrt/gemini-3.5-flash-lite"]));
        assert!(unpriced.contains(&("model:graphrt-prices".to_owned(), CompatibilityLevel::Blocker)), "{unpriced:?}");
        assert!(model_stays_here("graphrt", false) && !model_stays_here("graphrt", true));
        assert!(model_stays_here("ollama", true), "only Graphrt Credit goes");
    }

    #[test]
    fn abilities_the_online_version_lacks_are_named_and_helpers_block() {
        let abilities = AbilitiesInUse {
            memory: true,
            helpers: true,
            custom_long_conversations: true,
            spending_limit: true,
            spending_unreadable: false,
            money_limit: true,
            token_limit: false,
        };
        let facts = CompatibilityFacts { abilities, ..CompatibilityFacts::default() };
        let report = check_compatibility(&facts);
        assert!(!report.ready);
        let ids: Vec<_> = report.items.iter().map(|item| (item.id.as_str(), item.level)).collect();
        assert_eq!(ids[0], ("ability:helpers", CompatibilityLevel::Blocker));
        assert!(ids.contains(&("ability:memory", CompatibilityLevel::Info)), "{ids:?}");

        let memory_only = CompatibilityFacts {
            abilities: AbilitiesInUse { memory: true, ..AbilitiesInUse::default() },
            ..CompatibilityFacts::default()
        };
        assert!(check_compatibility(&memory_only).ready, "memory alone does not block");
        assert!(ids.contains(&("ability:spending", CompatibilityLevel::Info)), "{ids:?}");
        assert!(ids.contains(&("ability:context", CompatibilityLevel::Info)), "{ids:?}");
        // Newer tools run memory and long conversations; helpers and the limit are not sent yet.
        // Tools that carry helpers and limits in the agent file and keep memory (graphrt#188).
        let memory = crate::deploy::cli::TargetMemory { fly: Some(true), cloud_run: Some(true), lambda: Some(false) };
        let online = OnlineSupport { helpers: true, limits: true, prices: true, memory, ..OnlineSupport::default() };
        let supported = CompatibilityFacts { abilities, online, ..CompatibilityFacts::default() };
        let report = check_compatibility(&supported);
        assert!(report.ready, "nothing blocks: {:?}", report.items);
        let left: Vec<_> =
            report.items.iter().map(|item| (item.id.as_str(), item.level, item.title.as_str())).collect();
        assert_eq!(left, [("ability:memory", CompatibilityLevel::Info, "AWS Lambda can't keep what it remembers")]);

        let everywhere =
            OnlineSupport { memory: crate::deploy::cli::TargetMemory { lambda: Some(true), ..memory }, ..online };
        let report =
            check_compatibility(&CompatibilityFacts { abilities, online: everywhere, ..CompatibilityFacts::default() });
        assert_eq!(
            report.items.iter().map(|item| (item.id.as_str(), item.level)).collect::<Vec<_>>(),
            [("ability:memory", CompatibilityLevel::Ok)]
        );
    }

    #[test]
    fn without_downloaded_tools_the_abilities_are_checked_later_and_do_not_block() {
        let abilities =
            AbilitiesInUse { helpers: true, memory: true, spending_limit: true, ..AbilitiesInUse::default() };
        let online = OnlineSupport { tools_missing: true, ..OnlineSupport::default() };
        let report = check_compatibility(&CompatibilityFacts { abilities, online, ..CompatibilityFacts::default() });
        assert!(report.ready, "{:?}", report.items);
        let ids: Vec<_> = report.items.iter().map(|item| (item.id.as_str(), item.level)).collect();
        assert_eq!(ids, [("ability:tools-later", CompatibilityLevel::Info)]);
        // An agent without abilities hears nothing about them.
        let plain = CompatibilityFacts { online, ..CompatibilityFacts::default() };
        assert!(check_compatibility(&plain).items.is_empty());
    }

    #[test]
    fn without_downloaded_tools_what_helpers_bring_that_cannot_go_still_blocks() {
        let abilities = AbilitiesInUse { helpers: true, ..AbilitiesInUse::default() };
        let online = OnlineSupport { tools_missing: true, ..OnlineSupport::default() };
        let facts = CompatibilityFacts {
            abilities,
            online,
            helpers_with_knowledge: vec!["Menu".into()],
            helper_local_models: vec![("Stock".into(), "ollama".into())],
            ..CompatibilityFacts::default()
        };
        let report = check_compatibility(&facts);
        assert!(!report.ready);
        let ids: Vec<&str> = report.items.iter().map(|item| item.id.as_str()).collect();
        assert!(ids.contains(&"ability:helper-knowledge") && ids.contains(&"ability:helper-model:0"), "{ids:?}");
        assert!(ids.contains(&"ability:tools-later") && !ids.contains(&"ability:helpers"), "{ids:?}");
    }

    #[test]
    fn places_whose_tools_say_nothing_about_memory_are_named() {
        let abilities = AbilitiesInUse { memory: true, ..AbilitiesInUse::default() };
        let memory = crate::deploy::cli::TargetMemory { fly: Some(true), cloud_run: None, lambda: None };
        let online = OnlineSupport { helpers: true, limits: true, memory, ..OnlineSupport::default() };
        let report = check_compatibility(&CompatibilityFacts { abilities, online, ..CompatibilityFacts::default() });
        let memory_item = report.items.iter().find(|item| item.id == "ability:memory").unwrap();
        assert_eq!(memory_item.level, CompatibilityLevel::Info);
        assert_eq!(memory_item.title, "It's not known whether Google Cloud or AWS Lambda keeps what it remembers");
        assert_eq!(either_list(&["Fly.io", "Google Cloud", "AWS Lambda"]), "Fly.io, Google Cloud or AWS Lambda");
    }

    #[test]
    fn several_helpers_with_knowledge_are_named_together() {
        let abilities = AbilitiesInUse { helpers: true, ..AbilitiesInUse::default() };
        let online = OnlineSupport { helpers: true, limits: true, ..OnlineSupport::default() };
        let facts = CompatibilityFacts {
            abilities,
            online,
            helpers_with_knowledge: vec!["Menu".into(), "Stock".into(), "Prices".into()],
            ..CompatibilityFacts::default()
        };
        let report = check_compatibility(&facts);
        let item = report.items.iter().find(|item| item.id == "ability:helper-knowledge").unwrap();
        assert_eq!(item.title, "Menu, Stock and Prices use knowledge, which helpers can't take online yet");
        assert!(item.detail.contains("Take them off"), "{}", item.detail);
    }

    #[test]
    fn a_money_limit_stays_here_with_tools_that_cannot_take_prices_alone() {
        let abilities = AbilitiesInUse { spending_limit: true, money_limit: true, ..AbilitiesInUse::default() };
        let online = OnlineSupport { helpers: true, limits: true, prices: false, ..OnlineSupport::default() };
        let facts = CompatibilityFacts {
            abilities,
            online,
            // Not counted against a limit that does not go online.
            unpriced_models: vec!["openai/gpt-9".into()],
            ..CompatibilityFacts::default()
        };
        let report = check_compatibility(&facts);
        assert!(report.ready, "information only: {:?}", report.items);
        let ids: Vec<_> = report.items.iter().map(|item| (item.id.as_str(), item.level)).collect();
        assert_eq!(ids, [("ability:spending-money", CompatibilityLevel::Info)]);
        assert!(
            report.items[0].detail.starts_with("Online runs are not stopped by the money limit yet"),
            "{:?}",
            report.items
        );
        let with_tokens = CompatibilityFacts {
            abilities: AbilitiesInUse { token_limit: true, ..abilities },
            online,
            ..CompatibilityFacts::default()
        };
        let report = check_compatibility(&with_tokens);
        assert!(report.items[0].detail.starts_with("Online runs stop at its token limit"), "{:?}", report.items);

        // A token limit alone goes online in full.
        let tokens_only = CompatibilityFacts {
            abilities: AbilitiesInUse { money_limit: false, ..abilities },
            online,
            ..CompatibilityFacts::default()
        };
        assert!(check_compatibility(&tokens_only).items.is_empty());
        // Tools that take prices alone carry the money limit too.
        let with_prices = CompatibilityFacts {
            abilities,
            online: OnlineSupport { prices: true, ..online },
            ..CompatibilityFacts::default()
        };
        assert!(check_compatibility(&with_prices).items.is_empty());
    }

    #[test]
    fn a_helper_with_knowledge_blocks_even_when_helpers_go_online() {
        let abilities = AbilitiesInUse { helpers: true, ..AbilitiesInUse::default() };
        let online = OnlineSupport { helpers: true, limits: true, ..OnlineSupport::default() };
        let facts = CompatibilityFacts {
            abilities,
            online,
            helpers_with_knowledge: vec!["Menu expert".into()],
            ..CompatibilityFacts::default()
        };
        let report = check_compatibility(&facts);
        assert!(!report.ready);
        assert_eq!(report.items[0].id, "ability:helper-knowledge");
        assert!(report.items[0].title.starts_with("Menu expert uses knowledge"));
    }

    fn plugin(name: &str, needs_browser: bool, needs_session: bool) -> PluginFacts {
        PluginFacts { name: name.into(), display_name: format!("{name} plugin"), needs_browser, needs_session }
    }

    #[test]
    fn an_agent_on_api_models_with_saved_keys_is_ready() {
        let report = check_compatibility(&CompatibilityFacts {
            model_providers: vec!["openai".into()],
            keys: vec![KeyFacts { friendly_name: "Your OpenAI key".into(), is_saved: true }],
            connected_api_providers: vec![ModelProvider::Openai],
            ..CompatibilityFacts::default()
        });
        assert!(report.ready);
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].title, "Your OpenAI key can be copied safely");
    }

    #[test]
    fn local_models_block_and_offer_the_first_connected_provider() {
        let report = check_compatibility(&CompatibilityFacts {
            model_providers: vec!["claude-code-cli".into(), "claude-code-cli".into(), "ollama".into()],
            connected_api_providers: vec![ModelProvider::Openai, ModelProvider::Gemini],
            ..CompatibilityFacts::default()
        });
        assert!(!report.ready);
        assert_eq!(report.items.len(), 2, "one item per provider");
        assert_eq!(report.items[0].title, "Claude Code only works on this computer — use OpenAI instead");
        assert_eq!(report.items[0].fix_label.as_deref(), Some("Use OpenAI (already connected)"));
        assert_eq!(
            report.items[1].fix,
            Some(CompatibilityFix::SwitchModel {
                from_provider: "ollama".into(),
                to_provider: ModelProvider::Openai,
                to_provider_name: "OpenAI".into()
            })
        );
    }

    #[test]
    fn local_models_without_a_connected_service_have_no_fix() {
        let report = check_compatibility(&CompatibilityFacts {
            model_providers: vec!["codex-cli".into()],
            ..CompatibilityFacts::default()
        });
        assert_eq!(report.items[0].fix, None);
        assert!(report.items[0].title.contains("connect an AI service first"));
    }

    #[test]
    fn whatsapp_web_switches_only_when_whatsapp_business_is_available() {
        let facts = CompatibilityFacts { plugins: vec![plugin(WHATSAPP_WEB_PLUGIN, true, true)], ..Default::default() };
        let without = check_compatibility(&facts);
        assert_eq!(without.items[0].level, CompatibilityLevel::Blocker);
        assert_eq!(without.items[0].fix, None);
        let with = check_compatibility(&CompatibilityFacts { whatsapp_cloud_available: true, ..facts });
        assert_eq!(with.items[0].fix, Some(CompatibilityFix::SwitchWhatsAppToCloud));
    }

    #[test]
    fn browser_plugins_block_and_other_plugins_go_along() {
        let report = check_compatibility(&CompatibilityFacts {
            plugins: vec![plugin("google-maps", false, false), plugin("web-scraper", true, false)],
            ..Default::default()
        });
        assert_eq!(
            report.items[0].title,
            "web-scraper plugin needs a browser on this computer, so it can't run online"
        );
        assert_eq!(report.items[1].level, CompatibilityLevel::Ok);
        assert!(!report.ready);
    }

    #[test]
    fn knowledge_is_information_and_missing_keys_block() {
        let report = check_compatibility(&CompatibilityFacts {
            uses_knowledge: true,
            keys: vec![KeyFacts { friendly_name: "Your OpenAI key".into(), is_saved: false }],
            ..Default::default()
        });
        assert_eq!(report.items[0].title, "Your OpenAI key is missing");
        assert_eq!(report.items[1].level, CompatibilityLevel::Info);
        assert!(!report.ready);
        let only_knowledge = check_compatibility(&CompatibilityFacts { uses_knowledge: true, ..Default::default() });
        assert!(only_knowledge.ready, "knowledge alone never blocks");
    }

    #[test]
    fn fixes_serialize_for_the_ui() {
        let fix = CompatibilityFix::SwitchModel {
            from_provider: "ollama".into(),
            to_provider: ModelProvider::Anthropic,
            to_provider_name: "Anthropic".into(),
        };
        assert_eq!(
            serde_json::to_value(&fix).unwrap(),
            serde_json::json!({ "kind": "switch_model", "fromProvider": "ollama", "toProvider": "anthropic", "toProviderName": "Anthropic" })
        );
    }

    #[test]
    fn azure_openai_goes_online_only_with_tools_that_build_it() {
        let ids = |facts: &CompatibilityFacts| {
            check_compatibility(facts)
                .items
                .into_iter()
                .filter(|item| item.id == "model:azure-openai")
                .map(|item| item.level)
                .collect::<Vec<_>>()
        };
        let older = CompatibilityFacts { uses_azure_openai: true, ..CompatibilityFacts::default() };
        assert_eq!(ids(&older), [CompatibilityLevel::Blocker]);
        assert!(!check_compatibility(&older).ready);
        let not_downloaded = CompatibilityFacts {
            online: OnlineSupport { tools_missing: true, ..OnlineSupport::default() },
            ..older.clone()
        };
        assert_eq!(ids(&not_downloaded), [CompatibilityLevel::Info]);
        let newer =
            CompatibilityFacts { online: OnlineSupport { azure_openai: true, ..OnlineSupport::default() }, ..older };
        assert!(ids(&newer).is_empty() && check_compatibility(&newer).ready);
        assert!(ids(&CompatibilityFacts::default()).is_empty(), "agents without Azure OpenAI are not told about it");
        assert_eq!(api_provider_display_name(ModelProvider::AzureOpenai), "Azure OpenAI");
    }

    #[test]
    fn deepseek_and_azure_openai_knowledge_go_online_only_with_tools_that_run_them() {
        let levels = |facts: &CompatibilityFacts, id: &str| {
            check_compatibility(facts)
                .items
                .into_iter()
                .filter(|item| item.id == id)
                .map(|item| item.level)
                .collect::<Vec<_>>()
        };
        let deepseek = CompatibilityFacts { uses_deepseek: true, ..CompatibilityFacts::default() };
        assert_eq!(levels(&deepseek, "model:deepseek"), [CompatibilityLevel::Blocker]);
        let supported =
            CompatibilityFacts { online: OnlineSupport { deepseek: true, ..OnlineSupport::default() }, ..deepseek };
        assert!(levels(&supported, "model:deepseek").is_empty() && check_compatibility(&supported).ready);

        let knowledge = CompatibilityFacts { uses_azure_openai_embeddings: true, ..CompatibilityFacts::default() };
        assert_eq!(levels(&knowledge, "knowledge:azure-openai"), [CompatibilityLevel::Blocker]);
        let later = CompatibilityFacts {
            online: OnlineSupport { tools_missing: true, ..OnlineSupport::default() },
            ..knowledge.clone()
        };
        assert_eq!(levels(&later, "knowledge:azure-openai"), [CompatibilityLevel::Info]);
        let supported = CompatibilityFacts {
            online: OnlineSupport { azure_openai_embedder: true, ..OnlineSupport::default() },
            ..knowledge
        };
        assert!(levels(&supported, "knowledge:azure-openai").is_empty());
    }

    #[test]
    fn backup_models_go_online_only_where_they_can_answer() {
        let newer = OnlineSupport { model_fallbacks: true, azure_openai: true, ..OnlineSupport::default() };
        assert!(fallback_runs_online("anthropic", newer));
        assert!(fallback_runs_online("azure-openai", newer));
        assert!(!fallback_runs_online("deepseek", newer), "tools that build no DeepSeek");
        assert!(!fallback_runs_online("ollama", newer));
        assert!(!fallback_runs_online("claude-code-cli", newer));
        assert!(!fallback_runs_online("anthropic", OnlineSupport::default()), "older tools read no backups");

        let left = CompatibilityFacts {
            fallbacks_left_here: vec!["ollama/llama3.2".into()],
            online: newer,
            ..CompatibilityFacts::default()
        };
        let report = check_compatibility(&left);
        assert!(report.ready, "a backup left here never blocks");
        let item = report.items.iter().find(|item| item.id == "model:fallbacks").unwrap();
        assert_eq!(item.level, CompatibilityLevel::Info);
        assert!(item.detail.contains("ollama/llama3.2"), "{}", item.detail);
        let older = CompatibilityFacts {
            fallbacks_left_here: vec!["anthropic/claude-haiku-4-5".into()],
            ..CompatibilityFacts::default()
        };
        let report = check_compatibility(&older);
        let item = report.items.iter().find(|item| item.id == "model:fallbacks").unwrap();
        assert!(item.detail.contains("graphrt tools"), "{}", item.detail);
        assert!(check_compatibility(&CompatibilityFacts::default())
            .items
            .iter()
            .all(|item| item.id != "model:fallbacks"));
    }

    #[test]
    fn tools_that_build_azure_deepseek_and_ask_backups_leave_nothing_here() {
        // What graphrt 0.8.0 declares (see `cli::tests::capabilities_of_graphrt_0_8_0_...`).
        let online = OnlineSupport {
            azure_openai: true,
            deepseek: true,
            azure_openai_embedder: true,
            model_fallbacks: true,
            ..OnlineSupport::default()
        };
        for provider in ["openai", "anthropic", "gemini", "deepseek", "azure-openai"] {
            assert!(fallback_runs_online(provider, online), "{provider}");
        }
        let report = check_compatibility(&CompatibilityFacts {
            model_providers: vec!["azure-openai".into(), "deepseek".into()],
            uses_azure_openai: true,
            uses_deepseek: true,
            uses_azure_openai_embeddings: true,
            online,
            ..CompatibilityFacts::default()
        });
        assert!(report.ready, "{:?}", report.items);
        let ids: Vec<&str> = report.items.iter().map(|item| item.id.as_str()).collect();
        for id in ["model:azure-openai", "model:deepseek", "knowledge:azure-openai", "model:fallbacks"] {
            assert!(!ids.contains(&id), "{id} in {ids:?}");
        }
    }

    #[test]
    fn bedrock_goes_online_only_with_tools_that_build_it_and_never_on_lambda() {
        let levels = |facts: &CompatibilityFacts| {
            check_compatibility(facts)
                .items
                .into_iter()
                .filter(|item| item.id == "model:bedrock")
                .map(|item| item.level)
                .collect::<Vec<_>>()
        };
        let older = CompatibilityFacts { uses_bedrock: true, ..CompatibilityFacts::default() };
        assert_eq!(levels(&older), [CompatibilityLevel::Blocker]);
        assert!(!check_compatibility(&older).ready);
        let later = CompatibilityFacts {
            online: OnlineSupport { tools_missing: true, ..OnlineSupport::default() },
            ..older.clone()
        };
        assert_eq!(levels(&later), [CompatibilityLevel::Info]);
        // Tools that build it: ready, with a word about Lambda.
        let newer = OnlineSupport { bedrock: true, model_fallbacks: true, ..OnlineSupport::default() };
        let supported = CompatibilityFacts { online: newer, ..older };
        assert_eq!(levels(&supported), [CompatibilityLevel::Info]);
        assert!(check_compatibility(&supported).ready);
        let backup_only =
            CompatibilityFacts { online: newer, bedrock_backups_online: true, ..CompatibilityFacts::default() };
        assert_eq!(levels(&backup_only), [CompatibilityLevel::Info]);
        assert!(levels(&CompatibilityFacts { online: newer, ..CompatibilityFacts::default() }).is_empty());
        // A Bedrock backup goes online only with tools that build Bedrock.
        assert!(fallback_runs_online("bedrock", newer));
        assert!(!fallback_runs_online("bedrock", OnlineSupport { model_fallbacks: true, ..OnlineSupport::default() }));
        assert_eq!(api_provider_display_name(ModelProvider::Bedrock), "Amazon Bedrock");
    }

    #[test]
    fn a_lookup_table_kept_as_a_file_blocks_and_says_what_still_works() {
        let report = check_compatibility(&CompatibilityFacts {
            config_files: vec!["config/markets.csv".into(), "config/stores.csv".into()],
            ..Default::default()
        });
        assert!(!report.ready);
        let item = &report.items[0];
        assert_eq!((item.id.as_str(), item.level), ("config-files", CompatibilityLevel::Blocker));
        assert!(item.fix.is_none());
        // What cannot go, which files, and what still works: no jargon.
        assert!(item.detail.contains("config/markets.csv, config/stores.csv"), "{}", item.detail);
        assert!(item.detail.contains("keep testing and running it here"), "{}", item.detail);
        assert!(check_compatibility(&CompatibilityFacts::default()).ready);
    }
}
