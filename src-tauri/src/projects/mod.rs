//! Import a Graphrt project from a folder on this computer: a project made outside the app
//! with the `graphrt` CLI (`graphrt.yaml`, workflow files, prompt files, its own plugins).
//!
//! Flow (Home › Agents › Import, `src/pages/ImportProjectPage.tsx`):
//!
//! 1. [`inspect`]: read `graphrt.yaml` (or take the folder's workflow files when it has none),
//!    pick the main workflow (the one no other workflow runs; the person picks when there are
//!    several), and say what it needs: the workflows it runs, prompt files, plugins and
//!    credentials, plus every problem in plain words. Nothing is changed; the env file is not
//!    read.
//! 2. Plugins the project brings are linked one by one (`PluginService::link_project_plugin`,
//!    see `plugins::project_link`), after the person approved running them.
//! 3. [`import`]: the main workflow becomes an agent. The folder stays the source: the agent
//!    remembers it (`store`), and before every run [`prepare_run`] reads the folder again;
//!    when a workflow, prompt file or `graphrt.yaml` changed, the new files are saved as a new
//!    agent version first ("Updated from the project folder"), so the run uses what is in the
//!    folder now and the history shows when it changed.
//! 4. Credentials: the names `graphrt run` reads (`AZURE_OPENAI_API_KEY`, a workflow's own
//!    `env`) are mapped to Connections ([`needs`]). The app never reads the env file unless the
//!    person chooses "Use this file" ([`env_file`]).
//!
//! "From GitHub" ([`github`]) is another way to get the folder: a shallow copy of the
//! repository in the app's data folder; everything after "which folder" is the same. Copies
//! that never became an agent are removed ([`github_cleanup`]).

pub mod archive;
pub mod built;
pub mod config;
pub mod env_file;
pub(crate) mod extras;
pub mod github;
pub mod github_cleanup;
pub mod needs;
pub mod publish;
pub mod sample_check;
pub mod store;
pub mod workflows;
pub mod write_back;

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value as Json;

use crate::credentials::{CredentialStore, ModelProvider};
use crate::error::{AppError, AppResult};
use crate::plugins::PluginService;
use crate::storage::models::{Agent, AgentKind, NewAgent};
use crate::storage::Database;
use needs::CredentialNeed;
use store::{Budgets, LinkedCopy, ProjectRecord};
use workflows::{ReadProject, WorkflowFile};

/// Change summary of a version saved because the folder changed.
pub const UPDATED_FROM_FOLDER: &str = "Updated from the project folder";

/// A workflow file the person can pick as the main workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowChoice {
    /// Relative to the project folder.
    pub file: String,
    pub name: Option<String>,
    pub description: Option<String>,
}

/// A plugin the project brings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPlugin {
    pub name: String,
    pub version: String,
    pub description: String,
    /// Its folder, relative to the project folder.
    pub folder: String,
    /// What it runs, e.g. `uv` or `python`.
    pub command: String,
    /// The Python environment graphrt prepares for it (`python 3.12.13`), when it declares one.
    pub environment: Option<String>,
    /// The main workflow (or one it runs) uses it.
    pub used: bool,
    /// Linked to this folder with its current files approved.
    pub approved: bool,
    /// Why it cannot be used, in plain words.
    pub problem: Option<String>,
}

/// Where a plugin the workflows use comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginNeedState {
    /// In the project's plugin folders (see [`ProjectSummary::plugins`]).
    Project,
    /// Already installed in the app.
    Installed,
    /// In the catalog, not installed: the agent's first test asks to install it.
    Catalog,
    /// In the catalog, but for a newer graphrt than this app's: the import cannot go ahead.
    NewerApp,
    /// Nowhere: the import cannot go ahead.
    Missing,
}

/// A plugin the main workflow (or one it runs) uses, so the Check step can say it before the
/// first run asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginNeed {
    pub name: String,
    /// What people see (catalog or install record name, else the humanized name).
    pub display_name: String,
    pub state: PluginNeedState,
}

