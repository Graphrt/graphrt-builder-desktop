//! A query that reads the person's file must say which month and which brands it counts.
//!
//! The twelfth retest of the report builder wrote `SELECT Country, count(*), sum(GMV) FROM
//! transactions GROUP BY Country` and declared `params: { month }` that no query read. The file
//! holds two months and two brands per country, so "Indonesia: 11,359 orders" added September and
//! October of Aurora Run and Pinewood, and the grounding check could not tell: the number is in the
//! data. Two checks send such a draft back before it is built:
//!
//! - **Period**: the flow has a month (a start input or a param called month, period, bulan) and a
//!   query reads a file that has a date column without comparing anything with that month.
//! - **Brands**: the attached file has a brand, storefront or store column with two or more values
//!   (read from the file here, on this computer) and a query reads the file without filtering or
//!   grouping by it.
//!
//! Both are waivable ([`super::waivers`]): a query that really wants every month or every brand
//! (a trend, a lookup of the brands) is not stuck, and the person is told the check was given up.
//! The model never reads the values of a column. It is told how many there are, and the app asks the
//! person which ones the report covers ([`question`]), listing them from the file.

use serde_json::Value as Json;

use super::file_reads::{self, FileRead};
use super::file_structure::{name_words, ExampleFileInfo, ValueColumn, ValueColumnKind};
use super::language::Language;

/// Words of a start input or a param that name the month of the report.
const PERIOD_WORDS: &[&str] = &["month", "bulan", "period", "periode"];
/// Words of a column that holds when a row happened.
const DATE_WORDS: &[&str] = &["date", "time", "tanggal", "tgl", "created", "datetime", "timestamp", "ordertime"];

fn has_word(name: &str, list: &[&str]) -> bool {
    name_words(name).iter().any(|word| list.contains(&word.as_str()))
}

/// The names the flow gives the month of the report: start inputs and the params of the SQL steps.
fn period_names(nodes: &[Json]) -> (Vec<String>, Vec<String>) {
    let mut inputs = Vec::new();
    let mut params = Vec::new();
    for node in nodes {
        if node.get("type").and_then(Json::as_str) == Some("start") {
            for variable in node.get("variables").and_then(Json::as_array).into_iter().flatten() {
                if let Some(name) = variable.get("variable").and_then(Json::as_str) {
                    if has_word(name, PERIOD_WORDS) {
                        inputs.push(name.to_owned());
                    }
                }
            }
        }
        if node.get("type").and_then(Json::as_str) == Some("duckdb.query") {
            for name in node.get("params").and_then(Json::as_object).into_iter().flat_map(|declared| declared.keys()) {
                if has_word(name, PERIOD_WORDS) && !params.contains(name) {
                    params.push(name.clone());
                }
            }
        }
    }
    (inputs, params)
}

/// The date columns of a file.
fn date_columns(file: &ExampleFileInfo) -> Vec<&String> {
    file.columns
        .iter()
        .filter(|column| {
            let lowered = column.to_lowercase();
            has_word(column, DATE_WORDS) || DATE_WORDS.iter().any(|word| lowered.ends_with(word))
        })
        .collect()
}

/// The problem to send back when a query reads a file with a date column and does not compare
/// anything with the month of the report; `None` when the flow has no month or every query does.
pub(super) fn period_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let (inputs, params) = period_names(nodes);
    if inputs.is_empty() && params.is_empty() {
        return None;
    }
    let mut left: Vec<String> = Vec::new();
    for read in file_reads::file_reads(nodes, files) {
        let dates = date_columns(read.file);
        if dates.is_empty() {
            continue;
        }
        let plain = file_reads::plain_sql(read.sql);
        let filter = filter_text(&plain);
        let uses_period = params.iter().any(|name| filter.contains(&format!("${}", name.to_lowercase())))
            || inputs.iter().any(|name| filter.contains(&format!("{{{{#start.{}#}}}}", name.to_lowercase())))
            // A date column compared with something else (a range, a literal) is the person's own filter.
            || dates.iter().any(|column| file_reads::filters(&plain, column));
        if !uses_period {
            let entry = format!(
                "{} of step `{}` reads `{}` (its date column is `{}`)",
                read.place, read.step, read.table, dates[0]
            );
            if !left.contains(&entry) {
                left.push(entry);
            }
        }
    }
    if left.is_empty() {
        return None;
    }
    let month = params
        .first()
        .map(|name| format!("`${name}`"))
        .or_else(|| inputs.first().map(|name| format!("`{{{{#start.{name}#}}}}`")))
        .unwrap_or_else(|| "the month".to_owned());
    Some(format!(
        "{}: no month filter, so every query adds up every month the file holds (a file of two months gives numbers \
         twice as large, and the number check cannot see it: the figure is in the data). Compare the date column with \
         the month of the report in the `WHERE` of each of them (for example `strftime(CAST(<date column> AS DATE), \
         '%Y-%m') = {month}`, with `params: {{ month: ... }}` on the step), including the query of segments and \
         channels. A query that really needs every month (a trend) says so in its name and compares with a range",
        left.join("; ")
    ))
}

