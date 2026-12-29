//! Everything checked and built before a run is recorded: the compiled
//! workflow, the provider-key check, graphrt services and run inputs.

use std::sync::Arc;

use graphrt_core::engine::Limits;
use graphrt_core::memory::MemoryDefaults;
use graphrt_core::tool::ToolRegistry;
use graphrt_core::{Engine, IndexMap, Services, Value};

use super::ModelRegistrySource;
use crate::agent_files::{FileAccess, FileWiring};
use crate::credentials::CredentialStore;
use crate::desktop::app_settings::AppSettings;
use crate::error::{AppError, AppResult};
use crate::flow::{self, TrustedHosts};
use crate::plugins::run_env::RunPluginEnv;
use crate::recordings::instrument::RecordingPlan;
use crate::storage::models::Agent;
use crate::storage::Database;

/// Who a run belongs to and what it may reach.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RunScope<'a> {
    /// The agent the run belongs to (`None` for a workflow that is no agent's, such as a
    /// judge): its steps keep long term memory under its id, and its spending limit bounds
    /// the run.
    pub agent_id: Option<&'a str>,
    pub trusted_hosts: &'a TrustedHosts,
    /// Whose file workspace the run may use; `None` gives the run none.
    pub files: Option<&'a FileAccess>,
    /// Plugin settings of this run only (see `plugins::run_env`); `None` for none.
    pub plugin_env: Option<&'a RunPluginEnv>,
}

/// Compiles the flow, checks provider keys and wires graphrt services.
///
/// `tools` is the graphrt tool registry for `tool` / `agent` nodes (the
/// `agents` provider, see `agent_tools`); other tool providers are added to it.
///
/// # Errors
/// `MissingPlugins` when the flow uses plugins that are not installed,
/// `InvalidInput` / `Workflow` for a bad flow, `MissingCredentials` when a model
/// provider the flow uses is not configured, or whatever building the model
/// registry / HTTP client reports.
pub(super) fn build_engine(
    flow_yaml: &str,
    scope: &RunScope<'_>,
    credentials: &CredentialStore,
    db: &Database,
    model_source: &dyn ModelRegistrySource,
    tools: ToolRegistry,
) -> AppResult<Engine> {
    build_engine_recorded(flow_yaml, scope, credentials, db, model_source, tools, None)
}

