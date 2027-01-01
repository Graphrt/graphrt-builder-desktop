use crate::host::State;

use crate::credentials::{
    self, ModelChoice, ModelProvider, ProviderStatus, SETTING_DEFAULT_MODEL, SETTING_DEFAULT_PROVIDER,
    SETTING_OLLAMA_BASE_URL, SETTING_WELCOME_CHOICE,
};
use crate::error::{AppError, AppResult};
use crate::flow;
use crate::local_cli::{self, LocalCli, LocalCliCheck};
use crate::state::AppState;

/// Runs blocking work (subprocess detection, keychain reads) off the async runtime.
async fn run_blocking<T: Send + 'static>(work: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| AppError::Internal(format!("a background task failed: {error}")))?
}

fn local_cli_of(provider: ModelProvider) -> AppResult<LocalCli> {
    provider.local_cli().ok_or_else(|| AppError::InvalidInput(format!("{} is not a local CLI", serde_name(provider))))
}

fn serde_name(provider: ModelProvider) -> String {
    serde_json::to_value(provider).ok().and_then(|name| name.as_str().map(str::to_owned)).unwrap_or_default()
}

#[crate::host::command]
pub fn set_api_key(state: State<'_, AppState>, provider: ModelProvider, api_key: String) -> AppResult<()> {
    state.credentials.set_api_key(provider, api_key.trim())?;
    state.model_catalog.forget(provider);
    Ok(())
}

#[crate::host::command]
pub fn delete_api_key(state: State<'_, AppState>, provider: ModelProvider) -> AppResult<()> {
    state.credentials.delete_api_key(provider)?;
    // Azure OpenAI's endpoint and deployments go with its key: "Remove" disconnects it.
    if provider == ModelProvider::AzureOpenai {
        crate::azure_openai::clear(&state.db)?;
    }
    // So do Bedrock's region, access key id and models.
    if provider == ModelProvider::Bedrock {
        crate::bedrock::clear(&state.db)?;
    }
    // Graphrt Credit: the token goes, and so does a default that pointed at it (the next usable
    // model takes over, as for any provider that is removed).
    if provider == ModelProvider::Graphrt {
        crate::graphrt_credit::forget_settings(&state.db)?;
    }
    state.model_catalog.forget(provider);
    Ok(())
}

/// "Connect" on the Graphrt Credit card: asks the router for the wallet with the pasted token,
/// and saves the token (keychain) and a router address only when it answers. Returns the balance.
///
/// # Errors
/// `InvalidInput` for an empty token or an address that is not https; `Credentials` when the
/// router does not accept the token; `Model` when it cannot be reached.
#[crate::host::command]
pub async fn connect_graphrt_credit(
    state: State<'_, AppState>,
    token: String,
    router_url: Option<String>,
) -> AppResult<crate::graphrt_credit::balance::CreditBalance> {
    let token = token.trim().to_owned();
    if token.is_empty() {
        return Err(AppError::InvalidInput("Paste your Graphrt token".into()));
    }
    let current = crate::graphrt_credit::RouterConfig::load(&state.db)?;
    let url = router_url.map(|url| url.trim().to_owned()).filter(|url| !url.is_empty());
    let config = crate::graphrt_credit::RouterConfig::new(
        url.as_deref().unwrap_or(&current.base_url),
        current.team_id.as_deref(),
    )?
    .with_user(current.user_id.as_deref())?;
    // Asking for the wallet is the check: the router answers 401 for a token it does not accept.
    let balance = crate::graphrt_credit::balance::fetch(&config, &token).await?;
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    run_blocking(move || {
        credentials.set_api_key(ModelProvider::Graphrt, &token)?;
        // Left alone when none was typed: a saved address stays.
        match url.as_deref() {
            Some(url) => crate::graphrt_credit::save_router_url(&db, Some(url)),
            None => Ok(()),
        }
    })
    .await?;
    state.model_catalog.forget(ModelProvider::Graphrt);
    Ok(balance)
}

