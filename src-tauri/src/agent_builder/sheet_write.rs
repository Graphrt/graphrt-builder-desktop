//! A request to put the result into a sheet reaches a step that writes to one.
//!
//! Item 378's rerun 4, uc04: the request said the agent "logs every email into our triage sheet (the template is attached,
//! an Excel file for now)" and the person repeated it ("Append to the Excel triage sheet using the template's columns").
//! The agent read the template and wrote nothing: no step of the document wrote to a sheet. The same slip as a channel
//! the job sends to and no step sends through ([`super::delivery`]), for the other place a result goes.
//!
//! The sentence must say where the result goes (a write verb, then within a few words `to`, `into`, `in` and a sheet,
//! Excel or spreadsheet): "reads the Excel file and writes a summary to Slack" says nothing of a sheet.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value as Json;

/// Plugins whose steps write to a sheet or a table: the plugin's name says it and so does the operation's.
const SHEET_PLUGIN_WORDS: &[&str] = &["excel", "csv", "sheet", "airtable", "xlsx"];
/// Words of an operation that put rows somewhere.
const WRITE_WORDS: &[&str] = &["write", "append", "insert", "add_row", "update", "upsert", "create_row", "set_row"];

fn pattern() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(
                r"(?ix)
                \b(?:log|logs|logged|logging|record|records|append|appends|write|writes|save|saves|store|stores|
                   catat|mencatat|tulis|menulis|simpan|menyimpan|masukkan|memasukkan)\b
                [^.!?\n]{0,60}?
                \b(?:to|into|in|onto|on|ke|di|pada|dalam)\b
                [^.!?\n]{0,40}?
                \b(?:sheet|sheets|spreadsheet|spreadsheets|excel|xlsx|workbook|worksheet|lembar|spreadsheet)\b",
            )
            .ok()
        })
        .as_ref()
}

/// Whether `request` says the result is written into a sheet.
fn asks_for_a_sheet(request: &str) -> bool {
    pattern().is_some_and(|pattern| pattern.is_match(request))
}

/// Whether a step of the document writes rows to a sheet.
fn writes_to_a_sheet(kind: &str) -> bool {
    let Some((plugin, operation)) = kind.split_once('.') else { return false };
    let plugin = plugin.to_lowercase();
    let operation = operation.to_lowercase();
    SHEET_PLUGIN_WORDS.iter().any(|word| plugin.contains(word))
        && WRITE_WORDS.iter().any(|word| operation.contains(word))
}

/// The problem to send back when `request` writes into a sheet and no step of `flow_yaml` writes to one; `None` when
/// the request does not say so, the agent is a chatbot, or a step writes.
pub(super) fn missing_sheet_write(flow_yaml: &str, request: &str) -> Option<String> {
    if !asks_for_a_sheet(request) {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    if nodes.iter().any(|node| node.get("type").and_then(Json::as_str) == Some("answer")) {
        return None;
    }
    if nodes.iter().filter_map(|node| node.get("type").and_then(Json::as_str)).any(writes_to_a_sheet) {
        return None;
    }
    Some(
        "The request says the agent writes its result into a sheet (Excel or a spreadsheet), and no step of the document \
         writes to one. Add an `excel-csv.write` step (`mode: append` for a sheet that already has rows, the same `input` \
         and `sheet` as the file the person attached, one row for each item, the columns of the template) after the step \
         that makes the rows, and after the person's approval when the request asks for one. If the job needs an answer \
         first (which file, which sheet), ask it under Questions instead"
            .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_that_put_a_result_into_a_sheet_are_found() {
        for request in [
            "I want an agent that logs every email into our triage sheet (the template is attached, an Excel file for now).",
            "Append to the Excel triage sheet using the template's columns.",
            "Tulis hasilnya ke Excel setiap hari.",
            "Catat tiap faktur di sheet Rekap.",
            "Save each row in the spreadsheet.",
        ] {
            assert!(asks_for_a_sheet(request), "{request}");
        }
        for request in [
            "Read the Excel file and write a summary to Slack.",
            "The data is in an Excel file. Send the totals by email.",
            "Baca file Excel lalu kirim ringkasan ke Slack.",
        ] {
            assert!(!asks_for_a_sheet(request), "{request}");
        }
    }
}
