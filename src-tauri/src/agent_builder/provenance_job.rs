//! Jobs whose text states figures ("a weekly summary of the deals", "laporan penjualan per toko").
//!
//! Such a job is drafted with the sources guide (`guides/provenance.md`) and a small worked example
//! (`fixtures/flows/figures_with_sources.yaml`): a `fact-set` step after the step that computes the
//! figures, and a model step that cites the facts, so the run result can show where each figure comes from.
//! Like the report guide, the guide stays out of the prompt of every other job.

/// Words that name a text with figures (English and Indonesian; plurals match too).
const REPORT_WORDS: &[&str] = &[
    "report",
    "reporting",
    "laporan",
    "recap",
    "rekap",
    "summary",
    "ringkasan",
    "insight",
    "narrative",
    "narasi",
    "kpi",
    "dashboard",
];

/// Words that say the text is about numbers, not about words (so "a summary of the news" is not one).
const FIGURE_WORDS: &[&str] = &[
    "figure",
    "number",
    "angka",
    "revenue",
    "sale",
    "sales",
    "penjualan",
    "pendapatan",
    "omzet",
    "metric",
    "metrik",
    "total",
    "deal",
    "deals",
    "orders",
    "pesanan",
    "csv",
    "excel",
    "xlsx",
    "spreadsheet",
    "data",
    "transaction",
    "transaksi",
    "pipeline",
    "profit",
    "cost",
    "biaya",
    "growth",
    "pertumbuhan",
];

/// Whether `job` (a description, or a description and a change) is a text that states figures
/// and so gets facts with sources: a report word and a word about numbers or data.
///
/// @example "Each week a summary of the CRM deals for the sales manager" is one;
/// "Send me a summary of the news every morning" is not.
pub(super) fn reports_figures(job: &str) -> bool {
    let words = words(job);
    let has = |list: &[&str]| list.iter().any(|word| has_word(&words, word));
    has(REPORT_WORDS) && has(FIGURE_WORDS)
}

/// Whether this app's graphrt has what the guide describes: the `fact-set` node and the `cite`
/// check of the model step (the `provenance` feature of graphrt-llm is built in with the node).
pub(super) fn sources_available() -> bool {
    crate::flow::has_fact_set_node()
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
    use super::reports_figures;

    #[test]
    fn a_text_of_figures_is_a_job_with_sources() {
        for job in [
            "Each week a summary of the CRM deals for the sales manager",
            "Tiap bulan saya bikin laporan penjualan per toko dari CSV",
            "Make a weekly recap of the transactions export",
            "Monthly KPI report with revenue and growth",
        ] {
            assert!(reports_figures(job), "{job}");
        }
    }

    #[test]
    fn other_jobs_are_not() {
        for job in [
            "Send me a summary of the news every morning",
            "Write a polite reply to a complaint",
            "Find cafes in Bandar Lampung and message each one on WhatsApp",
            "Check the data every morning",
        ] {
            assert!(!reports_figures(job), "{job}");
        }
    }
}
