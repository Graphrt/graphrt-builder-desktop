//! Files and pictures attached to a message in the builder chat (screen 04).
//!
//! A person can drop, choose or paste files next to a change request ("answer from this price
//! list", "make the report look like this screenshot"). Two kinds are taken:
//!
//! - **Pictures** (PNG, JPEG, GIF, WebP): cleaned of metadata like a chatbot attachment
//!   (`agent_files::intake`) and sent to the model as image input. A builder model that cannot
//!   look at pictures refuses them with a message naming the model; they are never dropped quietly.
//! - **Documents** (PDF, Word, text, Markdown, Excel, CSV, PowerPoint): the app decides what each
//!   is for, with the same rules as the New agent page (`file_roles::suggest`), and never asks.
//!   A document the request says the agent looks things up in (or whose name says so) goes into
//!   the agent's knowledge; every other one is background for this conversation only: a shortened
//!   text with emails, phone numbers and ID numbers masked (`context_files`) goes to the model and
//!   nothing is kept. The reply names the use of each file.
//!
//! [`inspect`] checks files as they are attached, so a refusal shows at once; [`prepare`] checks
//! them again when the request is sent (the file may have changed) and makes what the revision
//! needs ([`ChatExtras`]). Only names are saved with the chat message.

use std::path::Path;
use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};

use super::file_roles::{self, FileRole, MAX_CONTEXT_FILES, MAX_KNOWLEDGE_FILES};
use super::language::Language;
use super::{context_files, knowledge_files};
use super::{BuildProgress, RevisionResult};
use crate::agent_files::{clean_picture, read_host_file, AttachProblem};
use crate::credentials::{CredentialStore, ModelChoice, ModelProvider};
use crate::error::{AppError, AppResult};
use crate::knowledge::KnowledgeService;
use crate::storage::models::{ChatAttachmentKind, ChatAttachmentNote};
use crate::storage::Database;
use graphrt_llm::types::{ContentPart, Message};

/// Most files and pictures one message takes.
pub const MAX_FILES_PER_MESSAGE: usize = 8;
/// Most pictures among them (each one costs the model's reading time and tokens).
pub const MAX_PICTURES_PER_MESSAGE: usize = 4;
/// Longest edge of the small copy a picture's chip shows.
const THUMBNAIL_EDGE: u32 = 160;
/// Largest pasted picture, as bytes after decoding (same as an attached file, `agent_files`).
const MAX_PASTED_BYTES: usize = 25 * 1024 * 1024;

/// Types of documents the chat takes: what New agent takes as background or knowledge. Excel
/// without a table the knowledge index reads (`xls`, `xlsm`) and Parquet are for example input
/// of a new agent only, so the chat refuses them.
pub const DOCUMENT_EXTENSIONS: &[&str] =
    &["pdf", "docx", "md", "markdown", "txt", "text", "xlsx", "csv", "tsv", "pptx"];

/// Files and pictures chosen for one message: paths from the file dialog or a drop, and pictures
/// pasted from the clipboard (which have no path).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAttachments {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub pasted_pictures: Vec<PastedPicture>,
}

impl ChatAttachments {
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.pasted_pictures.is_empty()
    }

    fn len(&self) -> usize {
        self.paths.len() + self.pasted_pictures.len()
    }
}

/// A picture pasted from the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PastedPicture {
    /// A name for the chip ("Pasted picture.png"); only its last part is used.
    pub name: String,
    pub data_base64: String,
}

/// Why a file was not attached. The screen words each one; keep `src/api/types.ts` in sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum ChatFileProblem {
    #[error("this is not a file")]
    NotAFile,
    #[error("the file could not be read")]
    Unreadable,
    #[error("the file is empty")]
    Empty,
    #[error("the file is larger than 25 MB")]
    TooLarge,
    #[error("this kind of file is not supported")]
    UnsupportedKind,
    #[error("this kind of picture is not supported: save it as JPG or PNG")]
    UnsupportedPicture,
    #[error("the picture is too large")]
    PictureTooLarge,
    #[error("the file has no text the builder can read")]
    NoReadableText,
    #[error("the builder's model does not look at pictures")]
    ModelSeesNoPictures,
    #[error("too many files for one message")]
    TooMany,
    #[error("too many pictures for one message")]
    TooManyPictures,
}

