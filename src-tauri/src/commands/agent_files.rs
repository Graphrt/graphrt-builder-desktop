//! Attaching files to a chat, and showing and saving the files an agent made
//! (`crate::agent_files`).
//!
//! The webview never sends a path on this computer to these commands, except the paths of
//! a drop, which are taken only when the window reported that drop. Picking and saving
//! open the system dialogs from here.

use std::path::PathBuf;

use crate::host::State;
use serde::Serialize;
#[cfg(feature = "desktop")]
use tauri::Window;
#[cfg(feature = "desktop")]
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::agent_files::abilities::FlowFileUse;
use crate::agent_files::{AttachOutcome, FileAbilities, FileCard, FilePreview, FileScope, PathOrigin};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[cfg(feature = "desktop")]
/// Longest dialog title taken from the webview (it is only shown, never used as a path).
const MAX_DIALOG_TITLE_CHARS: usize = 80;

#[cfg(feature = "desktop")]
fn dialog_title(title: &str) -> String {
    title.chars().filter(|character| !character.is_control()).take(MAX_DIALOG_TITLE_CHARS).collect()
}

/// Whether an agent reads files, looks at pictures and hands files back.
#[crate::host::command]
pub fn get_agent_file_abilities(state: State<'_, AppState>, agent_id: String) -> AppResult<FileAbilities> {
    Ok(FlowFileUse::of(&state.db.get_agent(&agent_id)?.flow_yaml).abilities())
}

/// What the owner can attach to their own reply: documents and pictures, whatever the
/// chatbot itself reads (the file is for the customer, not for the bot).
const OWNER_ATTACHMENTS: FileAbilities = FileAbilities { reads_files: true, sees_pictures: true, makes_files: false };

/// The scope of a conversation's attachments and which kinds it takes. A customer's
/// attachment (`as_owner` false) must be something the chatbot's steps can use.
fn chat_scope(state: &AppState, conversation_id: &str, as_owner: bool) -> AppResult<(FileScope, FileAbilities)> {
    let conversation = state.db.get_conversation(conversation_id)?;
    let agent = state.db.get_agent(&conversation.agent_id)?;
    let scope = FileScope::conversation(&agent.id, conversation_id);
    if as_owner {
        return Ok((scope, OWNER_ATTACHMENTS));
    }
    let abilities = FlowFileUse::of(&agent.flow_yaml).abilities();
    if !abilities.takes_attachments() {
        return Err(AppError::InvalidInput("this chatbot does not take files yet".into()));
    }
    Ok((scope, abilities))
}

/// Opens the system file dialog and attaches what the person chose to the conversation.
/// Returns one outcome per chosen file; an empty list when the dialog was closed.
/// `as_owner` is true for the owner's own reply in the Inbox.
#[crate::host::command]
pub async fn pick_chat_attachments(
    window: Window,
    state: State<'_, AppState>,
    conversation_id: String,
    title: String,
    already_attached: usize,
    as_owner: Option<bool>,
) -> AppResult<Vec<AttachOutcome>> {
    let (scope, abilities) = chat_scope(&state, &conversation_id, as_owner.unwrap_or(false))?;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    window.dialog().file().set_parent(&window).set_title(dialog_title(&title)).pick_files(move |chosen| {
        // The receiver is gone only when the command was dropped: nothing to tell.
        let _ = sender.send(chosen);
    });
    let chosen = receiver.await.map_err(|_| AppError::Internal("the file dialog closed unexpectedly".into()))?;
    let paths: Vec<PathBuf> =
        chosen.unwrap_or_default().into_iter().filter_map(|chosen: FilePath| chosen.into_path().ok()).collect();
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    state.agent_files.attach_host_files(&scope, abilities, paths, PathOrigin::PickedInDialog, already_attached).await
}

/// Attaches files dropped onto the window. A path the window did not report as dropped
/// is refused.
#[crate::host::command]
pub async fn attach_dropped_chat_files(
    state: State<'_, AppState>,
    conversation_id: String,
    paths: Vec<String>,
    already_attached: usize,
    as_owner: Option<bool>,
) -> AppResult<Vec<AttachOutcome>> {
    let (scope, abilities) = chat_scope(&state, &conversation_id, as_owner.unwrap_or(false))?;
    let paths = paths.into_iter().map(PathBuf::from).collect();
    state.agent_files.attach_host_files(&scope, abilities, paths, PathOrigin::Dropped, already_attached).await
}

/// Removes an attached file the person took off the message before sending it. A file a
/// message already shows is never removed this way.
#[crate::host::command]
pub async fn discard_chat_attachment(
    state: State<'_, AppState>,
    conversation_id: String,
    reference: String,
) -> AppResult<()> {
    state.conversations.discard_attachment(&conversation_id, &reference).await
}

/// The files a run made, for the Run result screen.
#[crate::host::command]
pub async fn list_run_files(state: State<'_, AppState>, run_id: String) -> AppResult<Vec<FileCard>> {
    let run = state.db.get_run(&run_id)?;
    let events = state.db.list_run_events(&run_id)?;
    state.agent_files.run_file_cards(&run.agent_id, events.iter().map(|record| &record.event)).await
}

/// What a card may show of a file: a small copy of a picture, or nothing.
#[crate::host::command]
pub async fn preview_agent_file(
    state: State<'_, AppState>,
    agent_id: String,
    reference: String,
) -> AppResult<FilePreview> {
    state.agent_files.preview(&agent_id, &reference).await
}

/// What saving a file did. Keep `src/api/agentFileTypes.ts` in sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveOutcome {
    /// `false` when the person closed the dialog.
    pub saved: bool,
    /// The name it was saved under.
    pub file_name: Option<String>,
}

/// Opens the system save dialog and writes a copy of the file where the person chose.
/// The one way a file of an agent leaves the app: chat replies, run results and UI blocks
/// all name the file by its `reference`.
#[crate::host::command]
pub async fn save_agent_file(
    window: Window,
    state: State<'_, AppState>,
    agent_id: String,
    reference: String,
    title: String,
) -> AppResult<SaveOutcome> {
    let (_, path, _) = state.agent_files.locate(&agent_id, &reference).await?;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title(dialog_title(&title))
        .set_file_name(path.file_name())
        .save_file(move |chosen| {
            // The receiver is gone only when the command was dropped: nothing to tell.
            let _ = sender.send(chosen);
        });
    let chosen = receiver.await.map_err(|_| AppError::Internal("the save dialog closed unexpectedly".into()))?;
    let Some(destination) = chosen.and_then(|chosen: FilePath| chosen.into_path().ok()) else {
        return Ok(SaveOutcome { saved: false, file_name: None });
    };
    state.agent_files.save_copy(&agent_id, &reference, &destination).await?;
    let file_name = destination.file_name().map(|name| name.to_string_lossy().into_owned());
    Ok(SaveOutcome { saved: true, file_name })
}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use super::*;

    #[test]
    fn dialog_titles_are_short_plain_text() {
        assert_eq!(dialog_title("Attach files"), "Attach files");
        assert_eq!(dialog_title("a\nb\u{0}c"), "abc");
        assert_eq!(dialog_title(&"x".repeat(500)).chars().count(), MAX_DIALOG_TITLE_CHARS);
    }
}
