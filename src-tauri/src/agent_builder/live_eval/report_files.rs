//! A check of the builder that says a file was not written, held against the folder the saved run wrote to.
//!
//! Item 378's rerun 8 (uc09): the check against the request said "no .xlsx file was written (the run wrote no file)" and the
//! report of the round repeated it; the folder of the saved run held four `.xlsx` files. The check runs the agent on its own
//! (a cheap model, a work folder of its own), so its verdict is about that run; the report must not say the agent wrote no file
//! when the saved run did. The harness prints what contradicts the check, and the report is written from that line.

use std::path::Path;

/// The files below `root` (relative paths), at most a few hundred.
pub(super) fn files_below(root: &Path) -> Vec<String> {
    fn walk(base: &Path, folder: &Path, found: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, found);
            } else if found.len() < 500 {
                if let Ok(relative) = path.strip_prefix(base) {
                    found.push(relative.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    let mut found = Vec::new();
    walk(root, root, &mut found);
    found.sort();
    found
}

/// The claims of `summary` that no file of `.ext` was written, which a file of `files` contradicts, one sentence each.
///
/// @example "✗ An Excel file ... (no .xlsx file was written (the run wrote no file))" with `reports/a.xlsx` is contradicted
pub(super) fn contradicted_file_claims(summary: &str, files: &[String]) -> Vec<String> {
    let mut contradicted = Vec::new();
    for line in summary.lines() {
        let Some(at) = line.find("no .") else { continue };
        let rest = &line[at + 4..];
        let extension: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if extension.is_empty() || !rest[extension.len()..].starts_with(" file was written") {
            continue;
        }
        let suffix = format!(".{}", extension.to_lowercase());
        let found: Vec<&String> = files.iter().filter(|file| file.to_lowercase().ends_with(&suffix)).collect();
        if !found.is_empty() {
            contradicted.push(format!(
                "the check says no {suffix} file was written, but the saved run wrote {} ({})",
                found.len(),
                found.iter().take(3).map(|file| file.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    contradicted
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMMARY: &str = "Check against your request: 7 of 14 items met.\n✗ An Excel workbook is written (no .xlsx file was written (the run wrote no file))\n✓ The run ends";

    #[test]
    fn a_file_of_the_saved_run_contradicts_the_claim_that_none_was_written() {
        let files = vec!["reports/a.xlsx".to_owned(), "reports/b.XLSX".to_owned(), "notes.txt".to_owned()];
        let found = contradicted_file_claims(SUMMARY, &files);
        assert_eq!(found.len(), 1);
        assert!(
            found[0].contains(".xlsx") && found[0].contains("wrote 2") && found[0].contains("reports/a.xlsx"),
            "{found:?}"
        );
    }

    #[test]
    fn a_claim_no_file_contradicts_is_left_alone() {
        assert!(contradicted_file_claims(SUMMARY, &["notes.txt".to_owned()]).is_empty());
        assert!(contradicted_file_claims(SUMMARY, &[]).is_empty());
        assert!(contradicted_file_claims("✓ all good", &["a.xlsx".to_owned()]).is_empty());
    }

    #[test]
    fn the_files_below_a_folder_are_listed_with_their_relative_paths() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("reports")).unwrap();
        std::fs::write(root.path().join("reports/a.xlsx"), b"x").unwrap();
        std::fs::write(root.path().join("b.txt"), b"x").unwrap();
        assert_eq!(files_below(root.path()), ["b.txt", "reports/a.xlsx"]);
    }
}
