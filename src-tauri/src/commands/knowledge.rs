//! Knowledge base commands. Indexing runs in the background; progress arrives
//! as `knowledge-event` Tauri events (see `knowledge::events`).

use crate::host::State;

use crate::error::AppResult;
use crate::knowledge::models::{
    KnowledgeBase, KnowledgeBaseDetail, KnowledgeChunkPage, KnowledgeDocument, KnowledgePassage, KnowledgeSettings,
    KnowledgeSource, SourceKind,
};
use crate::knowledge::retrieval_preview::RetrievalPreview;
use crate::state::AppState;

/// Passages returned when the caller does not say.
const DEFAULT_SEARCH_LIMIT: usize = 8;
/// Passages per page of the passage viewer when the caller does not say.
const DEFAULT_CHUNK_PAGE: usize = 20;

#[crate::host::command]
pub fn list_knowledge_bases(state: State<'_, AppState>) -> AppResult<Vec<KnowledgeBase>> {
    state.knowledge.list_knowledge_bases()
}

#[crate::host::command]
pub fn get_knowledge_base(state: State<'_, AppState>, knowledge_base_id: String) -> AppResult<KnowledgeBaseDetail> {
    state.knowledge.get_knowledge_base(&knowledge_base_id)
}

#[crate::host::command]
pub fn create_knowledge_base(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
) -> AppResult<KnowledgeBase> {
    state.knowledge.create_knowledge_base(&name, description.as_deref().unwrap_or_default())
}

#[crate::host::command]
pub fn rename_knowledge_base(
    state: State<'_, AppState>,
    knowledge_base_id: String,
    name: String,
) -> AppResult<KnowledgeBase> {
    state.knowledge.rename_knowledge_base(&knowledge_base_id, &name)
}

#[crate::host::command]
pub fn delete_knowledge_base(state: State<'_, AppState>, knowledge_base_id: String) -> AppResult<()> {
    state.knowledge.delete_knowledge_base(&knowledge_base_id)
}

/// Adds a file, folder or link and starts indexing it in the background.
#[crate::host::command]
pub fn add_knowledge_source(
    state: State<'_, AppState>,
    knowledge_base_id: String,
    kind: SourceKind,
    location: String,
) -> AppResult<KnowledgeSource> {
    crate::knowledge::web_host::check_space()?;
    let source = state.knowledge.add_source(&knowledge_base_id, kind, &location)?;
    state.knowledge.spawn_sync(knowledge_base_id);
    Ok(source)
}

#[crate::host::command]
pub async fn remove_knowledge_source(state: State<'_, AppState>, source_id: String) -> AppResult<()> {
    state.knowledge.remove_source(&source_id).await
}

/// Re-reads every source in the background; unchanged files are skipped.
#[crate::host::command]
pub fn sync_knowledge_base(state: State<'_, AppState>, knowledge_base_id: String) -> AppResult<KnowledgeBase> {
    crate::knowledge::web_host::check_space()?;
    let knowledge_base = state.knowledge.knowledge_base_summary(&knowledge_base_id)?;
    state.knowledge.spawn_sync(knowledge_base_id);
    Ok(knowledge_base)
}

/// Saves settings; a new embedding model re-indexes in the background.
#[crate::host::command]
pub async fn update_knowledge_settings(
    state: State<'_, AppState>,
    knowledge_base_id: String,
    settings: KnowledgeSettings,
) -> AppResult<KnowledgeBase> {
    let (knowledge_base, needs_sync) = state.knowledge.update_settings(&knowledge_base_id, settings).await?;
    if needs_sync {
        state.knowledge.spawn_sync(knowledge_base_id);
    }
    Ok(knowledge_base)
}

/// Searches the given knowledge bases (all when omitted), best match first.
#[crate::host::command]
pub async fn search_knowledge(
    state: State<'_, AppState>,
    query: String,
    knowledge_base_ids: Option<Vec<String>>,
    limit: Option<usize>,
) -> AppResult<Vec<KnowledgePassage>> {
    state.knowledge.search(&query, knowledge_base_ids, limit.unwrap_or(DEFAULT_SEARCH_LIMIT)).await
}

/// Adds a source that syncs from a web site, an API, Google Drive, Notion or
/// SharePoint, and starts its first sync in the background. Credentials go to
/// the keychain and are never sent back.
#[crate::host::command]
pub fn add_knowledge_connector_source(
    state: State<'_, AppState>,
    knowledge_base_id: String,
    source: crate::knowledge::connectors::NewConnectorSource,
) -> AppResult<KnowledgeSource> {
    crate::knowledge::web_host::check_space()?;
    let added = state.knowledge.add_connector_source(&knowledge_base_id, source)?;
    let knowledge = state.knowledge.clone();
    let source_id = added.id.clone();
    crate::host::spawn(async move {
        if let Err(error) = knowledge.sync_sources(&knowledge_base_id, &[source_id]).await {
            log::warn!("first sync of a knowledge connector failed: {error}");
        }
    });
    Ok(added)
}

