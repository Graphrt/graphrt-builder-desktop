//! The sentence of the builder's first reply that says an agent was made with files: the long
//! SQL and instructions are in a project folder the person can read in the Source tab.

use super::language::Language;
use crate::projects::built::{ChangedFile, FileChange};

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

/// The sentences this module adds to a reply (the files made, the files changed), taken out: the
/// model reads earlier replies as chat context and must see the same chat whether or not the agent
/// has a project folder.
pub(super) fn without_file_sentences(reply: &str) -> String {
    let mut text = reply.to_owned();
    // (start of the sentence, last words that end it)
    for (start, end) in [
        ("I kept the long SQL and instructions", "Open the Source tab to read them."),
        ("SQL dan instruksi yang panjang saya simpan", "Buka tab Sumber untuk membacanya."),
        ("This change is saved in the app only", "files in that folder."),
        ("Perubahan ini hanya tersimpan di aplikasi", "berkas di folder itu."),
    ] {
        if let Some(from) = text.find(start) {
            if let Some(to) = text[from..].find(end) {
                text.replace_range(from..from + to + end.len(), "");
            }
        }
    }
    for start in ["Files changed: ", "Berkas yang berubah: "] {
        if let Some(from) = text.find(start) {
            // The list ends with `).` or `more.` / `lainnya.`
            let rest = &text[from..];
            let to = [").", " more.", " lainnya."]
                .iter()
                .filter_map(|end| rest.find(end).map(|at| at + end.len()))
                .min()
                .unwrap_or(rest.len());
            text.replace_range(from..from + to, "");
        }
    }
    text.trim().to_owned()
}

fn change_word(change: FileChange, language: Language) -> &'static str {
    match (change, language == Language::Indonesian) {
        (FileChange::Added, false) => "added",
        (FileChange::Changed, false) => "changed",
        (FileChange::Removed, false) => "removed",
        (FileChange::Added, true) => "ditambah",
        (FileChange::Changed, true) => "diubah",
        (FileChange::Removed, true) => "dihapus",
    }
}

/// "Files: metrics/a.sql (changed), ..." for the summary of a version.
pub(super) fn files_summary(files: &[ChangedFile]) -> String {
    let listed: Vec<String> = files
        .iter()
        .take(MAX_NAMED)
        .map(|file| format!("{} ({})", file.path, change_word(file.change, Language::English)))
        .collect();
    let more = files.len().saturating_sub(MAX_NAMED);
    let rest = if more > 0 { format!(" and {more} more") } else { String::new() };
    format!("Files: {}{rest}", listed.join(", "))
}

/// What a change did to the files, as a sentence of the reply.
pub(super) fn changed_files_sentence(files: &[ChangedFile], language: Language) -> String {
    let listed: Vec<String> = files
        .iter()
        .take(MAX_NAMED)
        .map(|file| format!("{} ({})", file.path, change_word(file.change, language)))
        .collect();
    let more = files.len().saturating_sub(MAX_NAMED);
    match language {
        Language::Indonesian => {
            let rest = if more > 0 { format!(" dan {more} lainnya") } else { String::new() };
            format!("Berkas yang berubah: {}{rest}.", listed.join(", "))
        }
        Language::English | Language::Unknown => {
            let rest = if more > 0 { format!(" and {more} more") } else { String::new() };
            format!("Files changed: {}{rest}.", listed.join(", "))
        }
    }
}

/// A change to an imported project stays in the app until the person lets the builder change the
/// folder's files.
pub(super) fn app_only_note(language: Language) -> String {
    match language {
        Language::Indonesian => "Perubahan ini hanya tersimpan di aplikasi; folder project kamu tidak diubah. Centang \
                                 izin di halaman agent ini kalau builder boleh mengubah berkas di folder itu."
            .to_owned(),
        Language::English | Language::Unknown => "This change is saved in the app only; your project folder is not \
                                                   changed. Tick the permission on this agent's page if the builder may \
                                                   change the files in that folder."
            .to_owned(),
    }
}

/// Part of [`app_only_note`] in either language, to see that it was said already.
pub(super) fn said_app_only(reply: &str) -> bool {
    reply.contains("project folder is not changed") || reply.contains("folder project kamu tidak diubah")
}

