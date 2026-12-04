//! Criterion d of the builder evaluations ("configuration apart from logic"), scored by a
//! program, not by eye, so every run of a prompt gets the same score for the same draft.
//!
//! - **d=1**: a query of more than 6 lines or an instruction of more than 300 characters is
//!   still inside the workflow document (what every draft had before the split).
//! - **d=2**: every long query and instruction is in a file, but a fixed list is still written
//!   into a query (`IN ('id', 'ph', 'my', 'sg')`, a `VALUES` table) or into a static `rows`
//!   table.
//! - **d=3**: every long text is in a file and no fixed list of four or more values is left in
//!   a query or a table.
//! - **not applicable**: the agent has nothing worth a file (a greeting agent): it is not
//!   scored, and staying one document is the right result.
//!
//! d=3 means the lint sees no fixed list; it does not prove the lists were moved to a config
//! file (that part of the split is not built yet), and it cannot see a list written in other
//! forms (an input's default, a sentence in a prompt).
//!
//! A draft is scored twice: as the model wrote it, and as the app writes it
//! ([`config_split::split`]). The harness records both next to each built agent
//! (`config-split.txt`, see [`record`]); the replay test below scores the 28 different drafts the
//! evaluations saved, without a model.

use std::path::Path;

use regex::Regex;
use serde_json::Value as Json;

use crate::agent_builder::config_split::{self, Layout, PathMap};

/// The score of one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Score {
    /// `None` when there is nothing to separate.
    pub d: Option<u8>,
    /// Why, in words: what stayed inline, what fixed list was left.
    pub reasons: Vec<String>,
}

impl Score {
    fn text(&self) -> String {
        let value = self.d.map_or_else(|| "n/a".to_owned(), |d| d.to_string());
        match self.reasons.is_empty() {
            true => format!("d={value}"),
            false => format!("d={value} ({})", self.reasons.join("; ")),
        }
    }
}

