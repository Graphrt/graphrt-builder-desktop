//! What each file the person attached is for.
//!
//! A person can drop more than the example of a report: a CV, a proposal template, a price list,
//! a PDF of the policy. The builder gives every file one of three roles:
//!
//! - `Example`: the file shows the shape of the job's input (an Excel summary, a CSV, last month's
//!   deck). Only its structure is read (`file_structure`).
//! - `Context`: background for building the agent only (a CV the agent writes in the style of,
//!   a proposal template). A shortened text with personal details masked goes to the model
//!   (`context_files`); the running agent never sees the file.
//! - `Knowledge`: a document the running agent looks things up in. It is indexed into a
//!   knowledge base of the agent (the retrieval path of `knowledge`), never put in a prompt.
//!
//! [`suggest`] decides from the file's type, its name and the job's words, with no model call.
//! It answers `None` when those do not settle it (a spreadsheet that may be an example or a price
//! list, a PDF that may be a template or a policy), and the screen asks the person instead of
//! guessing. [`check_chosen`] is the backend's own check of the roles the screen sends.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Most files of each role one build takes.
pub(crate) const MAX_CONTEXT_FILES: usize = 6;
pub(crate) const MAX_KNOWLEDGE_FILES: usize = 10;

/// What a file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    Example,
    Context,
    Knowledge,
    /// The result the person wants for the example input: the builder checks what the agent makes
    /// against it (`example_pairs`). Only chosen, or suggested by the file's name.
    Expected,
}

/// Why the app picked a role (the screen words it in the person's language), or why it asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleReason {
    /// The only role this type of file can have.
    OnlyRole,
    /// A spreadsheet or deck with nothing saying otherwise: the usual example of an input.
    UsualExample,
    /// The job is about reading or reporting on tables.
    JobSaysExample,
    /// The job is about answering from documents.
    JobSaysKnowledge,
    /// The job uses the file as a model to write from.
    JobSaysContext,
    /// The file's name says it is a reference document (price list, FAQ, policy).
    NameSaysKnowledge,
    /// The file's name says it is a model to write from (CV, template, proposal).
    NameSaysContext,
    /// The file's name says it is the result the person wants ("expected", "hasil").
    NameSaysExpected,
    /// The job's words point both ways.
    Conflicting,
    /// Nothing settles it.
    Unclear,
}

/// The app's answer for one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRoleSuggestion {
    pub path: String,
    pub name: String,
    /// `None` when the person has to choose.
    pub role: Option<FileRole>,
    pub reason: RoleReason,
    /// The roles this file may have, the suggested one first.
    pub allowed: Vec<FileRole>,
}

const TABULAR: &[&str] = &["xlsx", "xlsm", "xls", "csv", "tsv", "pptx"];
const DOCUMENTS: &[&str] =
    &["pdf", "docx", "md", "markdown", "txt", "text", "html", "htm", "json", "yaml", "yml", "xml"];
/// Text files that are only background (a table schema is not something an agent looks things up in).
const BACKGROUND_TEXT: &[&str] = &["sql"];
/// Spreadsheets the knowledge index reads (`xlsm` and `xls` it does not).
const KNOWLEDGE_TABULAR: &[&str] = &["xlsx", "csv", "tsv", "pptx"];

