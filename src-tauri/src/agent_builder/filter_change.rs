//! A change that only adds a value must not narrow the report, and a value a filter compares a
//! column with must be one the example file has.
//!
//! A retest asked a built report agent to "Add Vietnam to the countries". The SQL had no country
//! filter (every country was counted), and the revision wrote `WHERE Country IN ('Vietnam')`: the
//! report then covered one country, and the column holds codes (`ID`, `PH`, `VN`), so it matched
//! nothing and the run stopped on an empty list. Two checks go back to the model:
//!
//! - **Narrowing**: the message adds ("add", "tambah", "also") and does not ask to restrict
//!   ("only", "hanya", "replace"), and the new SQL filters a column to values where the old one
//!   had no filter on it, or dropped values it filtered to. Adding means keeping what was there.
//! - **Unknown value**: a literal a column is compared with is not among the values of that
//!   column in an example CSV (read here, locally: no cell value reaches the model; it hears the
//!   shape of the column ("two-letter codes") and, for a country name, the code that fits).
//!
//! The model is told it may reply `No change:` with one question when it cannot tell which value
//! is meant.

use std::collections::BTreeMap;
use std::path::Path;

use regex::Regex;
use serde_json::Value as Json;

use super::file_structure::{self, ColumnValues, ExampleFileInfo};

/// Words of a message that add something to what the agent has.
const ADD_WORDS: &[&str] = &[
    "add",
    "adding",
    "include",
    "including",
    "also",
    "tambah",
    "tambahkan",
    "tambahin",
    "sertakan",
    "juga",
    "masukkan",
];

/// Words of a message that ask for fewer values, or for the filter itself.
const RESTRICT_WORDS: &[&str] = &[
    "only", "just", "replace", "instead", "remove", "exclude", "drop", "filter", "limit", "restrict", "hanya", "cuma",
    "saja", "ganti", "hapus", "buang", "kecuali", "batasi", "saring",
];

/// What a column is compared with: its name as the SQL writes it and the literals, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Restriction {
    column: String,
    values: Vec<String>,
}

/// The problem to send back, or `None`. `before` is the agent's document when this is a change,
/// `change` the person's message; `files` and `paths` are the example files and where they are.
/// Reading a file happens on the blocking pool.
pub(super) async fn check(
    after: &str,
    before: Option<&str>,
    change: Option<&str>,
    files: &[ExampleFileInfo],
    paths: &[String],
) -> Option<String> {
    let old = before.map(restrictions).unwrap_or_default();
    let new = restrictions(after);
    if let (Some(_), Some(change)) = (before, change) {
        if let Some(problem) = narrowing(&old, &new, change) {
            return Some(problem);
        }
    }
    // A rule that tests a value of the facts (`country == 'Vietnam'`) must name a value the data has too.
    let old = merged(old, before.map(rule_literals).unwrap_or_default());
    let new = merged(new, rule_literals(after));
    let fresh: Vec<Restriction> = new
        .iter()
        .filter_map(|restriction| {
            let known = old.iter().find(|old| old.column.eq_ignore_ascii_case(&restriction.column));
            let values: Vec<String> = restriction
                .values
                .iter()
                .filter(|value| !known.is_some_and(|old| old.values.iter().any(|v| v.eq_ignore_ascii_case(value))))
                .cloned()
                .collect();
            (!values.is_empty()).then(|| Restriction { column: restriction.column.clone(), values })
        })
        .collect();
    if fresh.is_empty() || paths.is_empty() {
        return None;
    }
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    let paths = paths.to_vec();
    tokio::task::spawn_blocking(move || unknown_values(&fresh, &names, &paths)).await.ok().flatten()
}

/// The restrictions of `first` and `second` in one list, per column (any case).
fn merged(first: Vec<Restriction>, second: Vec<Restriction>) -> Vec<Restriction> {
    let mut all = first;
    for restriction in second {
        match all.iter_mut().find(|known| known.column.eq_ignore_ascii_case(&restriction.column)) {
            Some(known) => {
                for value in restriction.values {
                    if !known.values.contains(&value) {
                        known.values.push(value);
                    }
                }
            }
            None => all.push(restriction),
        }
    }
    all
}