/// Fixed lists of four or more values inside a query.
fn list_patterns() -> [(&'static str, Regex); 2] {
    [
        // `x IN ('id', 'ph', 'my', 'sg')`
        ("IN list", Regex::new(r"(?is)\bin\s*\(\s*(?:'[^']*'\s*,\s*){3,}'[^']*'\s*\)").unwrap_or_else(never)),
        // `VALUES ('id', 1), ('ph', 2), ('my', 3), ('sg', 4)`
        ("VALUES table", Regex::new(r"(?is)\bvalues\s*(?:\([^()]*\)\s*,\s*){3,}\([^()]*\)").unwrap_or_else(never)),
    ]
}

/// The patterns are literals that compile; this is only for the `unwrap_or_else` above.
fn never<T>(error: regex::Error) -> T {
    panic!("a built-in pattern does not compile: {error}")
}

/// Fixed lists in the queries and static tables of `document` (files already joined in).
fn fixed_lists(joined: &Json) -> Vec<String> {
    let mut found = Vec::new();
    let patterns = list_patterns();
    let nodes = joined.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    for node in &nodes {
        let config = node.get("data").filter(|data| data.is_object()).unwrap_or(node);
        if config.get("type").and_then(Json::as_str).or_else(|| node.get("type").and_then(Json::as_str))
            != Some("duckdb.query")
        {
            continue;
        }
        let id = node.get("id").and_then(Json::as_str).unwrap_or("step");
        let queries = config.get("queries").and_then(Json::as_array).into_iter().flatten();
        let texts =
            config.get("sql").and_then(Json::as_str).into_iter().chain(queries.filter_map(|q| q.get("sql")?.as_str()));
        for text in texts {
            for (name, pattern) in &patterns {
                if pattern.is_match(text) {
                    found.push(format!("{id}: a fixed {name} in the SQL"));
                }
            }
        }
        for (table, source) in config.get("tables").and_then(Json::as_object).into_iter().flatten() {
            let rows = source.get("rows").and_then(Json::as_array).map_or(0, Vec::len);
            if rows >= 4 && source.get("rows").is_some_and(|rows| !rows.is_string()) {
                found.push(format!("{id}: the table {table} holds {rows} fixed rows"));
            }
        }
    }
    found
}

/// Scores a document that may already name files; `files` are what it names.
pub(super) fn score(document: &Json, files: &std::collections::BTreeMap<String, String>) -> Score {
    let long = config_split::long_inline_texts(document).unwrap_or_default();
    if !long.is_empty() {
        return Score { d: Some(1), reasons: long.into_iter().map(|place| format!("{place} is inline")).collect() };
    }
    let has_files = !files.is_empty();
    let Ok(joined) = config_split::join(document, files) else {
        return Score { d: Some(1), reasons: vec!["a file the document names is missing".to_owned()] };
    };
    let lists = fixed_lists(&joined);
    match (has_files, lists.is_empty()) {
        (false, true) => Score { d: None, reasons: Vec::new() },
        (_, true) => Score { d: Some(3), reasons: Vec::new() },
        (_, false) => Score { d: Some(2), reasons: lists },
    }
}

/// The score of the document as the model wrote it.
pub(super) fn score_as_written(document: &Json) -> Score {
    score(document, &std::collections::BTreeMap::new())
}

/// The score of the project the app makes from the document.
pub(super) fn score_after_split(document: &Json) -> Score {
    match config_split::split(document, &PathMap::default()) {
        Ok(split) if split.layout == Layout::Project => score(&split.document, &split.files),
        _ => score_as_written(document),
    }
}

/// Writes `config-split.txt` next to a built agent: the score as written and after the split.
/// A document that is not YAML is left without one (the build record says why).
pub(super) fn record(dir: &Path, flow_yaml: &str) {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return };
    let text = format!(
        "as written: {}\nafter split: {}\n",
        score_as_written(&document).text(),
        score_after_split(&document).text()
    );
    if let Err(error) = std::fs::write(dir.join("config-split.txt"), text) {
        println!("could not write config-split.txt: {error}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    fn sql_of(lines: usize) -> String {
        (0..lines).map(|line| format!("SELECT {line} AS c{line}")).collect::<Vec<_>>().join("\n")
    }

    fn workflow(nodes: Json) -> Json {
        json!({"graph": {"nodes": nodes, "edges": []}})
    }

    fn rule() -> String {
        "Write short, confident sentences. ".repeat(12)
    }

    #[test]
    fn the_score_follows_what_is_left_in_the_document() {
        let long = workflow(json!([
            {"id": "n", "type": "duckdb.query", "sql": sql_of(9)},
            {"id": "w", "type": "llm", "prompt_template": [{"role": "system", "text": rule()}]}
        ]));
        let written = score_as_written(&long);
        assert_eq!(written.d, Some(1));
        assert_eq!(written.reasons, ["n/sql is inline", "w/prompt/system/0 is inline"]);
        assert_eq!(score_after_split(&long), Score { d: Some(3), reasons: Vec::new() });

        // Short texts only: nothing to separate, not scored.
        let small =
            workflow(json!([{"id": "hi", "type": "llm", "prompt_template": [{"role": "system", "text": "Greet."}]}]));
        assert_eq!(score_as_written(&small).d, None);
        assert_eq!(score_after_split(&small).d, None);
    }

    #[test]
    fn a_fixed_list_in_a_query_or_a_table_caps_the_score_at_two() {
        for sql in [
            "SELECT * FROM t WHERE country IN ('id', 'ph', 'my', 'sg')",
            "SELECT * FROM t WHERE country in (\n 'id',\n 'ph',\n 'my',\n 'sg',\n 'vn')",
            "WITH c(code, name) AS (VALUES ('id', 'Indonesia'), ('ph', 'Philippines'), ('my', 'Malaysia'), ('sg', 'Singapore'))\nSELECT * FROM c",
        ] {
            let document = workflow(json!([{"id": "n", "type": "duckdb.query", "sql": format!("{sql}\n{}", sql_of(7))}]));
            let after = score_after_split(&document);
            assert_eq!(after.d, Some(2), "{sql}: {after:?}");
        }
        // Three values are a condition, not a list.
        let short = workflow(
            json!([{"id": "n", "type": "duckdb.query", "sql": format!("SELECT * FROM t WHERE c IN ('a', 'b', 'c')\n{}", sql_of(7))}]),
        );
        assert_eq!(score_after_split(&short).d, Some(3));
        // A static table of fixed rows.
        let rows = json!([{"c": "id"}, {"c": "ph"}, {"c": "my"}, {"c": "sg"}]);
        let table = workflow(
            json!([{"id": "n", "type": "duckdb.query", "tables": {"markets": {"rows": rows}}, "sql": sql_of(9)}]),
        );
        let after = score_after_split(&table);
        assert_eq!((after.d, after.reasons.len()), (Some(2), 1));
        // Rows of an earlier step are not fixed.
        let wired = workflow(
            json!([{"id": "n", "type": "duckdb.query", "tables": {"x": {"rows": "{{#read.data.rows#}}"}}, "sql": sql_of(9)}]),
        );
        assert_eq!(score_after_split(&wired).d, Some(3));
    }

    #[test]
    fn a_missing_file_scores_one() {
        let document = workflow(json!([{"id": "n", "type": "duckdb.query", "file": "metrics/n.sql"}]));
        assert_eq!(score(&document, &BTreeMap::new()).d, Some(1));
    }

    #[test]
    fn the_harness_records_both_scores() {
        let directory = tempfile::tempdir().unwrap();
        let yaml =
            serde_saphyr::to_string(&workflow(json!([{"id": "n", "type": "duckdb.query", "sql": sql_of(9)}]))).unwrap();
        record(directory.path(), &yaml);
        let text = std::fs::read_to_string(directory.path().join("config-split.txt")).unwrap();
        assert_eq!(text, "as written: d=1 (n/sql is inline)\nafter split: d=3\n");
        record(directory.path(), "not: [valid");
    }

    // ---- replay of the saved drafts, no model ----

    fn saved_drafts() -> Vec<(String, Json)> {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/agent_builder/config_split/fixtures");
        let mut drafts: Vec<(String, Json)> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                (name, serde_saphyr::from_str::<Json>(&std::fs::read_to_string(&path).unwrap()).unwrap())
            })
            .collect();
        drafts.sort_by(|left, right| left.0.cmp(&right.0));
        drafts
    }

    /// The scores of the saved drafts of one prompt: (as written, after the split) per draft.
    fn replay(prompt: &str) -> Vec<(String, Score, Score)> {
        saved_drafts()
            .into_iter()
            .filter(|(name, _)| name.starts_with(&format!("{prompt}-")))
            .map(|(name, document)| {
                let written = score_as_written(&document);
                let after = score_after_split(&document);
                (name, written, after)
            })
            .collect()
    }

    #[test]
    fn prompt_p1_drafts_go_from_d1_to_at_least_d2() {
        let scores = replay("p1");
        assert_eq!(scores.len(), 4, "{scores:#?}");
        for (name, written, after) in &scores {
            assert_eq!(written.d, Some(1), "{name}: {written:?}");
            assert!(after.d >= Some(2), "{name}: {after:?}");
        }
    }

    #[test]
    fn prompt_p2_drafts_go_from_d1_to_at_least_d2() {
        let scores = replay("p2");
        assert_eq!(scores.len(), 24, "{scores:#?}");
        for (name, written, after) in &scores {
            assert_eq!(written.d, Some(1), "{name}: {written:?}");
            assert!(after.d >= Some(2), "{name}: {after:?}");
        }
    }

    #[test]
    fn the_replay_summary_is_the_one_the_plan_states() {
        // Printed with `--nocapture`: the table the plan quotes.
        let mut by_score: BTreeMap<(String, Option<u8>, Option<u8>), usize> = BTreeMap::new();
        for prompt in ["p1", "p2"] {
            for (_, written, after) in replay(prompt) {
                *by_score.entry((prompt.to_owned(), written.d, after.d)).or_default() += 1;
            }
        }
        for ((prompt, written, after), count) in &by_score {
            println!("{prompt}: written d={written:?} after split d={after:?}: {count} drafts");
        }
        // Every saved draft starts at d=1. After the split two p1 and one p2 draft keep a fixed
        // list in a query (d=2), the others have none the lint can see (d=3).
        let expected = BTreeMap::from([
            (("p1".to_owned(), Some(1), Some(2)), 2),
            (("p1".to_owned(), Some(1), Some(3)), 2),
            (("p2".to_owned(), Some(1), Some(2)), 1),
            (("p2".to_owned(), Some(1), Some(3)), 23),
        ]);
        assert_eq!(by_score, expected);
    }
}
