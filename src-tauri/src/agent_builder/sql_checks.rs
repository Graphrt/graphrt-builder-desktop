//! Draft checks on the SQL of `duckdb.query` steps, against the columns of the example files.
//!
//! A column the SQL names that no attached file has stops the run at the first query
//! (`Referenced column "DF Segment" not found`), and the model repeated it after a generic
//! repair. The attached files' columns are known when the draft is made, so the draft is sent
//! back then with the columns that exist. The same module holds the personal-data guards of a
//! report draft: every personal column is hashed or dropped, and the facts are checked for
//! email addresses and phone numbers before a model reads them.

use std::collections::HashSet;

use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;

/// Most similar columns named in a repair message.
const MAX_SUGGESTIONS: usize = 5;

fn duckdb_steps(nodes: &[Json]) -> impl Iterator<Item = &Json> {
    nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query"))
}

/// The step that reads the blocks of a summary sheet as named facts, with no SQL.
const BLOCKS_STEP: &str = "excel-csv.extract_blocks";

/// Steps whose output is cells of the person's sheets: the blocks of a tab, or the rows of a read.
fn block_steps(nodes: &[Json]) -> impl Iterator<Item = &Json> {
    nodes.iter().filter(|node| matches!(node.get("type").and_then(Json::as_str), Some(BLOCKS_STEP | "excel-csv.read")))
}

/// The SQL texts of a `duckdb.query` step: its closing `sql` and each query's.
pub(super) fn sql_texts(node: &Json) -> Vec<&str> {
    let mut texts: Vec<&str> = node.get("sql").and_then(Json::as_str).into_iter().collect();
    if let Some(queries) = node.get("queries").and_then(Json::as_array) {
        texts.extend(queries.iter().filter_map(|query| query.get("sql").and_then(Json::as_str)));
    }
    texts
}

/// Double-quoted identifiers of `sql` (outside single-quoted strings) and the names it gives
/// itself: `AS name`, `AS "name"`, and `name AS (` of a `WITH`.
fn identifiers(sql: &str) -> (Vec<String>, Vec<String>) {
    let chars: Vec<char> = sql.chars().collect();
    let (mut quoted, mut defined) = (Vec::new(), Vec::new());
    let mut previous_word = String::new();
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '\'' => {
                index += 1;
                while index < chars.len() {
                    if chars[index] == '\'' {
                        if chars.get(index + 1) == Some(&'\'') {
                            index += 1;
                        } else {
                            break;
                        }
                    }
                    index += 1;
                }
                index += 1;
                previous_word.clear();
            }
            '"' => {
                let mut name = String::new();
                index += 1;
                while index < chars.len() && chars[index] != '"' {
                    name.push(chars[index]);
                    index += 1;
                }
                index += 1;
                if previous_word == "as" {
                    defined.push(name);
                } else {
                    quoted.push(name);
                }
                previous_word.clear();
            }
            character if character.is_alphanumeric() || character == '_' => {
                let mut word = String::new();
                while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_') {
                    word.push(chars[index]);
                    index += 1;
                }
                let word = word.to_lowercase();
                if previous_word == "as" {
                    defined.push(word.clone());
                }
                previous_word = word;
            }
            character => {
                if !character.is_whitespace() {
                    previous_word.clear();
                }
                index += 1;
            }
        }
    }
    (quoted, defined)
}

#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Quoted(String),
    Dot,
    Comma,
    Other,
}

/// Words, dots and commas of `sql`; strings and quoted identifiers are one `Other` each.
fn tokens(sql: &str) -> Vec<Token> {
    let chars: Vec<char> = sql.chars().collect();
    let mut found = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let character = chars[index];
        if character == '\'' || character == '"' {
            index += 1;
            let mut inside = String::new();
            while index < chars.len() {
                if chars[index] == character {
                    if chars.get(index + 1) == Some(&character) {
                        index += 1;
                    } else {
                        break;
                    }
                }
                inside.push(chars[index]);
                index += 1;
            }
            index += 1;
            found.push(if character == '"' { Token::Quoted(inside) } else { Token::Other });
        } else if character.is_alphanumeric() || character == '_' {
            let mut word = String::new();
            while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_') {
                word.push(chars[index]);
                index += 1;
            }
            found.push(Token::Word(word.to_lowercase()));
        } else {
            match character {
                '.' => found.push(Token::Dot),
                ',' => found.push(Token::Comma),
                other if other.is_whitespace() => {}
                _ => found.push(Token::Other),
            }
            index += 1;
        }
    }
    found
}

