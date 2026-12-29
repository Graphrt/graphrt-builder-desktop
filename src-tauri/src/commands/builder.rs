use crate::host::Channel;
use crate::host::State;

use crate::agent_builder::build_modes::{self, BuildModes};
use crate::agent_builder::build_spend::{self, Meter, SpendNotice};
use crate::agent_builder::chat_files::{self, ChatAttachments, ChatFileOutcome};
use crate::agent_builder::file_roles::{self, FileRoleSuggestion};
use crate::agent_builder::knowledge_files;
use crate::agent_builder::{self, BuildProgress, BuildRequest, RevisionResult};
use crate::error::{AppError, AppResult};
use crate::flow::{self, FlowSummary};
use crate::state::AppState;
use crate::storage::models::{Agent, BuilderMessage};

/// One update of screen 03: the progress of the build and what it has spent so far against its limit
/// (`build_spend`), with the question while it waits for the person's yes to spend more.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildUpdate {
    #[serde(flatten)]
    progress: BuildProgress,
    spend: SpendNotice,
}

/// Progress arrives on `on_progress` while the agent is drafted (screen 03).
#[crate::host::command]
pub async fn build_agent(
    state: State<'_, AppState>,
    mut request: BuildRequest,
    on_progress: Channel<BuildUpdate>,
) -> AppResult<Agent> {
    if request.description.trim().is_empty() {
        return Err(AppError::InvalidInput("describe what the agent should do".into()));
    }
    // What the build spends on models, against the limit of a build with or without example files.
    let meter = Meter::for_build(!request.example_files.is_empty());
    let report = {
        let meter = meter.clone();
        move |progress: BuildProgress| {
            // A closed channel only means the screen was left; building continues.
            let _ = on_progress.send(BuildUpdate { progress, spend: meter.notice() });
        }
    };
    // The builder lists catalog plugins too; a slow network only delays this briefly.
    state.plugins.refresh_catalog_for_builder().await;
    // Files the person chose as knowledge get their own knowledge base before the draft, so the
    // builder can wire a retrieval step to it; indexing starts once the agent exists.
    request.knowledge_base =
        knowledge_files::create_for_build(&state.knowledge, &request.description, &request.knowledge_files)?;
    let knowledge_base = request.knowledge_base.clone();
    let (input_files, expected_files) = (request.example_files.clone(), request.expected_files.clone());
    // The models of the mode the person picked (`build_modes.yaml`), for the draft and the repairs of this build.
    let stage_models = build_modes::StageModels::of(build_modes::config(), request.mode.as_deref());
    let built = build_spend::metered(
        meter,
        build_modes::in_mode(stage_models, async {
            let built =
                agent_builder::build_agent(&state.db, &state.credentials, request, &report, Some(&state.data_dir))
                    .await;
            // An example of the result: the agent is run on the example input and improved until it matches.
            // What it finds is told in the chat; a build that could not be checked is still a build.
            if let (Ok(agent), false) = (&built, expected_files.is_empty()) {
                if let Err(error) = agent_builder::example_pairs::match_examples(
                    &state.db,
                    &state.credentials,
                    &agent.id,
                    &input_files,
                    &expected_files,
                    &report,
                    &state.data_dir,
                )
                .await
                {
                    log::warn!("could not check agent {} against the example: {error}", agent.id);
                }
            }
            // The check against the request: a checklist from it, a cheap run on the example files, a judge of what
            // the agent made, and a fix for what it lacks, within the build's limit.
            if let Ok(agent) = &built {
                if let Err(error) = agent_builder::brief_check::check_new_agent(
                    &state.db,
                    &state.credentials,
                    &agent.id,
                    &input_files,
                    &report,
                )
                .await
                {
                    log::warn!("could not check agent {} against the request: {error}", agent.id);
                }
            }
            built
        }),
    )
    .await;
    let built = built.and_then(|agent| state.db.get_agent(&agent.id));
    match (&built, &knowledge_base) {
        (Ok(agent), Some(base)) => knowledge_files::start_indexing(&state.knowledge, base, &agent.name),
        (Err(_), Some(base)) => knowledge_files::discard(&state.knowledge, base),
        _ => {}
    }
    built
}