/// The balance of the wallet Graphrt Credit charges, or `None` while it is not connected.
///
/// # Errors
/// `Credentials` when the router no longer accepts the token; `Model` when it cannot be reached.
#[crate::host::command]
pub async fn get_graphrt_credit_balance(
    state: State<'_, AppState>,
) -> AppResult<Option<crate::graphrt_credit::balance::CreditBalance>> {
    let balance = get_graphrt_credit_balance_for(&state).await?;
    if let Some(balance) = &balance {
        crate::notifications::producers::note_credit_balance(&state.notifications, &state.db, balance);
    }
    Ok(balance)
}

async fn get_graphrt_credit_balance_for(
    state: &AppState,
) -> AppResult<Option<crate::graphrt_credit::balance::CreditBalance>> {
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    let Some((config, token)) = run_blocking(move || {
        let Some(token) = credentials.read_api_key(ModelProvider::Graphrt)? else { return Ok(None) };
        Ok(Some((crate::graphrt_credit::RouterConfig::load(&db)?, token)))
    })
    .await?
    else {
        return Ok(None);
    };
    crate::graphrt_credit::balance::fetch(&config, &token).await.map(Some)
}

/// "Sign in" on the Graphrt Credit card: signs in to the Graphrt account in the browser (the collab sign
/// in of Team server; nothing is asked again when it is signed in already), asks the router for the
/// wallet with the account's token, and only then marks Graphrt Credit as using the account. No token is
/// typed or stored here: the access token is renewed per request from the account's refresh token.
///
/// # Errors
/// `Credentials` when the sign in does not finish or the router does not accept the account; `Model`
/// when the router or the sign in server cannot be reached.
#[crate::host::command]
pub async fn sign_in_graphrt_credit(
    state: State<'_, AppState>,
) -> AppResult<crate::graphrt_credit::balance::CreditBalance> {
    if !state.collab.status().await?.signed_in {
        state.collab.sign_in(None).await?;
    }
    let config = crate::graphrt_credit::RouterConfig::load(&state.db)?;
    let marker = crate::graphrt_credit::account::SIGNED_IN_MARKER;
    let balance = crate::graphrt_credit::balance::fetch(&config, marker).await?;
    let credentials = state.credentials.clone();
    run_blocking(move || credentials.set_api_key(ModelProvider::Graphrt, marker)).await?;
    state.model_catalog.forget(ModelProvider::Graphrt);
    Ok(balance)
}

/// Whether Graphrt Credit is signed in with the account (rather than a pasted token), for the card.
#[crate::host::command]
pub async fn graphrt_credit_uses_account(state: State<'_, AppState>) -> AppResult<bool> {
    let credentials = state.credentials.clone();
    let stored = run_blocking(move || credentials.read_api_key(ModelProvider::Graphrt)).await?;
    Ok(stored.is_some_and(|stored| crate::graphrt_credit::account::is_signed_in_marker(&stored)))
}

/// "Top up": asks the router for a payment session for the wallet Graphrt Credit charges and opens the
/// payment page it returns in the default browser. The page is the router's, never one the screen sends.
/// What cannot be done (no top up on the router yet, not the team owner, an amount under the minimum)
/// comes back as a `status` for the screen to word, not as an error.
///
/// # Errors
/// `InvalidInput` when Graphrt Credit is not connected; `Credentials` when the sign in ended; `Model` when
/// the router cannot be reached.
#[crate::host::command]
pub async fn start_graphrt_top_up(
    state: State<'_, AppState>,
    amount_idr: i64,
) -> AppResult<crate::graphrt_credit::topup::TopUpOutcome> {
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    let (config, token) = run_blocking(move || {
        let token = credentials
            .read_api_key(ModelProvider::Graphrt)?
            .ok_or_else(|| AppError::InvalidInput("Graphrt Credit is not connected".into()))?;
        Ok((crate::graphrt_credit::RouterConfig::load(&db)?, token))
    })
    .await?;
    match crate::graphrt_credit::topup::create(&config, &token, amount_idr).await? {
        crate::graphrt_credit::topup::Created::Refused(outcome) => Ok(outcome),
        crate::graphrt_credit::topup::Created::Session(session) => {
            // A Studio server has no browser of the person's: the page opens the address it gets back.
            #[cfg(not(all(feature = "studio", not(feature = "desktop"))))]
            crate::crash_reports::sharing::open_in_browser(&session.payment_url)?;
            Ok(session.into_opened())
        }
    }
}

