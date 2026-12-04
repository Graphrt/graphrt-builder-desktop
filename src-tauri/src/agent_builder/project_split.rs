//! "Split it into files" and "put it back in one document", typed in the chat of an agent.
//!
//! An agent made before the builder kept files is one document; the person can ask for its long
//! SQL and instructions to be moved into files (a project folder, as a new build would make) and
//! can ask to go back. Neither calls a model, neither changes the document (so neither adds a
//! version: there is nothing to undo, saying so again goes back), and nothing happens by itself:
//! only these words start it.

use std::path::Path;

use super::language::Language;
use super::{answered, edit_lock};
use crate::error::AppResult;
use crate::projects::built::{self, ChangedFile, Conversion, FileChange};
use crate::storage::Database;

/// What the person asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    SplitIntoFiles,
    BackToOneDocument,
}

/// Longest message that counts as one of these requests: a long message that happens to mention
/// files is a change to the agent, for the model.
const MAX_WORDS: usize = 14;

fn words_of(message: &str) -> Vec<String> {
    message
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn request_in(message: &str) -> Option<Request> {
    let words = words_of(message);
    if words.is_empty() || words.len() > MAX_WORDS {
        return None;
    }
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    let lowered = message.to_lowercase();
    let one_document = lowered.contains("one document")
        || lowered.contains("single document")
        || lowered.contains("satu dokumen")
        || lowered.contains("1 dokumen");
    if one_document
        && has(&["back", "merge", "combine", "kembalikan", "gabung", "gabungkan", "satukan", "jadikan", "make", "put"])
    {
        return Some(Request::BackToOneDocument);
    }
    let split = has(&["split", "separate", "pecah", "pisah", "pisahkan", "pindahkan", "keluarkan"]);
    let target = has(&["berkas", "file", "files", "folder"]);
    (split && target).then_some(Request::SplitIntoFiles)
}

fn english(language: Language) -> bool {
    language != Language::Indonesian
}

/// Handles the message when it is one of the two requests: `None` for any other message (and when
/// the app has no data folder to keep projects in).
///
/// # Errors
/// Storage and disk errors.
pub(super) fn handle(
    db: &Database,
    data_dir: Option<&Path>,
    agent_id: &str,
    instruction: &str,
) -> AppResult<Option<super::RevisionResult>> {
    let (Some(data_dir), Some(request)) = (data_dir, request_in(instruction)) else { return Ok(None) };
    let _guard = edit_lock::begin_builder_edit(agent_id);
    let agent = db.get_agent(agent_id)?;
    let language = super::language::detect(instruction);
    let en = english(language);
    let say = |english_text: String, indonesian_text: String| if en { english_text } else { indonesian_text };
    let result = match request {
        Request::SplitIntoFiles => match built::convert(db, data_dir, &agent)? {
            Conversion::Split(files) => {
                let listed: Vec<ChangedFile> =
                    files.iter().map(|path| ChangedFile { path: path.clone(), change: FileChange::Added }).collect();
                let names = super::project_note::files_note(&files, language);
                let text = say(
                    format!("Done. {names} The steps themselves did not change. To go back, say \"put it back in one document\"."),
                    format!("Sudah. {names} Langkah-langkahnya sendiri tidak berubah. Untuk kembali, tulis \"jadikan satu dokumen lagi\"."),
                );
                let mut result = answered(agent, text, language);
                result.changed_files = listed;
                result
            }
            Conversion::NothingToSplit => answered(
                agent,
                say(
                    "Nothing in this agent is long enough to be worth a file (SQL over 6 lines, or instructions over 300 characters), so it stays one document."
                        .to_owned(),
                    "Tidak ada SQL atau instruksi yang cukup panjang untuk dijadikan berkas (SQL lebih dari 6 baris, atau instruksi lebih dari 300 karakter), jadi agent ini tetap satu dokumen."
                        .to_owned(),
                ),
                language,
            ),
            Conversion::AlreadyAProject => answered(
                agent,
                say(
                    "This agent already has its files: open the Source tab.".to_owned(),
                    "Agent ini sudah punya berkas: buka tab Sumber.".to_owned(),
                ),
                language,
            ),
        },
        Request::BackToOneDocument => {
            let text = if built::detach(db, data_dir, agent_id)? {
                say(
                    "Done. The agent is one document again and its project folder is removed. The steps did not change."
                        .to_owned(),
                    "Sudah. Agent ini satu dokumen lagi dan folder project-nya dihapus. Langkah-langkahnya tidak berubah."
                        .to_owned(),
                )
            } else {
                say(
                    "This agent is one document already (or its files are an imported folder, which stays yours)."
                        .to_owned(),
                    "Agent ini sudah satu dokumen (atau berkasnya dari folder yang kamu import, yang tetap milikmu)."
                        .to_owned(),
                )
            };
            answered(agent, text, language)
        }
    };
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_short_messages_that_say_split_and_files_are_a_request() {
        for yes in [
            "split it into files",
            "Pecah jadi berkas",
            "pecah jadi berkas dong",
            "pisahkan SQL dan instruksi ke berkas",
            "please separate the SQL and the instructions into files",
            "pindahkan sql ke file",
        ] {
            assert_eq!(request_in(yes), Some(Request::SplitIntoFiles), "{yes}");
        }
        for yes in ["put it back in one document", "jadikan satu dokumen lagi", "gabungkan jadi satu dokumen"] {
            assert_eq!(request_in(yes), Some(Request::BackToOneDocument), "{yes}");
        }
        for no in [
            "save the report to a file",
            "split the report per country",
            "add Vietnam to the countries",
            "Tulis laporan ke file excel",
            "split the SQL into files and also add Vietnam to the list of countries and change the schedule to nine in the morning please",
            "",
        ] {
            assert_eq!(request_in(no), None, "{no}");
        }
    }
}
