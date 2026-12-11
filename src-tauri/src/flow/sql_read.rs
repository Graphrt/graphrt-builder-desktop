//! Whether a database or warehouse query step only reads, so it needs no approval before it.
//!
//! A `bigquery.query` and its like run whatever SQL they are given: the plugins hold back writes for
//! agent tools only, never for a step. The step reads only when its SQL is written out in the step,
//! is one `SELECT` (with its `WITH`, `UNION` and subqueries) and calls only functions known to read
//! (`sql_read_functions.yaml`). Whatever the check cannot be sure of asks first: SQL built from values
//! of the run, a second statement, comments and escapes a server may read another way, table
//! functions, `SELECT … INTO`, row locks and every other statement.

use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Map, Value as Json};
use sqlparser::ast::{Expr, ObjectName, ObjectNamePart, Query, SetExpr, Statement, TableFactor, Visit, Visitor};
use sqlparser::dialect::{
    BigQueryDialect, ClickHouseDialect, Dialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect, SnowflakeDialect,
};
use sqlparser::parser::Parser;

const FUNCTIONS: &str = include_str!("sql_read_functions.yaml");

#[derive(Debug, Deserialize)]
struct FunctionList {
    functions: String,
}

/// The listed functions in lower case. An unreadable list allows no function at all.
fn reading_functions() -> &'static HashSet<String> {
    static PARSED: OnceLock<HashSet<String>> = OnceLock::new();
    PARSED.get_or_init(|| match serde_saphyr::from_str::<FunctionList>(FUNCTIONS) {
        Ok(list) => list.functions.split_whitespace().map(str::to_lowercase).collect(),
        Err(error) => {
            log::error!("sql_read_functions.yaml is not valid: {error}");
            HashSet::new()
        }
    })
}

/// The step kinds that run SQL to read rows: the config field with the SQL, and its dialect.
fn sql_of(kind: &str) -> Option<(&'static str, Box<dyn Dialect>)> {
    let (field, dialect): (_, Box<dyn Dialect>) = match kind {
        "bigquery.query" => ("sql", Box::new(BigQueryDialect {})),
        "snowflake.execute" => ("statement", Box::new(SnowflakeDialect {})),
        "postgres.query" => ("sql", Box::new(PostgreSqlDialect {})),
        "mysql.query" => ("sql", Box::new(MySqlDialect {})),
        "sqlite.query" => ("sql", Box::new(SQLiteDialect {})),
        "clickhouse.query" => ("sql", Box::new(ClickHouseDialect {})),
        _ => return None,
    };
    Some((field, dialect))
}

/// Whether a step of this kind and config is a query that only reads (see the module docs).
pub(super) fn only_reads(kind: &str, config: &Map<String, Json>) -> bool {
    let Some((field, dialect)) = sql_of(kind) else { return false };
    let Some(sql) = config.get(field).and_then(Json::as_str) else { return false };
    is_one_reading_select(kind, sql, dialect.as_ref())
}

fn is_one_reading_select(kind: &str, sql: &str, dialect: &dyn Dialect) -> bool {
    let sql = sql.trim();
    let sql = sql.strip_suffix(';').unwrap_or(sql);
    if may_be_read_another_way(sql) || (kind == "snowflake.execute" && sql.contains("->>")) {
        return false;
    }
    let Ok(statements) = Parser::parse_sql(dialect, sql) else { return false };
    let [statement @ Statement::Query(_)] = statements.as_slice() else { return false };
    statement.visit(&mut ReadingOnly { statements: 0 }).is_continue()
}

/// Text that the parser here and the server may split differently: a second statement, a
/// `{{#…#}}` value, comments (`/* */`, `#`, `--x`), escapes, dollar quotes and a carriage return
/// of its own (it ends a comment for a server). Snowflake's `->>`, which runs the next statement,
/// is refused by the caller: other databases use it to read JSON.
fn may_be_read_another_way(sql: &str) -> bool {
    [";", "{{", "/*", "#", "\\", "$$"].iter().any(|mark| sql.contains(mark))
        || sql.replace("\r\n", "\n").contains('\r')
        || sql.split("--").skip(1).any(|after| after.chars().next().is_some_and(|next| !next.is_whitespace()))
}

/// Stops at the first part of a query that is not known to only read.
struct ReadingOnly {
    statements: usize,
}

impl Visitor for ReadingOnly {
    type Break = ();

    fn pre_visit_statement(&mut self, _statement: &Statement) -> ControlFlow<()> {
        self.statements += 1;
        // Only the query itself: a statement inside it is a write (`WITH x AS (DELETE …)`).
        stop_unless(self.statements == 1)
    }

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<()> {
        stop_unless(
            query.locks.is_empty()
                && query.settings.is_none()
                && query.format_clause.is_none()
                && query.pipe_operators.is_empty()
                && body_reads(&query.body),
        )
    }

    fn pre_visit_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<()> {
        stop_unless(matches!(
            factor,
            // A name with arguments is a table function (`url(…)`, `remote(…)`).
            TableFactor::Table { args: None, .. }
                | TableFactor::Derived { .. }
                | TableFactor::NestedJoin { .. }
                | TableFactor::UNNEST { .. }
                | TableFactor::Pivot { .. }
                | TableFactor::Unpivot { .. }
        ))
    }

    fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<()> {
        stop_unless(match expr {
            Expr::Function(function) => is_reading_function(&function.name),
            // `sequence.NEXTVAL` moves the sequence on.
            Expr::CompoundIdentifier(parts) => {
                parts.last().is_some_and(|part| !part.value.eq_ignore_ascii_case("nextval"))
            }
            _ => true,
        })
    }
}

fn stop_unless(reads: bool) -> ControlFlow<()> {
    if reads {
        ControlFlow::Continue(())
    } else {
        ControlFlow::Break(())
    }
}

/// A `SELECT` without `INTO`, a set of them or listed values; never a write inside a query.
fn body_reads(body: &SetExpr) -> bool {
    match body {
        SetExpr::Select(select) => select.into.is_none(),
        SetExpr::SetOperation { left, right, .. } => body_reads(left) && body_reads(right),
        SetExpr::Query(_) | SetExpr::Values(_) | SetExpr::Table(_) => true,
        SetExpr::Insert(_) | SetExpr::Update(_) | SetExpr::Delete(_) | SetExpr::Merge(_) => false,
    }
}

/// An unqualified function of the list (BigQuery's `SAFE.` prefix aside).
fn is_reading_function(name: &ObjectName) -> bool {
    let parts: Option<Vec<&str>> = name
        .0
        .iter()
        .map(|part| match part {
            ObjectNamePart::Identifier(ident) => Some(ident.value.as_str()),
            ObjectNamePart::Function(_) => None,
        })
        .collect();
    let function = match parts.as_deref() {
        Some([function]) => function,
        Some([prefix, function]) if prefix.eq_ignore_ascii_case("safe") => function,
        _ => return false,
    };
    reading_functions().contains(&function.to_lowercase())
}

#[cfg(test)]
mod tests;