/// The credential file `graphrt.yaml` names (never read here).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvFileInfo {
    /// As written in `graphrt.yaml`.
    pub path: String,
    pub exists: bool,
    pub optional: bool,
}

/// What importing the folder would make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    /// The folder (absolute).
    pub folder: String,
    /// The folder's own name.
    pub folder_name: String,
    /// `graphrt.yaml` / `graphrt.yml`, when the project has one.
    pub config_file: Option<String>,
    /// Workflows nobody else runs: the main workflow is one of these.
    pub main_choices: Vec<WorkflowChoice>,
    /// The main workflow, when known (one choice, or the one asked for).
    pub main: Option<WorkflowChoice>,
    /// Workflows the main workflow runs, by name.
    pub sub_workflows: Vec<String>,
    /// Prompt files read, relative to the folder.
    pub prompt_files: Vec<String>,
    pub plugins: Vec<ProjectPlugin>,
    /// Every plugin the workflows use, in the order the steps first use them.
    pub needed_plugins: Vec<PluginNeed>,
    pub credentials: Vec<CredentialNeed>,
    pub env_file: Option<EnvFileInfo>,
    /// `model:` of `graphrt.yaml`, applied to every AI step (`provider/name`).
    pub model_override: Option<String>,
    /// `graphrt.yaml` settings the app does not apply (`providers`, `mcp`, ...).
    pub unused_settings: Vec<String>,
    /// What stops the import, in plain words (empty when it can go ahead).
    pub problems: Vec<String>,
}

/// What a run of an imported agent gets from its project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRun {
    /// The workflows the main workflow runs, by name (saved copies).
    pub linked: Vec<(String, String)>,
    /// `sys.workflow_dir`: the main workflow's folder, which plugins read relative paths against.
    pub workflow_dir: PathBuf,
    /// `sys.run_dir`: the project folder (where `graphrt run` is started).
    pub run_dir: PathBuf,
    pub budgets: Budgets,
    /// `plugin_env` of `graphrt.yaml`: settings of plugins for this project's runs.
    pub plugin_env: crate::plugins::run_env::PluginEnv,
}

/// The project folder the person chose, resolved.
///
/// # Errors
/// `InvalidInput` for a relative path or something that is not a folder.
fn project_root(folder: &str) -> AppResult<PathBuf> {
    let trimmed = folder.trim();
    if trimmed.is_empty() || !Path::new(trimmed).is_absolute() {
        return Err(AppError::InvalidInput("choose the project folder".into()));
    }
    let root = std::fs::canonicalize(trimmed)
        .map_err(|_| AppError::InvalidInput(format!("the folder {trimmed} is not on this computer")))?;
    if !root.is_dir() {
        return Err(AppError::InvalidInput(format!("{trimmed} is a file: choose the project's folder")));
    }
    Ok(root)
}

/// The folders workflow files are looked for in.
fn workflow_folders(root: &Path, config: Option<&config::ProjectConfig>) -> Vec<PathBuf> {
    match config.and_then(|config| config.workflows.clone()) {
        Some(folder) => vec![folder],
        None => vec![root.to_path_buf(), root.join("workflows")],
    }
}

fn choice(workflow: &WorkflowFile) -> WorkflowChoice {
    WorkflowChoice {
        file: workflow.relative_path.clone(),
        name: workflow.name.clone(),
        description: workflow.description.clone(),
    }
}

/// Reads the folder and says what importing it would make (see the module docs). `main` picks
/// the main workflow among [`ProjectSummary::main_choices`].
///
/// # Errors
/// `InvalidInput` in plain words for a folder that is not there, an invalid `graphrt.yaml`,
/// a folder without workflow files, or a `main` that is not one of its workflows. Problems of a
/// project that can be read come back in [`ProjectSummary::problems`].
pub fn inspect(
    folder: &str,
    main: Option<&str>,
    plugins: &PluginService,
    credentials: &CredentialStore,
    db: &Database,
) -> AppResult<ProjectSummary> {
    inspect_for_host(folder, main, plugins, credentials, db, PROJECT_PLUGINS_RUN_HERE)
}