impl From<AttachProblem> for ChatFileProblem {
    fn from(problem: AttachProblem) -> Self {
        match problem {
            AttachProblem::NotAFile | AttachProblem::NotChosen => Self::NotAFile,
            AttachProblem::Empty => Self::Empty,
            AttachProblem::TooLarge => Self::TooLarge,
            AttachProblem::UnsupportedPicture => Self::UnsupportedPicture,
            AttachProblem::PictureTooLarge => Self::PictureTooLarge,
            AttachProblem::UnsupportedKind | AttachProblem::FilesNotRead => Self::UnsupportedKind,
            AttachProblem::PicturesNotSeen => Self::ModelSeesNoPictures,
            AttachProblem::TooMany => Self::TooMany,
            AttachProblem::Unreadable | AttachProblem::NoRoomLeft | AttachProblem::NotStored => Self::Unreadable,
        }
    }
}

/// What happened to one file at the moment it was attached. Keep `src/api/types.ts` in sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFileOutcome {
    /// The file's own name, without its folder.
    pub name: String,
    /// `None` when the file was refused before its kind was known.
    pub kind: Option<ChatAttachmentKind>,
    pub size_bytes: u64,
    /// A small copy of a picture, as a data URL.
    pub thumbnail: Option<String>,
    /// Why it was refused; `None` when it can be sent.
    pub problem: Option<ChatFileProblem>,
    /// The model that cannot look at pictures, for the message.
    pub model: Option<String>,
}

impl ChatFileOutcome {
    fn refused(name: String, problem: ChatFileProblem, model: Option<&str>) -> Self {
        Self {
            name,
            kind: None,
            size_bytes: 0,
            thumbnail: None,
            problem: Some(problem),
            model: model.map(str::to_owned),
        }
    }
}

/// Whether the builder's model takes pictures as input. Local command-line providers answer text
/// only; for the others a model counts only when its name is known to look at pictures, so an
/// unknown model is refused with a message instead of failing inside the provider's call.
pub fn model_sees_pictures(choice: &ModelChoice) -> bool {
    let name = choice.name.to_ascii_lowercase();
    match choice.provider {
        ModelProvider::Anthropic | ModelProvider::Bedrock => name.contains("claude"),
        ModelProvider::Gemini => name.starts_with("gemini"),
        ModelProvider::Openai | ModelProvider::AzureOpenai | ModelProvider::Graphrt => {
            // The families OpenAI lists with image input (developers.openai.com/api/docs/models, read 2026-12-29).
            // o1, o3, o4-mini, gpt-4-turbo and chatgpt-4o-latest are shut down; Azure keeps them by its own dates.
            const SEEING: &[&str] = &["gpt-4o", "gpt-4.1", "gpt-5", "gpt-6"];
            const AZURE_ONLY: &[&str] = &["gpt-4-turbo", "o1", "o3", "o4"];
            let azure = choice.provider == ModelProvider::AzureOpenai;
            let families = SEEING.iter().chain(AZURE_ONLY.iter().filter(|_| azure));
            families.into_iter().any(|prefix| name.starts_with(prefix) || name.contains(&format!("/{prefix}")))
        }
        // DeepSeek's pricing page lists Vision for deepseek-flash (its old names are served by it), not for
        // deepseek-v4-pro (read 2026-12-29).
        ModelProvider::Deepseek => {
            ["deepseek-flash", "deepseek-v4-flash", "deepseek-v4-flash-vision-exp"].contains(&name.as_str())
        }
        _ => false,
    }
}

fn model_label(choice: &ModelChoice) -> String {
    choice.name.clone()
}