/// [`build_engine`] for a run that is recorded or replayed (`recordings`): its nodes, models and
/// tools go through the recording. A replay needs no key for the providers the recording used.
///
/// # Errors
/// As [`build_engine`].
pub(super) fn build_engine_recorded(
    flow_yaml: &str,
    scope: &RunScope<'_>,
    credentials: &CredentialStore,
    db: &Database,
    model_source: &dyn ModelRegistrySource,
    tools: ToolRegistry,
    recording: Option<&RecordingPlan>,
) -> AppResult<Engine> {
    let RunScope { agent_id, trusted_hosts, files, plugin_env } = *scope;
    // Plugin tools the owner lets run without asking (the plugin page) do not pause the run.
    let flow_yaml = &crate::agent_graph::auto_approve::with_auto_approved(flow_yaml)?;
    // On this computer graphrt knows `ask_before_effects`: tools that declare `write` wait like the ones that send.
    let flow_yaml = &crate::agent_graph::effect_approvals::with_write_effects_asked(flow_yaml)?;
    // Before the missing plugins check: a plugin turned off as harmful is not one to install.
    crate::plugins::malware_yank::check_not_turned_off(flow_yaml)?;
    ensure_plugins_installed(flow_yaml)?;
    // Code of an imported project's plugins is still what the person approved.
    crate::plugins::check_project_plugins_before_run(flow_yaml)?;
    // Memory is always the running agent's own (see `MemoryDefaults` below).
    crate::agent_graph::abilities::check_memory_scope(flow_yaml, agent_id)?;
    let mut tools = tools;
    // Plugins with other settings in this run get their own process (see `plugins::run_env`).
    let run_plugins = match plugin_env {
        Some(env) => crate::plugins::run_env::run_plugins(env)?,
        None => None,
    };
    // Held by the engine, so a plugin yanked while this runs can still be stopped.
    let mut in_use = crate::plugins::malware_yank::PluginsInUse::current();
    let mut registry = match run_plugins {
        Some(run_plugins) => {
            in_use.add(run_plugins.live);
            for (provider, runtime) in run_plugins.tools.providers() {
                tools.add(provider, runtime.clone());
            }
            run_plugins.registry
        }
        None => flow::node_registry(),
    };
    if let Some(plan) = recording {
        crate::recordings::instrument::instrument_registry(&mut registry, plan);
    }
    // File and image tools, only for a workflow that uses them (see `agent_files`).
    let file_wiring = match files {
        Some(access) => access.wire(flow_yaml, &mut tools)?,
        None => FileWiring::default(),
    };
    let summary = flow::summarize_flow(flow_yaml)?;
    // A replay is served from the recording: it needs no key for the models it was made with.
    let is_replay = recording.is_some_and(|plan| plan.session.mode() == graphrt_record::Mode::Replay);
    if !is_replay {
        ensure_providers_configured(&summary.model_providers, credentials, db)?;
    }
    let graph = flow::compile_flow_with_secret_env(flow_yaml, &keychain_env_names(&summary, credentials)?, &registry)?;
    ensure_lookups_trusted(&graph, trusted_hosts)?;
    let http_client = graphrt_http::HttpClient::new(egress_policy(&graph, trusted_hosts))
        .map_err(|error| AppError::Internal(format!("could not set up the HTTP client: {error}")))?;
    let mut models = model_source.build_registry(credentials, db)?;
    // List prices of the common models, and of each name the workflow and its helpers use exactly (a dated name
    // too), for an agent's spending limit in money.
    super::prices::add_list_prices(&mut models);
    let flows = flows_with_helpers(db, flow_yaml);
    let flows: Vec<&str> = flows.iter().map(String::as_str).collect();
    super::prices::add_prices_of_flows(&mut models, &flows, crate::model_lifecycle::today());
    let (models, tools) = match recording {
        Some(plan) => {
            let tools = crate::recordings::instrument::instrument_services(&mut models, &tools, plan);
            (models, tools)
        }
        None => (models, tools),
    };
    let services = Services::new().with(models).with(http_client).with(tools).with(in_use);
    // Knowledge bases for the `knowledge-retrieval` node (stores open on first search).
    let services = services.with(crate::knowledge::knowledge_service_for_runs(db, credentials)?);
    // Files the user chose for `file` / `file-list` inputs (and data URLs), then the
    // agent's own files when its workflow has a workspace.
    let file_resolver = super::chosen_files::run_file_resolver(file_wiring.resolver);
    // Pictures shown to a model go through the image gate first (metadata removed, size bounded).
    let services = match file_wiring.vision {
        true => services.with(crate::agent_files::image_gate(file_resolver.clone())),
        false => services,
    };
    let services = services.with(file_resolver);
    // Installed skills for `agent` steps that list `skills` (the store is read on first use).
    let services = match crate::skills::skills_service() {
        Some(skills) => services.with(skills),
        None => services,
    };
    // Approved lessons for `agent` steps with `learning` (read only; a run never writes one).
    let services = match crate::learning::lessons_service() {
        Some(lessons) => services.with(lessons),
        None => services,
    };
    // Long term memory for `agent` steps with `long_term_memory`, kept under the agent's id
    // (a step that names no memory agent uses it too).
    // The test of a cheaper model reads notes and saves none (see `recordings::trial`).
    let trial_guard = recording.and_then(|plan| plan.trial.as_ref());
    let services = match crate::memory::memories_service() {
        Some(memories) => {
            let memories = match trial_guard {
                Some(guard) => crate::recordings::trial::TrialMemories::wrap(memories, guard),
                None => memories,
            };
            services.with(memories).with(MemoryDefaults { tenant: None, agent: agent_id.map(str::to_owned) })
        }
        None => services,
    };
    let limits = match agent_id {
        Some(agent_id) => super::spending::load_for_run(db, agent_id)?.apply_to(run_limits(db)),
        None => run_limits(db),
    };
    Ok(Engine::new(Arc::new(graph)).with_services(services).with_limits(limits))
}

/// `InvalidInput` naming the first lookup that only runs without asking once its
/// host is trusted, while it is not (the builder may save such a lookup after
/// proposing "Trust <host> for lookups"; the host may also have been removed since).
/// `flow_yaml` and the workflows of the helper agents it may ask, theirs too, each once.
fn flows_with_helpers(db: &Database, flow_yaml: &str) -> Vec<String> {
    let mut flows = vec![flow_yaml.to_owned()];
    let mut seen: Vec<String> = Vec::new();
    let mut next = 0;
    while next < flows.len() {
        for id in crate::agent_graph::abilities::listed_helpers(&flows[next]).unwrap_or_default() {
            if !seen.contains(&id) {
                if let Ok(helper) = db.get_agent(&id) {
                    flows.push(helper.flow_yaml);
                }
                seen.push(id);
            }
        }
        next += 1;
    }
    flows
}