/// Changes when a connector source syncs by itself.
#[crate::host::command]
pub fn set_knowledge_source_schedule(
    state: State<'_, AppState>,
    source_id: String,
    schedule: graphrt_connect::SyncSchedule,
) -> AppResult<KnowledgeSource> {
    state.knowledge.set_connector_schedule(&source_id, schedule)
}

/// "Sync now" on one source, in the background (progress arrives as `knowledge-event`s).
#[crate::host::command]
pub fn sync_knowledge_source(state: State<'_, AppState>, source_id: String) -> AppResult<KnowledgeSource> {
    crate::knowledge::web_host::check_space()?;
    let source = state.knowledge.source(&source_id)?;
    let knowledge = state.knowledge.clone();
    let (knowledge_base_id, id) = (source.knowledge_base_id.clone(), source.id.clone());
    crate::host::spawn(async move {
        if let Err(error) = knowledge.sync_sources(&knowledge_base_id, &[id]).await {
            log::warn!("knowledge source sync failed: {error}");
        }
    });
    Ok(source)
}

/// Whether Google Drive or SharePoint can be signed in to with the app's own
/// registration, and what an own registration needs.
#[crate::host::command]
pub fn knowledge_connector_sign_in_setup(
    provider: crate::knowledge::connectors::OAuthProvider,
) -> crate::knowledge::connector_oauth::ProviderSetup {
    crate::knowledge::connector_oauth::provider_setup(provider)
}

/// Signs in to Google Drive or SharePoint / OneDrive in the browser (read only
/// access). Returns an id to pass with the new source; tokens stay in the backend.
#[crate::host::command]
pub async fn sign_in_knowledge_connector(
    provider: crate::knowledge::connectors::OAuthProvider,
    client: Option<crate::knowledge::connector_oauth::ClientChoice>,
) -> AppResult<crate::knowledge::connector_oauth::SignInResult> {
    let open_browser = |url: &str| crate::crash_reports::sharing::open_in_browser(url).map_err(|e| e.to_string());
    crate::knowledge::connector_oauth::sign_in(
        provider,
        client.unwrap_or_default(),
        &open_browser,
        crate::knowledge::connector_oauth::SIGN_IN_TIMEOUT,
    )
    .await
}

/// The indexed documents of a source (one for a file or link, every file of a folder).
#[crate::host::command]
pub fn list_knowledge_documents(state: State<'_, AppState>, source_id: String) -> AppResult<Vec<KnowledgeDocument>> {
    state.knowledge.list_source_documents(&source_id)
}

/// One page of a document's passages in document order, optionally filtered by words,
/// or the page holding passage `focus_chunk_id` ("Show in Indexing results").
#[crate::host::command]
pub async fn list_knowledge_chunks(
    state: State<'_, AppState>,
    source_id: String,
    document_id: String,
    filter: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
    focus_chunk_id: Option<String>,
) -> AppResult<KnowledgeChunkPage> {
    state
        .knowledge
        .list_document_chunks(
            &source_id,
            &document_id,
            filter.as_deref().unwrap_or_default(),
            offset.unwrap_or(0),
            limit.unwrap_or(DEFAULT_CHUNK_PAGE),
            focus_chunk_id.as_deref(),
        )
        .await
}

/// "Test retrieval": the passages an agent would get from one knowledge base for
/// `query`, ranked, with the search mode used. `top_k` defaults to "Passages per answer".
#[crate::host::command]
pub async fn preview_knowledge_retrieval(
    state: State<'_, AppState>,
    knowledge_base_id: String,
    query: String,
    top_k: Option<usize>,
) -> AppResult<RetrievalPreview> {
    state.knowledge.preview_retrieval(&knowledge_base_id, &query, top_k).await
}

/// Starts a sign-in to Google Drive or SharePoint / OneDrive from a browser page (Graphrt
/// Studio): returns the address to open in a new window and the `state` to wait on. The
/// desktop app signs in with [`sign_in_knowledge_connector`] instead.
#[crate::host::command]
pub fn start_knowledge_connector_web_sign_in(
    provider: crate::knowledge::connectors::OAuthProvider,
    client: Option<crate::knowledge::connector_oauth::ClientChoice>,
) -> AppResult<crate::knowledge::web_sign_in::WebSignInStart> {
    crate::knowledge::web_sign_in::begin(&crate::graphrt_credit::current_actor(), provider, client.unwrap_or_default())
}

/// Waits (up to `slice_seconds`, at most about half a minute) for the sign-in window to finish; the
/// page asks again while the answer is `waiting`. A done answer carries the id to pass with the
/// new source.
#[crate::host::command]
pub async fn wait_knowledge_connector_web_sign_in(
    state: String,
    slice_seconds: Option<u64>,
) -> AppResult<crate::knowledge::web_sign_in::WebSignInProgress> {
    let slice = slice_seconds.map_or(crate::knowledge::web_sign_in::WAIT_SLICE, |seconds| {
        std::time::Duration::from_secs(seconds).min(crate::knowledge::web_sign_in::WAIT_SLICE)
    });
    crate::knowledge::web_sign_in::wait(&crate::graphrt_credit::current_actor(), &state, slice).await
}