/// Tables and queries of a `duckdb.query` step that its SQL uses as a value (`list(detail)`,
/// `'rows': detail`) without reading them in a `FROM` or `JOIN`: DuckDB then reports
/// `Referenced column "detail" not found`. Each is `(step, name)`.
fn tables_used_without_from(node: &Json, columns: &HashSet<String>) -> Vec<(String, String)> {
    let mut names: HashSet<String> = HashSet::new();
    if let Some(tables) = node.get("tables").and_then(Json::as_object) {
        names.extend(tables.keys().map(|name| name.to_lowercase()));
    }
    if let Some(queries) = node.get("queries").and_then(Json::as_array) {
        names.extend(queries.iter().filter_map(|query| query.get("name")?.as_str()).map(str::to_lowercase));
    }
    names.retain(|name| !columns.contains(name));
    // A table named like a column the step's own queries produce (`count(*) AS transactions`, read
    // later as `t.transactions` or as `transactions` from the query that has it) is that column
    // wherever it is read: the ninth retest sent back a draft that read `FROM transactions` and also
    // listed the `transactions` column of its own result.
    names.retain(|name| !result_columns(node).contains(name));
    let mut found: Vec<(String, String)> = Vec::new();
    for (place, sql) in sql_places(node) {
        let tokens = tokens(sql);
        let mut read: HashSet<&str> = HashSet::new();
        let mut used: Vec<&str> = Vec::new();
        let mut expecting_name = false;
        for (index, token) in tokens.iter().enumerate() {
            match token {
                Token::Word(word) if expecting_name => {
                    read.insert(word);
                    expecting_name = false;
                }
                Token::Word(word) if word == "from" || word == "join" => expecting_name = true,
                Token::Word(word) if names.contains(word.as_str()) => {
                    let qualifier = tokens.get(index + 1) == Some(&Token::Dot);
                    let after_dot = index > 0 && tokens[index - 1] == Token::Dot;
                    let defined = matches!(index.checked_sub(1).map(|before| &tokens[before]), Some(Token::Word(before)) if before == "as");
                    if !qualifier && !after_dot && !defined {
                        used.push(word);
                    }
                }
                Token::Comma if index > 0 && matches!(tokens.get(index + 1), Some(Token::Word(_))) => {
                    // `FROM a, b`: the word after a comma right after a table (or its alias) is a table.
                    let before_is_table = match index.checked_sub(1).map(|before| &tokens[before]) {
                        Some(Token::Word(word)) => {
                            read.contains(word.as_str())
                                || index >= 2
                                    && matches!(&tokens[index - 2], Token::Word(table) if read.contains(table.as_str()))
                        }
                        _ => false,
                    };
                    expecting_name = before_is_table;
                }
                _ => {}
            }
        }
        for name in used {
            if !read.contains(name) && !found.iter().any(|(_, known)| known == name) {
                found.push((place.clone(), name.to_owned()));
            }
        }
    }
    found
}

/// Where each SQL text of a step is, for a message: "its closing `sql`" or "query `name`".
fn sql_places(node: &Json) -> Vec<(String, &str)> {
    let mut texts: Vec<(String, &str)> =
        node.get("sql").and_then(Json::as_str).map(|sql| ("its closing `sql`".to_owned(), sql)).into_iter().collect();
    if let Some(queries) = node.get("queries").and_then(Json::as_array) {
        for query in queries {
            let Some(sql) = query.get("sql").and_then(Json::as_str) else { continue };
            let name = query.get("name").and_then(Json::as_str).unwrap_or("?");
            texts.push((format!("query `{name}`"), sql));
        }
    }
    texts
}

/// Names the step's SQL gives to columns (`AS name`) or reads as a column of something
/// (`alias.name`), lowercased.
fn result_columns(node: &Json) -> HashSet<String> {
    let mut names = HashSet::new();
    for sql in sql_texts(node) {
        let tokens = tokens(sql);
        for (index, token) in tokens.iter().enumerate() {
            let Token::Word(word) = token else { continue };
            let after_as = index > 0 && matches!(&tokens[index - 1], Token::Word(before) if before == "as");
            let after_dot = index > 0 && tokens[index - 1] == Token::Dot;
            if after_as || after_dot {
                names.insert(word.clone());
            }
        }
    }
    names
}

/// Words that cannot be a table's alias.
const NOT_AN_ALIAS: &[&str] = &[
    "on",
    "where",
    "join",
    "left",
    "right",
    "inner",
    "cross",
    "full",
    "outer",
    "natural",
    "group",
    "order",
    "limit",
    "using",
    "union",
    "having",
    "window",
    "qualify",
    "select",
    "from",
    "except",
    "intersect",
    "lateral",
];

/// The columns of the rows a `duckdb.query` table reads from an `excel-csv.read` step of the
/// draft, when that step reads a named sheet of an attached workbook (`None` otherwise: a file
/// table, a query result, a templated sheet, a range, no header row).
pub(super) fn rows_table_columns(
    spec: &Json,
    nodes: &[Json],
    files: &[ExampleFileInfo],
) -> Option<(String, Vec<String>)> {
    let rows = spec.get("rows")?.as_str()?;
    let step = rows.trim().strip_prefix("{{#")?.split('.').next()?;
    let read = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step))?;
    if read.get("type").and_then(Json::as_str) != Some("excel-csv.read")
        || read.get("range").is_some()
        || read.get("header_row").and_then(Json::as_u64) == Some(0)
    {
        return None;
    }
    let sheet = read.get("sheet")?.as_str()?.trim();
    let mut columns: Vec<String> = files
        .iter()
        .flat_map(|file| &file.sheet_columns)
        .filter(|candidate| candidate.sheet == sheet)
        .flat_map(|candidate| candidate.columns.iter().cloned())
        .collect();
    columns.dedup();
    (!columns.is_empty()).then(|| (sheet.to_owned(), columns))
}

/// The problem to send back when a query of a `duckdb.query` step reads a column or table its
/// tables do not have ([`super::sql_bind`]); `None` otherwise.
#[cfg(test)]
pub(super) fn sql_bind_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    sql_bind_problem_waiving(flow_yaml, files, &[])
}

/// [`sql_bind_problem`] without the checks the app gave up on ([`super::waivers`]).
pub(super) fn sql_bind_problem_waiving(flow_yaml: &str, files: &[ExampleFileInfo], waived: &[&str]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    super::sql_bind::sql_bind_problem(
        flow_yaml,
        files,
        |spec, nodes, files| {
            let (_, mut columns) = rows_table_columns(spec, nodes, files)?;
            // The rows of a sheet get a 1-based `row_number` column.
            columns.push("row_number".to_owned());
            Some(columns)
        },
        |spec, nodes, files| Some(file_table_columns(spec, nodes, files)?.1),
        waived.contains(&super::waivers::OWN_NAME),
    )
}

/// The columns a `duckdb.query` file table has: those of the attached CSV, TSV or Parquet file its
/// `path` input stands for, less the `drop_columns`; `None` when the input matches no file or one
/// of several (see [`super::input_files`]).
pub(super) fn file_table_columns(
    spec: &Json,
    nodes: &[Json],
    files: &[ExampleFileInfo],
) -> Option<(String, Vec<String>)> {
    let input = super::example_inputs::start_input_of(spec.get("path")?.as_str()?)?;
    let file = super::input_files::file_of_input(nodes, input, files)?;
    if !is_table_file(&file.name) || file.columns.is_empty() {
        return None;
    }
    let dropped = listed(spec, "drop_columns");
    let columns: Vec<String> =
        file.columns.iter().filter(|column| !dropped.contains(&column.trim().to_lowercase())).cloned().collect();
    Some((file.name.clone(), columns))
}