/// The values the rules of every `rule-check` step compare a field of the facts with:
/// `selectattr('country', 'equalto', 'Vietnam')`, `country == 'Vietnam'` and `['country'] == 'Vietnam'`.
/// A model wrote the name of a country in a rule where the data holds codes, and the run stopped on
/// a rule that could never be true.
fn rule_literals(flow_yaml: &str) -> Vec<Restriction> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let Ok(pattern) = Regex::new(
        r#"selectattr\(\s*['"](\w+)['"]\s*,\s*['"](?:equalto|eq|==)['"]\s*,\s*['"]([^'"]+)['"]\s*\)|(?:\.|\[\s*['"])(\w+)(?:['"]\s*\])?\s*==\s*['"]([^'"]+)['"]"#,
    ) else {
        return Vec::new();
    };
    let mut found: Vec<Restriction> = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        let Some(rules) = node.get("rules").and_then(Json::as_array) else { continue };
        for rule in rules {
            for field in ["when", "for_each"] {
                let Some(text) = rule.get(field).and_then(Json::as_str) else { continue };
                for capture in pattern.captures_iter(text) {
                    let (column, value) = match (capture.get(1), capture.get(3)) {
                        (Some(column), _) => (column.as_str(), &capture[2]),
                        (None, Some(column)) => (column.as_str(), &capture[4]),
                        (None, None) => continue,
                    };
                    found.push(Restriction { column: column.to_owned(), values: vec![value.to_owned()] });
                }
            }
        }
    }
    // A name the SQL itself writes as a literal (`CASE WHEN Country = 'VN' THEN 'Vietnam'`) is a value of the facts.
    let sql: String = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query"))
        .flat_map(|node| {
            let queries = node.get("queries").and_then(Json::as_array).into_iter().flatten();
            node.get("sql").and_then(Json::as_str).into_iter().chain(queries.filter_map(|q| q.get("sql")?.as_str()))
        })
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();
    for restriction in &mut found {
        restriction.values.retain(|value| !sql.contains(&format!("'{}'", value.to_lowercase())));
    }
    found.retain(|restriction| !restriction.values.is_empty());
    merged(Vec::new(), found)
}

/// Whether no `duckdb.query` step of `flow_yaml` limits a column to a list of values: everything
/// in the data is counted, so a value to "add" is in the report already when the file has it.
pub(super) fn limits_nothing(flow_yaml: &str) -> bool {
    // A country code written in the SQL (`'ID'`, in a `CASE` that names the countries) is a list too.
    let names_codes = Regex::new(r"'[A-Z]{2}'").is_ok_and(|code| code.is_match(flow_yaml));
    flow_yaml.contains("duckdb.query") && restrictions(flow_yaml).is_empty() && !names_codes
}

/// The comparisons of every `duckdb.query` step of `flow_yaml`: `WHERE col IN ('a', 'b')` and
/// `AND col = 'a'`, merged per column (any case). A column wrapped in a function, `NOT IN`, `OR`
/// and a value taken from a parameter are not read.
fn restrictions(flow_yaml: &str) -> Vec<Restriction> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let Ok(pattern) = Regex::new(
        r#"(?is)\b(?:where|and)\s+(?:[A-Za-z_]\w*\.)?("[^"]+"|[A-Za-z_]\w*)\s*(?:in\s*\(([^)]*)\)|=\s*('(?:[^']|'')*'))"#,
    ) else {
        return Vec::new();
    };
    let Ok(literal) = Regex::new(r"'((?:[^']|'')*)'") else { return Vec::new() };
    let mut merged: BTreeMap<String, Restriction> = BTreeMap::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let mut texts: Vec<&str> = node.get("sql").and_then(Json::as_str).into_iter().collect();
        if let Some(queries) = node.get("queries").and_then(Json::as_array) {
            texts.extend(queries.iter().filter_map(|query| query.get("sql").and_then(Json::as_str)));
        }
        for text in texts {
            for capture in pattern.captures_iter(text) {
                let column = capture[1].trim_matches('"').to_owned();
                let list = capture.get(2).or_else(|| capture.get(3)).map_or("", |found| found.as_str());
                let values = literal.captures_iter(list).map(|value| value[1].replace("''", "'"));
                let entry = merged
                    .entry(column.to_lowercase())
                    .or_insert_with(|| Restriction { column: column.clone(), values: Vec::new() });
                for value in values {
                    if !entry.values.contains(&value) {
                        entry.values.push(value);
                    }
                }
            }
        }
    }
    merged.into_values().collect()
}

