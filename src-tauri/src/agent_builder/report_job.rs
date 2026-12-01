//! Jobs that make a report from the person's data files ("every month I make a report per
//! brand from an Excel summary and a transactions CSV, and update last month's deck").
//!
//! Such a job is drafted on the full path with the report guide (`guides/reports.md`) and a
//! worked example: its numbers are computed by SQL steps, checked, worded by one model step
//! that may only state them, and filled into a deck. A plan of the guided path has none of
//! those steps, so the guided path is skipped before any model call.

/// Words that name a report or its narrative (English and Indonesian; plurals match too).
const REPORT_WORDS: &[&str] = &[
    "report",
    "reporting",
    "laporan",
    "recap",
    "rekap",
    "insight",
    "narrative",
    "narasi",
    "summary",
    "ringkasan",
    "kpi",
    "dashboard",
];

/// Catalog plugins that make the job a report from data on their own: filling a deck, or
/// SQL over data files together with a report word.
const DECK_PLUGIN: &str = "pptx-template";
const DATA_PLUGIN: &str = "duckdb";

/// Data file types that the guided path cannot read at all: such a job is drafted in full
/// even without a report word.
const DATA_FILE_WORDS: &[&str] = &["excel", "xlsx", "xls", "csv", "tsv", "parquet"];

/// Whether `job` (a new agent's description, or a description and a change) makes a report
/// from data files or fills a deck.
///
/// @example "Each month a report per brand from the Excel summary and the transactions CSV" is one;
/// "Add a row to my Google Sheets spreadsheet" is not.
pub(super) fn is_report_job(job: &str) -> bool {
    let plugins = crate::plugins::plugins_aliased_by(job);
    if plugins.contains(&DECK_PLUGIN) {
        return true;
    }
    if !plugins.contains(&DATA_PLUGIN) {
        return false;
    }
    let job_words = words(job);
    let has = |list: &[&str]| list.iter().any(|word| has_word(&job_words, word));
    has(REPORT_WORDS) || has(DATA_FILE_WORDS)
}

fn has_word(words: &[String], word: &str) -> bool {
    words.iter().any(|candidate| candidate == word || candidate.strip_suffix('s') == Some(word))
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::is_report_job;

    #[test]
    fn reports_from_data_files_and_decks_are_report_jobs() {
        for job in [
            "Every month I make a report per brand from an Excel summary and a transactions CSV, with tables of \
             numbers and a narrative insight",
            "Update last month's PowerPoint deck with the new numbers",
            "Tiap bulan saya bikin laporan per brand dari ringkasan dan data transaksi",
            "Summarize the sales CSV",
            "Make a weekly recap of the transactions export",
        ] {
            assert!(is_report_job(job), "{job}");
        }
    }

    #[test]
    fn other_jobs_are_not_report_jobs() {
        for job in [
            "Write a polite reply to a complaint",
            "Add a row to my Google Sheets spreadsheet",
            "Find cafes in Bandar Lampung and message each one on WhatsApp",
            "Send me a summary of the news every morning",
            "Check the data every morning",
        ] {
            assert!(!is_report_job(job), "{job}");
        }
    }
}