/// The build modes the New agent page offers (`build_modes.yaml`), each with what a build costs. Only a builder on
/// Graphrt Credit has modes, and only the modes whose models the router lists (`GET /v1/models`): the list is empty
/// when there is nothing to choose, and the page shows no choice.
#[crate::host::command]
pub async fn list_build_modes(state: State<'_, AppState>) -> AppResult<BuildModes> {
    let config = build_modes::config();
    let nothing = BuildModes { default: config.default.clone(), modes: Vec::new() };
    let (credentials, db) = (state.credentials.clone(), state.db.clone());
    let router = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let choice = crate::credentials::working_default_model(&credentials, &db, crate::model_lifecycle::today())?;
        if choice.provider != crate::credentials::ModelProvider::Graphrt {
            return Ok(None);
        }
        let Some(token) = credentials.read_api_key(crate::credentials::ModelProvider::Graphrt)? else {
            return Ok(None);
        };
        Ok(Some((crate::graphrt_credit::RouterConfig::load(&db)?, token)))
    })
    .await
    .map_err(|error| AppError::Internal(format!("a background task failed: {error}")))??;
    let Some((router, token)) = router else { return Ok(nothing) };
    let served = match build_modes::remembered_served(&router.base_url) {
        Some(models) => models,
        None => match crate::graphrt_credit::served_models(&router, &token).await {
            Ok(models) => build_modes::remember_served(&router.base_url, models),
            Err(error) => {
                log::info!("the build modes are not offered: the router's models could not be read ({error})");
                Vec::new()
            }
        },
    };
    Ok(build_modes::offered(config, &served))
}

/// The person's answer to a build that asks before spending more than the amount that asks (`build_spend.yaml`).
/// Returns false when no build waits for this question.
#[crate::host::command]
pub fn answer_build_spend(question_id: String, approve: bool) -> bool {
    build_spend::answer(&question_id, approve)
}

/// What each attached file is for (an example of the input, background for the builder, or knowledge
/// for the running agent), decided from its type, its name and the job's words. A file whose role the
/// words do not settle comes back with no role, and the screen asks the person.
#[crate::host::command]
pub fn suggest_file_roles(description: String, paths: Vec<String>) -> Vec<FileRoleSuggestion> {
    file_roles::suggest(&description, &paths)
}

/// A change sent from the builder chat, with the files and pictures dropped, chosen or pasted next to it
/// (`attachments`, none for a plain message). `origin` says whether the person typed the message or the app put it
/// in the box ("Fix it in chat"); a client that does not say counts as the app, so its words stay on this computer.
#[crate::host::command]
pub async fn revise_agent(
    state: State<'_, AppState>,
    agent_id: String,
    instruction: String,
    origin: Option<agent_builder::RequestOrigin>,
    attachments: Option<ChatAttachments>,
    on_progress: Channel<BuildProgress>,
) -> AppResult<RevisionResult> {
    if instruction.trim().is_empty() {
        return Err(AppError::InvalidInput("describe the change".into()));
    }
    let report = move |progress: BuildProgress| {
        let _ = on_progress.send(progress);
    };
    state.plugins.refresh_catalog_for_builder().await;
    let services = chat_files::ChatServices {
        db: &state.db,
        credentials: &state.credentials,
        knowledge: &state.knowledge,
        data_dir: Some(&state.data_dir),
    };
    let flow_before = state.db.get_agent(&agent_id)?.flow_yaml;
    let mut revision = chat_files::revise_from_chat(
        &services,
        &agent_id,
        &instruction,
        origin.unwrap_or_default(),
        &attachments.unwrap_or_default(),
        &report,
    )
    .await?;
    // A change of the steps is checked against the request as a build is (owner decision, item 374): a trial on the
    // example files with Flash-Lite, within the limits of one build. Its fixes are in the chat; the agent is read again.
    match agent_builder::brief_check::after_change::check_after_change(
        &state.db,
        &state.credentials,
        &agent_id,
        &instruction,
        &flow_before,
        &report,
    )
    .await
    {
        Ok(Some(_)) => revision.agent = state.db.get_agent(&agent_id)?,
        Ok(None) => {}
        Err(error) => log::warn!("could not check agent {agent_id} after the change: {error}"),
    }
    // The runs it already made, played again from their recordings with the changed agent (no model call).
    if revision.agent.flow_yaml != flow_before {
        tell_recorded_runs(&state, &revision.agent, &instruction).await;
    }
    Ok(revision)
}

