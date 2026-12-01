//! Import a Graphrt project from a folder (Home › Agents › Import), see `crate::projects`.

use std::path::Path;

use tauri::State;

use crate::error::{AppError, AppResult};
use crate::plugins::models::InstalledPlugin;
use crate::projects::env_file::EnvFileResult;
use crate::projects::needs::NeedKind;
use crate::projects::{AgentProject, ProjectSummary};
use crate::state::AppState;
use crate::storage::models::Agent;

async fn run_blocking<T: Send + 'static>(work: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(work).await.map_err(|error| AppError::Internal(format!("the task stopped: {error}")))?
}

/// What importing `folder` would make; `main` picks the main workflow when there are several.
/// Reads the folder only (never the env file); changes nothing.
#[tauri::command]
pub async fn inspect_project_folder(
    state: State<'_, AppState>,
    folder: String,
    main: Option<String>,
) -> AppResult<ProjectSummary> {
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    run_blocking(move || crate::projects::inspect(&folder, main.as_deref(), &plugins, &credentials, &db)).await
}

/// Installs one plugin of the project (its folder relative to the project, as the summary
/// lists it), approving its files as they are now. The page calls it for each plugin in turn
/// after the person approved them, and shows each one's progress.
#[tauri::command]
pub async fn link_project_plugin(
    state: State<'_, AppState>,
    folder: String,
    main: String,
    plugin_folder: String,
) -> AppResult<InstalledPlugin> {
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    let inspected_folder = folder.clone();
    let summary =
        run_blocking(move || crate::projects::inspect(&inspected_folder, Some(&main), &plugins, &credentials, &db))
            .await?;
    // Only a plugin folder the summary listed: the page cannot name any other folder.
    let plugin = summary
        .plugins
        .iter()
        .find(|plugin| plugin.folder == plugin_folder)
        .ok_or_else(|| AppError::InvalidInput(format!("{plugin_folder} is not a plugin of this project")))?;
    if let Some(problem) = &plugin.problem {
        return Err(AppError::InvalidInput(format!("plugin {}: {problem}", plugin.name)));
    }
    let path = Path::new(&summary.folder).join(&plugin.folder);
    state.plugins.link_project_plugin(&path).await
}

/// Makes the agent (the plugins the workflows use must be installed first).
#[tauri::command]
pub async fn import_project(state: State<'_, AppState>, folder: String, main: String) -> AppResult<Agent> {
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    run_blocking(move || crate::projects::import(&folder, &main, &plugins, &credentials, &db)).await
}

/// "Use this file": the person agreed that the app reads the project's env file once and
/// keeps the values its workflows need (credentials not set up yet only). Returns variable
/// names, never values.
#[tauri::command]
pub async fn use_project_env_file(
    state: State<'_, AppState>,
    folder: String,
    main: String,
) -> AppResult<EnvFileResult> {
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    let (inspect_folder, inspect_main) = (folder.clone(), main.clone());
    let summary = run_blocking(move || {
        crate::projects::inspect(&inspect_folder, Some(&inspect_main), &plugins, &credentials, &db)
    })
    .await?;
    let env_file = crate::projects::env_file_of(&folder)?
        .ok_or_else(|| AppError::InvalidInput("this project's graphrt.yaml names no credential file".into()))?;
    let values = crate::projects::env_file::read_private(&env_file.path, &env_file.written)?;
    let needs: Vec<_> = summary.credentials.into_iter().filter(|need| !need.ready).collect();
    let azure = match needs.iter().any(|need| need.kind == NeedKind::ModelProvider && need.id == "azure-openai") {
        true => crate::projects::models_for(&folder, &main, crate::credentials::ModelProvider::AzureOpenai)?,
        false => Vec::new(),
    };
    let result = crate::projects::env_file::apply(&values, &needs, &azure, &state.credentials, &state.db).await?;
    if result.saved.iter().any(|name| name.starts_with("AZURE_OPENAI")) {
        state.model_catalog.forget(crate::credentials::ModelProvider::AzureOpenai);
    }
    log::info!("project env file used: {} values kept, {} missing", result.saved.len(), result.missing.len());
    Ok(result)
}

/// The project folder of an imported agent (`None` for other agents).
#[tauri::command]
pub async fn get_agent_project(state: State<'_, AppState>, agent_id: String) -> AppResult<Option<AgentProject>> {
    let db = state.db.clone();
    run_blocking(move || crate::projects::agent_project(&db, &agent_id)).await
}

/// "Reload from folder": reads the folder now (a changed file becomes a new version) and,
/// when the person approved it, installs the plugins whose files changed again. Returns the
/// project as it is now.
#[tauri::command]
pub async fn reload_agent_project(
    state: State<'_, AppState>,
    agent_id: String,
    approve_plugins: bool,
) -> AppResult<ProjectSummary> {
    let db = state.db.clone();
    let reload_id = agent_id.clone();
    let project = run_blocking(move || {
        let agent = db.get_agent(&reload_id)?;
        crate::projects::prepare_run(&db, agent)?;
        crate::projects::agent_project(&db, &reload_id)
    })
    .await?
    .ok_or_else(|| AppError::InvalidInput("this agent was not imported from a folder".into()))?;
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    let (folder, main) = (project.folder.clone(), project.main.clone());
    let summary =
        run_blocking(move || crate::projects::inspect(&folder, Some(&main), &plugins, &credentials, &db)).await?;
    if !approve_plugins {
        return Ok(summary);
    }
    for plugin in summary.plugins.iter().filter(|plugin| plugin.used && !plugin.approved && plugin.problem.is_none()) {
        state.plugins.link_project_plugin(&Path::new(&summary.folder).join(&plugin.folder)).await?;
    }
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    let (folder, main) = (project.folder, project.main);
    run_blocking(move || crate::projects::inspect(&folder, Some(&main), &plugins, &credentials, &db)).await
}
