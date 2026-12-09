//! Files next to the workflow of a report that the app writes once: a test for `graphrt eval` and the recipe to run
//! the agent without the app.
//!
//! The builder asked for tests and deploy files by the twelfth retest's reference (`tests/`, `deploy/`): a
//! report that reached the person's chat had neither, and nothing said how to run it elsewhere. Both are plain
//! files in the project folder, with no screen in the app:
//!
//! - `tests/<name>.eval.yaml`: a test case for `graphrt eval` with the inputs of the agent and assertions that hold
//!   for any report (no forbidden mark, nothing flagged as unsupported); numbers are for the person to add once
//!   they have checked a run, because the app has no right answer for their data;
//! - `tests/README.md` and `deploy/README.md`: what to do with them, from Markdown templates (`templates/`).
//!
//! They are written when the folder is made and never again, so a hand edit is never overwritten; they are not
//! part of the document the folder mirrors.

use std::path::Path;

use serde_json::{json, Value as Json};

const TESTS_README: &str = include_str!("templates/tests-readme.md");
const DEPLOY_README: &str = include_str!("templates/deploy-readme.md");

/// Whether the document is a report (SQL over files or a deck fill): the other agents get no such files.
fn is_report(document: &Json) -> bool {
    document.pointer("/graph/nodes").and_then(Json::as_array).is_some_and(|nodes| {
        nodes
            .iter()
            .any(|node| matches!(node.get("type").and_then(Json::as_str), Some("duckdb.query" | "pptx-template.fill")))
    })
}

/// The value a test gives an input: a month for a period, a file name for a file, else a word to replace.
fn sample_value(variable: &Json) -> Json {
    let name = variable.get("variable").and_then(Json::as_str).unwrap_or_default().to_lowercase();
    match variable.get("type").and_then(Json::as_str) {
        Some("file") => json!(format!("tests/data/{name}")),
        _ if ["month", "bulan", "period", "periode"].iter().any(|word| name.contains(word)) => json!("2026-10"),
        _ => json!("sample"),
    }
}

/// Whether some model step of the document forbids a semicolon in its answer (a rule of the person's).
fn forbids_semicolon(document: &Json) -> bool {
    document.pointer("/graph/nodes").and_then(Json::as_array).is_some_and(|nodes| {
        nodes.iter().any(|node| {
            node.pointer("/revise/checks/forbid")
                .and_then(Json::as_array)
                .is_some_and(|rules| rules.iter().any(|rule| rule.get("text").and_then(Json::as_str) == Some(";")))
        })
    })
}

/// The eval file of the agent: one test with its inputs and the assertions that hold for any report.
fn eval_file(document: &Json, name: &str, main: &str) -> Option<String> {
    eval_file_with(document, name, main, None)
}

/// [`eval_file`] with the values of an approved run for the inputs (`values`), a providers file that replays model
/// answers from cassettes, and the test named after the run.
pub(crate) fn eval_file_with(
    document: &Json,
    name: &str,
    main: &str,
    sample: Option<(&serde_json::Map<String, Json>, &str)>,
) -> Option<String> {
    let start =
        document.pointer("/graph/nodes")?.as_array()?.iter().find(|node| node.get("type") == Some(&json!("start")))?;
    let mut vars: serde_json::Map<String, Json> = start
        .get("variables")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|variable| Some((variable.get("variable")?.as_str()?.to_owned(), sample_value(variable))))
        .collect();
    if let Some((values, _)) = sample {
        for (key, value) in values {
            if vars.contains_key(key) {
                vars.insert(key.clone(), value.clone());
            }
        }
    }
    let mut asserts = vec![json!({ "type": "latency", "threshold": 900_000, "weight": 0 })];
    if forbids_semicolon(document) {
        asserts.push(json!({ "type": "not-contains", "value": ";" }));
    }
    let mut eval = json!({
        "description": format!("Run of {name} on sample files"),
        "workflow": format!("../{main}"),
        "tests": [{ "id": "sample-month", "vars": vars, "assert": asserts }],
    });
    if let Some((_, providers)) = sample {
        eval["description"] = json!(format!("Run of {name} on the sample data of an approved run"));
        eval["providers"] = json!(providers);
        eval["tests"][0]["id"] = json!("approved-run");
    }
    serde_saphyr::to_string(&eval).ok()
}

/// The files (relative path, text) a report gets next to its workflow; none for any other agent.
pub(crate) fn files_for(flow_yaml: &str, name: &str, main: &str, slug: &str) -> Vec<(String, String)> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    if !is_report(&document) {
        return Vec::new();
    }
    let mut files = vec![
        ("tests/README.md".to_owned(), TESTS_README.replace("{slug}", slug)),
        ("deploy/README.md".to_owned(), DEPLOY_README.replace("{main}", main)),
    ];
    if let Some(eval) = eval_file(&document, name, main) {
        files.push((format!("tests/{slug}.eval.yaml"), eval));
    }
    files
}

/// Writes `files` under `root` where there is no file yet. A failure is logged: these files are a help, and a
/// folder without them is complete.
pub(crate) fn write_once(root: &Path, files: &[(String, String)]) {
    for (path, text) in files {
        let target = root.join(path);
        if target.exists() {
            continue;
        }
        let made = target.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&target, text));
        if let Err(error) = made {
            log::warn!("could not write {path} of the project folder: {error}");
        }
    }
}

#[cfg(test)]
mod tests;