fn ensure_lookups_trusted(graph: &graphrt_core::Graph, trusted_hosts: &TrustedHosts) -> AppResult<()> {
    let untrusted_lookup = flow::unapproved_steps(graph, trusted_hosts)
        .into_iter()
        .find_map(|step| step.trustable_host.map(|host| (step.label, host)));
    match untrusted_lookup {
        None => Ok(()),
        Some((label, host)) => Err(AppError::InvalidInput(format!(
            "{label} looks up data on {host}, which this agent does not trust: trust {host} for lookups, or ask \
             before sending"
        ))),
    }
}

/// The run's HTTP rules: graphrt-http's defaults, except that a run with a
/// lookup that reads only because its host is trusted follows no redirects (a
/// 3xx response then fails that step). graphrt-http has no per-step redirect
/// setting, so the whole run stops following them; otherwise a trusted host
/// could bounce the lookup, with the values in its query, to a host nobody trusted.
pub(super) fn egress_policy(graph: &graphrt_core::Graph, trusted_hosts: &TrustedHosts) -> graphrt_http::EgressPolicy {
    let mut policy = graphrt_http::EgressPolicy::default();
    // Only in a test build: the rounds of the harness serve example pages from this computer (`live_eval::mock_pages`).
    // A release build has no such switch; its policy is the default.
    #[cfg(test)]
    {
        policy.allow_private = harness_loopback::allowed();
    }
    if flow::has_trusted_lookups(graph, trusted_hosts) {
        policy.max_redirects = 0;
    }
    policy
}

/// Declared env variables not typed `secret` whose value is stored in the
/// keychain: [`workflow_env`] passes those as secrets, so the run's graph
/// declares them `secret` too (graphrt checks supplied values against the type).
fn keychain_env_names(summary: &flow::FlowSummary, credentials: &CredentialStore) -> AppResult<Vec<String>> {
    let mut names = Vec::new();
    for variable in summary.env.iter().filter(|variable| !variable.is_secret) {
        if credentials.has_workflow_secret(&variable.name)? {
            names.push(variable.name.clone());
        }
    }
    Ok(names)
}

/// The run limits from Settings › Runner (graphrt counts active run time, not time paused).
/// A settings read failure is logged and the defaults apply.
pub(super) fn run_limits(db: &Database) -> Limits {
    AppSettings::load_or_default(db).run_limits.to_engine_limits()
}

/// `MissingPlugins` naming every plugin the flow uses that is not installed.
/// Drafts may use catalog plugins before they are installed; they never run.
fn ensure_plugins_installed(flow_yaml: &str) -> AppResult<()> {
    let missing_plugins = flow::find_missing_plugins(flow_yaml);
    if missing_plugins.is_empty() {
        Ok(())
    } else {
        Err(AppError::MissingPlugins(missing_plugins))
    }
}

/// `MissingCredentials` naming the first provider in `providers` without a key.
/// Providers the app does not know can never be configured, so they fail too.
fn ensure_providers_configured(providers: &[String], credentials: &CredentialStore, db: &Database) -> AppResult<()> {
    if providers.is_empty() {
        return Ok(());
    }
    let statuses = credentials.provider_statuses(db)?;
    let is_configured = |provider_name: &str| {
        statuses.iter().any(|status| {
            status.configured
                && serde_json::to_value(status.provider).ok().as_ref().and_then(serde_json::Value::as_str)
                    == Some(provider_name)
        })
    };
    match providers.iter().find(|provider_name| !is_configured(provider_name)) {
        Some(missing_provider) => {
            Err(AppError::MissingCredentials(match crate::local_cli::LocalCli::from_provider_name(missing_provider) {
                Some(cli) => format!("{} (turn it on in Connections > AI models)", cli.display_name()),
                None => missing_provider.clone(),
            }))
        }
        None => Ok(()),
    }
}

/// The flow of `version`: the agent's current flow, or the stored version's.
///
/// # Errors
/// `NotFound` when that version no longer exists.
pub(crate) fn flow_for_version(db: &Database, agent: &Agent, version: i64) -> AppResult<String> {
    if agent.current_version == version {
        return Ok(agent.flow_yaml.clone());
    }
    db.list_agent_versions(&agent.id)?
        .into_iter()
        .find(|agent_version| agent_version.version == version)
        .map(|agent_version| agent_version.flow_yaml)
        .ok_or_else(|| AppError::NotFound(format!("version {version} of agent {}", agent.id)))
}