/// Whether the plugins a project brings may be installed and run by this program: the desktop
/// app runs them on the person's own computer after they approved them; Graphrt Studio's server
/// is shared by a team and never runs code that came in a zip or a repository.
const PROJECT_PLUGINS_RUN_HERE: bool = cfg!(feature = "desktop");

/// What a project plugin says where it cannot be used (Graphrt Studio).
const PROJECT_PLUGIN_NOT_HERE: &str = "plugins that come with a project run only in the Graphrt Desktop app, not in \
     Graphrt Studio: import this project in the Desktop app, or use a catalog plugin";

/// [`inspect`] with the host's rule for project plugins spelled out.
pub(crate) fn inspect_for_host(
    folder: &str,
    main: Option<&str>,
    plugins: &PluginService,
    credentials: &CredentialStore,
    db: &Database,
    project_plugins_run_here: bool,
) -> AppResult<ProjectSummary> {
    let root = project_root(folder)?;
    let config = config::find(&root)?;
    let found = workflows::find_workflows(&root, &workflow_folders(&root, config.as_ref()))?;
    if found.is_empty() {
        return Err(AppError::InvalidInput(
            "this folder has no Graphrt workflow: choose the folder that holds graphrt.yaml, or a folder with \
             workflow files (.yaml with a graph)"
                .into(),
        ));
    }
    let main_choices: Vec<WorkflowChoice> = workflows::main_candidates(&found).into_iter().map(choice).collect();
    let main = match main {
        Some(asked) => Some(
            found
                .iter()
                .find(|workflow| workflow.relative_path == asked)
                .map(choice)
                .ok_or_else(|| AppError::InvalidInput(format!("{asked} is not a workflow of this project")))?,
        ),
        None if main_choices.len() == 1 => main_choices.first().cloned(),
        None => None,
    };
    let mut summary = ProjectSummary {
        folder: root.display().to_string(),
        folder_name: root.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
        config_file: config.as_ref().map(|config| config.file_name.clone()),
        main_choices,
        main: main.clone(),
        sub_workflows: Vec::new(),
        prompt_files: Vec::new(),
        plugins: Vec::new(),
        needed_plugins: Vec::new(),
        credentials: Vec::new(),
        env_file: config.as_ref().and_then(|config| config.env_file.as_ref()).map(|env_file| EnvFileInfo {
            path: env_file.written.clone(),
            exists: env_file.path.is_file(),
            optional: env_file.optional,
        }),
        model_override: config
            .as_ref()
            .and_then(|config| config.model.as_ref())
            .map(|(provider, name)| format!("{}/{name}", provider.registry_name())),
        unused_settings: config.as_ref().map(|config| config.unused_keys.clone()).unwrap_or_default(),
        problems: Vec::new(),
    };
    let Some(main) = main else { return Ok(summary) };
    let read = match workflows::read_project(
        &root,
        &main.file,
        config_path(&root, config.as_ref()).as_deref(),
        config.as_ref().and_then(|c| c.model.as_ref()),
    ) {
        Ok(read) => read,
        Err(error) => {
            summary.problems.push(plain(&error));
            return Ok(summary);
        }
    };
    summary.sub_workflows = read.linked.iter().map(|(name, _)| name.clone()).collect();
    summary.prompt_files = read.prompt_files.clone();
    let documents = parsed_documents(&read)?;
    let document_refs: Vec<&Json> = documents.iter().collect();
    let used_plugins = plugins_used(&document_refs);
    summary.plugins = project_plugins(&root, config.as_ref(), &used_plugins, plugins);
    if !project_plugins_run_here {
        for plugin in &mut summary.plugins {
            plugin.problem = Some(PROJECT_PLUGIN_NOT_HERE.to_owned());
        }
    }
    for plugin in summary.plugins.iter().filter(|plugin| plugin.used) {
        if let Some(problem) = &plugin.problem {
            summary.problems.push(format!("Plugin {}: {problem}", plugin.name));
        }
    }
    summary.needed_plugins = needed_plugins(&used_plugins, &summary.plugins, plugins);
    for need in summary.needed_plugins.iter().filter(|need| need.state == PluginNeedState::Missing) {
        summary.problems.push(format!(
            "the workflows use the plugin {}, which is not in the project's plugin folders and not installed",
            need.name
        ));
    }
    for need in summary.needed_plugins.iter().filter(|need| need.state == PluginNeedState::NewerApp) {
        summary.problems.push(format!(
            "the workflows use the plugin {}, whose catalog version needs a newer version of this app",
            need.name
        ));
    }
    if let Some(env_file) = &summary.env_file {
        if !env_file.exists && !env_file.optional {
            // Not blocking: the person can enter the values in the app instead.
            log::info!("project env file is not on this computer");
        }
    }
    summary.credentials = needs::credential_needs(&document_refs, credentials, db)?;
    summary.problems.extend(check_workflows(&root, &main.file, &read, &summary.plugins, plugins));
    Ok(summary)
}

