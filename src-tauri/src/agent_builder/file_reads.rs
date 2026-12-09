//! Where a `duckdb.query` step reads the person's files, for the checks of what a query leaves out.
//!
//! A query that reads a file table directly (`FROM transactions`) sees every row of the file: every
//! month, every brand, every market. The checks of the period ([`super::period_scope`]), of the
//! brands ([`super::scope_columns`]) and of money ([`super::currency`]) all need the same three
//! things: which file a query reads, what the query filters or groups by, and the text of the query
//! without its string literals. They are here once.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;

/// One query (or closing `sql`) of a step that reads a file table.
pub(super) struct FileRead<'a> {
    pub step: &'a str,
    /// "query `per_country`" or "its closing `sql`".
    pub place: String,
    /// The SQL as written, for the words that need its case.
    pub sql: &'a str,
    /// The table name the SQL reads (`transactions`).
    pub table: String,
    pub file: &'a ExampleFileInfo,
}

fn static_regex(cell: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

/// `sql` lower-cased, with the text of every string literal and comment removed (`'ID'` becomes
/// `''`), so a word inside a literal is never taken for a column.
pub(super) fn plain_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    let mut in_string = false;
    while let Some(character) = chars.next() {
        if in_string {
            if character == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                } else {
                    in_string = false;
                    out.push('\'');
                }
            }
            continue;
        }
        match character {
            '\'' => {
                in_string = true;
                out.push('\'');
            }
            '-' if chars.peek() == Some(&'-') => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            other => out.extend(other.to_lowercase()),
        }
    }
    out
}