/// Converts a JSON object (or `null`, meaning empty) into graphrt values.
///
/// Values come from the UI and are converted as untrusted JSON, so they can
/// never forge graphrt file references.
///
/// # Errors
/// `InvalidInput` when `json` is neither an object nor `null`.
pub(super) fn json_object_to_value_map(json: serde_json::Value, what: &str) -> AppResult<IndexMap<String, Value>> {
    match json {
        serde_json::Value::Null => Ok(IndexMap::new()),
        serde_json::Value::Object(fields) => {
            Ok(fields.into_iter().map(|(name, value)| (name, Value::from_json(value))).collect())
        }
        other => Err(AppError::InvalidInput(format!("{what} must be a JSON object, got {other}"))),
    }
}

/// Workflow `env.*` values for a run of `flow_yaml`, read from the keychain and
/// supplied on start and resume (graphrt never stores them in snapshots).
///
/// Every value read from the keychain is passed as a graphrt secret, so it is
/// masked in events, logs and stored rows even when the document does not
/// declare the variable `type: secret`. A variable with no stored value falls
/// back to its declared default (plain, from the document); one with neither is
/// reported as missing.
///
/// # Errors
/// `MissingCredentials` listing every variable that has no value and no default,
/// so the UI can ask for all of them at once.
pub(super) fn workflow_env(flow_yaml: &str, credentials: &CredentialStore) -> AppResult<IndexMap<String, Value>> {
    let summary = flow::summarize_flow(flow_yaml)?;
    let mut env = IndexMap::new();
    let mut missing_names = Vec::new();
    for variable in summary.env {
        match credentials.read_workflow_secret(&variable.name)? {
            // Everything kept in the keychain is masked, whatever type the document
            // declares: a draft must not unmask a stored secret by leaving out `type: secret`.
            Some(stored_value) => {
                env.insert(variable.name, Value::Secret(Arc::from(stored_value.as_str())));
            }
            None if variable.has_default => {}
            None => missing_names.push(variable.name),
        }
    }
    if missing_names.is_empty() {
        Ok(env)
    } else {
        Err(AppError::MissingCredentials(missing_names.join(", ")))
    }
}

/// The compiled engine and the `env.*` values for one run of `flow_yaml`,
/// for hosts that drive graphrt themselves instead of through `RunManager`
/// (chatbot conversations run one short workflow per customer message).
///
/// # Errors
/// Everything [`build_engine`] and [`workflow_env`] report.
pub(crate) fn prepare_engine_and_env(
    flow_yaml: &str,
    scope: &RunScope<'_>,
    credentials: &CredentialStore,
    db: &Database,
    model_source: &dyn ModelRegistrySource,
    tools: ToolRegistry,
) -> AppResult<(Engine, IndexMap<String, Value>)> {
    prepare_engine_and_env_recorded(flow_yaml, scope, credentials, db, model_source, tools, None)
}

/// [`prepare_engine_and_env`] under `recording` (a helper agent in the test of a cheaper model).
///
/// # Errors
/// As [`prepare_engine_and_env`].
pub(crate) fn prepare_engine_and_env_recorded(
    flow_yaml: &str,
    scope: &RunScope<'_>,
    credentials: &CredentialStore,
    db: &Database,
    model_source: &dyn ModelRegistrySource,
    tools: ToolRegistry,
    recording: Option<&RecordingPlan>,
) -> AppResult<(Engine, IndexMap<String, Value>)> {
    let engine = build_engine_recorded(flow_yaml, scope, credentials, db, model_source, tools, recording)?;
    let env = workflow_env(flow_yaml, credentials)?;
    Ok((engine, env))
}

/// Whether the HTTP steps of a run in a test build may reach this computer (off unless the harness of the rounds turns it
/// on, together with its page server). Compiled out of every other build.
#[cfg(test)]
pub(crate) mod harness_loopback {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ALLOWED: AtomicBool = AtomicBool::new(false);

    pub(crate) fn allow() {
        ALLOWED.store(true, Ordering::SeqCst);
    }

    pub(crate) fn allowed() -> bool {
        ALLOWED.load(Ordering::SeqCst)
    }
}