/// Columns a SQL text reads from a table of a sheet's rows that the sheet does not have:
/// `alias.column` of such a table, and (when every table the text reads is such a table) any
/// double-quoted column. DuckDB reports these only when the query runs
/// (`Values list "u" does not have a column named "campaign"`).
fn columns_missing_from_sheets(node: &Json, nodes: &[Json], files: &[ExampleFileInfo]) -> Vec<String> {
    let Some(tables) = node.get("tables").and_then(Json::as_object) else { return Vec::new() };
    let known: Vec<(String, String, Vec<String>)> = tables
        .iter()
        .filter_map(|(name, spec)| {
            if let Some((sheet, columns)) = rows_table_columns(spec, nodes, files) {
                return Some((name.to_lowercase(), format!("the rows of sheet \"{sheet}\""), columns));
            }
            let (file, columns) = file_table_columns(spec, nodes, files)?;
            Some((name.to_lowercase(), format!("the file `{file}`"), columns))
        })
        .collect();
    if known.is_empty() {
        return Vec::new();
    }
    let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
    let mut problems: Vec<String> = Vec::new();
    for sql in sql_texts(node) {
        let tokens = tokens(sql);
        // Aliases of the tables read in FROM / JOIN, and every table the text reads.
        let mut aliases: Vec<(String, String)> = Vec::new();
        let mut read: Vec<String> = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            let Token::Word(keyword) = token else { continue };
            if keyword != "from" && keyword != "join" {
                continue;
            }
            let Some(Token::Word(table)) = tokens.get(index + 1) else { continue };
            read.push(table.clone());
            let alias_at = if matches!(tokens.get(index + 2), Some(Token::Word(word)) if word == "as") {
                index + 3
            } else {
                index + 2
            };
            if let Some(Token::Word(alias)) = tokens.get(alias_at) {
                if !NOT_AN_ALIAS.contains(&alias.as_str()) {
                    aliases.push((alias.clone(), table.clone()));
                }
            }
            aliases.push((table.clone(), table.clone()));
        }
        let columns_of = |table: &str| known.iter().find(|(name, _, _)| name == table);
        for window in tokens.windows(3) {
            let [Token::Word(alias), Token::Dot, Token::Word(column) | Token::Quoted(column)] = window else {
                continue;
            };
            let Some((_, table)) = aliases.iter().find(|(name, _)| name == alias) else { continue };
            let Some((_, sheet, columns)) = columns_of(table) else { continue };
            if !columns.iter().any(|name| name.trim().eq_ignore_ascii_case(column.trim())) {
                problems.push(format!(
                    "step `{id}` reads `{alias}.{column}`, but table `{table}` ({sheet}) has no such \
                     column: its columns are {}",
                    quoted_list(columns)
                ));
            }
        }
        let only_sheets = !read.is_empty() && read.iter().all(|table| columns_of(table).is_some());
        if only_sheets {
            let allowed: Vec<&String> =
                read.iter().filter_map(|table| columns_of(table)).flat_map(|(_, _, columns)| columns).collect();
            let (_, defined) = identifiers(sql);
            for (index, token) in tokens.iter().enumerate() {
                let Token::Quoted(name) = token else { continue };
                let after_dot = index > 0 && tokens[index - 1] == Token::Dot;
                let lower = name.trim().to_lowercase();
                let is_own = defined.iter().any(|own| own.to_lowercase() == lower);
                if after_dot || is_own || allowed.iter().any(|column| column.trim().to_lowercase() == lower) {
                    continue;
                }
                let tables: Vec<String> = read.iter().map(|table| format!("`{table}`")).collect();
                let columns: Vec<&String> = allowed.to_vec();
                problems.push(format!(
                    "step `{id}` reads the column \"{name}\", but {} has only these columns: {}",
                    tables.join(" and "),
                    quoted_list(columns)
                ));
            }
            // Unquoted names: DuckDB matches them without case, so only the spelling can differ.
            let plain = without_params(sql);
            let lowered = plain.to_lowercase();
            let plain_tokens = self::tokens(&plain);
            let made: HashSet<String> = plain_tokens
                .windows(2)
                .filter_map(|pair| match pair {
                    [Token::Word(keyword), Token::Word(alias)] if keyword == "as" => Some(alias.clone()),
                    _ => None,
                })
                .chain(aliases.iter().flat_map(|(alias, table)| [alias.clone(), table.clone()]))
                .chain(aliases_after_a_call(&lowered))
                .collect();
            let columns: Vec<&String> = allowed.to_vec();
            let mut reported: Vec<String> = Vec::new();
            for (index, token) in plain_tokens.iter().enumerate() {
                let Token::Word(word) = token else { continue };
                let called = plain_tokens.get(index + 1).is_some_and(|next| matches!(next, Token::Other))
                    && is_called(&lowered, word);
                let qualifier = plain_tokens.get(index + 1) == Some(&Token::Dot);
                let after_dot = index > 0 && plain_tokens[index - 1] == Token::Dot;
                let numeric = word.chars().next().is_some_and(|first| first.is_ascii_digit());
                if called
                    || qualifier
                    || after_dot
                    || numeric
                    || SQL_WORDS.contains(&word.as_str())
                    || made.contains(word)
                    || columns.iter().any(|column| column.trim().to_lowercase() == *word)
                    || reported.contains(&word.to_owned())
                {
                    continue;
                }
                problems.push(format!(
                    "step `{id}` reads the column {word}, but the tables it reads have only these \
                     columns (write a name with spaces or capitals in double quotes): {}",
                    quoted_list(columns.iter().map(|column| column.as_str()))
                ));
                reported.push(word.clone());
            }
        }
    }
    problems.dedup();
    problems
}