const KNOWLEDGE_WORDS: &[&str] = &[
    "knowledge",
    "pengetahuan",
    "faq",
    "tanya jawab",
    "jawab",
    "menjawab",
    "answer",
    "customer question",
    "pertanyaan",
    "support",
    "helpdesk",
    "chatbot",
    "lookup",
    "look up",
    "cari di",
    "search the",
    "berdasarkan dokumen",
    "based on the document",
    "based on our",
    "policy",
    "kebijakan",
    "refer to",
    "rujuk",
    "retriev",
    "quote",
    "kutip",
];
const CONTEXT_WORDS: &[&str] = &[
    "template",
    "templat",
    "style",
    "gaya",
    "nada",
    "tone",
    "background",
    "latar",
    "referensi",
    "reference",
    "acuan",
    "cv",
    "resume",
    "proposal",
    "brief",
    "konteks",
    "context",
    "mirip",
    "similar to",
];
const EXAMPLE_WORDS: &[&str] = &[
    "report",
    "laporan",
    "summar",
    "ringkas",
    "rekap",
    "monthly",
    "bulanan",
    "analy",
    "analis",
    "every month",
    "setiap bulan",
    "dashboard",
    "column",
    "kolom",
    "sheet",
    "worksheet",
    "spreadsheet",
    "convert",
    "ubah",
    "merge",
    "gabung",
    "reconcil",
    "rekonsiliasi",
    "deck",
    "slide",
    "presentation",
    "presentasi",
];
const KNOWLEDGE_NAMES: &[&str] = &[
    "faq",
    "harga",
    "price",
    "prices",
    "pricelist",
    "pricing",
    "tarif",
    "katalog",
    "catalog",
    "catalogue",
    "menu",
    "policy",
    "policies",
    "kebijakan",
    "manual",
    "panduan",
    "guide",
    "sop",
    "handbook",
    "terms",
    "syarat",
];
const EXPECTED_NAMES: &[&str] = &["expected", "hasil", "result", "results", "output", "target", "final", "diharapkan"];
const CONTEXT_NAMES: &[&str] = &["cv", "resume", "template", "templat", "proposal", "brief", "profile", "profil"];