fn extension_of(name: &str) -> String {
    Path::new(name).extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn display_name(path: &str) -> String {
    Path::new(path.trim()).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A checked picture: the bytes the model gets and the small copy the chip shows.
struct CheckedPicture {
    bytes: Vec<u8>,
    mime: &'static str,
    thumbnail: Option<String>,
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// The cleaned picture (no metadata, upright) and its thumbnail; refuses what the decoder cannot read.
fn check_picture(bytes: &[u8]) -> Result<CheckedPicture, ChatFileProblem> {
    let cleaned = clean_picture(bytes)?;
    let info = graphrt_image::probe(&cleaned).map_err(|_| ChatFileProblem::UnsupportedPicture)?;
    let mime = info.format.mime();
    let small = graphrt_image::Transform {
        max_width: Some(THUMBNAIL_EDGE),
        max_height: Some(THUMBNAIL_EDGE),
        format: Some(info.format),
    };
    let thumbnail = graphrt_image::transform(&cleaned, &graphrt_image::ImageLimits::default(), small)
        .ok()
        .map(|processed| data_url(mime, &processed.bytes));
    Ok(CheckedPicture { bytes: cleaned, mime, thumbnail })
}

/// What a file's first bytes say: a picture the decoder (or a phone's HEIC) knows, or something else.
fn looks_like_picture(bytes: &[u8]) -> bool {
    graphrt_image::sniff_format(bytes).is_some() || bytes.get(4..8) == Some(b"ftyp".as_slice())
}

/// Reads and checks one file chosen by path.
fn check_path(path: &str, sees_pictures: bool, model: &str) -> (ChatFileOutcome, Option<CheckedPicture>) {
    let name = display_name(path);
    let host_file = match read_host_file(Path::new(path.trim())) {
        Ok(host_file) => host_file,
        Err(problem) => return (ChatFileOutcome::refused(name, problem.into(), None), None),
    };
    check_bytes(name, host_file.bytes, sees_pictures, model)
}

/// Checks the bytes of a file: a picture is cleaned, a document needs a type the chat takes.
fn check_bytes(
    name: String,
    bytes: Vec<u8>,
    sees_pictures: bool,
    model: &str,
) -> (ChatFileOutcome, Option<CheckedPicture>) {
    let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if looks_like_picture(&bytes) {
        if !sees_pictures {
            return (ChatFileOutcome::refused(name, ChatFileProblem::ModelSeesNoPictures, Some(model)), None);
        }
        return match check_picture(&bytes) {
            Ok(picture) => {
                let outcome = ChatFileOutcome {
                    name,
                    kind: Some(ChatAttachmentKind::Picture),
                    size_bytes,
                    thumbnail: picture.thumbnail.clone(),
                    problem: None,
                    model: None,
                };
                (outcome, Some(picture))
            }
            Err(problem) => (ChatFileOutcome::refused(name, problem, None), None),
        };
    }
    if !DOCUMENT_EXTENSIONS.contains(&extension_of(&name).as_str()) {
        return (ChatFileOutcome::refused(name, ChatFileProblem::UnsupportedKind, None), None);
    }
    let outcome = ChatFileOutcome {
        name,
        kind: Some(ChatAttachmentKind::Document),
        size_bytes,
        thumbnail: None,
        problem: None,
        model: None,
    };
    (outcome, None)
}

fn decode_pasted(picture: &PastedPicture) -> Result<Vec<u8>, ChatFileProblem> {
    // Base64 is 4 characters for 3 bytes: refuse a payload that is too large before decoding it.
    if picture.data_base64.len() / 4 * 3 > MAX_PASTED_BYTES + 3 {
        return Err(ChatFileProblem::TooLarge);
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(picture.data_base64.trim())
        .map_err(|_| ChatFileProblem::UnsupportedPicture)?;
    if bytes.is_empty() {
        return Err(ChatFileProblem::Empty);
    }
    if bytes.len() > MAX_PASTED_BYTES {
        return Err(ChatFileProblem::TooLarge);
    }
    Ok(bytes)
}

/// A checked file: its outcome and, for a picture, what goes to the model.
struct Checked {
    outcome: ChatFileOutcome,
    picture: Option<CheckedPicture>,
    /// Set for a document chosen by path.
    path: Option<String>,
}

fn check_all(attachments: &ChatAttachments, choice: &ModelChoice) -> Vec<Checked> {
    let sees_pictures = model_sees_pictures(choice);
    let model = model_label(choice);
    let mut checked = Vec::with_capacity(attachments.len());
    for path in &attachments.paths {
        let (outcome, picture) = check_path(path, sees_pictures, &model);
        checked.push(Checked { outcome, picture, path: Some(path.trim().to_owned()) });
    }
    for pasted in &attachments.pasted_pictures {
        let name = display_name(&pasted.name);
        let name = if name.is_empty() { "Pasted picture".to_owned() } else { name };
        let (outcome, picture) = match decode_pasted(pasted) {
            Ok(bytes) => check_bytes(name, bytes, sees_pictures, &model),
            Err(problem) => (ChatFileOutcome::refused(name, problem, None), None),
        };
        checked.push(Checked { outcome, picture, path: None });
    }
    checked
}

/// Marks the files beyond the limits as refused (`already` files are in the message already).
fn apply_limits(checked: &mut [Checked], already: usize) {
    let mut files = already;
    let mut pictures = 0;
    for entry in checked.iter_mut().filter(|entry| entry.outcome.problem.is_none()) {
        let is_picture = entry.outcome.kind == Some(ChatAttachmentKind::Picture);
        if files >= MAX_FILES_PER_MESSAGE {
            entry.outcome.problem = Some(ChatFileProblem::TooMany);
        } else if is_picture && pictures >= MAX_PICTURES_PER_MESSAGE {
            entry.outcome.problem = Some(ChatFileProblem::TooManyPictures);
        } else {
            files += 1;
            pictures += usize::from(is_picture);
        }
    }
}

/// Checks files as they are attached: one outcome per file, in the order of `attachments` (paths,
/// then pasted pictures). A document is also read once, so a file without text is refused now and
/// not when the message is sent.
///
/// `already_attached` is how many files the message holds so far.
pub async fn inspect(
    attachments: &ChatAttachments,
    already_attached: usize,
    choice: &ModelChoice,
) -> Vec<ChatFileOutcome> {
    let attachments = attachments.clone();
    let choice = choice.clone();
    let mut checked = tokio::task::spawn_blocking(move || check_all(&attachments, &choice)).await.unwrap_or_default();
    apply_limits(&mut checked, already_attached);
    for entry in &mut checked {
        let Some(path) = entry.path.as_deref().filter(|_| entry.outcome.problem.is_none()) else { continue };
        if entry.outcome.kind == Some(ChatAttachmentKind::Document)
            && context_files::read_text(path).await.map_or(true, |(_, text)| text.trim().is_empty())
        {
            entry.outcome.problem = Some(ChatFileProblem::NoReadableText);
        }
    }
    checked.into_iter().map(|entry| entry.outcome).collect()
}

/// What a message's files add to a revision.
#[derive(Debug, Clone, Default)]
pub(crate) struct ChatExtras {
    /// The background note (masked, shortened) and the line naming the knowledge base, for the request.
    notes: Vec<String>,
    /// The pictures as data URLs, for the model.
    pictures: Vec<String>,
    /// The knowledge base made for the files that go into the agent's knowledge.
    pub knowledge_base: Option<knowledge_files::KnowledgeBaseRef>,
    /// The request was written by the app (the fix after the check against the request), not typed by the person: it
    /// is a change, and the questions the app asks of a person's message (where the data comes from, which account) are
    /// not asked of it.
    pub from_the_app: bool,
    /// Who wrote the request: only a typed one may reach the plugin search on the server.
    pub origin: super::RequestOrigin,
}

impl ChatExtras {
    /// The extras of a request the app writes itself ([`ChatExtras::from_the_app`]).
    pub(crate) fn from_the_app() -> Self {
        Self { from_the_app: true, ..Self::default() }
    }

    /// The extras of a message without files, written by `origin`.
    pub(crate) fn with_origin(origin: super::RequestOrigin) -> Self {
        Self { origin, ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.pictures.is_empty() && self.knowledge_base.is_none()
    }

    /// The notes about the files, in one piece, for the request.
    pub fn note(&self) -> Option<String> {
        let mut notes = self.notes.clone();
        if let Some(base) = &self.knowledge_base {
            notes.push(knowledge_files::request_note(base));
        }
        (!notes.is_empty()).then(|| notes.join("\n\n"))
    }

    /// The request as the model gets it: the text, then the pictures.
    pub fn user_message(&self, text: String) -> Message {
        let mut message = Message::user(text);
        message.content.extend(self.pictures.iter().map(|url| ContentPart::Image { url: url.clone(), detail: None }));
        message
    }
}

/// The files of a message, decided and read, ready for a revision.
#[derive(Debug, Clone, Default)]
pub(crate) struct PreparedFiles {
    pub extras: ChatExtras,
    /// Paths of the documents that go into the agent's knowledge.
    pub knowledge_paths: Vec<String>,
    /// Names of the documents used as background for this conversation.
    pub background_names: Vec<String>,
    /// Names of the documents that go into the agent's knowledge.
    pub knowledge_names: Vec<String>,
    /// What the chat shows under the request.
    pub notes: Vec<ChatAttachmentNote>,
}

/// The sentence for a problem, naming the file.
fn refusal(name: &str, problem: ChatFileProblem, model: Option<&str>) -> AppError {
    let reason = match (problem, model) {
        (ChatFileProblem::ModelSeesNoPictures, Some(model)) => {
            format!("the builder's model ({model}) does not look at pictures. Choose another model in the chat, or remove the picture")
        }
        _ => problem.to_string(),
    };
    AppError::InvalidInput(format!("{name}: {reason}"))
}

/// Checks the files again and decides what each document is for. `job` is the agent's description
/// and the request, the words the roles are decided from.
///
/// # Errors
/// `InvalidInput` naming the first file that cannot be used (nothing is sent to the model then).
pub(crate) async fn prepare(
    attachments: &ChatAttachments,
    job: &str,
    choice: &ModelChoice,
) -> AppResult<PreparedFiles> {
    let owned = attachments.clone();
    let model_choice = choice.clone();
    let mut checked = tokio::task::spawn_blocking(move || check_all(&owned, &model_choice))
        .await
        .map_err(|error| AppError::Internal(format!("could not read the files: {error}")))?;
    apply_limits(&mut checked, 0);
    if let Some(failed) = checked.iter().find(|entry| entry.outcome.problem.is_some()) {
        let problem = failed.outcome.problem.unwrap_or(ChatFileProblem::Unreadable);
        return Err(refusal(&failed.outcome.name, problem, failed.outcome.model.as_deref()));
    }
    let mut prepared = PreparedFiles::default();
    let mut background_paths = Vec::new();
    for entry in checked {
        let note = ChatAttachmentNote {
            name: entry.outcome.name.clone(),
            kind: entry.outcome.kind.unwrap_or(ChatAttachmentKind::Document),
        };
        prepared.notes.push(note);
        if let Some(picture) = entry.picture {
            prepared.extras.pictures.push(data_url(picture.mime, &picture.bytes));
            continue;
        }
        let Some(path) = entry.path else { continue };
        match document_role(job, &path) {
            FileRole::Knowledge => {
                prepared.knowledge_names.push(entry.outcome.name);
                prepared.knowledge_paths.push(path);
            }
            _ => {
                prepared.background_names.push(entry.outcome.name);
                background_paths.push(path);
            }
        }
    }
    if background_paths.len() > MAX_CONTEXT_FILES {
        return Err(AppError::InvalidInput(format!(
            "at most {MAX_CONTEXT_FILES} files can be background for the builder: attach the others one message at a time"
        )));
    }
    if prepared.knowledge_paths.len() > MAX_KNOWLEDGE_FILES {
        return Err(AppError::InvalidInput(format!(
            "at most {MAX_KNOWLEDGE_FILES} files can go into the agent's knowledge"
        )));
    }
    if let Some(background) = context_files::background_note(&background_paths).await? {
        prepared.extras.notes.push(background);
    }
    Ok(prepared)
}

/// What a document is for: the agent's knowledge when the job or the name says the agent looks
/// things up in it, background for the conversation otherwise.
fn document_role(job: &str, path: &str) -> FileRole {
    let suggestion = file_roles::suggest(job, &[path.to_owned()]);
    match suggestion.first().and_then(|suggested| suggested.role) {
        Some(FileRole::Knowledge) => FileRole::Knowledge,
        _ => FileRole::Context,
    }
}

/// One sentence saying what each document was used for, added to the builder's reply so nothing
/// is decided silently. Empty when there were no documents.
pub(crate) fn used_as_sentence(prepared: &PreparedFiles, language: Language) -> String {
    let join = |names: &[String]| names.join(", ");
    let indonesian = language == Language::Indonesian;
    let mut parts = Vec::new();
    if !prepared.background_names.is_empty() {
        let names = join(&prepared.background_names);
        parts.push(if indonesian {
            format!("{names} saya pakai sebagai informasi tambahan untuk percakapan ini saja")
        } else {
            format!("I used {names} as background for this conversation only")
        });
    }
    if !prepared.knowledge_names.is_empty() {
        let names = join(&prepared.knowledge_names);
        parts.push(if indonesian {
            format!("{names} saya masukkan ke pengetahuan agent")
        } else {
            format!("I added {names} to the agent's knowledge")
        });
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("{}.", parts.join(". "))
}

/// What a chat revision with files works with.
pub struct ChatServices<'a> {
    pub db: &'a Database,
    pub credentials: &'a CredentialStore,
    pub knowledge: &'a Arc<KnowledgeService>,
    /// The app's data folder (project folders of built agents).
    pub data_dir: Option<&'a Path>,
}

/// [`super::revise_agent_from_chat`] for a request that came with files. Without files it is the same
/// call. Documents the request says the agent looks things up in get a knowledge base of their
/// own (indexing starts when the change used it; a change that did not removes it again), and
/// the reply names what each document was used for. A model that cannot look at pictures refuses
/// them before anything is sent.
///
/// # Errors
/// `InvalidInput` for a file that cannot be used; the errors of the revision otherwise.
pub async fn revise_from_chat(
    services: &ChatServices<'_>,
    agent_id: &str,
    instruction: &str,
    origin: super::RequestOrigin,
    attachments: &ChatAttachments,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
) -> AppResult<RevisionResult> {
    let ChatServices { db, credentials, knowledge, data_dir } = *services;
    if attachments.is_empty() {
        return super::revise_agent_from_chat(db, credentials, agent_id, instruction, origin, on_progress, data_dir)
            .await;
    }
    let instruction = instruction.trim();
    if instruction.is_empty() {
        return Err(AppError::InvalidInput("describe the change".into()));
    }
    let agent = db.get_agent(agent_id)?;
    let builder = super::resolve_builder_model(db, credentials)?;
    let prepared = prepare(attachments, &format!("{}\n{instruction}", agent.description), &builder.choice).await?;
    let base = knowledge_files::create_for_build(knowledge, &agent.description, &prepared.knowledge_paths)?;
    // The names of the files never reach the plugin search: only the typed message does, when it was typed.
    let extras = ChatExtras { knowledge_base: base.clone(), origin, ..prepared.extras.clone() };
    let language = super::language::of_change(instruction, &agent.description);
    let revision = async {
        let done = super::revise_agent_with_extras(db, &builder, agent_id, instruction, &extras, on_progress)
            .await
            .map_err(|error| super::offer_other_models(error, db, credentials, &builder.choice))?;
        let sentence = used_as_sentence(&prepared, language);
        let explanation = if sentence.is_empty() {
            done.explanation
        } else {
            format!("{} {sentence}", super::as_sentence(&done.explanation)).trim().to_owned()
        };
        Ok(RevisionResult { explanation, ..done })
    };
    let stoppable = super::stop::run_stoppable(agent_id, revision);
    let outcome =
        super::history::revise_with_chat_history_and_files(db, agent_id, instruction, &prepared.notes, stoppable).await;
    match (&outcome, &base) {
        (Ok(done), Some(base)) if done.agent.flow_yaml.contains(&base.id) => {
            knowledge_files::start_indexing(knowledge, base, &done.agent.name);
        }
        (_, Some(base)) => knowledge_files::discard(knowledge, base),
        _ => {}
    }
    outcome
}

#[cfg(test)]
mod tests;
