//! The rules every path of a project file passes, and how names are made.
//!
//! A path in the document comes from a model or from a person's folder, so it is never trusted:
//! no absolute path, no `..` that leaves the project, no hidden file, no drive letter, no
//! backslash. Names the app makes are plain ASCII (`metrics/by_country.sql`).

use std::collections::BTreeSet;

use super::{FileKind, RULES_DIR, SQL_DIR};

/// Longest project path.
const MAX_PATH_CHARS: usize = 200;
/// Longest part of a path.
const MAX_PART_CHARS: usize = 64;
/// Longest name the app makes from a step or query name.
const MAX_STEM_CHARS: usize = 48;

/// Why a path cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PathProblem {
    #[error("the path is empty")]
    Empty,
    #[error("the path is too long")]
    TooLong,
    #[error("it is an absolute path or names a drive")]
    Absolute,
    #[error("it goes outside the project folder")]
    Escapes,
    #[error("a path uses `/` between folders, with no backslash, control character or empty part")]
    BadCharacter,
    #[error("it names a hidden file or folder")]
    Hidden,
}

/// Names Windows keeps for devices; a file named so cannot be made there.
const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Checks one path that must stay inside the project (relative, `/`-separated).
///
/// # Errors
/// [`PathProblem`] naming the first rule it breaks.
pub fn check(path: &str) -> Result<(), PathProblem> {
    if path.is_empty() {
        return Err(PathProblem::Empty);
    }
    if path.chars().count() > MAX_PATH_CHARS {
        return Err(PathProblem::TooLong);
    }
    if path.starts_with('/') || path.starts_with('~') || path.contains(':') {
        return Err(PathProblem::Absolute);
    }
    if path.contains('\\') || path.chars().any(char::is_control) {
        return Err(PathProblem::BadCharacter);
    }
    for part in path.split('/') {
        match part {
            "" => return Err(PathProblem::BadCharacter),
            "." | ".." => return Err(PathProblem::Escapes),
            _ if part.starts_with('.') => return Err(PathProblem::Hidden),
            _ if part.chars().count() > MAX_PART_CHARS || part.ends_with(' ') => return Err(PathProblem::BadCharacter),
            _ => {}
        }
    }
    Ok(())
}

/// The project path `reference` names when read from `base` (a folder of the project, `""` for
/// the project folder). `..` may climb out of `base` but never out of the project.
///
/// # Errors
/// [`PathProblem`]: [`check`]'s rules for the reference, [`PathProblem::Escapes`] when it
/// climbs above the project folder.
pub fn resolve(base: &str, reference: &str) -> Result<String, PathProblem> {
    if reference.is_empty() {
        return Err(PathProblem::Empty);
    }
    if reference.starts_with('/') || reference.starts_with('~') || reference.contains(':') {
        return Err(PathProblem::Absolute);
    }
    if reference.contains('\\') || reference.chars().any(char::is_control) {
        return Err(PathProblem::BadCharacter);
    }
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for part in reference.split('/') {
        match part {
            "" => return Err(PathProblem::BadCharacter),
            "." => {}
            ".." => {
                parts.pop().ok_or(PathProblem::Escapes)?;
            }
            other => parts.push(other),
        }
    }
    let path = parts.join("/");
    check(&path)?;
    Ok(path)
}

/// Whether `path` is a valid name for a file of `kind`: in its folder, with its extension, and
/// a plain name. Used to trust a [`super::PathMap`] read back from storage.
pub fn is_name_for(kind: FileKind, path: &str) -> bool {
    let Some(rest) = path.strip_prefix(kind.dir()).and_then(|rest| rest.strip_prefix('/')) else { return false };
    let Some(stem) = rest.strip_suffix(&format!(".{}", kind.extension())) else { return false };
    check(path).is_ok() && !stem.is_empty() && stem.chars().all(is_name_char)
}

fn is_name_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
}

/// `text` as a file name: lowercase ASCII letters and digits, `_` between words, at most 48
/// characters, never empty, never a device name.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    let mut pending_gap = false;
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            if pending_gap && !out.is_empty() {
                out.push('_');
            }
            pending_gap = false;
            out.push(character.to_ascii_lowercase());
        } else if character == '-' && !out.is_empty() && !pending_gap {
            // A dash between words stays: `report-system` reads better than `report_system`.
            out.push('-');
        } else {
            pending_gap = true;
        }
    }
    let mut out: String = out.trim_matches(['_', '-']).chars().take(MAX_STEM_CHARS).collect();
    out = out.trim_end_matches(['_', '-']).to_owned();
    if out.is_empty() {
        out = "step".to_owned();
    }
    if RESERVED.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

/// A new path for a text of `kind`, not in `taken`: from `stem`, else from `fallback_stem`,
/// else numbered (`by_country_2.sql`).
pub fn fresh_path(kind: FileKind, stem: &str, fallback_stem: &str, taken: &BTreeSet<String>) -> String {
    let dir = match kind {
        FileKind::Sql => SQL_DIR,
        FileKind::Rule => RULES_DIR,
    };
    let make = |name: &str| format!("{dir}/{name}.{}", kind.extension());
    let first = slug(stem);
    if !taken.contains(&make(&first)) {
        return make(&first);
    }
    let second = slug(fallback_stem);
    if !taken.contains(&make(&second)) {
        return make(&second);
    }
    (2..)
        .map(|number| make(&format!("{first}_{number}")))
        .find(|path| !taken.contains(path))
        .unwrap_or_else(|| make(&first))
}