fn tokens(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A word of `words` is in `text`: a phrase as written, a single word as the start of a word of the text
/// (`analy` finds "analyze" and "analysis").
fn says(text: &str, words: &[&str]) -> bool {
    let lowered = text.to_lowercase();
    let text_tokens = tokens(text);
    words.iter().any(|word| {
        if word.contains(' ') {
            lowered.contains(word)
        } else {
            text_tokens.iter().any(|token| token.starts_with(word))
        }
    })
}

/// A word of the file's name equals one of `words` (names are matched whole: `cv` must not find `csv`).
fn name_says(path: &str, words: &[&str]) -> bool {
    let stem = Path::new(path).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    tokens(&stem).iter().any(|token| words.contains(&token.as_str()))
}

fn extension_of(path: &str) -> String {
    Path::new(path).extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// The roles a file of this type may have; empty for a type the builder cannot use.
pub(crate) fn allowed_roles(path: &str) -> Vec<FileRole> {
    let extension = extension_of(path);
    let extension = extension.as_str();
    let mut roles = Vec::new();
    if TABULAR.contains(&extension) || extension == "parquet" {
        roles.push(FileRole::Example);
    }
    if matches!(extension, "pdf" | "docx" | "md" | "markdown" | "txt" | "text" | "pptx")
        || DOCUMENTS.contains(&extension)
        || BACKGROUND_TEXT.contains(&extension)
    {
        roles.push(FileRole::Context);
    }
    if KNOWLEDGE_TABULAR.contains(&extension) || DOCUMENTS.contains(&extension) {
        roles.push(FileRole::Knowledge);
    }
    // The result of an example may be any file the agent could make: a table, a document, a deck, JSON.
    if TABULAR.contains(&extension) && extension != "xls" && extension != "xlsm"
        || matches!(extension, "json" | "pdf" | "docx" | "md" | "markdown" | "txt" | "text")
    {
        roles.push(FileRole::Expected);
    }
    roles
}

fn decided(path: &str, role: Option<FileRole>, reason: RoleReason) -> FileRoleSuggestion {
    let mut allowed = allowed_roles(path);
    if let Some(role) = role {
        allowed.sort_by_key(|candidate| *candidate != role);
    }
    let name =
        Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_owned());
    FileRoleSuggestion { path: path.to_owned(), name, role, reason, allowed }
}

/// The role of each file, from its type, its name and the job's words.
pub fn suggest(description: &str, paths: &[String]) -> Vec<FileRoleSuggestion> {
    paths.iter().map(|path| suggest_one(description, path)).collect()
}

fn suggest_one(description: &str, path: &str) -> FileRoleSuggestion {
    let allowed = allowed_roles(path);
    // A type the builder cannot use has no role to suggest.
    if allowed.is_empty() {
        return decided(path, None, RoleReason::Unclear);
    }
    // A type with one role (a Parquet file) is not a question.
    if allowed.len() == 1 {
        return decided(path, allowed.first().copied(), RoleReason::OnlyRole);
    }
    // A file named like a result ("expected.csv", "hasil.xlsx") is the example of the result.
    if allowed.contains(&FileRole::Expected) && name_says(path, EXPECTED_NAMES) {
        return decided(path, Some(FileRole::Expected), RoleReason::NameSaysExpected);
    }
    let job_knowledge = says(description, KNOWLEDGE_WORDS);
    let job_context = says(description, CONTEXT_WORDS);
    let job_example = says(description, EXAMPLE_WORDS);
    let name_knowledge = name_says(path, KNOWLEDGE_NAMES);
    let name_context = name_says(path, CONTEXT_NAMES);
    let is_document = DOCUMENTS.contains(&extension_of(path).as_str());
    if is_document {
        let knowledge = job_knowledge || name_knowledge;
        let context = job_context || name_context;
        return match (knowledge, context) {
            (true, false) => {
                let reason = if job_knowledge { RoleReason::JobSaysKnowledge } else { RoleReason::NameSaysKnowledge };
                decided(path, Some(FileRole::Knowledge), reason)
            }
            (false, true) => {
                let reason = if job_context { RoleReason::JobSaysContext } else { RoleReason::NameSaysContext };
                decided(path, Some(FileRole::Context), reason)
            }
            (true, true) => decided(path, None, RoleReason::Conflicting),
            (false, false) => decided(path, None, RoleReason::Unclear),
        };
    }
    // A spreadsheet or a deck is an example of the input unless the job says it is looked things up in.
    match (job_knowledge, job_example) {
        (true, true) => decided(path, None, RoleReason::Conflicting),
        (true, false) => decided(path, Some(FileRole::Knowledge), RoleReason::JobSaysKnowledge),
        (false, true) => decided(path, Some(FileRole::Example), RoleReason::JobSaysExample),
        (false, false) if name_knowledge => decided(path, None, RoleReason::NameSaysKnowledge),
        (false, false) => decided(path, Some(FileRole::Example), RoleReason::UsualExample),
    }
}

/// The files of each role, as the screen sends them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ChosenFiles<'a> {
    pub example: &'a [String],
    pub context: &'a [String],
    pub knowledge: &'a [String],
    pub expected: &'a [String],
}

/// Checks the roles the screen chose: each file's type may have its role, and each role is under its limit.
///
/// # Errors
/// `InvalidInput` naming the file or the limit.
pub(crate) fn check_chosen(chosen: &ChosenFiles<'_>) -> AppResult<()> {
    let groups = [
        (FileRole::Example, chosen.example),
        (FileRole::Context, chosen.context),
        (FileRole::Knowledge, chosen.knowledge),
        (FileRole::Expected, chosen.expected),
    ];
    let mut seen: Vec<&String> = Vec::new();
    for (role, paths) in groups {
        for path in paths {
            if !allowed_roles(path).contains(&role) {
                let name =
                    Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(AppError::InvalidInput(format!(
                    "{name} cannot be used as {role:?}: choose another use for it"
                )));
            }
            if seen.contains(&path) {
                return Err(AppError::InvalidInput(format!("{path} was given two uses: choose one")));
            }
            seen.push(path);
        }
    }
    if chosen.context.len() > MAX_CONTEXT_FILES {
        return Err(AppError::InvalidInput(format!(
            "at most {MAX_CONTEXT_FILES} files can be background for the builder"
        )));
    }
    if chosen.knowledge.len() > MAX_KNOWLEDGE_FILES {
        return Err(AppError::InvalidInput(format!(
            "at most {MAX_KNOWLEDGE_FILES} files can go into the agent's knowledge"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