/// The folder was edited while the change was made: it was left as the person had it.
pub(super) fn conflict_note(language: Language) -> String {
    match language {
        Language::Indonesian => "Berkas di folder project diubah selagi saya bekerja, jadi folder itu tidak saya timpa. \
                                 Perubahan saya tersimpan sebagai versi baru, dan berkas yang kamu ubah akan dibaca \
                                 sebagai versi berikutnya saat agent dijalankan. Cek tab Sumber, lalu minta lagi \
                                 kalau ada yang hilang."
            .to_owned(),
        Language::English | Language::Unknown => "Files in the project folder were changed while I worked, so I did not \
                                                   overwrite them. My change is saved as a new version, and the files you \
                                                   changed are read as the next version when the agent runs. Check the \
                                                   Source tab and ask again if something is missing."
            .to_owned(),
    }
}

/// The agent's files are too large to send to the model in one go.
pub(super) fn too_large_note(folder: &std::path::Path, kilobytes: usize, language: Language) -> String {
    let limit = crate::projects::built::MAX_CHAT_DOCUMENT_BYTES / 1024;
    let folder = folder.display();
    match language {
        Language::Indonesian => format!(
            "Berkas agent ini ({kilobytes} KB) lebih besar dari yang bisa saya baca sekaligus (batasnya {limit} KB), \
             jadi saya tidak mengubahnya lewat chat. Ubah langsung berkas yang kamu maksud di folder project, \
             {folder}. Perubahannya dibaca saat agent dijalankan."
        ),
        Language::English | Language::Unknown => format!(
            "This agent's files ({kilobytes} KB) are larger than I can read in one go (the limit is {limit} KB), so I \
             did not change them through the chat. Change the file you mean directly in the project folder, \
             {folder}. The change is read when the agent runs."
        ),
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

    fn changed(path: &str, change: FileChange) -> ChangedFile {
        ChangedFile { path: path.to_owned(), change }
    }

    #[test]
    fn the_files_a_change_touched_are_named() {
        let files = [changed("metrics/a.sql", FileChange::Changed), changed("rules/b.md", FileChange::Added)];
        assert_eq!(files_summary(&files), "Files: metrics/a.sql (changed), rules/b.md (added)");
        assert_eq!(
            changed_files_sentence(&files, Language::English),
            "Files changed: metrics/a.sql (changed), rules/b.md (added)."
        );
        assert!(changed_files_sentence(&files, Language::Indonesian)
            .starts_with("Berkas yang berubah: metrics/a.sql (diubah)"));
        let many: Vec<ChangedFile> =
            (0..6).map(|n| changed(&format!("metrics/q{n}.sql"), FileChange::Changed)).collect();
        assert!(changed_files_sentence(&many, Language::English).contains("and 2 more"));
    }

    #[test]
    fn the_app_only_note_is_said_once_and_kept_out_of_the_chat_context() {
        let english = app_only_note(Language::English);
        assert!(said_app_only(&english) && said_app_only(&app_only_note(Language::Indonesian)));
        assert!(!said_app_only("I changed the query."));
        assert_eq!(without_file_sentences(&format!("Done. {english}")), "Done.");
        assert_eq!(without_file_sentences(&format!("Siap. {}", app_only_note(Language::Indonesian))), "Siap.");
    }

    #[test]
    fn the_notes_say_what_to_do() {
        assert!(conflict_note(Language::English).contains("did not overwrite"));
        assert!(conflict_note(Language::Indonesian).contains("tidak saya timpa"));
        let too_large = too_large_note(std::path::Path::new("/data/projects/built/a1"), 300, Language::English);
        assert!(too_large.contains("300 KB") && too_large.contains("limit is 120 KB") && too_large.contains("a1"));
        assert!(too_large_note(std::path::Path::new("/x"), 300, Language::Indonesian).contains("batasnya 120 KB"));
    }

    #[test]
    fn the_sentences_this_module_adds_can_be_taken_out_of_a_reply() {
        let files = [changed("metrics/a.sql", FileChange::Changed), changed("rules/b.md", FileChange::Added)];
        let made = files_note(&names(2), Language::English);
        let reply =
            format!("It reads the file. {made} Anything else? {}", changed_files_sentence(&files, Language::English));
        assert_eq!(without_file_sentences(&reply), "It reads the file.  Anything else?");
        let indonesian = format!("Siap. {}", files_note(&names(2), Language::Indonesian));
        assert_eq!(without_file_sentences(&indonesian), "Siap.");
        assert_eq!(without_file_sentences("Nothing to take out."), "Nothing to take out.");
    }

    #[test]
    fn a_long_list_is_cut() {
        let note = files_note(&names(7), Language::English);
        assert!(note.contains("and 3 more"), "{note}");
        assert!(!note.contains("q4.sql"));
    }
}