/// `plain` from its first `WHERE`, `ON` or `HAVING`: where a parameter can filter rows.
fn filter_text(plain: &str) -> String {
    match plain.find("where") {
        Some(at) => plain[at..].to_owned(),
        None => {
            let after_on = plain.find(" on ").or_else(|| plain.find("having"));
            after_on.map(|at| plain[at..].to_owned()).unwrap_or_default()
        }
    }
}

/// The brand or store columns of `read`'s file that its SQL neither filters nor groups by.
fn open_scope_columns<'a>(read: &'a FileRead<'_>) -> Vec<&'a ValueColumn> {
    let plain = file_reads::plain_sql(read.sql);
    let scope: Vec<&ValueColumn> =
        read.file.value_columns.iter().filter(|column| column.kind == ValueColumnKind::Scope).collect();
    let is_open = |column: &&ValueColumn| {
        !file_reads::filters(&plain, &column.column) && !file_reads::groups_by(&plain, &column.column)
    };
    // A file with a brand column and a store column (`brand`, `DF` = brand and country) is scoped by either: a query
    // that filters one is not asked to filter the other as well (round 24: asked for `brand` after it filtered `DF`).
    if scope.iter().any(|column| !is_open(column)) {
        return Vec::new();
    }
    scope.into_iter().filter(is_open).collect()
}

/// The problem to send back when a query reads a file whose brand or store column has two or more
/// values and filters or groups by none of them; `None` otherwise.
pub(super) fn scope_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut left: Vec<String> = Vec::new();
    let mut columns: Vec<(String, usize)> = Vec::new();
    for read in file_reads::file_reads(nodes, files) {
        let open = open_scope_columns(&read);
        if open.is_empty() {
            continue;
        }
        let names: Vec<String> = open.iter().map(|column| format!("`{}`", column.column)).collect();
        let entry = format!(
            "{} of step `{}` reads `{}` and leaves out {}",
            read.place,
            read.step,
            read.table,
            names.join(", ")
        );
        if !left.contains(&entry) {
            left.push(entry);
        }
        for column in open {
            if !columns.iter().any(|(name, _)| *name == column.column) {
                columns.push((column.column.clone(), column.values.len()));
            }
        }
    }
    if left.is_empty() {
        return None;
    }
    let counts =
        columns.iter().map(|(name, count)| format!("`{name}` has {count} values")).collect::<Vec<_>>().join(", ");
    let first = columns.first().map(|(name, _)| name.as_str()).unwrap_or("brand");
    Some(format!(
        "{}. In the attached file {counts}, more than one value in it: the file holds the numbers of several brands \
         or stores, so without a filter each count adds them all up (a country's orders include the brands the report \
         is not about). Filter or group every query that reads the file by it: `WHERE {first} IN (...)` with the \
         values the person named, or, when the request names none, a `text-input` start input read as a param \
         (`WHERE {first} = $brand`) and a question under Questions asking which values the report covers. Never \
         guess which brands count",
        left.join("; ")
    ))
}

