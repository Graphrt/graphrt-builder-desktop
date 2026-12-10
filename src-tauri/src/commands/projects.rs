//! Import a Graphrt project from a folder (Home › Agents › Import), see `crate::projects`.

use std::path::Path;

#[cfg(feature = "desktop")]
use tauri::{AppHandle, Manager};

use crate::host::State;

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
#[crate::host::command]
pub async fn inspect_project_folder(
    state: State<'_, AppState>,
    folder: String,
    main: Option<String>,
) -> AppResult<ProjectSummary> {
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    run_blocking(move || crate::projects::inspect(&folder, main.as_deref(), &plugins, &credentials, &db)).await
}

/// "From GitHub": a shallow copy of the repository in the app's data folder, giving the
/// project folder for [`inspect_project_folder`] (see `crate::projects::github`). A wrong
/// address, a missing sign-in or a repository without a project comes back as
/// `CloneOutcome::Failed` with a reason the page words; nothing from the repository runs.
#[crate::host::command]
pub async fn clone_github_project(
    app: AppHandle,
    repository: String,
    branch: Option<String>,
    subfolder: Option<String>,
) -> AppResult<crate::projects::github::CloneOutcome> {
    use crate::projects::github::{self, CloneOutcome};
    let source = match github::read_source(&repository, branch.as_deref(), subfolder.as_deref()) {
        Ok(source) => source,
        Err(reason) => return Ok(CloneOutcome::Failed { reason, detail: None }),
    };
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| AppError::Internal(format!("the app's data folder is unknown: {error}")))?;
    let tools = run_blocking(|| Ok(github::GitTools::find())).await?;
    Ok(github::clone_project(&source, &data_dir.join(github::GITHUB_PROJECTS_DIR), tools).await)
}

/// "From GitHub" in Graphrt Studio, whose server has no git: the zip GitHub makes of a public
/// repository, downloaded from github.com only and unpacked like an uploaded zip into the
/// team's workspace (see `crate::projects::github::download_project`). Same answer as
/// [`clone_github_project`]; nothing from the repository runs.
#[crate::host::command]
pub async fn download_github_project(
    state: State<'_, AppState>,
    repository: String,
    branch: Option<String>,
    subfolder: Option<String>,
) -> AppResult<crate::projects::github::CloneOutcome> {
    use crate::projects::github::{self, CloneOutcome};
    let source = match github::read_source(&repository, branch.as_deref(), subfolder.as_deref()) {
        Ok(source) => source,
        Err(reason) => return Ok(CloneOutcome::Failed { reason, detail: None }),
    };
    let downloader = crate::plugins::download::HttpsDownloader::for_github_archives()?;
    Ok(github::download_project(&source, &state.data_dir.join(github::GITHUB_PROJECTS_DIR), &downloader).await)
}

