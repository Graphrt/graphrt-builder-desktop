//! The example kept with the agent: a folder the `graphrt` CLI can run as it is.
//!
//! ```text
//! <app data>/example-cases/<agent id>/example-1/
//!   case.yaml           what the input files and the example results are
//!   inputs/             the example input files (copies)
//!   expected/           the example results (copies)
//!   workflow.yaml       the agent's document, kept in step with the agent
//!   example.eval.yaml   the test: `graphrt eval example.eval.yaml`
//!   recording.jsonl     the calls of a run (`graphrt run --record`), when there is one
//!   README.md           the commands
//! ```
//!
//! Copies, not links: the person's files can move, and a test that needs them is worth nothing the
//! day they do.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::facts::Facts;
use super::suite::eval_suite;
use crate::error::{AppError, AppResult};
use crate::storage::models::Agent;

/// Folder, under the app data folder, of the examples kept with agents.
pub const EXAMPLES_DIR: &str = "example-cases";
const README: &str = include_str!("readme.md");
/// Biggest file kept as part of an example.
const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;

/// What `case.yaml` holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseFile {
    pub agent: String,
    pub inputs: Vec<String>,
    pub expected: Vec<String>,
}

/// An example kept on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedCase {
    pub folder: PathBuf,
    pub id: String,
    /// Paths of the input copies, in the order the person gave them.
    pub inputs: Vec<PathBuf>,
    /// Paths of the example result copies.
    pub expected: Vec<PathBuf>,
}

fn invalid(error: impl std::fmt::Display) -> AppError {
    AppError::InvalidInput(format!("could not keep the example: {error}"))
}

fn plain(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A file name that is safe as a name in the folder: the last part, no path separators.
fn file_name_of(path: &str, taken: &[String]) -> String {
    let name =
        Path::new(path).file_name().map_or_else(|| "file".to_owned(), |name| name.to_string_lossy().into_owned());
    let name: String = name.chars().map(|c| if c.is_control() || c == '/' || c == '\\' { '_' } else { c }).collect();
    if !taken.contains(&name) {
        return name;
    }
    (2..).map(|n| format!("{n}-{name}")).find(|candidate| !taken.contains(candidate)).unwrap_or(name)
}

fn copy_into(folder: &Path, files: &[String]) -> AppResult<Vec<PathBuf>> {
    std::fs::create_dir_all(folder).map_err(invalid)?;
    let mut names: Vec<String> = Vec::new();
    let mut copies = Vec::new();
    for source in files {
        let source = Path::new(source.trim());
        let size = std::fs::metadata(source).map_err(invalid)?.len();
        if size > MAX_FILE_BYTES {
            return Err(AppError::InvalidInput(format!(
                "{} is larger than {} MB, too big to keep as an example",
                source.display(),
                MAX_FILE_BYTES / (1024 * 1024)
            )));
        }
        let name = file_name_of(&source.to_string_lossy(), &names);
        let target = folder.join(&name);
        std::fs::copy(source, &target).map_err(invalid)?;
        names.push(name);
        copies.push(target);
    }
    Ok(copies)
}

/// Keeps the example of `agent`: copies of its input files and example results, and the files
/// the CLI needs to run it. Replaces an earlier `example-1`.
///
/// `file_inputs` are the names of the start inputs that take a file, in the order the input files
/// are given.
///
/// # Errors
/// `InvalidInput` when a file cannot be read or copied.
pub fn save(
    data_dir: &Path,
    agent: &Agent,
    input_files: &[String],
    expected_files: &[String],
    file_inputs: &[String],
    expected: &[Facts],
) -> AppResult<SavedCase> {
    if !plain(&agent.id) {
        return Err(invalid("the agent has no usable id"));
    }
    let id = "example-1".to_owned();
    let folder = data_dir.join(EXAMPLES_DIR).join(&agent.id).join(&id);
    // Only what this module wrote is replaced; the recording stays (it is the person's evidence).
    for part in ["inputs", "expected"] {
        let _ = std::fs::remove_dir_all(folder.join(part));
    }
    let inputs = copy_into(&folder.join("inputs"), input_files)?;
    let expected_copies = copy_into(&folder.join("expected"), expected_files)?;
    let names = |paths: &[PathBuf]| -> Vec<String> {
        paths.iter().filter_map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned())).collect()
    };
    let case = CaseFile { agent: agent.name.clone(), inputs: names(&inputs), expected: names(&expected_copies) };
    let text = serde_saphyr::to_string(&case).map_err(invalid)?;
    std::fs::write(folder.join("case.yaml"), text).map_err(invalid)?;
    std::fs::write(folder.join("README.md"), README.replace("{agent}", &agent.name)).map_err(invalid)?;
    let saved = SavedCase { folder, id, inputs, expected: expected_copies };
    write_workflow(&saved, agent, file_inputs, expected)?;
    Ok(saved)
}

/// Writes `workflow.yaml` and `example.eval.yaml` again, after the agent changed.
///
/// # Errors
/// `InvalidInput` when a file cannot be written.
pub fn write_workflow(saved: &SavedCase, agent: &Agent, file_inputs: &[String], expected: &[Facts]) -> AppResult<()> {
    std::fs::write(saved.folder.join("workflow.yaml"), &agent.flow_yaml).map_err(invalid)?;
    let vars: Vec<(String, String)> = file_inputs
        .iter()
        .zip(&saved.inputs)
        .filter_map(|(name, path)| Some((name.clone(), format!("inputs/{}", path.file_name()?.to_string_lossy()))))
        .collect();
    let suite = eval_suite(&agent.name, &saved.id, "workflow.yaml", &vars, expected);
    let text = serde_saphyr::to_string(&suite).map_err(invalid)?;
    std::fs::write(saved.folder.join("example.eval.yaml"), text).map_err(invalid)
}

/// The example of an agent, when it has one (the tests read it back; the CLI reads the folder).
#[cfg(test)]
pub fn load(data_dir: &Path, agent_id: &str) -> Option<SavedCase> {
    if !plain(agent_id) {
        return None;
    }
    let folder = data_dir.join(EXAMPLES_DIR).join(agent_id).join("example-1");
    let list = |part: &str| -> Vec<PathBuf> {
        let Ok(text) = std::fs::read_to_string(folder.join("case.yaml")) else { return Vec::new() };
        let Ok(case) = serde_saphyr::from_str::<CaseFile>(&text) else { return Vec::new() };
        let names = if part == "inputs" { case.inputs } else { case.expected };
        names.into_iter().map(|name| folder.join(part).join(name)).collect()
    };
    let (inputs, expected) = (list("inputs"), list("expected"));
    (!expected.is_empty()).then_some(SavedCase { folder, id: "example-1".to_owned(), inputs, expected })
}

/// Removes the examples of a deleted agent.
///
/// # Errors
/// The disk error when the folder cannot be removed.
pub fn forget(data_dir: &Path, agent_id: &str) -> std::io::Result<()> {
    if !plain(agent_id) {
        return Ok(());
    }
    match std::fs::remove_dir_all(data_dir.join(EXAMPLES_DIR).join(agent_id)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
