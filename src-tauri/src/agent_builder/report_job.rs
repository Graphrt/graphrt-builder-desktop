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

/// Whether this app can run the report pattern of `guides/reports.md`: its graphrt has the
/// `rule-check` node and loads the catalog's `duckdb` plugin. Until then the guide and its
/// example stay out of the prompt, so a report job never gets steps the app cannot run.
pub(super) fn report_pattern_available() -> bool {
    let duckdb_loads = crate::plugins::active::current_catalog().is_some_and(|catalog| {
        catalog.plugins.iter().any(|entry| entry.name == "duckdb" && crate::plugins::runs_on_this_graphrt(entry))
    });
    duckdb_loads && crate::flow::has_rule_check_node()
}

/// Whether the catalog's `excel-csv` has the `extract_blocks` step (plugin 0.3.0, which needs
/// graphrt 0.8.0) and this app's graphrt loads it. Until then the sheet-of-blocks guide stays out
/// of the prompt and the structure note of a block sheet points at SQL, so a draft never gets a
/// step the app cannot run.
pub(super) fn block_extract_available() -> bool {
    crate::plugins::active::current_catalog().is_some_and(|catalog| {
        catalog.plugins.iter().any(|entry| {
            entry.name == "excel-csv"
                && crate::plugins::runs_on_this_graphrt(entry)
                && entry.nodes.iter().any(|node| node.kind == "excel-csv.extract_blocks")
        })
    })
}

/// The report example of the prompt as this app's graphrt can run it: without its
/// `rule-check` steps (their neighbours joined) when graphrt has no such node. For tests of
/// the build and revision paths, which run on whichever graphrt is pinned.
#[cfg(test)]
pub(super) fn report_example_for_this_runtime() -> String {
    for_this_runtime(super::prompt::EXAMPLE_REPORT)
}

/// `flow_yaml` without its `rule-check` steps when this app's graphrt has no such node.
#[cfg(test)]
pub(super) fn for_this_runtime(flow_yaml: &str) -> String {
    use serde_json::Value as Json;
    let example = flow_yaml.to_owned();
    if crate::flow::has_rule_check_node() {
        return example;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&example) else { return example };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return example };
    let removed: Vec<String> = graph
        .get("nodes")
        .and_then(Json::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check"))
                .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let edge_end = |edge: &Json, end: &str| edge.get(end).and_then(Json::as_str).map(str::to_owned).unwrap_or_default();
    if let Some(edges) = graph.get_mut("edges").and_then(Json::as_array_mut) {
        for id in &removed {
            let sources: Vec<String> = edges
                .iter()
                .filter(|edge| edge_end(edge, "target") == *id)
                .map(|edge| edge_end(edge, "source"))
                .collect();
            let targets: Vec<String> = edges
                .iter()
                .filter(|edge| edge_end(edge, "source") == *id)
                .map(|edge| edge_end(edge, "target"))
                .collect();
            edges.retain(|edge| edge_end(edge, "source") != *id && edge_end(edge, "target") != *id);
            for source in &sources {
                for target in &targets {
                    edges.push(serde_json::json!({ "source": source, "target": target }));
                }
            }
        }
    }
    if let Some(nodes) = graph.get_mut("nodes").and_then(Json::as_array_mut) {
        nodes.retain(|node| !removed.iter().any(|id| node.get("id").and_then(Json::as_str) == Some(id.as_str())));
        for node in nodes.iter_mut() {
            if let Some(outputs) = node.get_mut("outputs").and_then(Json::as_array_mut) {
                outputs.retain(|output| {
                    let source = output.pointer("/value_selector/0").and_then(Json::as_str).unwrap_or_default();
                    !removed.iter().any(|id| id == source)
                });
            }
        }
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(example)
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
