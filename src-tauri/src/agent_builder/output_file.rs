//! A file the person asks for the agent to make.
//!
//! A fifth retest asked for "a deck, plus a summary file of the checks". The draft returned the
//! findings as run outputs (`raw_flags`, `checks_found`) and no file, and the reply did not say so.
//! The app cannot tell which format the person wants (CSV, Excel, a text), and a step that writes a
//! file needs a place to write it, so it does not invent one: when the request asks for a file and
//! the draft has no step that makes one, it says plainly what the agent gives instead and asks
//! for the format.

use regex::Regex;
use serde_json::Value as Json;

use super::language::Language;

/// Whether `request` asks the agent to make a file, apart from the files it reads: "plus a summary
/// file", "also a file with the findings", "save the findings to a CSV".
fn asks_for_a_file(request: &str) -> bool {
    static PLUS_FILE: std::sync::LazyLock<Option<Regex>> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:plus|serta|juga|beserta|also|along with|as well as)\s+(?:an?\s+|sebuah\s+)?((?:\w+\s+){0,2})(?:file|berkas|dokumen|document)\b",
        )
        .ok()
    });
    static SAVE_AS_FILE: std::sync::LazyLock<Option<Regex>> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:simpan|save|ekspor|export|tulis|write)\w*\s+(?:\w+\s+){0,3}(?:ke|as|sebagai|into|to)\s+(?:sebuah\s+|a\s+)?(?:file|berkas|csv|excel|pdf|xlsx)\b",
        )
        .ok()
    });
    // "plus the Excel file" is a file to read: what stands before "file" names what it holds.
    let plus_file = PLUS_FILE.as_ref().is_some_and(|pattern| {
        pattern.captures_iter(request).any(|found| {
            let between = found[1].to_lowercase();
            !INPUT_WORDS.iter().any(|word| between.split_whitespace().any(|spoken| spoken == *word))
        })
    });
    plus_file || SAVE_AS_FILE.as_ref().is_some_and(|pattern| pattern.is_match(request))
}

/// Words that make "plus ... file" a file the agent reads.
const INPUT_WORDS: &[&str] =
    &["excel", "csv", "raw", "transactions", "transaksi", "data", "input", "source", "sumber", "mentah"];

/// Whether a step of the document makes a file: the local-files writer, or an agent step with the
/// file or document tools.
fn makes_a_file(flow_yaml: &str) -> bool {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return false };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return false };
    nodes.iter().any(|node| match node.get("type").and_then(Json::as_str) {
        Some("local-files.write_file") => true,
        Some("agent") => node
            .get("tools")
            .map(|tools| tools.to_string())
            .is_some_and(|tools| tools.contains("documents/") || tools.contains("files/")),
        _ => false,
    })
}

/// Whether a question already asks about the file the person wanted (its format or where it goes).
pub(super) fn asks_about_the_file(question: &str) -> bool {
    let lowered = question.to_lowercase();
    let names_file = ["file", "berkas", "dokumen", "document"].iter().any(|word| lowered.contains(word));
    names_file && ["excel", "pdf", "csv", "format", "folder"].iter().any(|word| lowered.contains(word))
}

/// The question to add to the reply: the request asks for a file and nothing in the draft makes one.
pub(super) fn question(request: &str, flow_yaml: &str, language: Language) -> Option<String> {
    if !asks_for_a_file(request) || makes_a_file(flow_yaml) {
        return None;
    }
    Some(match language {
        Language::Indonesian => "Anda minta sebuah file hasil, tapi agent ini belum membuat berkas: temuannya hanya muncul \
                                 di hasil run. Mau dibuat dalam format apa (CSV, Excel, atau teks), dan disimpan di folder mana?"
            .to_owned(),
        _ => "You asked for a file, but this agent does not make one yet: the findings only show in the result of \
              a run. Which format should the file have (CSV, Excel or text), and in which folder should it be saved?"
            .to_owned(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_question_the_builder_asked_about_the_file_is_not_asked_again() {
        assert!(super::asks_about_the_file(
            "Apakah Anda juga ingin file temuan pengecekan angka terpisah sebagai Excel/PDF?"
        ));
        assert!(super::asks_about_the_file("Which format should the file have?"));
        assert!(!super::asks_about_the_file("Which channel should send the deck: email or WhatsApp?"));
    }

    use super::*;

    const P1_REQUEST: &str = "Hasil akhirnya deck PowerPoint dengan layout sama kayak deck bulan lalu, plus file \
                              ringkasan temuan pengecekan angka.";
    const P1: &str = include_str!("eval5_fixtures/p1-eval5.yaml");

    #[test]
    fn a_file_the_request_asks_for_that_the_draft_does_not_make_is_asked_about() {
        let asked = question(P1_REQUEST, P1, Language::Indonesian).unwrap();
        assert!(asked.contains("belum membuat berkas") && asked.contains("format apa"), "{asked}");
        let english = question("A deck, plus a summary file of the checks.", P1, Language::English).unwrap();
        assert!(english.contains("does not make one yet"), "{english}");
        assert!(question("Save the findings to a CSV every month", P1, Language::English).is_some());
    }

    #[test]
    fn files_the_agent_reads_are_not_files_it_is_asked_to_make() {
        let reads = "Datanya dari tiga tempat: file Excel ringkasan CRM per negara, file Excel performa segmen, dan \
                     export transaksi. Buatkan laporan dari file Excel itu.";
        assert_eq!(question(reads, P1, Language::Indonesian), None);
        assert_eq!(question("Every month I make a report from an Excel file", P1, Language::English), None);
    }

    #[test]
    fn a_draft_with_a_step_that_makes_the_file_is_not_asked() {
        let writes = P1.replace(
            "  - id: segment_check\n",
            "  - id: write_summary\n    type: local-files.write_file\n  - id: segment_check\n",
        );
        assert_ne!(writes, P1);
        assert_eq!(question(P1_REQUEST, &writes, Language::Indonesian), None);
        let agent = "graph:\n  nodes:\n    - { id: a, type: agent, tools: [documents/*] }\n";
        assert_eq!(question(P1_REQUEST, agent, Language::Indonesian), None);
    }
}