/// The person agreed to the expensive step Graphrt Credit asked about (`confirm_required`): the
/// next request of this person (in Studio, of this member) says so, with the router's
/// `confirm_token` when the refusal carried one. Does nothing when Graphrt Credit is not connected.
#[crate::host::command]
pub async fn confirm_graphrt_credit_step(state: State<'_, AppState>, confirm_token: Option<String>) -> AppResult<()> {
    let credentials = state.credentials.clone();
    let token = run_blocking(move || credentials.read_api_key(ModelProvider::Graphrt)).await?;
    // Outside the blocking task: the member of the request lives in the async task.
    if let Some(token) = token {
        crate::graphrt_credit::confirm_next_request(&token, confirm_token.as_deref());
    }
    Ok(())
}

/// What the Azure OpenAI card sends: the endpoint, the deployment names and, optionally, an
/// `api-version`. `api_key` is `None` (or blank) to keep the saved key while changing the rest.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureOpenAiInput {
    pub endpoint: String,
    #[serde(default)]
    pub api_key: Option<String>,
    pub deployments: Vec<String>,
    #[serde(default)]
    pub api_version: Option<String>,
    /// The deployment of an embedding model for knowledge bases (optional).
    #[serde(default)]
    pub embedding_deployment: Option<String>,
}

/// "Connect" on the Azure OpenAI card: checks the endpoint, the key and every deployment with
/// Azure (a model list, then one tiny request per deployment), and saves them only when all
/// answer. The key goes to the keychain and is never returned; problems come back in the
/// result for the card to word.
///
/// # Errors
/// `InvalidInput` for an endpoint, deployment name or API version that cannot be used, or no
/// key (none pasted, none saved); keychain and settings failures.
#[crate::host::command]
pub async fn connect_azure_openai(
    state: State<'_, AppState>,
    input: AzureOpenAiInput,
) -> AppResult<crate::azure_openai::AzureCheck> {
    let settings = crate::azure_openai::AzureOpenAiSettings::from_input(
        &input.endpoint,
        &input.deployments,
        input.api_version.as_deref(),
        input.embedding_deployment.as_deref(),
    )?;
    let pasted_key = input.api_key.map(|key| key.trim().to_owned()).filter(|key| !key.is_empty());
    let api_key = match &pasted_key {
        Some(key) => key.clone(),
        None => {
            let credentials = state.credentials.clone();
            run_blocking(move || credentials.read_api_key(ModelProvider::AzureOpenai))
                .await?
                .ok_or_else(|| AppError::InvalidInput("Paste the key of your Azure OpenAI resource".into()))?
        }
    };
    let check = crate::azure_openai::check(&settings, &api_key).await;
    if !check.ok {
        return Ok(check);
    }
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    run_blocking(move || {
        if let Some(key) = pasted_key {
            credentials.set_api_key(ModelProvider::AzureOpenai, &key)?;
        }
        crate::azure_openai::save(&db, &settings)
    })
    .await?;
    state.model_catalog.forget(ModelProvider::AzureOpenai);
    Ok(check)
}

/// What the Amazon Bedrock card sends: the AWS region, the access key id, the model ids and the
/// secret access key, `None` (or blank) to keep the saved one while changing the rest.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedrockInput {
    pub region: String,
    pub access_key_id: String,
    #[serde(default)]
    pub secret_access_key: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
}