/// `sql` with each `$name` parameter replaced by a string, so its name is not read as a column.
fn without_params(sql: &str) -> String {
    let mut plain = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '$' {
            while chars.next_if(|next| next.is_alphanumeric() || *next == '_').is_some() {}
            plain.push_str("''");
        } else {
            plain.push(character);
        }
    }
    plain
}

/// Names given without `AS` right after a closing parenthesis: `sum(x) total`.
fn aliases_after_a_call(sql: &str) -> Vec<String> {
    sql.match_indices(')')
        .filter_map(|(at, _)| {
            let rest = sql[at + 1..].trim_start();
            let word: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            (!word.is_empty()).then_some(word)
        })
        .collect()
}

/// Whether `word` is written as a function call (`count(*)`, `round (x)`) in the lowercase `sql`.
fn is_called(sql: &str, word: &str) -> bool {
    sql.match_indices(word).any(|(at, _)| {
        let before = sql[..at].chars().next_back();
        let after = sql[at + word.len()..].trim_start();
        !before.is_some_and(|character| character.is_alphanumeric() || character == '_') && after.starts_with('(')
    })
}

/// Words of SQL that are not column names: keywords, types and the functions written without
/// parentheses.
const SQL_WORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "group",
    "by",
    "order",
    "having",
    "limit",
    "offset",
    "distinct",
    "all",
    "as",
    "on",
    "join",
    "left",
    "right",
    "inner",
    "outer",
    "full",
    "cross",
    "natural",
    "using",
    "union",
    "intersect",
    "except",
    "with",
    "recursive",
    "case",
    "when",
    "then",
    "else",
    "end",
    "and",
    "or",
    "not",
    "in",
    "is",
    "null",
    "like",
    "ilike",
    "between",
    "exists",
    "true",
    "false",
    "asc",
    "desc",
    "nulls",
    "first",
    "last",
    "over",
    "partition",
    "rows",
    "range",
    "unbounded",
    "preceding",
    "following",
    "current",
    "row",
    "filter",
    "within",
    "qualify",
    "window",
    "lateral",
    "cast",
    "try_cast",
    "interval",
    "date",
    "timestamp",
    "time",
    "varchar",
    "integer",
    "int",
    "bigint",
    "double",
    "float",
    "decimal",
    "boolean",
    "text",
    "numeric",
    "real",
    "smallint",
    "tinyint",
    "hugeint",
    "any",
    "some",
    "array",
    "struct",
    "map",
    "list",
    "json",
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "second",
    "epoch",
    "similar",
    "to",
    "escape",
    "collate",
    "values",
    "default",
    "exclude",
    "replace",
    "rename",
    "only",
    "current_date",
    "current_timestamp",
    "unnest",
    "pivot",
    "unpivot",
    "tablesample",
    "using",
    "sample",
    "at",
    "zone",
];

fn quoted_list<S: AsRef<str>>(columns: impl IntoIterator<Item = S>) -> String {
    columns.into_iter().take(40).map(|column| format!("\"{}\"", column.as_ref())).collect::<Vec<_>>().join(", ")
}

fn words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Known columns that share a word with `name`, else the first few columns.
fn similar_columns<'a>(name: &str, known: &'a [String]) -> Vec<&'a String> {
    let wanted = words(name);
    let mut similar: Vec<&String> =
        known.iter().filter(|column| words(column).iter().any(|word| wanted.contains(word))).collect();
    if similar.is_empty() {
        similar = known.iter().collect();
    }
    similar.dedup();
    similar.truncate(MAX_SUGGESTIONS);
    similar
}

/// The problem to send back when a SQL step names a double-quoted column that none of the
/// attached files has and the SQL does not make itself; `None` otherwise (also without
/// example files or columns).
#[cfg(test)]
pub(super) fn sql_columns_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    sql_columns_problem_waiving(flow_yaml, files, &[])
}