/// The tables `sql` reads after `FROM` and `JOIN`, lower-cased.
pub(super) fn tables_read(plain: &str) -> Vec<String> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    let mut found: Vec<String> = Vec::new();
    let Some(pattern) = static_regex(&PATTERN, r#"\b(?:from|join)\s+"?(\w+)"?"#) else { return found };
    for caught in pattern.captures_iter(plain) {
        let name = caught[1].to_owned();
        if !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// Every query of every `duckdb.query` step that reads a table made of an attached file
/// (`path: uploads/{{#start.<input>#}}`), once per file table it reads.
pub(super) fn file_reads<'a>(nodes: &'a [Json], files: &'a [ExampleFileInfo]) -> Vec<FileRead<'a>> {
    let mut found = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let step = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let Some(tables) = node.get("tables").and_then(Json::as_object) else { continue };
        let mut places: Vec<(String, &str)> = Vec::new();
        if let Some(queries) = node.get("queries").and_then(Json::as_array) {
            for query in queries {
                let Some(sql) = query.get("sql").and_then(Json::as_str) else { continue };
                let name = query.get("name").and_then(Json::as_str).unwrap_or("?");
                places.push((format!("query `{name}`"), sql));
            }
        }
        if let Some(sql) = node.get("sql").and_then(Json::as_str) {
            places.push(("its closing `sql`".to_owned(), sql));
        }
        for (place, sql) in places {
            let read = tables_read(&plain_sql(sql));
            for (name, spec) in tables {
                if !read.contains(&name.to_lowercase()) {
                    continue;
                }
                let Some(input) =
                    spec.get("path").and_then(Json::as_str).and_then(super::example_inputs::start_input_of)
                else {
                    continue;
                };
                let Some(file) = super::input_files::file_of_input(nodes, input, files) else { continue };
                found.push(FileRead { step, place: place.clone(), sql, table: name.clone(), file });
            }
        }
    }
    found
}

/// The part of `plain` that can filter rows: from the first `WHERE`, `ON`, `HAVING` or `QUALIFY`.
fn filter_part(plain: &str) -> &str {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    match static_regex(&PATTERN, r"\b(?:where|on|having|qualify)\b").and_then(|pattern| pattern.find(plain)) {
        Some(found) => &plain[found.start()..],
        None => "",
    }
}

fn escaped(column: &str) -> String {
    regex::escape(&column.trim().trim_matches('"').to_lowercase())
}

/// The part of `plain` where rows are filtered (from its first `where`, `on` or `having`).
pub(super) fn filter_text_of(plain: &str) -> &str {
    filter_part(plain)
}

/// Whether `plain` compares `column` with something in a `WHERE`, `ON` or `HAVING`: `= 'ID'`,
/// `IN (...)`, `= $brand`, `lower(column) = ...`, `column BETWEEN ...`.
pub(super) fn filters(plain: &str, column: &str) -> bool {
    let part = filter_part(plain);
    if part.is_empty() {
        return false;
    }
    let pattern = format!(
        r#"(?:^|[^\w."])(?:\w+\.)?"?{column}"?\s*\)?\s*(?:=|<>|!=|<=|>=|<|>|in\b|not\s+in\b|like\b|ilike\b|between\b|is\b)"#,
        column = escaped(column)
    );
    if Regex::new(&pattern).is_ok_and(|regex| regex.is_match(part)) {
        return true;
    }
    // The column inside a function that tests it against a list or a pattern: `list_contains(string_split($brands, ','),
    // replace(DF, ' ', ''))` (round 24: a filter by the person's own list, not found, so "the brand filter" stayed open).
    let tested = format!(
        r#"(?:list_contains|array_contains|list_has|contains|starts_with|ends_with|regexp_matches|regexp_full_match)\s*\([^;]*?(?:^|[^\w."])(?:\w+\.)?"?{column}"?\b"#,
        column = escaped(column)
    );
    Regex::new(&tested).is_ok_and(|regex| regex.is_match(part))
}

/// Whether `plain` groups by `column` (`GROUP BY country`, `GROUP BY ALL` over a query that names it).
pub(super) fn groups_by(plain: &str, column: &str) -> bool {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    let word = Regex::new(&format!(r#"(?:^|[^\w])(?:\w+\.)?"?{}"?(?:$|[^\w])"#, escaped(column)));
    let Ok(word) = word else { return false };
    let Some(groups) =
        static_regex(&PATTERN, r"group\s+by\s+([^;]*?)(?:\bhaving\b|\border\s+by\b|\blimit\b|\bqualify\b|\)|$)")
    else {
        return false;
    };
    groups.captures_iter(plain).any(|caught| {
        let listed = caught[1].trim();
        if listed == "all" {
            word.is_match(plain)
        } else {
            word.is_match(listed)
        }
    })
}

/// Whether `plain` mentions `column` at all, as a word.
pub(super) fn mentions(plain: &str, column: &str) -> bool {
    Regex::new(&format!(r#"(?:^|[^\w])"?{}"?(?:$|[^\w])"#, escaped(column))).is_ok_and(|regex| regex.is_match(plain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_are_removed_and_case_is_folded() {
        assert_eq!(plain_sql("SELECT 'DF = 1' AS X -- Note\nFROM T"), "select '' as x \nfrom t");
    }

    #[test]
    fn a_filter_is_a_comparison_after_where_not_a_select_word() {
        let sql = plain_sql("SELECT DF, count(*) FROM t WHERE DF IN ('A', 'B') GROUP BY DF");
        assert!(filters(&sql, "DF"));
        assert!(groups_by(&sql, "DF"));
        let only_selected = plain_sql("SELECT DF AS storefront, count(*) FROM t GROUP BY Country");
        assert!(!filters(&only_selected, "DF"));
        assert!(!groups_by(&only_selected, "DF"));
        assert!(filters(&plain_sql("SELECT 1 FROM t WHERE lower(brand) = $brand"), "brand"));
        assert!(!filters(&plain_sql("SELECT 1 FROM t WHERE brand_id = 3"), "brand"));
    }

    #[test]
    fn the_tables_read_are_those_after_from_and_join() {
        let sql = plain_sql("SELECT * FROM transactions t JOIN \"Rates\" r ON r.c = t.c");
        assert_eq!(tables_read(&sql), vec!["transactions".to_owned(), "rates".to_owned()]);
    }
}