/// "Connect" on the Amazon Bedrock card: asks every model one tiny question with the key, and
/// saves the connection only when all answer. The secret goes to the keychain and is never
/// returned; problems come back in the result for the card to word.
///
/// # Errors
/// `InvalidInput` for a region, access key id or model id that cannot be used, or no secret
/// (none pasted, none saved); keychain and settings failures.
#[crate::host::command]
pub async fn connect_bedrock(
    state: State<'_, AppState>,
    input: BedrockInput,
) -> AppResult<crate::bedrock::BedrockCheck> {
    let settings = crate::bedrock::BedrockSettings::from_input(&input.region, &input.access_key_id, &input.models)?;
    let pasted = input.secret_access_key.map(|secret| secret.trim().to_owned()).filter(|secret| !secret.is_empty());
    let secret = match &pasted {
        Some(secret) => secret.clone(),
        None => {
            let credentials = state.credentials.clone();
            run_blocking(move || credentials.read_api_key(ModelProvider::Bedrock))
                .await?
                .ok_or_else(|| AppError::InvalidInput("Paste the secret access key of your AWS access key".into()))?
        }
    };
    let check = crate::bedrock::check(&settings, &secret).await;
    if !check.ok {
        return Ok(check);
    }
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    run_blocking(move || {
        if let Some(secret) = pasted {
            credentials.set_api_key(ModelProvider::Bedrock, &secret)?;
        }
        crate::bedrock::save(&db, &settings)
    })
    .await?;
    state.model_catalog.forget(ModelProvider::Bedrock);
    Ok(check)
}