/// [`sql_columns_problem`] without the checks the app gave up on ([`super::waivers`]).
pub(super) fn sql_columns_problem_waiving(
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    waived: &[&str],
) -> Option<String> {
    let known: Vec<String> = files.iter().flat_map(|file| file.columns.iter().cloned()).collect();
    if known.is_empty() {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let known_lower: HashSet<String> = known.iter().map(|column| column.trim().to_lowercase()).collect();
    let mut problems = Vec::new();
    for node in duckdb_steps(nodes) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let mut own: HashSet<String> =
            ["block", "storefront", "channel", "pos"].iter().map(|name| (*name).to_owned()).collect();
        if let Some(tables) = node.get("tables").and_then(Json::as_object) {
            own.extend(tables.keys().map(|name| name.to_lowercase()));
        }
        if let Some(queries) = node.get("queries").and_then(Json::as_array) {
            own.extend(queries.iter().filter_map(|query| query.get("name")?.as_str()).map(str::to_lowercase));
        }
        let mut quoted = Vec::new();
        for sql in sql_texts(node) {
            let (names, defined) = identifiers(sql);
            own.extend(defined.iter().map(|name| name.to_lowercase()));
            quoted.extend(names);
        }
        let table_checks = if waived.contains(&super::waivers::TABLE_AS_COLUMN) {
            Vec::new()
        } else {
            tables_used_without_from(node, &known_lower)
        };
        for (place, name) in table_checks {
            problems.push(format!(
                "step `{id}`, {place}: `{name}` is read as a column, but `{name}` is a table or an earlier query \
                 (no query of the step gives a column that name) and this SQL does not read it with FROM or JOIN: \
                 read it in a FROM (`FROM {name}`), or put the list in a subquery such as `(SELECT list(...) FROM \
                 {name})`"
            ));
        }
        let sheet_problems = columns_missing_from_sheets(node, nodes, files);
        let on_sheets = !sheet_problems.is_empty();
        problems.extend(sheet_problems);
        let mut reported: Vec<String> = Vec::new();
        for name in quoted.into_iter().filter(|_| !on_sheets) {
            let lower = name.trim().to_lowercase();
            if known_lower.contains(&lower) || own.contains(&lower) || reported.contains(&lower) {
                continue;
            }
            let similar: Vec<String> =
                similar_columns(&name, &known).iter().map(|column| format!("\"{column}\"")).collect();
            problems.push(format!(
                "step `{id}` reads the column \"{name}\", which no attached file has: use a column written as in \
                 the attached files' structure (similar: {})",
                similar.join(", ")
            ));
            reported.push(lower);
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

fn listed(spec: &Json, field: &str) -> Vec<String> {
    spec.get(field)
        .and_then(Json::as_array)
        .map(|names| names.iter().filter_map(Json::as_str).map(str::to_lowercase).collect())
        .unwrap_or_default()
}

fn is_table_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".csv", ".tsv", ".parquet"].iter().any(|extension| lower.ends_with(extension))
}

/// The problem to send back when a CSV, TSV or Parquet example file has a personal-data
/// column (by its name, or because a sampled cell held an email address or a phone number)
/// that no `duckdb.query` table hashes or drops; `None` otherwise (also for a draft with no
/// such table).
pub(super) fn personal_columns_left_open(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut handled: HashSet<String> = HashSet::new();
    let mut file_tables = false;
    for node in duckdb_steps(nodes) {
        let Some(tables) = node.get("tables").and_then(Json::as_object) else { continue };
        for spec in tables.values().filter(|spec| spec.get("path").is_some()) {
            file_tables = true;
            handled.extend(listed(spec, "hash_columns"));
            handled.extend(listed(spec, "drop_columns"));
        }
    }
    if !file_tables {
        return None;
    }
    let open: Vec<String> = files
        .iter()
        .filter(|file| is_table_file(&file.name))
        .flat_map(|file| {
            let name = file.name.clone();
            file.personal_columns.iter().map(move |column| (name.clone(), column))
        })
        .filter(|(_, column)| !handled.contains(&column.trim().to_lowercase()))
        .map(|(file, column)| format!("\"{column}\" of `{file}`"))
        .collect();
    (!open.is_empty()).then(|| {
        format!(
            "personal-data columns that no `duckdb.query` table hashes or drops: {}. Put each in `hash_columns` \
             of the table that reads its file when it is only counted or joined, otherwise in `drop_columns`; a \
             column named after something else can still hold emails or phone numbers",
            open.join(", ")
        )
    })
}

/// Every path of step `id`'s output that `node` reads: `{{#id.data.results.q.rows#}}` gives
/// `[id, data, results, q, rows]`, and so does the selector `[id, data, results, q, rows]`.
pub(super) fn read_paths(node: &Json, id: &str) -> Vec<Vec<String>> {
    let text = node.to_string();
    let mut paths = Vec::new();
    let template = format!("{{{{#{id}.");
    let mut rest = text.as_str();
    while let Some(at) = rest.find(&template) {
        let after = &rest[at + 3..];
        let inside = after.split("#}}").next().unwrap_or(after);
        paths.push(inside.split('.').map(|part| part.trim().to_owned()).collect());
        rest = &rest[at + template.len()..];
    }
    let selector = format!("[\"{id}\"");
    let mut rest = text.as_str();
    while let Some(at) = rest.find(&selector) {
        let after = &rest[at + 1..];
        let inside = after.split(']').next().unwrap_or(after);
        paths.push(inside.split(',').map(|part| part.trim().trim_matches('"').to_owned()).collect());
        rest = &rest[at + selector.len()..];
    }
    paths
}

/// Whether a `text-check` of the draft forbids emails and phone numbers in what `path` points
/// at: its `text` is that value or a value above it (`[numbers, data]` covers
/// `numbers.data.results.q.rows` and `numbers.data.value`; `[numbers, data, value]` does not
/// cover the first).
pub(super) fn pii_checked(nodes: &[Json], path: &[String]) -> bool {
    nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("text-check")).any(|node| {
        let detects: Vec<&str> = node
            .get("forbid")
            .and_then(Json::as_array)
            .map(|rules| rules.iter().filter_map(|rule| rule.get("detect")?.as_str()).collect())
            .unwrap_or_default();
        let checked: Vec<String> = match node.get("text") {
            Some(Json::Array(selector)) => selector.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
            Some(Json::String(text)) => {
                read_paths(&Json::String(text.clone()), &path[0]).into_iter().next().unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let covers = !checked.is_empty() && path.len() >= checked.len() && path[..checked.len()] == checked[..];
        covers && detects.contains(&"email") && detects.contains(&"phone")
    })
}

/// The problem to send back when something a `duckdb.query` step (or an `excel-csv.extract_blocks`
/// step, whose rows come straight from the sheet) outputs reaches a model step
/// without a `text-check` forbidding emails and phone numbers in exactly that output; `None`
/// otherwise. Nothing else stops personal data that reached the numbers (a free-text column
/// holding an address, in a file whose columns the builder cannot sample) from being sent to
/// the model: a check on one SQL step left another step's rows, 5 MB of them, going out, and a
/// check on `data.value` leaves `data.results.<query>.rows` (every row) open.
pub(super) fn facts_without_pii_check(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let is_model = |node: &Json| {
        matches!(
            node.get("type").and_then(Json::as_str),
            Some("llm" | "agent" | "question-classifier" | "parameter-extractor")
        )
    };
    let mut problems = Vec::new();
    for source in duckdb_steps(nodes).chain(block_steps(nodes)) {
        let Some(id) = source.get("id").and_then(Json::as_str) else { continue };
        // What the owner wrote (the settings table the app made from the request) is not what the people of the agent
        // hand in: a check that stops on any address would stop on the address the report is for.
        if super::owner_data::is_owner_source(source) {
            continue;
        }
        let reads_blocks = matches!(source.get("type").and_then(Json::as_str), Some(BLOCKS_STEP | "excel-csv.read"));
        // The check that leaves the contacts of a sheet's rows out covers a model that reads what it hands on, not one
        // that reads the rows themselves (item 378's rerun 4).
        let covering: Vec<Json> = if source.get("type").and_then(Json::as_str) == Some("excel-csv.read") {
            nodes.iter().filter(|node| !super::block_checks::leaves_contacts_out(node)).cloned().collect()
        } else {
            nodes.clone()
        };
        for reader in nodes.iter().filter(|node| is_model(node)) {
            let Some(path) = read_paths(reader, id).into_iter().find(|path| !pii_checked(&covering, path)) else {
                continue;
            };
            let reader_id = reader.get("id").and_then(Json::as_str).unwrap_or("?");
            let read = path.join(".");
            let advice = if reads_blocks {
                "it covers the `facts`, the `digest` and the `notes` of a sheet or its `rows`, one check for \
                 each `excel-csv.extract_blocks` or `excel-csv.read` step a model reads"
            } else {
                "it covers `value` and every query's rows, one check for each SQL step a model reads, and give the \
                 model only the small facts object of the last `sql`, never rows"
            };
            problems.push(format!(
                "the model step `{reader_id}` reads `{read}` with no personal-data check of it: add a `text-check` \
                 with `text: [{id}, data]` ({advice}), `forbid: [{{ detect: email }}, {{ detect: phone }}]` and \
                 `on_fail: error` before that model step"
            ));
        }
    }
    problems.dedup();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// The problem to send back when a report draft (SQL numbers read by a model) has no
/// `rule-check` rule of severity `error`: facts that come out empty (a filter that matched
/// nothing, a join on the wrong column) then fill the deck with nothing and the run still
/// succeeds. `None` when this app's graphrt has no `rule-check` node.
pub(super) fn facts_without_error_rule(flow_yaml: &str) -> Option<String> {
    if !crate::flow::has_rule_check_node() {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let model_reads_sql = duckdb_steps(nodes).filter_map(|sql| sql.get("id")?.as_str()).any(|id| {
        nodes
            .iter()
            .filter(|node| matches!(node.get("type").and_then(Json::as_str), Some("llm" | "agent")))
            .any(|node| !read_paths(node, id).is_empty())
    });
    if !model_reads_sql {
        return None;
    }
    let has_error_rule = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check"))
        .filter_map(|node| node.get("rules").and_then(Json::as_array))
        .flatten()
        .any(|rule| rule.get("severity").and_then(Json::as_str) == Some("error"));
    if has_error_rule {
        return None;
    }
    Some(
        "no `rule-check` rule has `severity: error`: facts that come out empty would fill the deck with nothing and \
         the run would still succeed. Add a `rule-check` over the facts with an error rule for each list the report \
         is made of, such as `when: facts.storefronts | length == 0`"
            .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, columns: &[&str], personal: &[&str]) -> ExampleFileInfo {
        ExampleFileInfo {
            name: name.into(),
            columns: columns.iter().map(|c| (*c).to_owned()).collect(),
            personal_columns: personal.iter().map(|c| (*c).to_owned()).collect(),
            ..ExampleFileInfo::default()
        }
    }

    fn step(tables: &str, sql: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      tables:\n{tables}\n      sql: >-\n        {sql}\n"
        )
    }

    const TABLE: &str = "        sales: { path: \"uploads/x\", hash_columns: [email], drop_columns: [] }";

    #[test]
    fn a_column_no_file_has_is_a_problem_naming_similar_ones() {
        let files = [file("segments.xlsx", &["Segment", "Unique Recipient"], &[])];
        let flow = step(TABLE, "SELECT \"DF Segment\", \"Unique Recipient\" AS \"recipients\" FROM sales");
        let problem = sql_columns_problem(&flow, &files).unwrap();
        assert!(problem.contains("\"DF Segment\", which no attached file has"), "{problem}");
        assert!(problem.contains("\"Segment\""), "{problem}");
        assert!(!problem.contains("recipients"), "{problem}");
    }

    #[test]
    fn a_table_used_like_a_column_without_a_from_is_a_problem() {
        let files = [file("segments.xlsx", &["Segment"], &[])];
        let tables = "        sales: { path: \"uploads/x\" }\n        detail: { rows: \"{{#r.data.rows#}}\" }";
        let bad = step(tables, "SELECT {'rows': list(detail), 'n': count(*)} AS facts FROM sales");
        let problem = sql_columns_problem(&bad, &files).unwrap();
        assert!(problem.contains("`detail` is read as a column"), "{problem}");
        for good in [
            "SELECT {'rows': (SELECT list(d) FROM detail d)} AS facts FROM sales",
            "SELECT s.segment, d.x FROM sales s JOIN detail d ON d.k = s.k",
            "SELECT detail.x FROM sales, detail",
            "SELECT count(*) FROM sales a, detail b",
        ] {
            assert_eq!(sql_columns_problem(&step(tables, good), &files), None, "{good}");
        }
    }

    fn sheet_flow(sql: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: read_uplift\n      type: excel-csv.read\n      sheet: Uplift\n      header_row: 1\n    \
             - id: numbers\n      type: duckdb.query\n      tables:\n        uplift: {{ rows: \"{{{{#read_uplift.data.rows#}}}}\" }}\n        \
             sales: {{ path: \"uploads/x\" }}\n      sql: >-\n        {sql}\n"
        )
    }

    fn workbook() -> ExampleFileInfo {
        ExampleFileInfo {
            name: "detail.xlsx".into(),
            sheets: vec!["Uplift".into(), "Summary".into()],
            sheet_columns: vec![
                crate::agent_builder::file_structure::SheetColumns {
                    sheet: "Uplift".into(),
                    columns: vec!["Campaign".into(), "Uplift %".into()],
                },
                crate::agent_builder::file_structure::SheetColumns {
                    sheet: "Summary".into(),
                    columns: vec!["DF / Type".into(), "Unique Recipient".into()],
                },
            ],
            columns: vec!["Campaign".into(), "Uplift %".into(), "DF / Type".into(), "Unique Recipient".into()],
            ..ExampleFileInfo::default()
        }
    }

    #[test]
    fn a_column_of_another_sheet_is_a_problem_for_the_rows_of_this_sheet() {
        let files = [workbook()];
        let qualified = sheet_flow("SELECT u.storefront FROM uplift u");
        let problem = sql_columns_problem(&qualified, &files).unwrap();
        assert!(problem.contains("`u.storefront`") && problem.contains("sheet \"Uplift\""), "{problem}");
        assert!(problem.contains("\"Campaign\", \"Uplift %\""), "{problem}");
        let bare = sheet_flow("SELECT \"Unique Recipient\" FROM uplift");
        let problem = sql_columns_problem(&bare, &files).unwrap();
        assert!(problem.contains("\"Unique Recipient\", but `uplift`"), "{problem}");
        for good in [
            "SELECT u.campaign, u.\"Uplift %\" FROM uplift AS u",
            "SELECT \"Campaign\" FROM uplift",
            "SELECT \"Unique Recipient\" FROM sales JOIN uplift ON true",
        ] {
            assert_eq!(sql_columns_problem(&sheet_flow(good), &files), None, "{good}");
        }
    }

    #[test]
    fn a_plain_column_the_sheet_does_not_have_is_a_problem_and_ordinary_sql_is_not() {
        let files = [workbook()];
        let wrong = sheet_flow("SELECT campaign, gmv FROM uplift");
        let problem = sql_columns_problem(&wrong, &files).unwrap();
        assert!(
            problem.contains("reads the column gmv") && !problem.contains("reads the column campaign"),
            "{problem}"
        );
        for good in [
            "SELECT campaign, sum(\"Uplift %\") total, ROUND (SUM(CAST(\"Uplift %\" AS DOUBLE)), 2) AS total, COUNT(*) AS n FROM uplift WHERE campaign <> $month AND campaign IS NOT NULL GROUP BY campaign ORDER BY total DESC LIMIT 5",
            "SELECT u.campaign, CASE WHEN u.campaign LIKE 'a%' THEN 1 ELSE 0 END AS flag FROM uplift u LEFT JOIN uplift v ON u.campaign = v.campaign",
            "SELECT {'campaign': campaign, 'rows': list(campaign ORDER BY campaign)} AS value FROM uplift",
        ] {
            assert_eq!(sql_columns_problem(&sheet_flow(good), &files), None, "{good}");
        }
    }

    #[test]
    fn a_column_the_csv_of_a_table_does_not_have_is_a_problem_but_not_when_it_is_in_another_file() {
        let csv = ExampleFileInfo {
            name: "raw-transactions.csv".into(),
            columns: vec!["storefront".into(), "gmv".into(), "customer_email".into()],
            ..ExampleFileInfo::default()
        };
        let parquet = ExampleFileInfo {
            name: "sku-2026-10.parquet".into(),
            columns: vec!["sku_code".into(), "storefront".into()],
            ..ExampleFileInfo::default()
        };
        let files = [csv, parquet];
        let flow = |sql: &str| {
            format!(
                "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - {{ variable: raw_transactions, type: file }}\n        - {{ variable: sku, type: file, label: sku-2026-10.parquet }}\n    - id: numbers\n      type: duckdb.query\n      tables:\n        tx: {{ path: \"uploads/{{{{#start.raw_transactions#}}}}\", drop_columns: [customer_email] }}\n      sql: \"{sql}\"\n"
            )
        };
        let problem = sql_columns_problem(&flow("SELECT storefront, sku_code FROM tx"), &files).unwrap();
        assert!(
            problem.contains("reads the column sku_code") && problem.contains("\"storefront\", \"gmv\""),
            "{problem}"
        );
        // A dropped column is not in the table either.
        let dropped = sql_columns_problem(&flow("SELECT customer_email FROM tx"), &files).unwrap();
        assert!(dropped.contains("customer_email") && !dropped.contains("\"customer_email\""), "{dropped}");
        assert_eq!(
            sql_columns_problem(&flow("SELECT storefront, sum(gmv) AS total FROM tx GROUP BY storefront"), &files),
            None
        );
    }

    #[test]
    fn known_columns_own_aliases_and_strings_pass() {
        let files = [file("segments.xlsx", &["Segment", "Net Sales"], &[])];
        let flow = step(
            TABLE,
            "WITH t AS (SELECT \"Net Sales\" AS \"Total Net\", 'a \"quoted\" word' AS note FROM sales) SELECT \"Total Net\", \"segment\" FROM t",
        );
        assert_eq!(sql_columns_problem(&flow, &files), None);
        assert_eq!(sql_columns_problem(&flow, &[]), None);
    }

    #[test]
    fn a_personal_column_nobody_hashes_or_drops_is_a_problem_even_with_an_innocent_name() {
        let files = [file("raw.csv", &["email", "coupon_rule_name"], &["email", "coupon_rule_name"])];
        let flow = step(TABLE, "SELECT 1");
        let problem = personal_columns_left_open(&flow, &files).unwrap();
        assert!(problem.contains("\"coupon_rule_name\" of `raw.csv`"), "{problem}");
        assert!(!problem.contains("\"email\""), "{problem}");
        let handled = step(
            "        sales: { path: \"uploads/x\", hash_columns: [email], drop_columns: [Coupon_Rule_Name] }",
            "SELECT 1",
        );
        assert_eq!(personal_columns_left_open(&handled, &files), None);
    }

    const SECOND_STEP: &str = "    - id: sku\n      type: duckdb.query\n      sql: SELECT 1\n";

    fn guard(text: &str, detects: &str) -> String {
        format!("    - id: guard_{text}\n      type: text-check\n      text: [{text}, data, value]\n      forbid: [{detects}]\n")
    }

    fn with_model(reads: &[&str], rest: &str) -> String {
        let prompt: String = reads.iter().map(|id| format!("{{{{#{id}.data.value#}}}} ")).collect();
        format!(
            "{}{SECOND_STEP}{rest}    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: user, text: \"{prompt}\" }}\n",
            step(TABLE, "SELECT 1")
        )
    }

    #[test]
    fn the_owners_settings_need_no_text_check_but_the_users_rows_next_to_them_still_do() {
        let owner = "    - id: app_settings\n      type: duckdb.query\n      tables:\n        settings:\n          path: config/settings.csv\n      sql: SELECT 1 AS facts\n";
        let reads = |ids: &[&str]| {
            let prompt: String = ids.iter().map(|id| format!("{{{{#{id}.data.value.x#}}}} ")).collect();
            format!(
                "{}{owner}    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: user, text: \"{prompt}\" }}\n",
                step(TABLE, "SELECT 1")
            )
        };
        assert_eq!(facts_without_pii_check(&reads(&["app_settings"])), None);
        let problem = facts_without_pii_check(&reads(&["app_settings", "numbers"])).unwrap();
        assert!(problem.contains("reads `numbers.data.value.x`") && !problem.contains("app_settings"), "{problem}");
    }

    #[test]
    fn each_sql_step_a_model_reads_needs_its_own_text_check_for_emails_and_phones() {
        let both = "{ detect: email }, { detect: phone }";
        let problem = facts_without_pii_check(&with_model(&["numbers"], "")).unwrap();
        assert!(problem.contains("the model step `write` reads `numbers.data.value`"), "{problem}");
        let only_email = with_model(&["numbers"], &guard("numbers", "{ detect: email }"));
        assert!(facts_without_pii_check(&only_email).is_some());
        // The check of one SQL step does not cover the rows of another (5 MB of them went out).
        let other_step = with_model(&["numbers", "sku"], &guard("numbers", both));
        let problem = facts_without_pii_check(&other_step).unwrap();
        assert!(problem.contains("reads `sku.data.value`") && !problem.contains("`numbers.data.value`"), "{problem}");
        let covered = with_model(&["numbers", "sku"], &format!("{}{}", guard("numbers", both), guard("sku", both)));
        assert_eq!(facts_without_pii_check(&covered), None);
        assert_eq!(facts_without_pii_check(&with_model(&[], "")), None);
    }

    #[test]
    fn rows_of_the_results_need_a_check_that_covers_the_whole_output() {
        let both = "{ detect: email }, { detect: phone }";
        let reads_rows = |rest: &str| {
            format!(
                "{}{rest}    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: user, text: \"{{{{#numbers.data.results.q.rows#}}}}\" }}\n",
                step(TABLE, "SELECT 1")
            )
        };
        let value_only = reads_rows(&guard("numbers", both));
        let problem = facts_without_pii_check(&value_only).unwrap();
        assert!(problem.contains("`numbers.data.results.q.rows`"), "{problem}");
        let whole = reads_rows("    - id: g\n      type: text-check\n      text: [numbers, data]\n      forbid: [{ detect: email }, { detect: phone }]\n");
        assert_eq!(facts_without_pii_check(&whole), None);
    }

    #[test]
    fn what_a_model_reads_of_a_sheet_of_blocks_needs_a_text_check_but_no_sql_is_needed() {
        let draft = |check: &str, prompt: &str| {
            format!(
                "graph:\n  nodes:\n    - {{ id: blocks, type: excel-csv.extract_blocks, input: \"uploads/x.xlsx\", sheet: Summary, digest: true }}\n{check}    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: user, text: \"{prompt}\" }}\n      grounding: {{ facts: [[blocks, data, facts]], check: numbers, on_fail: output }}\n"
            )
        };
        let digest = "{{#blocks.data.digest#}}";
        let guarded = "    - id: guard\n      type: text-check\n      text: [blocks, data]\n      forbid: [{ detect: email }, { detect: phone }]\n      on_fail: error\n";
        let narrow = "    - id: guard\n      type: text-check\n      text: [blocks, data, digest]\n      forbid: [{ detect: email }, { detect: phone }]\n";
        assert!(facts_without_pii_check(&draft(guarded, digest)).is_none());
        let open = facts_without_pii_check(&draft("", digest)).unwrap();
        assert!(open.contains("`blocks.data.digest`") && open.contains("text: [blocks, data]"), "{open}");
        // The grounding selector reads the facts too, so a check of the digest alone leaves them open.
        let facts_open = facts_without_pii_check(&draft(narrow, digest)).unwrap();
        assert!(facts_open.contains("`blocks.data.facts`"), "{facts_open}");
        // A draft with no SQL step at all is no problem for the other checks.
        assert!(facts_without_error_rule(&draft(guarded, digest)).is_none());
    }

    #[test]
    fn a_report_draft_needs_an_error_rule_when_this_graphrt_has_rule_check() {
        let draft = with_model(&["numbers"], "");
        let with_rule = with_model(
            &["numbers"],
            "    - id: qc\n      type: rule-check\n      rules:\n        - { id: empty, when: \"facts.x | length == 0\", severity: error, message: m }\n",
        );
        let only_warning = with_model(
            &["numbers"],
            "    - id: qc\n      type: rule-check\n      rules:\n        - { id: w, when: \"true\", severity: warning, message: m }\n",
        );
        if crate::flow::has_rule_check_node() {
            assert!(facts_without_error_rule(&draft).is_some());
            assert!(facts_without_error_rule(&only_warning).is_some());
            assert_eq!(facts_without_error_rule(&with_rule), None);
        } else {
            assert_eq!(facts_without_error_rule(&draft), None);
        }
        assert_eq!(facts_without_error_rule(&with_model(&[], "")), None);
    }
}