fn has_word(message: &str, words: &[&str]) -> bool {
    message.to_lowercase().split(|character: char| !character.is_alphanumeric()).any(|word| words.contains(&word))
}

fn quoted(values: &[String]) -> String {
    values.iter().map(|value| format!("'{}'", value.replace('\'', "''"))).collect::<Vec<_>>().join(", ")
}

/// A message that adds, answered with a filter that keeps fewer values than the agent had.
fn narrowing(old: &[Restriction], new: &[Restriction], change: &str) -> Option<String> {
    if !has_word(change, ADD_WORDS) || has_word(change, RESTRICT_WORDS) {
        return None;
    }
    let mut problems = Vec::new();
    for restriction in new {
        let before = old.iter().find(|old| old.column.eq_ignore_ascii_case(&restriction.column));
        match before {
            None => problems.push(format!(
                "the change filters `{column}` to ({values}), and the SQL did not filter `{column}` before: every \
                 `{column}` value was already counted, so the report would now cover only the listed ones and drop \
                 the rest. The message adds a value, it does not ask to limit the report. Do not add the filter. If \
                 the value is already counted, reply `No change:` and say so; if you cannot tell what the person \
                 wants, reply `No change:` with one short question",
                column = restriction.column,
                values = quoted(&restriction.values),
            )),
            Some(old) => {
                let dropped: Vec<String> = old
                    .values
                    .iter()
                    .filter(|value| !restriction.values.iter().any(|new| new.eq_ignore_ascii_case(value)))
                    .cloned()
                    .collect();
                if !dropped.is_empty() {
                    let mut all = old.values.clone();
                    for value in &restriction.values {
                        if !all.iter().any(|known| known.eq_ignore_ascii_case(value)) {
                            all.push(value.clone());
                        }
                    }
                    problems.push(format!(
                        "the change replaced the values of the filter on `{column}` ({before}) with ({after}): the \
                         message adds a value, so the earlier ones stay. Write `{column} IN ({all})`",
                        column = restriction.column,
                        before = quoted(&old.values),
                        after = quoted(&restriction.values),
                        all = quoted(&all),
                    ));
                }
            }
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// The literals no example CSV that has the column holds.
fn unknown_values(fresh: &[Restriction], names: &[String], paths: &[String]) -> Option<String> {
    let mut problems = Vec::new();
    for restriction in fresh {
        // The first example CSV that has the column decides.
        let found = paths
            .iter()
            .filter(|path| {
                Path::new(path.trim())
                    .file_name()
                    .is_some_and(|name| names.iter().any(|known| *known == name.to_string_lossy()))
            })
            .find_map(|path| file_structure::column_values(Path::new(path.trim()), &restriction.column));
        let Some(ColumnValues::Few(values)) = found else { continue };
        // DuckDB compares text exactly: `'id'` matches nothing in a column that holds `ID`.
        let miscased: Vec<(&String, &String)> = restriction
            .values
            .iter()
            .filter(|value| !values.iter().any(|known| known == value.trim()))
            .filter_map(|value| {
                values.iter().find(|known| known.eq_ignore_ascii_case(value.trim())).map(|known| (value, known))
            })
            .collect();
        for (value, known) in &miscased {
            problems.push(format!(
                "`'{value}'` is not written like the value `'{known}'` of the column `{}` in the example file, and \
                 the comparison is case sensitive, so the filter would match nothing for it: compare with `'{known}'`",
                restriction.column
            ));
        }
        let unknown: Vec<&String> = restriction
            .values
            .iter()
            .filter(|value| !values.iter().any(|known| known.eq_ignore_ascii_case(value.trim())))
            .collect();
        if unknown.is_empty() {
            continue;
        }
        let codes = !values.is_empty() && values.iter().all(|value| is_code(value));
        let shape = if codes { "short codes of two or three letters" } else { "other values" };
        for value in unknown {
            let fitting = codes
                .then(|| country_code(value))
                .flatten()
                .filter(|code| values.iter().any(|known| known.eq_ignore_ascii_case(code)));
            problems.push(match fitting {
                Some(code) => format!(
                    "`{value}` is not a value of the column `{}` in the example file, which holds {shape}; the code \
                     of {value} is `{code}`: compare with `'{code}'`",
                    restriction.column
                ),
                None => format!(
                    "`{value}` is not a value of the column `{}` in the example file, which holds {shape}, so the \
                     filter would match nothing. If you cannot tell which value the person means, do not write a \
                     document: reply `No change:` and ask once which value of that column they mean",
                    restriction.column
                ),
            });
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

fn is_code(value: &str) -> bool {
    (2..=3).contains(&value.chars().count()) && value.chars().all(|character| character.is_ascii_uppercase())
}

/// The two-letter code of a country written as a name (English or Indonesian).
pub(super) fn country_code(name: &str) -> Option<&'static str> {
    let name = name.trim().to_lowercase();
    COUNTRIES.iter().find(|(names, _)| names.contains(&name.as_str())).map(|(_, code)| *code)
}

const COUNTRIES: &[(&[&str], &str)] = &[
    (&["vietnam", "viet nam"], "VN"),
    (&["indonesia"], "ID"),
    (&["philippines", "the philippines", "filipina", "filipin"], "PH"),
    (&["malaysia"], "MY"),
    (&["singapore", "singapura"], "SG"),
    (&["thailand", "thailand "], "TH"),
    (&["brunei", "brunei darussalam"], "BN"),
    (&["cambodia", "kamboja"], "KH"),
    (&["laos"], "LA"),
    (&["myanmar", "burma"], "MM"),
    (&["timor-leste", "east timor", "timor leste"], "TL"),
    (&["india"], "IN"),
    (&["china", "tiongkok"], "CN"),
    (&["japan", "jepang"], "JP"),
    (&["south korea", "korea selatan", "korea"], "KR"),
    (&["taiwan"], "TW"),
    (&["hong kong"], "HK"),
    (&["australia"], "AU"),
    (&["new zealand", "selandia baru"], "NZ"),
    (&["united states", "usa", "united states of america", "amerika serikat"], "US"),
    (&["united kingdom", "uk", "great britain", "inggris"], "GB"),
    (&["germany", "jerman"], "DE"),
    (&["france", "prancis"], "FR"),
    (&["netherlands", "belanda"], "NL"),
    (&["spain", "spanyol"], "ES"),
    (&["italy", "italia"], "IT"),
    (&["canada", "kanada"], "CA"),
    (&["brazil", "brasil"], "BR"),
    (&["mexico", "meksiko"], "MX"),
    (&["united arab emirates", "uae", "uni emirat arab"], "AE"),
    (&["saudi arabia", "arab saudi"], "SA"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(sql: &str) -> String {
        let sql: String = sql.lines().map(|line| format!("            {line}\n")).collect();
        format!("graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      queries:\n        - name: q\n          sql: |-\n{sql}")
    }

    fn restrictions_of(sql: &str) -> Vec<(String, Vec<String>)> {
        restrictions(&flow(sql)).into_iter().map(|r| (r.column, r.values)).collect()
    }

    #[test]
    fn reads_lists_and_equalities_and_skips_what_it_cannot_judge() {
        let sql = "SELECT 1 FROM tx WHERE tx.Country IN ('ID', 'PH') AND \"Brand\" = 'O''Neil' AND Segment NOT IN ('x') AND lower(Region) = 'a' AND Day = $day";
        assert_eq!(
            restrictions_of(sql),
            vec![
                ("Brand".to_owned(), vec!["O'Neil".to_owned()]),
                ("Country".to_owned(), vec!["ID".to_owned(), "PH".to_owned()]),
            ]
        );
    }

    #[test]
    fn adding_a_value_where_there_was_no_filter_is_sent_back_and_may_end_in_no_change() {
        let old = restrictions(&flow("SELECT Country FROM tx GROUP BY Country"));
        let new = restrictions(&flow("SELECT Country FROM tx WHERE Country IN ('Vietnam') GROUP BY Country"));
        let problem = narrowing(&old, &new, "Add Vietnam to the countries").unwrap();
        assert!(problem.contains("did not filter `Country` before") && problem.contains("'Vietnam'"), "{problem}");
        assert!(problem.contains("`No change:`"), "{problem}");
        // The same change in Indonesian.
        assert!(narrowing(&old, &new, "Tambahkan Vietnam ke negara").is_some());
    }

    #[test]
    fn adding_a_value_to_a_filter_keeps_the_values_it_had() {
        let old = restrictions(&flow("SELECT 1 FROM tx WHERE Country IN ('ID', 'PH')"));
        let replaced = restrictions(&flow("SELECT 1 FROM tx WHERE Country IN ('VN')"));
        let problem = narrowing(&old, &replaced, "Add Vietnam").unwrap();
        assert!(problem.contains("Country IN ('ID', 'PH', 'VN')"), "{problem}");
        let kept = restrictions(&flow("SELECT 1 FROM tx WHERE Country IN ('ID', 'PH', 'VN')"));
        assert_eq!(narrowing(&old, &kept, "Add Vietnam"), None);
    }

    #[test]
    fn a_message_that_restricts_or_does_not_add_is_left_alone() {
        let old = restrictions(&flow("SELECT 1 FROM tx"));
        let new = restrictions(&flow("SELECT 1 FROM tx WHERE Country IN ('VN')"));
        assert_eq!(narrowing(&old, &new, "Only Vietnam please"), None);
        assert_eq!(narrowing(&old, &new, "Add a filter for Vietnam only"), None);
        assert_eq!(narrowing(&old, &new, "Make it for Vietnam"), None, "not an addition");
        let replaced = restrictions(&flow("SELECT 1 FROM tx WHERE Country IN ('ID')"));
        assert_eq!(narrowing(&replaced, &new, "Replace Indonesia with Vietnam"), None);
    }

    fn rule_flow(when: &str, sql: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      sql: |-\n        {sql}\n    - id: gate\n      type: rule-check\n      rules:\n        - id: r\n          severity: error\n          when: >-\n            {when}\n"
        )
    }

    #[test]
    fn rule_literals_are_read_in_the_three_spellings_and_a_value_the_sql_writes_is_not_one() {
        let when = "facts.countries | selectattr('country', 'equalto', 'Vietnam') | list | length == 0";
        let read = |flow: &str| rule_literals(flow).into_iter().map(|r| (r.column, r.values)).collect::<Vec<_>>();
        assert_eq!(read(&rule_flow(when, "SELECT 1")), vec![("country".to_owned(), vec!["Vietnam".to_owned()])]);
        assert_eq!(
            read(&rule_flow("facts.country == 'Vietnam'", "SELECT 1")),
            vec![("country".to_owned(), vec!["Vietnam".to_owned()])]
        );
        assert_eq!(
            read(&rule_flow("facts['country'] == \"Vietnam\"", "SELECT 1")),
            vec![("country".to_owned(), vec!["Vietnam".to_owned()])]
        );
        let named = "SELECT CASE WHEN Country = 'VN' THEN 'Vietnam' END AS country FROM tx";
        assert!(read(&rule_flow(when, named)).is_empty(), "the SQL writes the name itself");
    }

    #[tokio::test]
    async fn a_rule_that_looks_for_a_country_name_where_the_column_has_codes_is_sent_back() {
        let (_dir, paths, files) = csv_dir("PH,1\nVN,3");
        let when = "facts.countries | selectattr('country', 'equalto', 'Vietnam') | list | length == 0";
        let after = rule_flow(when, "SELECT Country AS country FROM tx GROUP BY Country");
        let problem = check(&after, None, None, &files, &paths).await.unwrap();
        assert!(problem.contains("`Vietnam` is not a value of the column `country`"), "{problem}");
        assert!(problem.contains("compare with `'VN'`"), "{problem}");
        let right = after.replace("'Vietnam'", "'VN'");
        assert_eq!(check(&right, None, None, &files, &paths).await, None);
    }

    fn csv_dir(country: &str) -> (tempfile::TempDir, Vec<String>, Vec<ExampleFileInfo>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tx.csv");
        std::fs::write(&path, format!("Country,GMV\n{country}\nID,2\n")).unwrap();
        let files = vec![ExampleFileInfo { name: "tx.csv".into(), ..ExampleFileInfo::default() }];
        (dir, vec![path.to_string_lossy().into_owned()], files)
    }

    #[tokio::test]
    async fn a_country_name_where_the_column_has_codes_is_sent_back_with_the_code() {
        let (_dir, paths, files) = csv_dir("PH,1\nVN,3");
        let after = flow("SELECT 1 FROM tx WHERE Country IN ('Vietnam')");
        let problem = check(&after, None, None, &files, &paths).await.unwrap();
        assert!(problem.contains("`Vietnam` is not a value of the column `Country`"), "{problem}");
        assert!(problem.contains("compare with `'VN'`"), "{problem}");
        // Nothing of the file but its shape reaches the problem: not the other values, not a number.
        assert!(!problem.contains("PH") && !problem.contains("GMV"), "{problem}");
    }

    #[tokio::test]
    async fn a_value_with_no_fitting_code_asks_the_person_and_known_values_pass() {
        let (_dir, paths, files) = csv_dir("PH,1");
        let unknown = flow("SELECT 1 FROM tx WHERE Country IN ('Vietnam')");
        let problem = check(&unknown, None, None, &files, &paths).await.unwrap();
        assert!(problem.contains("reply `No change:` and ask once"), "{problem}");
        let known = flow("SELECT 1 FROM tx WHERE country IN ('PH', 'ID')");
        assert_eq!(check(&known, None, None, &files, &paths).await, None);
        // The same codes written in lower case match nothing: the comparison is exact.
        let lower = flow("SELECT 1 FROM tx WHERE country IN ('ph', 'ID')");
        let problem = check(&lower, None, None, &files, &paths).await.unwrap();
        assert!(problem.contains("case sensitive") && problem.contains("compare with `'PH'`"), "{problem}");
        assert_eq!(check(&unknown, None, None, &files, &[]).await, None, "no file to look at");
    }

    #[tokio::test]
    async fn a_value_the_agent_already_had_is_not_checked_again_and_an_open_column_is_not_judged() {
        let (_dir, paths, files) = csv_dir("PH,1");
        let before = flow("SELECT 1 FROM tx WHERE Country IN ('Vietnam')");
        assert_eq!(check(&before, Some(&before), Some("rename a step"), &files, &paths).await, None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tx.csv");
        let body: String = (0..100).map(|n| format!("name{n},1\n")).collect();
        std::fs::write(&path, format!("Country,GMV\n{body}")).unwrap();
        let many = vec![path.to_string_lossy().into_owned()];
        let after = flow("SELECT 1 FROM tx WHERE Country IN ('Vietnam')");
        assert_eq!(check(&after, None, None, &files, &many).await, None, "free text has no list of values");
    }

    #[test]
    fn country_names_in_english_and_indonesian_map_to_their_codes() {
        assert_eq!(country_code("Vietnam"), Some("VN"));
        assert_eq!(country_code(" singapura "), Some("SG"));
        assert_eq!(country_code("Atlantis"), None);
    }
}