fn config_path(root: &Path, config: Option<&config::ProjectConfig>) -> Option<PathBuf> {
    config.map(|config| root.join(&config.file_name))
}

/// The main workflow and those it runs, parsed.
fn parsed_documents(read: &ReadProject) -> AppResult<Vec<Json>> {
    std::iter::once(&read.main_yaml)
        .chain(read.linked.iter().map(|(_, yaml)| yaml))
        .map(|yaml| serde_saphyr::from_str::<Json>(yaml).map_err(|error| AppError::InvalidInput(error.to_string())))
        .collect()
}

/// Plugin names of the node kinds the documents use (`map_report.extract_facts` -> `map_report`).
fn plugins_used(documents: &[&Json]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for document in documents {
        let nodes = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array);
        for node in nodes.into_iter().flatten() {
            let config = node.get("data").filter(|data| data.is_object()).unwrap_or(node);
            let kind = config.get("type").or_else(|| node.get("type")).and_then(Json::as_str).unwrap_or_default();
            if let Some((plugin, _)) = kind.split_once('.') {
                if graphrt_plugin::is_valid_name(plugin) && !names.iter().any(|known| known == plugin) {
                    names.push(plugin.to_owned());
                }
            }
        }
    }
    names
}

/// Where each plugin of `used` comes from: the project's folders first, then the installed
/// plugins, then the catalog. A catalog plugin is installed like for any agent: the agent's
/// page and its first run ask for it.
fn needed_plugins(used: &[String], brought: &[ProjectPlugin], plugins: &PluginService) -> Vec<PluginNeed> {
    let installed = plugins.list_installed().unwrap_or_else(|error| {
        log::warn!("installed plugins could not be listed for the import check: {error}");
        Vec::new()
    });
    used.iter()
        .map(|name| {
            let humanized = || crate::plugins::display_name::humanize_plugin_name(name);
            let (display_name, state) = if brought.iter().any(|plugin| plugin.name == *name) {
                (humanized(), PluginNeedState::Project)
            } else if let Some(plugin) = installed.iter().find(|plugin| plugin.name == *name) {
                (plugin.display_name.clone(), PluginNeedState::Installed)
            } else if let Some((display_name, runs_here)) = plugins.catalog_display_name(name) {
                (display_name, if runs_here { PluginNeedState::Catalog } else { PluginNeedState::NewerApp })
            } else {
                (humanized(), PluginNeedState::Missing)
            };
            PluginNeed { name: name.clone(), display_name, state }
        })
        .collect()
}

