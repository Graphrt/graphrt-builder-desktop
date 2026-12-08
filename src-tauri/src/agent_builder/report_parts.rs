//! The parts of a report that the data holds and the report may leave out without anyone noticing.
//!
//! The twelfth retest of the report builder declared the SKU file and never read it, left promotions
//! and campaigns out although the data had their columns, and compared nothing with the previous
//! month: the report was valid and short. The person who wrote one sentence of brief did not know the
//! data could give those parts, and the builder did not say. Two things fix that:
//!
//! - **Offer** ([`question`]): when a column of an attached file looks like a part (a promo column, a
//!   product column) that the request does not name and no query reads, one question lists those
//!   parts, so the person says which of them the report has.
//! - **Deliver** ([`unread_problem`]): a part the request does name, whose column is in the file, that
//!   no query reads, goes back to the model. Waivable and soft ([`super::waivers`]).
//!
//! What a part is, and the words that show it, are in `report_parts.yaml`, not in code.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value as Json;

use super::file_reads;
use super::file_structure::{name_words, ExampleFileInfo};
use super::language::Language;
use super::sql_checks::sql_texts;

const PARTS: &str = include_str!("report_parts.yaml");

#[derive(Debug, Deserialize)]
struct Parts {
    parts: Vec<Part>,
}

#[derive(Debug, Deserialize)]
struct Part {
    name: String,
    en: String,
    id: String,
    columns: Vec<String>,
    in_request: Vec<String>,
    #[serde(default)]
    sql_words: Vec<String>,
}

fn parts() -> &'static [Part] {
    static PARSED: OnceLock<Vec<Part>> = OnceLock::new();
    PARSED
        .get_or_init(|| match serde_saphyr::from_str::<Parts>(PARTS) {
            Ok(parsed) => parsed.parts,
            Err(error) => {
                log::error!("report_parts.yaml is not valid: {error}");
                Vec::new()
            }
        })
        .as_slice()
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn request_names(part: &Part, request: &str) -> bool {
    let lowered = request.to_lowercase();
    let spoken = words(&lowered);
    part.in_request
        .iter()
        .any(|term| if term.contains([' ', '-']) { lowered.contains(term) } else { spoken.contains(term) })
}

/// The columns of `files` that look like `part`.
fn columns_of<'a>(part: &Part, files: &'a [ExampleFileInfo]) -> Vec<&'a String> {
    files
        .iter()
        .flat_map(|file| file.columns.iter())
        .filter(|column| name_words(column).iter().any(|word| part.columns.contains(word)))
        .collect()
}

/// Whether any SQL of the flow reads one of `columns`, or has a word that shows `part`.
fn is_read(part: &Part, columns: &[&String], sqls: &[String]) -> bool {
    sqls.iter().any(|plain| {
        columns.iter().any(|column| file_reads::mentions(plain, column))
            || part.sql_words.iter().any(|word| plain.contains(word.as_str()))
    })
}

fn flow_sqls(flow_yaml: &str) -> Option<Vec<String>> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    Some(
        nodes
            .iter()
            .filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query"))
            .flat_map(sql_texts)
            .map(file_reads::plain_sql)
            .collect(),
    )
}

/// The problem to send back when the request names a part, a file has its column, and no query reads it.
pub(super) fn unread_problem(flow_yaml: &str, files: &[ExampleFileInfo], request: &str) -> Option<String> {
    let sqls = flow_sqls(flow_yaml)?;
    // A flow with no SQL has no numbers to leave a part out of.
    if sqls.is_empty() {
        return None;
    }
    let mut missing: Vec<String> = Vec::new();
    for part in parts() {
        if !request_names(part, request) {
            continue;
        }
        let columns = columns_of(part, files);
        if columns.is_empty() || is_read(part, &columns, &sqls) {
            continue;
        }
        log::info!("the part `{}` is asked for and no query reads it", part.name);
        let shown: Vec<String> = columns.iter().take(3).map(|column| format!("`{column}`")).collect();
        missing.push(format!("{} (a column of the attached files: {})", part.en, shown.join(", ")));
    }
    (!missing.is_empty()).then(|| {
        format!(
            "The request asks for {}, and no query reads it. A part of the report that nothing computes is empty \
             and the report does not say so. Compute it in a query and put it in the facts, or tell the person in your \
             opening sentences which part the report leaves out and why",
            missing.join("; ")
        )
    })
}

/// The question that lists the parts the data can give and the request does not name; `None` when the
/// data has no such part or the report already reads it.
pub(super) fn question(
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    request: &str,
    language: Language,
) -> Option<String> {
    let sqls = flow_sqls(flow_yaml)?;
    let offered: Vec<&Part> = parts()
        .iter()
        .filter(|part| !request_names(part, request))
        .filter(|part| {
            let columns = columns_of(part, files);
            // The comparison with the previous month is offered with a date column only when a month is the report's period.
            !columns.is_empty() && !is_read(part, &columns, &sqls)
        })
        .collect();
    if offered.is_empty() {
        return None;
    }
    let listed = |pick: fn(&Part) -> &str| offered.iter().map(|part| pick(part)).collect::<Vec<_>>().join("; ");
    Some(match language {
        Language::Indonesian => format!(
            "Data Anda juga punya kolom untuk: {}. Bagian mana yang masuk ke laporan? Sampai Anda memilih, laporan hanya berisi apa yang Anda sebut.",
            listed(|part| part.id.as_str())
        ),
        _ => format!(
            "Your data also has columns for: {}. Which of them should the report have? Until you choose, it has only what you named.",
            listed(|part| part.en.as_str())
        ),
    })
}

#[cfg(test)]
mod tests;