/// The problem to send back when a query keeps one value of a store column with `= $param` while that column holds a
/// value for each market (`AuroraRun.id`, `AuroraRun.ph`...) and the report covers several of them: round 23's p1
/// filtered `DF = $brand` for five countries, and its own check then said "only 1 of 5 countries".
pub(super) fn single_value_for_markets_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut found: Vec<String> = Vec::new();
    for read in file_reads::file_reads(nodes, files) {
        let markets: Vec<String> = read
            .file
            .value_columns
            .iter()
            .filter(|column| column.kind == ValueColumnKind::Market)
            .flat_map(|column| column.values.iter().map(|value| value.to_lowercase()))
            .collect();
        for column in read.file.value_columns.iter().filter(|column| column.kind == ValueColumnKind::Scope) {
            // The column holds one value for each market: how many markets a value ends with (`.id`, `_ph`).
            let covered: std::collections::BTreeSet<&String> = markets
                .iter()
                .filter(|market| {
                    column.values.iter().any(|value| {
                        let value = value.to_lowercase();
                        value.ends_with(&format!(".{market}")) || value.ends_with(&format!("_{market}"))
                    })
                })
                .collect();
            if covered.len() < 2 {
                continue;
            }
            let plain = file_reads::plain_sql(read.sql);
            let name = regex::escape(&column.column.trim_matches('"').to_lowercase());
            let Ok(equal) = regex::Regex::new(&format!(r#"(?:^|[^\w."])(?:\w+\.)?"?{name}"?\s*=\s*\$\w+"#)) else {
                continue;
            };
            if equal.is_match(file_reads::filter_text_of(&plain)) {
                found.push(format!(
                    "{} of step `{}` keeps one value of `{}` with `= $...`",
                    read.place, read.step, column.column
                ));
            }
        }
    }
    found.dedup();
    (!found.is_empty()).then(|| {
        format!(
            "{}, but that column has a value for each market of the report ({}), so one value keeps one country and the \
             rule that counts the countries then says only one of them has data. Read a list of values from the input \
             (`list_contains(string_split(replace($brands, ' ', ''), ','), {})`), or filter by the market column and the \
             brand column apart",
            found.join("; "),
            "AuroraRun.id, AuroraRun.ph...",
            "DF"
        )
    })
}

/// The text literals a query compares `column` with in its `WHERE`/`ON`: `= 'a'`, `IN ('a', 'b')`.
fn literals_of(sql: &str, column: &str) -> Vec<String> {
    let escaped = regex::escape(column.trim().trim_matches('"'));
    let pattern =
        format!(r#"(?is)(?:^|[^\w."])(?:\w+\.)?"?{escaped}"?\s*\)?\s*(?:=|in\b)\s*(?:\(([^)]*)\)|('(?:[^']|'')*'))"#);
    let Ok(pattern) = regex::Regex::new(&pattern) else { return Vec::new() };
    let Ok(text) = regex::Regex::new(r"'((?:[^']|'')*)'") else { return Vec::new() };
    let mut found: Vec<String> = Vec::new();
    for caught in pattern.captures_iter(sql) {
        let list = caught.get(1).or_else(|| caught.get(2)).map_or("", |matched| matched.as_str());
        for literal in text.captures_iter(list) {
            let value = literal[1].replace("''", "'");
            if !found.contains(&value) {
                found.push(value);
            }
        }
    }
    found
}

/// The problem to send back when a query filters a brand or store column with a text the file does not
/// hold in that column (`DF IN ('Aurora Run')` over `AuroraRun.id`): such a filter keeps no row, so the
/// report comes out empty. The values of a brand or store column are labels, not personal data: a few of
/// them are named so the model can choose.
pub(super) fn scope_values_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut found: Vec<String> = Vec::new();
    for read in file_reads::file_reads(nodes, files) {
        for column in read.file.value_columns.iter().filter(|column| column.kind == ValueColumnKind::Scope) {
            let unknown: Vec<String> = literals_of(read.sql, &column.column)
                .into_iter()
                .filter(|literal| !column.values.iter().any(|value| value.eq_ignore_ascii_case(literal.trim())))
                .collect();
            if unknown.is_empty() {
                continue;
            }
            let shown: Vec<&str> = column.values.iter().take(LISTED_VALUES).map(String::as_str).collect();
            let entry = format!(
                "{} of step `{}` compares `{}` with {}, which {} not a value of that column in the attached file (it has {})",
                read.place,
                read.step,
                column.column,
                unknown.iter().map(|value| format!("'{value}'")).collect::<Vec<_>>().join(", "),
                if unknown.len() == 1 { "is" } else { "are" },
                shown.join(", ")
            );
            if !found.contains(&entry) {
                found.push(entry);
            }
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{}. A filter with a text the column never holds keeps no row, so every number of the report is empty. \
             Use the values the file holds (a `LIKE`, or the exact values), or read the brands from a start input",
            found.join("; ")
        )
    })
}

/// Whether any query of the flow compares `column` with something, in any step that reads a file.
fn filtered_somewhere(flow_yaml: &str, files: &[ExampleFileInfo], column: &str) -> bool {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return false };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return false };
    file_reads::file_reads(nodes, files)
        .iter()
        .any(|read| file_reads::filters(&file_reads::plain_sql(read.sql), column))
}