/// The plugins in the project's plugin folders.
fn project_plugins(
    root: &Path,
    config: Option<&config::ProjectConfig>,
    used: &[String],
    plugins: &PluginService,
) -> Vec<ProjectPlugin> {
    let mut found = Vec::new();
    for plugin_dir in config.map(|config| config.plugin_dirs.as_slice()).unwrap_or_default() {
        let Ok(entries) = std::fs::read_dir(plugin_dir) else { continue };
        let mut folders: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .filter(|path| !path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.')))
            .collect();
        folders.sort();
        for folder in folders {
            if let Some(plugin) = describe_plugin(root, &folder, used, plugins) {
                found.push(plugin);
            }
        }
    }
    found
}

/// One plugin folder; `None` for a folder without a plugin manifest.
fn describe_plugin(root: &Path, folder: &Path, used: &[String], plugins: &PluginService) -> Option<ProjectPlugin> {
    let manifest_file = ["graphrt-plugin.json", "graphrt-plugin.yaml", "graphrt-plugin.yml"]
        .iter()
        .map(|name| folder.join(name))
        .find(|path| path.is_file())?;
    let relative = workflows::display_relative(root, folder);
    let folder_name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let raw: Option<Json> =
        std::fs::read_to_string(&manifest_file).ok().and_then(|text| serde_saphyr::from_str::<Json>(&text).ok());
    let text =
        |key: &str| raw.as_ref().and_then(|raw| raw.get(key)).and_then(Json::as_str).unwrap_or_default().to_owned();
    let name = match text("name") {
        name if name.is_empty() => folder_name,
        name => name,
    };
    let mut plugin = ProjectPlugin {
        used: used.contains(&name),
        approved: false,
        version: text("version"),
        description: text("description"),
        command: text("command"),
        environment: None,
        folder: relative,
        problem: None,
        name,
    };
    match graphrt_plugin::LoadedManifest::from_dir(folder) {
        Ok(manifest) if !matches!(manifest.manifest.runtime, graphrt_plugin::Runtime::Process(_)) => {
            plugin.problem = Some("only plugins that run as a process can come with a project".into());
        }
        Ok(manifest) => {
            if let graphrt_plugin::Runtime::Process(process) = &manifest.manifest.runtime {
                plugin.environment = process.environment.as_ref().map(graphrt_plugin::Environment::label);
            }
            plugin.approved = plugins.project_plugin_is_current(&plugin.name, folder);
        }
        Err(error) => {
            let refusal = crate::plugins::app_requirement::manifest_refusal(error.to_string(), |message| message);
            plugin.problem = Some(plain(&refusal));
        }
    }
    Some(plugin)
}

/// Compiles every workflow the way a run will, project plugins included: what graphrt Desktop
/// cannot run is said now, not at the first run. Plugins not linked yet are registered from
/// their folder for the check (no process starts).
fn check_workflows(
    root: &Path,
    main: &str,
    read: &ReadProject,
    brought: &[ProjectPlugin],
    plugins: &PluginService,
) -> Vec<String> {
    // The service's own plugins (the app publishes the same set process-wide).
    let mut registry = plugins.node_registry();
    let installed: Vec<String> =
        plugins.list_installed().unwrap_or_default().into_iter().map(|plugin| plugin.name).collect();
    let mut host = graphrt_plugin::PluginHost::new();
    for plugin in
        brought.iter().filter(|plugin| plugin.used && plugin.problem.is_none() && !installed.contains(&plugin.name))
    {
        if let Ok(manifest) = graphrt_plugin::LoadedManifest::from_dir(&root.join(&plugin.folder)) {
            if let Err(error) = host.add(manifest) {
                log::warn!("project plugin {} could not be checked: {error}", plugin.name);
            }
        }
    }
    let mut tools = graphrt_core::tool::ToolRegistry::new();
    let mut problems = Vec::new();
    if let Err(error) = host.register(&mut registry, &mut tools) {
        problems.push(format!("the project's plugins cannot be used together with the installed ones: {error}"));
        return problems;
    }
    // Steps of catalog plugins that are not installed yet are checked against the catalog.
    plugins.add_catalog_placeholders(&mut registry);
    for (what, yaml) in std::iter::once((main.to_owned(), &read.main_yaml))
        .chain(read.linked.iter().map(|(name, yaml)| (format!("{name}.yaml"), yaml)))
    {
        if let Err(error) = graphrt_core::Graph::from_text(yaml, &registry) {
            problems.push(format!(
                "{what} cannot run in graphrt Desktop: {error}. If it runs with a newer graphrt CLI, update graphrt \
                 Desktop"
            ));
        }
    }
    problems
}

/// The import itself: the main workflow becomes an agent (see the module docs). The plugins the
/// workflows use must be linked first.
///
/// # Errors
/// `InvalidInput` naming the first problem of [`inspect`], a plugin that is not linked yet, or
/// no main workflow picked.
pub fn import(
    folder: &str,
    main: &str,
    plugins: &PluginService,
    credentials: &CredentialStore,
    db: &Database,
) -> AppResult<Agent> {
    let summary = inspect(folder, Some(main), plugins, credentials, db)?;
    if let Some(problem) = summary.problems.first() {
        return Err(AppError::InvalidInput(problem.clone()));
    }
    if let Some(plugin) = summary.plugins.iter().find(|plugin| plugin.used && !plugin.approved) {
        return Err(AppError::InvalidInput(format!("approve and install the plugin {} first", plugin.name)));
    }
    let root = project_root(folder)?;
    let config = config::find(&root)?;
    let read = workflows::read_project(
        &root,
        main,
        config_path(&root, config.as_ref()).as_deref(),
        config.as_ref().and_then(|c| c.model.as_ref()),
    )?;
    let main_choice = summary.main.ok_or_else(|| AppError::InvalidInput("choose the main workflow".into()))?;
    let name = main_choice.name.clone().unwrap_or_else(|| summary.folder_name.clone());
    let agent = db.create_agent(NewAgent {
        name: agent_name(&name),
        kind: AgentKind::Task,
        description: main_choice.description.clone().unwrap_or_default(),
        flow_yaml: read.main_yaml.clone(),
    })?;
    let record = ProjectRecord {
        folder: root,
        main: main.to_owned(),
        fingerprint: read.fingerprint.clone(),
        read_at: crate::storage::now_rfc3339(),
        budgets: budgets(config.as_ref()),
        copies: [(agent.current_version, read.fingerprint.clone())].into(),
        built: false,
    };
    store::save_copy(db, &agent.id, &read.fingerprint, &LinkedCopy { linked: read.linked })?;
    store::save(db, &agent.id, &record)?;
    log::info!("imported a project as agent {} ({} workflows linked)", agent.id, summary.sub_workflows.len());
    Ok(agent)
}

/// `my-report_mbr` -> `My report mbr`: workflow names are file-like, agent names are for people.
fn agent_name(name: &str) -> String {
    let spaced: String = name.chars().map(|c| if c == '-' || c == '_' { ' ' } else { c }).collect();
    let trimmed = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Imported project".to_owned(),
    }
}