/// Plays the agent's last good recorded runs again with its changed document and says in the chat how they went. A
/// failure to check is logged: the change itself is saved.
async fn tell_recorded_runs(state: &AppState, agent: &crate::storage::models::Agent, instruction: &str) {
    use agent_builder::brief_check::recorded_runs;
    let checks = match recorded_runs::check_recorded_runs(&state.runs, &state.db, agent).await {
        Ok(checks) => checks,
        Err(error) => {
            log::warn!("could not play the recorded runs of agent {} again: {error}", agent.id);
            return;
        }
    };
    let Some(note) = recorded_runs::chat_note_for_change(&checks, instruction, &agent.description) else { return };
    let message = crate::storage::models::NewBuilderMessage::builder_reply(
        &note,
        None,
        (Some(agent.current_version), agent.current_version),
    );
    if let Err(error) = state.db.add_builder_messages(&agent.id, &[message]) {
        log::warn!("could not say in the chat how the recorded runs of agent {} went: {error}", agent.id);
    }
}

/// Checks files as they are attached to a builder chat message, so a refusal shows at once: one
/// outcome per file (paths first, then pasted pictures) with its kind, a small copy of a picture,
/// or why it cannot be sent (too large, not supported, the builder's model does not look at pictures).
#[crate::host::command]
pub async fn inspect_builder_attachments(
    state: State<'_, AppState>,
    attachments: ChatAttachments,
    already_attached: usize,
) -> AppResult<Vec<ChatFileOutcome>> {
    let choice =
        crate::credentials::working_default_model(&state.credentials, &state.db, crate::model_lifecycle::today())?;
    Ok(chat_files::inspect(&attachments, already_attached, &choice).await)
}

/// "Stop the builder": cancels the running chat change of `agent_id` (its model call is
/// dropped, the Nodes view can edit again and the chat notes "Stopped by you").
/// Returns false when no change was running.
#[crate::host::command]
pub fn stop_agent_revision(agent_id: String) -> bool {
    agent_builder::stop::stop_revisions(&agent_id)
}

/// The agent's saved builder chat, oldest first, shown before new changes on screen 04.
#[crate::host::command]
pub fn list_builder_messages(state: State<'_, AppState>, agent_id: String) -> AppResult<Vec<BuilderMessage>> {
    state.db.list_builder_messages(&agent_id)
}

/// Steps and inputs of an agent's current version, for the builder and run screens.
#[crate::host::command]
pub fn get_flow_summary(state: State<'_, AppState>, agent_id: String) -> AppResult<FlowSummary> {
    let agent = state.db.get_agent(&agent_id)?;
    flow::summarize_flow(&agent.flow_yaml)
}

/// "Test run" of a new agent, shown as a card in the builder chat: runs the agent once on example
/// input (sample data and a fixture model by default, the real reads and models when `mode` is
/// `real`), previews whatever it would send, and asks the builder to fix a failing step at most
/// twice. Progress arrives on `on_progress`.
#[crate::host::command]
pub async fn test_run_agent(
    state: State<'_, AppState>,
    agent_id: String,
    mode: agent_builder::test_run::Mode,
    on_progress: Channel<BuildProgress>,
) -> AppResult<agent_builder::test_run::TestRunReport> {
    let report = move |progress: BuildProgress| {
        let _ = on_progress.send(progress);
    };
    state.plugins.refresh_catalog_for_builder().await;
    agent_builder::test_run::test_agent(&state.db, &state.credentials, &agent_id, mode, &report, Some(&state.data_dir))
        .await
}