/// Whether a query of the flow compares `column` with a start input (`DF = $df`, `DF IN ($a)`): the person types the
/// value, so the form needs to say which values the column holds.
fn filtered_by_input(flow_yaml: &str, files: &[ExampleFileInfo], column: &str) -> bool {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return false };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return false };
    let pattern = format!(
        r#"(?i)(?:^|[^\w."])(?:\w+\.)?"?{column}"?\s*(?:=|<>|!=|in\b|not\s+in\b|like\b|ilike\b)\s*\(?\s*\$\w+"#,
        column = regex::escape(column.trim().trim_matches('"'))
    );
    let Ok(regex) = regex::Regex::new(&pattern) else { return false };
    file_reads::file_reads(nodes, files).iter().any(|read| regex.is_match(&file_reads::plain_sql(read.sql)))
}

/// Most values listed in a question.
const LISTED_VALUES: usize = 8;

/// The questions about the brands or stores of the attached files: one per brand or store column
/// with several values that no query filters and whose values the request does not name. The values
/// are listed from the file, here, so the person picks from what the file holds.
pub(super) fn questions(flow_yaml: &str, files: &[ExampleFileInfo], request: &str, language: Language) -> Vec<String> {
    let request = request.to_lowercase();
    let mut asked = Vec::new();
    for file in files {
        // (column, number of values, the values shown): one question for the file, not one for each column that
        // names brands or stores (the fifteenth measure asked about `DF` and `brand` one after the other).
        let mut open: Vec<(&str, usize, String)> = Vec::new();
        let mut typed: Vec<(&str, usize, String)> = Vec::new();
        for column in file.value_columns.iter().filter(|column| column.kind == ValueColumnKind::Scope) {
            // A column a query filters by a value the person types is handled by that input; when another column of
            // the file is asked about, it is listed with it, with its own values: the question and the filter are
            // about the same columns (round 19: the question was about `brand` and the filter was on `DF`, so the
            // value the person gave matched nothing).
            if filtered_somewhere(flow_yaml, files, &column.column) {
                if filtered_by_input(flow_yaml, files, &column.column) {
                    let shown: Vec<&str> = column.values.iter().take(LISTED_VALUES).map(String::as_str).collect();
                    let more = column.values.len().saturating_sub(LISTED_VALUES);
                    let list =
                        if more > 0 { format!("{}, and {more} more", shown.join(", ")) } else { shown.join(", ") };
                    typed.push((column.column.as_str(), column.values.len(), list));
                }
                continue;
            }
            // The person named one of the values: the filter is theirs to write.
            if column.values.iter().any(|value| !value.is_empty() && request.contains(&value.to_lowercase())) {
                continue;
            }
            let shown: Vec<&str> = column.values.iter().take(LISTED_VALUES).map(String::as_str).collect();
            let more = column.values.len().saturating_sub(LISTED_VALUES);
            let list = if more > 0 { format!("{}, and {more} more", shown.join(", ")) } else { shown.join(", ") };
            open.push((column.column.as_str(), column.values.len(), list));
        }
        if !open.is_empty() {
            typed.append(&mut open);
            open = typed;
        }
        match open.as_slice() {
            [] => {}
            [(column, count, list)] => asked.push(match language {
                Language::Indonesian => format!(
                    "Kolom `{column}` di `{}` berisi {count} nilai ({}). Mana yang masuk ke laporan? Angkanya saya hitung dari \
                     semua nilai sampai Anda memilih.",
                    file.name,
                    list.replace(", and ", ", dan ")
                ),
                _ => format!(
                    "The column `{column}` in `{}` has {count} values ({list}). Which ones does the report cover? Until you \
                     choose, its numbers count every value.",
                    file.name
                ),
            }),
            many => {
                let parts: Vec<String> = many
                    .iter()
                    .map(|(column, count, list)| match language {
                        Language::Indonesian => format!("`{column}` ({count} nilai: {})", list.replace(", and ", ", dan ")),
                        _ => format!("`{column}` ({count} values: {list})"),
                    })
                    .collect();
                asked.push(match language {
                    Language::Indonesian => format!(
                        "Kolom {} di `{}` sama-sama menyebut brand atau toko. Mana yang masuk ke laporan? Angkanya saya hitung \
                         dari semua nilai sampai Anda memilih.",
                        parts.join(" dan "),
                        file.name
                    ),
                    _ => format!(
                        "The columns {} in `{}` all name brands or stores. Which ones does the report cover? Until you choose, \
                         its numbers count every value.",
                        parts.join(" and "),
                        file.name
                    ),
                });
            }
        }
    }
    asked
}

#[cfg(test)]
mod tests;