fn budgets(config: Option<&config::ProjectConfig>) -> Budgets {
    config.map_or_else(Budgets::default, |config| Budgets {
        timeout_ms: config.timeout_ms,
        max_steps: config.max_steps,
        max_tokens_per_run: config.max_tokens_per_run,
    })
}

/// Before a run of `agent`: for an imported agent, reads its folder again and saves a new
/// version when a file changed, then gives what the run needs from the project. Agents that
/// were not imported come back as they are, with `None`.
///
/// # Errors
/// `InvalidInput` in plain words when the folder is gone or a file cannot be used any more.
pub fn prepare_run(db: &Database, agent: Agent) -> AppResult<(Agent, Option<ProjectRun>)> {
    let Some(mut record) = store::load(db, &agent.id)? else { return Ok((agent, None)) };
    // A project the builder made mirrors the agent and runs in the agent's own workspace.
    if record.built {
        return Ok((built::prepare(db, agent, record), None));
    }
    if !record.folder.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "the project folder of this agent ({}) is not on this computer any more: put it back, or import the \
             project again",
            record.folder.display()
        )));
    }
    let config = config::find(&record.folder)?;
    let read = workflows::read_project(
        &record.folder,
        &record.main,
        config_path(&record.folder, config.as_ref()).as_deref(),
        config.as_ref().and_then(|c| c.model.as_ref()),
    )
    .map_err(|error| {
        AppError::InvalidInput(format!("the project folder changed and cannot be used: {}", plain(&error)))
    })?;
    let mut agent = agent;
    if read.fingerprint != record.fingerprint {
        agent = db.update_agent_flow(&agent.id, &read.main_yaml, UPDATED_FROM_FOLDER)?;
        store::save_copy(db, &agent.id, &read.fingerprint, &LinkedCopy { linked: read.linked.clone() })?;
        record.copies.insert(agent.current_version, read.fingerprint.clone());
        record.fingerprint = read.fingerprint.clone();
        record.budgets = budgets(config.as_ref());
        record.read_at = crate::storage::now_rfc3339();
        store::save(db, &agent.id, &record)?;
        log::info!("agent {}: project folder changed, saved as version {}", agent.id, agent.current_version);
    }
    let plugin_env = config.map(|config| config.plugin_env).unwrap_or_default();
    let run = run_of(db, &agent.id, &record, agent.current_version, plugin_env)?;
    Ok((agent, Some(run)))
}