/// The chat models every connected provider offers, asked from the providers with the
/// stored keys (cached for ten minutes; `refresh` asks again). Keys are never returned.
#[crate::host::command]
pub async fn list_available_models(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> AppResult<Vec<crate::model_catalog::ProviderModels>> {
    state.model_catalog.list(&state.credentials, &state.db, refresh.unwrap_or(false)).await
}

/// Whether Ollama can be used right now: asks its local server (a two second wait at
/// most) and, when it does not answer, looks for the installed app. Never fails for a
/// missing Ollama; that is one of the answers.
#[crate::host::command]
pub async fn check_ollama(state: State<'_, AppState>) -> AppResult<crate::ollama_check::OllamaCheck> {
    let db = state.db.clone();
    let (base_url, configured) =
        run_blocking(move || Ok((credentials::ollama_base_url(&db), credentials::ollama_configured(&db)))).await?;
    if !configured {
        // A server (Graphrt Studio) only asks an Ollama whose address was set on purpose.
        return Ok(crate::ollama_check::summarize(&base_url, None, false));
    }
    let server_models = state.model_catalog.ask_ollama(&base_url).await;
    // The app is only looked for when the server is silent: a running server settles it.
    let is_installed = match server_models {
        Some(_) => true,
        None => {
            run_blocking(|| Ok(crate::ollama_check::is_installed(&local_cli::detect::Locator::from_environment())))
                .await?
        }
    };
    Ok(crate::ollama_check::summarize(&base_url, server_models, is_installed))
}

/// Every provider's status. The local CLIs' detection is cached for a few minutes;
/// `refresh` looks for them again ("Detect again").
#[crate::host::command]
pub async fn list_provider_statuses(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> AppResult<Vec<ProviderStatus>> {
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    run_blocking(move || {
        if refresh.unwrap_or(false) {
            for cli in LocalCli::ALL {
                local_cli::detect::cached(cli, true);
            }
        }
        credentials.provider_statuses(&db)
    })
    .await
}

/// Turns a local CLI provider (Claude Code, Codex, Gemini CLI, …) on or off (Experimental, opt-in) and
/// returns its new status.
#[crate::host::command]
pub async fn set_local_cli_enabled(
    state: State<'_, AppState>,
    provider: ModelProvider,
    enabled: bool,
) -> AppResult<ProviderStatus> {
    local_cli_of(provider)?;
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    let status = run_blocking(move || credentials::set_local_cli_enabled(&credentials, &db, provider, enabled)).await?;
    state.model_catalog.forget(provider);
    Ok(status)
}

/// "Check connection": one tiny prompt through the CLI (spends a little of the user's
/// plan), so only when the user asks.
#[crate::host::command]
pub async fn check_local_cli(state: State<'_, AppState>, provider: ModelProvider) -> AppResult<LocalCliCheck> {
    let cli = local_cli_of(provider)?;
    let db = state.db.clone();
    let (detection, uses_own_plan) =
        run_blocking(move || Ok((local_cli::detect::cached(cli, false), local_cli::uses_own_plan(cli, &db)))).await?;
    Ok(local_cli::check_connection(cli, detection, uses_own_plan).await)
}

/// Chooses the signed-in Claude plan over a gateway set in Claude Code's own settings, for the
/// calls graphrt starts (or goes back to the gateway), and returns the provider's new status.
#[crate::host::command]
pub async fn set_local_cli_uses_own_plan(
    state: State<'_, AppState>,
    provider: ModelProvider,
    uses_own_plan: bool,
) -> AppResult<ProviderStatus> {
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    run_blocking(move || credentials::set_local_cli_uses_own_plan(&credentials, &db, provider, uses_own_plan)).await
}

/// Where Ollama is downloaded from.
const OLLAMA_DOWNLOAD_URL: &str = "https://ollama.com/download";

/// Opens the official install page of a local CLI or Ollama in the default browser (fixed
/// addresses only; the frontend names the provider, never a URL).
#[crate::host::command]
pub fn open_model_install_page(provider: ModelProvider) -> AppResult<()> {
    let url = match provider {
        ModelProvider::Ollama => OLLAMA_DOWNLOAD_URL,
        other => local_cli_of(other)?.install_url(),
    };
    crate::crash_reports::sharing::open_in_browser(url)
}

/// What the user picked on the Welcome screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WelcomeChoice {
    #[serde(rename = "claude-code-cli")]
    ClaudeCodeCli,
    #[serde(rename = "codex-cli")]
    CodexCli,
    #[serde(rename = "gemini-cli")]
    GeminiCli,
    #[serde(rename = "cursor-cli")]
    CursorCli,
    #[serde(rename = "copilot-cli")]
    CopilotCli,
    #[serde(rename = "opencode-cli")]
    OpencodeCli,
    #[serde(rename = "qwen-code-cli")]
    QwenCodeCli,
    #[serde(rename = "ollama")]
    Ollama,
    #[serde(rename = "api-key")]
    ApiKey,
    /// "Skip for now — explore first".
    #[serde(rename = "skip")]
    Skip,
}

/// The Welcome choice, or `None` before the first launch was finished.
#[crate::host::command]
pub fn get_welcome_choice(state: State<'_, AppState>) -> AppResult<Option<WelcomeChoice>> {
    let stored = state.db.get_setting(SETTING_WELCOME_CHOICE)?;
    Ok(stored.and_then(|choice| serde_json::from_value(serde_json::Value::String(choice)).ok()))
}

#[crate::host::command]
pub fn set_welcome_choice(state: State<'_, AppState>, choice: WelcomeChoice) -> AppResult<()> {
    let name = serde_json::to_value(choice)?;
    state.db.set_setting(SETTING_WELCOME_CHOICE, name.as_str().unwrap_or_default())
}

#[crate::host::command]
pub fn get_default_model(state: State<'_, AppState>) -> AppResult<ModelChoice> {
    credentials::default_model(&state.credentials, &state.db)
}

/// The saved default model when its vendor shut it down or will soon: the date, the model to switch to and both
/// prices (Connections and the builder say so and offer the switch). `None` otherwise.
#[crate::host::command]
pub fn get_default_model_closing(
    state: State<'_, AppState>,
) -> AppResult<Option<crate::agent_graph::closing_models::ClosingModel>> {
    let choice = credentials::default_model(&state.credentials, &state.db)?;
    Ok(crate::agent_graph::closing_models::closing_default(&choice, crate::model_lifecycle::today()))
}

#[crate::host::command]
pub fn set_default_model(state: State<'_, AppState>, choice: ModelChoice) -> AppResult<()> {
    if choice.name.trim().is_empty() {
        return Err(AppError::InvalidInput("model name is empty".into()));
    }
    if let Some(cli) = choice.provider.local_cli() {
        if !credentials::is_provider_ready(&state.credentials, &state.db, choice.provider)? {
            return Err(AppError::InvalidInput(format!(
                "turn on {} in Connections > AI models first",
                cli.display_name()
            )));
        }
    }
    let provider_name = serde_json::to_value(choice.provider)?;
    let provider_name = provider_name.as_str().unwrap_or_default().to_owned();
    state.db.set_setting(SETTING_DEFAULT_PROVIDER, &provider_name)?;
    state.db.set_setting(SETTING_DEFAULT_MODEL, choice.name.trim())
}

#[crate::host::command]
pub fn set_ollama_base_url(state: State<'_, AppState>, base_url: String) -> AppResult<()> {
    let trimmed = base_url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(AppError::InvalidInput("Ollama address must start with http:// or https://".into()));
    }
    state.db.set_setting(SETTING_OLLAMA_BASE_URL, trimmed)
}

