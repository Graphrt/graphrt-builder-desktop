//! The files a document reads must be in the agent that is saved.
//!
//! Item 378's rerun 8 (uc07) saved an agent whose document reads `config/settings.csv` and whose run stopped at once with
//! `not_found: tables.settings.path: no file at "config/settings.csv"`: the file was only in the app's database (the
//! agent was one document, so it had no project folder) and the run copied the file from the folder only. The run now
//! puts the saved text in the workspace when there is no folder (`engine::put_rates_in_workspace`); this check is the
//! second guard, at the end of the build: every file a `duckdb.query` table reads by a literal path must be one the agent
//! has at its first run. The person's files come in as an input of type file (`uploads/<input>`), the owner's tables are
//! made by the app (`config/settings.csv`, `config/markets.csv`). Anything else is a file nobody will have.

use serde_json::Value as Json;

use super::{markets, settings_table};

/// The files of the tables of `node`: `(table, path)`, only the literal ones (a path with a reference is a file input).
fn table_paths(node: &Json) -> Vec<(String, String)> {
    node.get("tables")
        .and_then(Json::as_object)
        .map(|tables| {
            tables
                .iter()
                .filter_map(|(name, table)| Some((name.clone(), table.get("path")?.as_str()?.trim().to_owned())))
                .filter(|(_, path)| !path.is_empty() && !path.contains("{{"))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `settings` is a table with at least one row.
fn has_rows(settings: Option<&str>) -> bool {
    settings.is_some_and(|text| text.lines().skip(1).any(|line| !line.trim().is_empty()))
}

/// The problem to send back when a table of the document reads a file the saved agent will not have; `None` when every
/// literal path is `uploads/...`, the rates (the app always writes them), or the settings and the agent has settings rows
/// (`settings`: the table the build made, or the one the agent already has).
pub(super) fn problem(flow_yaml: &str, settings: Option<&str>) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        for (table, path) in table_paths(node) {
            if path.starts_with("uploads/") || path.starts_with('/') || path == markets::PATH {
                continue;
            }
            if path == settings_table::PATH {
                if !has_rows(settings) {
                    problems.push(format!(
                        "step `{id}` table `{table}` reads `{path}`, but the agent has no such table (no row was made for \
                         it): read each value with `(SELECT value FROM {table} WHERE setting = '<name>')` so the app makes \
                         a row for it, or take the table out"
                    ));
                }
                continue;
            }
            problems.push(format!(
                "step `{id}` table `{table}` reads `{path}`, a file the agent will not have when it runs: the files of the \
                 person come in as an input of type `file` (`path: \"uploads/{{{{#start.<input>#}}}}\"`), and the values the \
                 person may change are rows of `{}` that the app makes",
                settings_table::PATH
            ));
        }
    }
    problems.dedup();
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(path: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: read\n      type: duckdb.query\n      tables:\n        t:\n          path: \"{path}\"\n      sql: SELECT 1\n"
        )
    }

    const ROWS: &str = "setting,value,note\nlimit,3,x\n";

    #[test]
    fn the_files_the_agent_has_at_its_first_run_are_not_a_problem() {
        assert_eq!(problem(&flow("uploads/{{#start.file#}}"), None), None);
        assert_eq!(problem(&flow("uploads/stock.csv"), None), None);
        assert_eq!(problem(&flow("config/markets.csv"), None), None);
        assert_eq!(problem(&flow("config/settings.csv"), Some(ROWS)), None);
        assert_eq!(problem(&flow("/home/me/stock.csv"), None), None);
    }

    #[test]
    fn a_settings_table_with_no_rows_or_no_table_is_a_file_nobody_will_have() {
        for settings in [None, Some(""), Some("setting,value,note\n")] {
            let text = problem(&flow("config/settings.csv"), settings).unwrap();
            assert!(text.contains("step `read` table `t` reads `config/settings.csv`"), "{text}");
        }
    }

    #[test]
    fn any_other_literal_path_is_sent_back_with_how_a_file_comes_in() {
        let text = problem(&flow("data/prices.csv"), Some(ROWS)).unwrap();
        assert!(text.contains("`data/prices.csv`") && text.contains("uploads/"), "{text}");
        assert!(problem("version: \"1\"", None).is_none());
    }
}