/// What a run of `version` of an imported agent needs (a resumed run: no new read of the
/// folder). `None` for an agent that was not imported.
///
/// # Errors
/// Storage errors.
pub fn run_for_version(db: &Database, agent_id: &str, version: i64) -> AppResult<Option<ProjectRun>> {
    match store::load(db, agent_id)? {
        Some(record) if record.built => Ok(None),
        Some(record) => {
            // Settings are read from the folder as it is now: they are never kept in the app.
            let plugin_env = config::find(&record.folder)?.map(|config| config.plugin_env).unwrap_or_default();
            run_of(db, agent_id, &record, version, plugin_env).map(Some)
        }
        None => Ok(None),
    }
}

/// `plugin_env` of the project of `agent_id` (empty for an agent that was not imported, or
/// whose folder or `graphrt.yaml` cannot be read now): what its runs get besides the
/// plugins' own settings.
pub fn plugin_env_of(db: &Database, agent_id: &str) -> crate::plugins::run_env::PluginEnv {
    let record = match store::load(db, agent_id) {
        Ok(Some(record)) if !record.built => record,
        Ok(Some(_) | None) => return Default::default(),
        Err(error) => {
            log::warn!("could not read the project of agent {agent_id}: {error}");
            return Default::default();
        }
    };
    match config::find(&record.folder) {
        Ok(config) => config.map(|config| config.plugin_env).unwrap_or_default(),
        Err(error) => {
            log::info!("the project config of agent {agent_id} cannot be read: {error}");
            Default::default()
        }
    }
}

fn run_of(
    db: &Database,
    agent_id: &str,
    record: &ProjectRecord,
    version: i64,
    plugin_env: crate::plugins::run_env::PluginEnv,
) -> AppResult<ProjectRun> {
    let linked = match record.copy_for(version) {
        Some(fingerprint) => store::load_copy(db, agent_id, fingerprint)?.linked,
        None => Vec::new(),
    };
    let main = record.folder.join(&record.main);
    let workflow_dir = main.parent().map(Path::to_path_buf).unwrap_or_else(|| record.folder.clone());
    Ok(ProjectRun { linked, workflow_dir, run_dir: record.folder.clone(), budgets: record.budgets, plugin_env })
}

/// The project of an imported agent, for its page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentProject {
    pub folder: String,
    pub main: String,
    pub read_at: String,
    pub folder_exists: bool,
    /// The person let the builder change the files of this folder in the chat.
    pub builder_may_write: bool,
}

/// The project of `agent_id`, `None` for an agent that was not imported.
///
/// # Errors
/// Storage errors.
pub fn agent_project(db: &Database, agent_id: &str) -> AppResult<Option<AgentProject>> {
    Ok(store::load(db, agent_id)?.filter(|record| !record.built).map(|record| AgentProject {
        folder: record.folder.display().to_string(),
        main: record.main.clone(),
        read_at: record.read_at.clone(),
        folder_exists: record.folder.is_dir(),
        builder_may_write: write_back::allowed(db, agent_id),
    }))
}

