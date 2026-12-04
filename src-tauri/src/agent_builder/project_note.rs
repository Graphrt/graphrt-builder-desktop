//! The sentence of the builder's first reply that says an agent was made with files: the long
//! SQL and instructions are in a project folder the person can read in the Source tab.

use super::language::Language;

/// Most file names listed in the sentence.
const MAX_NAMED: usize = 4;

/// "I kept the long SQL and instructions in files...", in the job's language.
pub(super) fn files_note(files: &[String], language: Language) -> String {
    let mut shown: Vec<&str> = files.iter().take(MAX_NAMED).map(String::as_str).collect();
    shown.sort_unstable();
    let more = files.len().saturating_sub(MAX_NAMED);
    let list = shown.join(", ");
    match language {
        Language::Indonesian => {
            let rest = if more > 0 { format!(" dan {more} lainnya") } else { String::new() };
            format!(
                "SQL dan instruksi yang panjang saya simpan di berkas terpisah supaya bisa kamu ubah tanpa menyentuh \
                 langkah-langkahnya: {list}{rest}. Buka tab Sumber untuk membacanya."
            )
        }
        Language::English | Language::Unknown => {
            let rest = if more > 0 { format!(" and {more} more") } else { String::new() };
            format!(
                "I kept the long SQL and instructions in separate files so you can change them without touching the \
                 steps: {list}{rest}. Open the Source tab to read them."
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(count: usize) -> Vec<String> {
        (0..count).map(|number| format!("metrics/q{number}.sql")).collect()
    }

    #[test]
    fn the_sentence_names_the_files_in_the_jobs_language() {
        let english = files_note(&names(2), Language::English);
        assert!(english.contains("metrics/q0.sql, metrics/q1.sql."), "{english}");
        assert!(english.contains("Source tab"));
        assert!(files_note(&names(2), Language::Indonesian).contains("Buka tab Sumber"));
        assert!(files_note(&names(2), Language::Unknown).starts_with("I kept"));
    }

    #[test]
    fn a_long_list_is_cut() {
        let note = files_note(&names(7), Language::English);
        assert!(note.contains("and 3 more"), "{note}");
        assert!(!note.contains("q4.sql"));
    }
}