/// Import from a zip in Graphrt Studio: unpacks the zip the person uploaded (`path`, a file in
/// their upload folder) into a new folder of the team's workspace and gives the project folder
/// in it, or why not (`CloneOutcome::Failed`: not a zip, a name or link that leaves the folder,
/// over the size limits, no project in it). Nothing in the zip runs. See `crate::projects::archive`.
#[crate::host::command]
pub async fn unpack_project_zip(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<crate::projects::github::CloneOutcome> {
    use crate::projects::github;
    let archive = Path::new(&path);
    let label = archive.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(github::unpack_project_zip(archive, &label, &state.data_dir.join(github::UPLOADED_PROJECTS_DIR)).await)
}

/// The page no longer needs a copy it made (the wizard was left, Check could not read it, or
/// another source is copied): removes the whole copy holding `folder`, unless an agent or an
/// installed plugin reads from it. Folders outside the copies folders are never touched. See
/// `crate::projects::github_cleanup`.
#[crate::host::command]
pub async fn discard_github_project(
    state: State<'_, AppState>,
    folder: String,
) -> AppResult<crate::projects::github_cleanup::DiscardOutcome> {
    use crate::projects::github_cleanup;
    let (plugins, db, data_dir) = (state.plugins.clone(), state.db.clone(), state.data_dir.clone());
    run_blocking(move || {
        let in_use = github_cleanup::folders_in_use(&db, &plugins)?;
        Ok(github_cleanup::discard_any_copy(&data_dir, Path::new(&folder), &in_use))
    })
    .await
}

/// Installs one plugin of the project (its folder relative to the project, as the summary
/// lists it), approving its files as they are now. The page calls it for each plugin in turn
/// after the person approved them, and shows each one's progress.
#[crate::host::command]
pub async fn link_project_plugin(
    state: State<'_, AppState>,
    folder: String,
    main: String,
    plugin_folder: String,
) -> AppResult<InstalledPlugin> {
    let path = listed_plugin_folder(&state, folder, main, &plugin_folder).await?;
    state.plugins.link_project_plugin(&path).await
}

/// Prepares the Python environment of one plugin of the project (graphrt#233/#239: Python and
/// its locked packages, downloaded the first time), before it is installed. The page shows it as
/// its own progress line. `None` for a plugin that declares no environment.
#[crate::host::command]
pub async fn prepare_project_plugin_environment(
    state: State<'_, AppState>,
    folder: String,
    main: String,
    plugin_folder: String,
) -> AppResult<Option<crate::plugins::environments::PreparedEnvironment>> {
    let path = listed_plugin_folder(&state, folder, main, &plugin_folder).await?;
    state.plugins.prepare_project_environment(&path).await
}

/// The absolute folder of a plugin the project's summary lists (the page cannot name any other).
async fn listed_plugin_folder(
    state: &State<'_, AppState>,
    folder: String,
    main: String,
    plugin_folder: &str,
) -> AppResult<std::path::PathBuf> {
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    let summary =
        run_blocking(move || crate::projects::inspect(&folder, Some(&main), &plugins, &credentials, &db)).await?;
    let plugin = summary
        .plugins
        .iter()
        .find(|plugin| plugin.folder == plugin_folder)
        .ok_or_else(|| AppError::InvalidInput(format!("{plugin_folder} is not a plugin of this project")))?;
    if let Some(problem) = &plugin.problem {
        return Err(AppError::InvalidInput(format!("plugin {}: {problem}", plugin.name)));
    }
    Ok(Path::new(&summary.folder).join(&plugin.folder))
}

/// Makes the agent (the plugins the workflows use must be installed first).
#[crate::host::command]
pub async fn import_project(state: State<'_, AppState>, folder: String, main: String) -> AppResult<Agent> {
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    run_blocking(move || crate::projects::import(&folder, &main, &plugins, &credentials, &db)).await
}

/// "Use this file": the person agreed that the app reads the project's env file once and
/// keeps the values its workflows need (credentials not set up yet only). Returns variable
/// names, never values.
#[crate::host::command]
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
#[crate::host::command]
pub async fn get_agent_project(state: State<'_, AppState>, agent_id: String) -> AppResult<Option<AgentProject>> {
    let db = state.db.clone();
    run_blocking(move || crate::projects::agent_project(&db, &agent_id)).await
}

/// The files of an agent the builder made with a project folder (long SQL, instructions, the
/// workflow), for the Source tab. Empty for an agent that is one document.
#[crate::host::command]
pub async fn list_agent_files(
    state: State<'_, AppState>,
    agent_id: String,
) -> AppResult<Vec<crate::projects::built::ProjectFile>> {
    let db = state.db.clone();
    run_blocking(move || crate::projects::built::files(&db, &agent_id)).await
}

/// The text of one file listed by [`list_agent_files`] (read-only).
#[crate::host::command]
pub async fn read_agent_file(state: State<'_, AppState>, agent_id: String, path: String) -> AppResult<String> {
    let db = state.db.clone();
    run_blocking(move || crate::projects::built::read_file(&db, &agent_id, &path)).await
}

/// Saves a new text of one SQL or instruction file of an agent the builder made, as a new version
/// (Source tab). Refused when the agent moved on since `base_version`, when the file's text is no
/// longer the one with `expected_hash`, or while the builder is changing the agent.
#[crate::host::command]
pub async fn save_project_file(
    state: State<'_, AppState>,
    agent_id: String,
    path: String,
    text: String,
    expected_hash: String,
    base_version: i64,
) -> AppResult<crate::projects::built::SavedFile> {
    let db = state.db.clone();
    run_blocking(move || crate::projects::built::save_file(&db, &agent_id, &path, &text, &expected_hash, base_version))
        .await
}

/// Writes the project of an agent the builder made as a zip at `path` (a folder Import reads
/// again). Returns the path written.
#[crate::host::command]
pub async fn export_agent_project(state: State<'_, AppState>, agent_id: String, path: String) -> AppResult<String> {
    let db = state.db.clone();
    run_blocking(move || {
        crate::projects::built::export_zip(&db, &agent_id, std::path::Path::new(path.trim()))
            .map(|written| written.to_string_lossy().into_owned())
    })
    .await
}

/// "Check the agent with sample data", the plan: what a test written from this run would keep in the project folder
/// (see `crate::projects::sample_check`). Changes nothing.
#[crate::host::command]
pub async fn plan_sample_check(
    state: State<'_, AppState>,
    run_id: String,
) -> AppResult<crate::projects::sample_check::SamplePlan> {
    let db = state.db.clone();
    run_blocking(move || crate::projects::sample_check::plan(&db, &run_id)).await
}

/// "Check the agent with sample data": writes the test of a succeeded run into the agent's project folder. A copy of
/// the person's data that is kept whole needs `consent`.
#[crate::host::command]
pub async fn write_sample_check(
    state: State<'_, AppState>,
    run_id: String,
    consent: bool,
) -> AppResult<crate::projects::sample_check::SampleWritten> {
    let db = state.db.clone();
    let recordings = state.recordings.clone();
    run_blocking(move || crate::projects::sample_check::write(&db, &recordings, &run_id, consent)).await
}

/// Push to GitHub, status: whether this computer has a GitHub sign-in to push with, which
/// accounts may get a new repository, and where this agent was pushed last. Graphrt Studio has
/// its own command of this name (the team's GitHub connection, see `docs/push-to-github.md`).
#[crate::host::command(desktop_only)]
pub async fn github_push_status(
    state: State<'_, AppState>,
    agent_id: String,
) -> AppResult<crate::projects::publish::Status> {
    use crate::projects::publish;
    let db = state.db.clone();
    let remembered = run_blocking({
        let (db, agent_id) = (db.clone(), agent_id.clone());
        move || publish::remembered(&db, &agent_id)
    })
    .await?;
    match computer_client().await {
        Ok(client) => publish::person_status(&client, &db, &agent_id).await,
        Err(problem) => Ok(publish::Status::unavailable(problem, remembered)),
    }
}

/// The GitHub client of this computer's sign-in (see `crate::projects::publish::token`).
#[cfg(feature = "desktop")]
async fn computer_client(
) -> Result<crate::projects::publish::api::GithubClient, crate::projects::publish::PublishFailure> {
    use crate::projects::publish::{api, token, PublishFailure};
    let tools =
        run_blocking(|| Ok(crate::projects::github::GitTools::find())).await.map_err(|_| PublishFailure::Other)?;
    let secret = token::find_token(tools).await?;
    api::GithubClient::new(secret, api::Listing::SignedInUser).map_err(|_| PublishFailure::Other)
}

/// The repositories the signed-in GitHub account can push to, for "an existing repository".
#[crate::host::command(desktop_only)]
pub async fn github_push_repositories() -> AppResult<crate::projects::publish::Repositories> {
    use crate::projects::publish::Repositories;
    Ok(match computer_client().await {
        Ok(client) => crate::projects::publish::repositories(&client).await,
        Err(problem) => Repositories { repositories: Vec::new(), problem: Some(problem) },
    })
}

/// What pushing the agent's project would change in the destination (reads GitHub, writes nothing).
#[crate::host::command(desktop_only)]
pub async fn github_push_preview(
    state: State<'_, AppState>,
    agent_id: String,
    request: crate::projects::publish::PublishRequest,
) -> AppResult<crate::projects::publish::Preview> {
    use crate::projects::publish::Preview;
    match computer_client().await {
        Ok(client) => Ok(crate::projects::publish::preview(&client, &state.db, &agent_id, &request).await),
        Err(reason) => Ok(Preview::Failed { reason, detail: None }),
    }
}

/// Pushes the agent's project (the same files Export writes) to GitHub: a new repository, or a
/// pull request / a confirmed commit on an existing one. Remembers the destination for next time.
#[crate::host::command(desktop_only)]
pub async fn github_push_run(
    state: State<'_, AppState>,
    agent_id: String,
    request: crate::projects::publish::PublishRequest,
) -> AppResult<crate::projects::publish::Outcome> {
    use crate::projects::publish::Outcome;
    match computer_client().await {
        Ok(client) => Ok(crate::projects::publish::run(&client, &state.db, &agent_id, &request).await),
        Err(reason) => Ok(Outcome::Failed { reason, detail: None }),
    }
}

/// The person's tick on an imported agent's page: the builder may (or may not) change the files of
/// its project folder when a change is asked for in the chat. Returns the project as it is now.
#[crate::host::command]
pub async fn set_builder_writes(
    state: State<'_, AppState>,
    agent_id: String,
    allowed: bool,
) -> AppResult<Option<AgentProject>> {
    let db = state.db.clone();
    run_blocking(move || {
        crate::projects::write_back::set_allowed(&db, &agent_id, allowed)?;
        crate::projects::agent_project(&db, &agent_id)
    })
    .await
}

/// "Reload from folder": reads the folder now (a changed file becomes a new version) and,
/// when the person approved it, installs the plugins whose files changed again. Returns the
/// project as it is now.
#[crate::host::command]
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
        let path = Path::new(&summary.folder).join(&plugin.folder);
        // A changed lockfile needs its environment prepared again before the plugin can load.
        state.plugins.prepare_project_environment(&path).await?;
        state.plugins.link_project_plugin(&path).await?;
    }
    let (plugins, credentials, db) = (state.plugins.clone(), state.credentials.clone(), state.db.clone());
    let (folder, main) = (project.folder, project.main);
    run_blocking(move || crate::projects::inspect(&folder, Some(&main), &plugins, &credentials, &db)).await
}