/// What a chat change would do to the files of the agent's project, before the version is saved.
#[derive(Debug, Clone, Default)]
pub struct ChangePreview {
    /// The files it touches; `None` for an agent that is one document (or imported without the
    /// person's say-so, whose change stays in the app).
    pub files: Option<Vec<built::ChangedFile>>,
    plan: Option<write_back::Plan>,
}

/// What `new_flow_yaml` would change in the project files of `agent_id`. A failure is logged and
/// gives no files (the change is then saved in the app only).
pub fn preview_change(db: &Database, agent_id: &str, new_flow_yaml: &str) -> ChangePreview {
    match built::changed_files(db, agent_id, new_flow_yaml) {
        Ok(Some(files)) => return ChangePreview { files: Some(files), plan: None },
        Ok(None) => {}
        Err(error) => {
            log::warn!("could not compare the project files of agent {agent_id}: {error}");
            return ChangePreview::default();
        }
    }
    match write_back::plan(db, agent_id, new_flow_yaml) {
        Ok(Some(plan)) => ChangePreview { files: Some(plan.changed.clone()), plan: Some(plan) },
        Ok(None) => ChangePreview::default(),
        Err(error) => {
            log::warn!("could not plan the project files of agent {agent_id}: {error}");
            ChangePreview::default()
        }
    }
}

/// After the new version `agent` was saved: the project folder says what it says.
pub fn commit_change(db: &Database, agent: &Agent, preview: &ChangePreview) -> built::Sync {
    match &preview.plan {
        Some(plan) => write_back::apply(db, agent, plan),
        None => built::sync_after_save(db, agent),
    }
}

/// After a version was saved without a preview (Restore): the project folder follows it.
pub fn sync_saved(db: &Database, agent: &Agent) -> built::Sync {
    match built::sync_after_save(db, agent) {
        built::Sync::NotBuilt => write_back::sync_saved(db, agent),
        done => done,
    }
}

/// The agent as it is now for a chat change to start from: a file of its project folder edited by
/// hand is read first (a new version). Any failure gives the agent as stored.
pub fn fresh(db: &Database, agent: Agent) -> Agent {
    match store::load(db, &agent.id) {
        Ok(Some(record)) if record.built => built::prepare(db, agent, record),
        Ok(Some(_)) => match prepare_run(db, agent.clone()) {
            Ok((read, _)) => read,
            Err(error) => {
                log::info!("agent {}: its project folder could not be read before a change: {error}", agent.id);
                agent
            }
        },
        _ => agent,
    }
}

/// Whether `agent_id` was imported from a folder and the person has not let the builder change it:
/// its chat changes stay in the app.
pub fn changes_stay_in_the_app(db: &Database, agent_id: &str) -> bool {
    matches!(store::load(db, agent_id), Ok(Some(record)) if !record.built) && !write_back::allowed(db, agent_id)
}

/// The deployments of `provider` the project's workflows use (for "Use this file").
///
/// # Errors
/// As [`inspect`].
pub fn models_for(folder: &str, main: &str, provider: ModelProvider) -> AppResult<Vec<String>> {
    let root = project_root(folder)?;
    let config = config::find(&root)?;
    let read = workflows::read_project(
        &root,
        main,
        config_path(&root, config.as_ref()).as_deref(),
        config.as_ref().and_then(|c| c.model.as_ref()),
    )?;
    let documents = parsed_documents(&read)?;
    let refs: Vec<&Json> = documents.iter().collect();
    Ok(needs::models_of(&refs, provider))
}

/// The env file of the project at `folder`, resolved (`None` when `graphrt.yaml` names none).
///
/// # Errors
/// As [`config::find`].
pub fn env_file_of(folder: &str) -> AppResult<Option<config::EnvFileRef>> {
    let root = project_root(folder)?;
    Ok(config::find(&root)?.and_then(|config| config.env_file))
}

/// An error's message without the `invalid input:` prefix the UI does not need.
fn plain(error: &AppError) -> String {
    match error {
        AppError::InvalidInput(message) => message.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests;