/// One `env.*` value an agent's workflow needs, and whether it is set.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSecretStatus {
    pub name: String,
    pub description: Option<String>,
    pub is_secret: bool,
    /// No default in the document, so a run cannot start without it.
    pub required: bool,
    pub configured: bool,
}

/// The `env.*` values the agent's current version declares, with their status.
/// Values themselves are never returned.
#[crate::host::command]
pub fn list_workflow_secrets(state: State<'_, AppState>, agent_id: String) -> AppResult<Vec<WorkflowSecretStatus>> {
    let agent = state.db.get_agent(&agent_id)?;
    let summary = flow::summarize_flow(&agent.flow_yaml)?;
    summary
        .env
        .into_iter()
        .map(|variable| {
            Ok(WorkflowSecretStatus {
                configured: state.credentials.has_workflow_secret(&variable.name)?,
                required: !variable.has_default,
                name: variable.name,
                description: variable.description,
                is_secret: variable.is_secret,
            })
        })
        .collect()
}

/// Saves or replaces one secret's value (Replace, or a value the builder asks for)
/// and remembers its name so the builder can offer it to other agents.
#[crate::host::command]
pub fn set_workflow_secret(state: State<'_, AppState>, name: String, value: String) -> AppResult<()> {
    crate::workflow_secrets::saved::replace_workflow_secret(&state.db, &state.credentials, &name, &value)
}

/// Saves the value of a plain setting the agent needs (a website address, a city): it is
/// part of the agent's workflow, as a new version, never the keychain. Returns the agent.
#[crate::host::command]
pub fn set_agent_setting(
    state: State<'_, AppState>,
    agent_id: String,
    name: String,
    value: String,
) -> AppResult<crate::storage::models::Agent> {
    crate::workflow_secrets::set_agent_setting(&state.db, &agent_id, &name, &value)
}

/// Adds a secret the user names themselves (Connections > Advanced > Secrets > Add secret).
#[crate::host::command]
pub fn add_workflow_secret(
    state: State<'_, AppState>,
    secret: crate::workflow_secrets::saved::NewWorkflowSecret,
) -> AppResult<()> {
    crate::workflow_secrets::saved::add_workflow_secret(&state.db, &state.credentials, secret)
}

/// Every secret name any agent declares or an MCP server needs, with its
/// status and users (Connections > Advanced > Secrets). Never values.
#[crate::host::command]
pub fn list_all_workflow_secrets(
    state: State<'_, AppState>,
) -> AppResult<Vec<crate::workflow_secrets::WorkflowSecretOverview>> {
    let mcp_servers = crate::mcp::definitions::load_definitions(&state.db)?;
    crate::workflow_secrets::list_all_workflow_secrets(&state.db, &state.credentials, &mcp_servers)
}

#[crate::host::command]
pub fn delete_workflow_secret(state: State<'_, AppState>, name: String) -> AppResult<()> {
    crate::workflow_secrets::saved::remove_workflow_secret(&state.db, &state.credentials, &name)
}
