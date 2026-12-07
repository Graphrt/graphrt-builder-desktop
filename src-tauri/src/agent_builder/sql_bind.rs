//! A static dry run of the SQL of `duckdb.query` steps against the columns of the example files.
//!
//! DuckDB reports a column that a query reads from a table that does not have it (`Referenced
//! column "brand_name" not found in FROM clause`), an ambiguous column, an aggregate inside another
//! and a table that does not exist only when the step runs, so the run failed after the draft was
//! accepted and a fix round often rewrote the same query. The columns of every table of a step are
//! known (the rows of a sheet, an attached CSV or Parquet file less its dropped columns) and the
//! columns an earlier query or a CTE gives are the ones it selects, so the queries are bound here
//! the way DuckDB binds them, with no data at all: the SQL text and the column names are all it
//! reads. Anything it cannot follow (a table function, a lambda, a `NATURAL` join, SQL it cannot
//! parse) leaves that query unchecked: a valid query must never be sent back.

use std::collections::HashMap;
use std::ops::ControlFlow;

use serde_json::Value as Json;
use sqlparser::ast::{
    Expr, JoinConstraint, JoinOperator, Query, Select, SelectItem, SelectItemQualifiedWildcardKind, SetExpr,
    TableFactor, TableWithJoins, Visit, Visitor,
};
use sqlparser::dialect::DuckDbDialect;
use sqlparser::parser::Parser;

use super::file_structure::ExampleFileInfo;

/// Most columns named in a message.
const MAX_LISTED: usize = 30;

/// The columns of a relation: `None` when they cannot be told.
type Columns = Option<Vec<String>>;

/// What a step's queries can read: tables and earlier queries by lowercase name.
type Catalog = HashMap<String, Columns>;

/// One relation of a `FROM`: the name its columns are reached by and its columns.
struct Relation {
    alias: String,
    columns: Columns,
}

fn lower(text: &str) -> String {
    text.trim().to_lowercase()
}

fn last_name(name: &sqlparser::ast::ObjectName) -> Option<String> {
    match name.0.last()? {
        sqlparser::ast::ObjectNamePart::Identifier(ident) => Some(lower(&ident.value)),
        sqlparser::ast::ObjectNamePart::Function(_) => None,
    }
}

/// Functions that aggregate: one inside another is a Binder Error.
const AGGREGATES: &[&str] = &[
    "sum",
    "count",
    "avg",
    "min",
    "max",
    "list",
    "array_agg",
    "string_agg",
    "group_concat",
    "first",
    "last",
    "any_value",
    "median",
    "mode",
    "stddev",
    "variance",
    "arg_max",
    "arg_min",
    "bool_and",
    "bool_or",
    "histogram",
    "list_agg",
];

/// Identifiers an expression tree reads, outside nested queries, and what could make the reading
/// unreliable.
#[derive(Default)]
struct Reads {
    unqualified: Vec<String>,
    qualified: Vec<Vec<String>>,
    nested_aggregate: Option<String>,
    opaque: bool,
    /// Tables written with a catalog or schema (`step.data.rows`), at any depth.
    qualified_tables: Vec<String>,
    query_depth: usize,
    aggregate_depth: usize,
}

impl Visitor for Reads {
    type Break = ();

    fn pre_visit_query(&mut self, _query: &Query) -> ControlFlow<()> {
        self.query_depth += 1;
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _query: &Query) -> ControlFlow<()> {
        self.query_depth -= 1;
        ControlFlow::Continue(())
    }

    fn pre_visit_relation(&mut self, relation: &sqlparser::ast::ObjectName) -> ControlFlow<()> {
        let parts: Vec<String> = relation
            .0
            .iter()
            .filter_map(|part| match part {
                sqlparser::ast::ObjectNamePart::Identifier(ident) => Some(lower(&ident.value)),
                sqlparser::ast::ObjectNamePart::Function(_) => None,
            })
            .collect();
        let builtin = ["main", "memory", "temp", "system", "information_schema", "pg_catalog"];
        if parts.len() >= 2 && !builtin.contains(&parts[0].as_str()) {
            self.qualified_tables.push(parts.join("."));
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<()> {
        if self.query_depth > 0 {
            return ControlFlow::Continue(());
        }
        match expr {
            Expr::Identifier(ident) => self.unqualified.push(lower(&ident.value)),
            Expr::CompoundIdentifier(parts) => {
                self.qualified.push(parts.iter().map(|part| lower(&part.value)).collect());
            }
            Expr::Lambda(_) => self.opaque = true,
            Expr::Function(function) => {
                let name = last_name(&function.name).unwrap_or_default();
                if AGGREGATES.contains(&name.as_str()) && function.over.is_none() {
                    if self.aggregate_depth > 0 && self.nested_aggregate.is_none() {
                        self.nested_aggregate = Some(name);
                    }
                    self.aggregate_depth += 1;
                }
            }
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn post_visit_expr(&mut self, expr: &Expr) -> ControlFlow<()> {
        if self.query_depth == 0 {
            if let Expr::Function(function) = expr {
                let name = last_name(&function.name).unwrap_or_default();
                if AGGREGATES.contains(&name.as_str()) && function.over.is_none() {
                    self.aggregate_depth = self.aggregate_depth.saturating_sub(1);
                }
            }
        }
        ControlFlow::Continue(())
    }
}

struct Binder<'a> {
    /// The step and query being bound, for the messages.
    place: String,
    problems: &'a mut Vec<String>,
    /// Whether a result named like a column it reads is left alone ([`super::waivers`]).
    skip_own_names: bool,
    /// The relations of the selects around the query being bound: a subquery may read their columns.
    outer: Vec<(String, Columns)>,
}

/// The queries written inside the expressions of a select (a scalar subquery of the projection or the
/// `WHERE`), not the ones of its `FROM`.
#[derive(Default)]
struct NestedQueries {
    found: Vec<Query>,
    depth: usize,
}

impl Visitor for NestedQueries {
    type Break = ();

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<()> {
        if self.depth == 0 {
            self.found.push(query.clone());
        }
        self.depth += 1;
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _query: &Query) -> ControlFlow<()> {
        self.depth -= 1;
        ControlFlow::Continue(())
    }
}

fn listed(columns: &[String]) -> String {
    columns.iter().take(MAX_LISTED).map(|column| format!("\"{column}\"")).collect::<Vec<_>>().join(", ")
}

impl Binder<'_> {
    /// The columns a query gives, binding it (and its CTEs) on the way.
    fn query(&mut self, query: &Query, catalog: &Catalog) -> Columns {
        let mut scope = catalog.clone();
        if let Some(with) = &query.with {
            for cte in &with.cte_tables {
                let mut columns = self.query(&cte.query, &scope);
                if !cte.alias.columns.is_empty() {
                    columns = Some(cte.alias.columns.iter().map(|column| lower(&column.name.value)).collect());
                }
                scope.insert(lower(&cte.alias.name.value), columns);
            }
        }
        self.set_expr(&query.body, &scope)
    }

    fn set_expr(&mut self, body: &SetExpr, scope: &Catalog) -> Columns {
        match body {
            SetExpr::Select(select) => self.select(select, scope),
            SetExpr::Query(query) => self.query(query, scope),
            SetExpr::SetOperation { left, right, .. } => {
                let columns = self.set_expr(left, scope);
                self.set_expr(right, scope);
                columns
            }
            _ => None,
        }
    }

    fn relation(&mut self, factor: &TableFactor, scope: &Catalog) -> Relation {
        match factor {
            TableFactor::Table { name, alias, args: None, .. } => {
                let table = last_name(name).unwrap_or_default();
                let columns = match scope.get(&table) {
                    Some(columns) => columns.clone(),
                    None => {
                        let known: Vec<String> = scope.keys().cloned().collect();
                        let mut known = known;
                        known.sort();
                        self.problems.push(format!(
                            "{}: the table `{table}` does not exist: a query reads the tables of the step and the \
                             queries written before it ({})",
                            self.place,
                            known.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
                        ));
                        None
                    }
                };
                let alias = alias.as_ref().map_or(table, |alias| lower(&alias.name.value));
                Relation { alias, columns }
            }
            TableFactor::Derived { lateral: false, subquery, alias, .. } => {
                let columns = self.query(subquery, scope);
                Relation { alias: alias.as_ref().map(|alias| lower(&alias.name.value)).unwrap_or_default(), columns }
            }
            _ => Relation { alias: String::new(), columns: None },
        }
    }

    fn select(&mut self, select: &Select, scope: &Catalog) -> Columns {
        let mut relations: Vec<Relation> = Vec::new();
        let mut using: Vec<String> = Vec::new();
        let mut opaque = false;
        for TableWithJoins { relation, joins } in &select.from {
            relations.push(self.relation(relation, scope));
            for join in joins {
                relations.push(self.relation(&join.relation, scope));
                let constraint = match &join.join_operator {
                    JoinOperator::Join(constraint)
                    | JoinOperator::Inner(constraint)
                    | JoinOperator::Left(constraint)
                    | JoinOperator::LeftOuter(constraint)
                    | JoinOperator::Right(constraint)
                    | JoinOperator::RightOuter(constraint)
                    | JoinOperator::FullOuter(constraint) => Some(constraint),
                    _ => None,
                };
                match constraint {
                    Some(JoinConstraint::Using(names) | JoinConstraint::UsingAlias(names, _)) => {
                        using.extend(names.iter().filter_map(last_name));
                    }
                    Some(JoinConstraint::Natural) => opaque = true,
                    Some(_) => {}
                    None => opaque = true,
                }
            }
        }
        opaque |= relations.iter().any(|relation| relation.columns.is_none());
        // A subquery in an expression is bound with the relations around it as its outer scope.
        let mut nested = NestedQueries::default();
        for item in &select.projection {
            let _ = match item {
                SelectItem::UnnamedExpr(expr) | SelectItem::ExprWithAlias { expr, .. } => expr.visit(&mut nested),
                _ => ControlFlow::Continue(()),
            };
        }
        for expr in select.selection.iter().chain(select.having.iter()) {
            let _ = expr.visit(&mut nested);
        }
        if !nested.found.is_empty() {
            let depth = self.outer.len();
            self.outer.extend(relations.iter().map(|relation| (relation.alias.clone(), relation.columns.clone())));
            for query in &nested.found {
                self.query(query, scope);
            }
            self.outer.truncate(depth);
        }
        let aliases: Vec<String> = select
            .projection
            .iter()
            .filter_map(|item| match item {
                SelectItem::ExprWithAlias { alias, .. } => Some(lower(&alias.value)),
                _ => None,
            })
            .collect();
        let mut reads = Reads::default();
        let _ = select.visit(&mut reads);
        if let Some(name) = &reads.nested_aggregate {
            self.problems.push(format!(
                "{}: an aggregate (`{name}`) is called inside another aggregate, which DuckDB refuses: compute the \
                 inner one in an earlier entry of `queries` and aggregate its result",
                self.place
            ));
        }
        for table in &reads.qualified_tables {
            self.problems.push(format!(
                "{}: `{table}` is not a table: a query reads only the tables named in the step's `tables` and the \
                 queries written before it, never the output of another step (pass its rows as a `rows` table)",
                self.place
            ));
        }
        if !opaque && !reads.opaque {
            self.check_reads(&reads, &relations, &aliases, &using);
            if !self.skip_own_names {
                self.check_own_names(select, &relations);
            }
        }
        self.outputs(select, &relations)
    }

    /// A result named like a column its own expression reads (`COALESCE(NULLIF(segment, ''), df) AS
    /// segment`) reads that column, not the result: when no table has such a column, DuckDB stops
    /// with `Alias with name "segment" exists, but aliases cannot be used as part of an expression`.
    /// The names of the results hide the missing column from [`Self::check_reads`], so they are
    /// looked at here.
    fn check_own_names(&mut self, select: &Select, relations: &[Relation]) {
        let known: Vec<(&String, &Vec<String>)> =
            relations.iter().filter_map(|relation| Some((&relation.alias, relation.columns.as_ref()?))).collect();
        let mut reported: Vec<String> = Vec::new();
        for item in &select.projection {
            let SelectItem::ExprWithAlias { expr, alias } = item else { continue };
            let name = lower(&alias.value);
            let mut reads = Reads::default();
            let _ = expr.visit(&mut reads);
            let is_relation = relations.iter().any(|relation| relation.alias == name);
            let held = known.iter().any(|(_, columns)| columns.contains(&name));
            if !reads.unqualified.contains(&name) || is_relation || held || reported.contains(&name) {
                continue;
            }
            self.problems.push(format!(
                "{}: the result `{name}` is computed from a column `{name}`, but no table of this query has a \
                 column with that name (DuckDB: `Alias with name \"{name}\" exists, but aliases cannot be used as \
                 part of an expression`). The tables have: {}. Read a column that exists, and give the result a \
                 name no column of its tables has (for example `{name}_name`), then read that name in the queries \
                 and the facts that follow",
                self.place,
                known
                    .iter()
                    .map(|(alias, columns)| format!("`{alias}`: {}", listed(columns)))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
            reported.push(name);
        }
    }

    fn check_reads(&mut self, reads: &Reads, relations: &[Relation], aliases: &[String], using: &[String]) {
        let known: Vec<(&String, &Vec<String>)> =
            relations.iter().filter_map(|relation| Some((&relation.alias, relation.columns.as_ref()?))).collect();
        let overview = || {
            known
                .iter()
                .map(|(alias, columns)| format!("`{alias}`: {}", listed(columns)))
                .collect::<Vec<_>>()
                .join("; ")
        };
        let mut reported: Vec<&str> = Vec::new();
        for name in &reads.unqualified {
            // A table's name or alias used alone is the row as a value (`list(t)`).
            let is_relation = relations.iter().any(|relation| relation.alias == *name);
            if aliases.contains(name) || is_relation || reported.contains(&name.as_str()) {
                continue;
            }
            let holders = known.iter().filter(|(_, columns)| columns.contains(name)).count();
            let outer_has =
                self.outer.iter().any(|(_, columns)| columns.as_ref().is_none_or(|columns| columns.contains(name)));
            if holders == 0 && outer_has {
                continue;
            }
            if holders == 0 {
                self.problems.push(format!(
                    "{}: the column `{name}` is not in the tables this query reads. They have: {}. Use one of \
                     these, select the column in the earlier query that reads the table that has it, or read that \
                     table here. A column listed in a table's `drop_columns` is removed from it: drop only \
                     personal data that the SQL never reads",
                    self.place,
                    overview()
                ));
                reported.push(name);
            } else if holders > 1 && !using.contains(name) {
                self.problems.push(format!(
                    "{}: the column `{name}` is in more than one table of this query ({}): write it with the \
                     table's alias, such as `t.{name}`",
                    self.place,
                    known
                        .iter()
                        .filter(|(_, columns)| columns.contains(name))
                        .map(|(alias, _)| format!("`{alias}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                reported.push(name);
            }
        }
        for path in &reads.qualified {
            let [first, second, ..] = path.as_slice() else { continue };
            let in_scope_column = known.iter().any(|(_, columns)| columns.contains(first));
            match known.iter().find(|(alias, _)| *alias == first) {
                Some((alias, columns)) if path.len() == 2 && !columns.contains(second) => {
                    let message = format!(
                        "{}: `{alias}` has no column `{second}`. Its columns are {}",
                        self.place,
                        listed(columns)
                    );
                    if !self.problems.contains(&message) {
                        self.problems.push(message);
                    }
                }
                Some(_) => {}
                None if in_scope_column || aliases.contains(first) => {}
                None if self.outer.iter().any(|(alias, _)| alias == first) => {}
                None => {
                    let message = format!(
                        "{}: `{first}` is neither a table of this query nor one of its columns: a query reads the \
                         tables it names in its own FROM or JOIN (here {})",
                        self.place,
                        known.iter().map(|(alias, _)| format!("`{alias}`")).collect::<Vec<_>>().join(", ")
                    );
                    if !self.problems.contains(&message) {
                        self.problems.push(message);
                    }
                }
            }
        }
    }

    /// The columns a select gives under their names; `None` when a wildcard cannot be followed.
    fn outputs(&self, select: &Select, relations: &[Relation]) -> Columns {
        let mut columns = Vec::new();
        for item in &select.projection {
            match item {
                SelectItem::ExprWithAlias { alias, .. } => columns.push(lower(&alias.value)),
                SelectItem::UnnamedExpr(Expr::Identifier(ident)) => columns.push(lower(&ident.value)),
                SelectItem::UnnamedExpr(Expr::CompoundIdentifier(parts)) => {
                    columns.push(lower(&parts.last()?.value));
                }
                SelectItem::UnnamedExpr(_) => {}
                SelectItem::Wildcard(options) => {
                    if options.opt_exclude.is_some()
                        || options.opt_except.is_some()
                        || options.opt_replace.is_some()
                        || options.opt_rename.is_some()
                        || options.opt_ilike.is_some()
                    {
                        return None;
                    }
                    for relation in relations {
                        columns.extend(relation.columns.as_ref()?.iter().cloned());
                    }
                }
                SelectItem::QualifiedWildcard(SelectItemQualifiedWildcardKind::ObjectName(name), options) => {
                    if options.opt_exclude.is_some() || options.opt_replace.is_some() {
                        return None;
                    }
                    let wanted = last_name(name)?;
                    let relation = relations.iter().find(|relation| relation.alias == wanted)?;
                    columns.extend(relation.columns.as_ref()?.iter().cloned());
                }
                _ => return None,
            }
        }
        Some(columns)
    }
}

/// The catalog of a `duckdb.query` step: its tables with their columns (`None` when unknown).
fn step_catalog(
    step: &Json,
    nodes: &[Json],
    files: &[ExampleFileInfo],
    rows: impl Fn(&Json, &[Json], &[ExampleFileInfo]) -> Option<Vec<String>>,
    file_table: impl Fn(&Json, &[Json], &[ExampleFileInfo]) -> Option<Vec<String>>,
) -> Catalog {
    let mut catalog = Catalog::new();
    if let Some(tables) = step.get("tables").and_then(Json::as_object) {
        for (name, spec) in tables {
            let columns = rows(spec, nodes, files).or_else(|| file_table(spec, nodes, files));
            catalog.insert(lower(name), columns.map(|columns| columns.iter().map(|column| lower(column)).collect()));
        }
    }
    catalog
}

pub(super) fn parse(sql: &str) -> Option<Query> {
    let statements = Parser::parse_sql(&DuckDbDialect {}, sql).ok()?;
    match statements.into_iter().next()? {
        sqlparser::ast::Statement::Query(query) => Some(*query),
        _ => None,
    }
}

/// The problem to send back when a query of a `duckdb.query` step reads a column or a table that
/// its tables do not have, names a column that two of its tables share, or calls an aggregate
/// inside another; `None` otherwise (also without example files, or for SQL that cannot be
/// followed). `rows` and `file_table` give the columns of a `tables` entry that reads the rows of
/// a sheet or a file.
pub(super) fn sql_bind_problem(
    flow_yaml: &str,
    files: &[ExampleFileInfo],
    rows: impl Fn(&Json, &[Json], &[ExampleFileInfo]) -> Option<Vec<String>>,
    file_table: impl Fn(&Json, &[Json], &[ExampleFileInfo]) -> Option<Vec<String>>,
    skip_own_names: bool,
) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let id = step.get("id").and_then(Json::as_str).unwrap_or("?");
        let mut catalog = step_catalog(step, nodes, files, &rows, &file_table);
        let mut texts: Vec<(String, &str)> = Vec::new();
        if let Some(queries) = step.get("queries").and_then(Json::as_array) {
            for query in queries {
                if let (Some(name), Some(sql)) =
                    (query.get("name").and_then(Json::as_str), query.get("sql").and_then(Json::as_str))
                {
                    texts.push((name.to_owned(), sql));
                }
            }
        }
        if let Some(sql) = step.get("sql").and_then(Json::as_str) {
            texts.push((String::new(), sql));
        }
        for (name, sql) in texts {
            let place = if name.is_empty() {
                format!("step `{id}`, closing `sql`")
            } else {
                format!("step `{id}`, query `{name}`")
            };
            let columns = match parse(&strip_params(sql)) {
                Some(query) => {
                    Binder { place, problems: &mut problems, skip_own_names, outer: Vec::new() }.query(&query, &catalog)
                }
                None => None,
            };
            if !name.is_empty() {
                catalog.insert(lower(&name), columns);
            }
        }
    }
    problems.dedup();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// `sql` with each `$name` parameter replaced by a string literal, which the parser reads as is.
pub(super) fn strip_params(sql: &str) -> String {
    let mut plain = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    let mut in_string = false;
    while let Some(character) = chars.next() {
        if character == '\'' {
            in_string = !in_string;
        }
        if character == '$' && !in_string {
            while chars.next_if(|next| next.is_alphanumeric() || *next == '_').is_some() {}
            plain.push_str("''");
        } else {
            plain.push(character);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(tables: &str, queries: &[(&str, &str)], sql: &str) -> Option<String> {
        let queries: String = queries
            .iter()
            .map(|(name, sql)| format!("        - {{ name: {name}, sql: \"{}\" }}\n", sql.replace('"', "\\\"")))
            .collect();
        let flow = format!(
            "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      tables:\n{tables}      queries:\n{queries}      sql: \"{}\"\n",
            sql.replace('"', "\\\"")
        );
        let columns = |names: &[&str]| Some(names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>());
        sql_bind_problem(
            &flow,
            &[],
            |spec, _, _| match spec.get("rows")?.as_str()? {
                "sheet" => columns(&["Campaign", "Total GMV"]),
                _ => None,
            },
            |spec, _, _| match spec.get("path")?.as_str()? {
                "tx" => columns(&["storefront", "brand", "gmv", "order_id"]),
                "sku" => columns(&["sku_code", "brand_name", "storefront"]),
                _ => None,
            },
            false,
        )
    }

    const TABLES: &str = "        tx: { path: tx }\n        sku: { path: sku }\n        seg: { rows: sheet }\n";

    #[test]
    fn a_column_the_tables_of_the_query_do_not_have_is_found_with_what_they_have() {
        let found = problem(TABLES, &[], "SELECT storefront, brand_name FROM tx").unwrap();
        assert!(found.contains("the column `brand_name` is not in the tables this query reads"), "{found}");
        assert!(found.contains("`tx`: \"storefront\", \"brand\""), "{found}");
        // From an earlier query that did not select it, and through a CTE and a derived table.
        let chained = problem(
            TABLES,
            &[("per_brand", "SELECT brand, sum(gmv) AS gmv FROM tx GROUP BY brand")],
            "SELECT brand, order_id FROM per_brand",
        )
        .unwrap();
        assert!(
            chained.contains("`order_id`") && chained.contains("query") || chained.contains("closing"),
            "{chained}"
        );
        let cte = problem(TABLES, &[], "WITH t AS (SELECT brand FROM tx) SELECT brand, gmv FROM t").unwrap();
        assert!(cte.contains("`gmv`"), "{cte}");
        let derived = problem(TABLES, &[], "SELECT d.gmv FROM (SELECT brand FROM tx) d").unwrap();
        assert!(derived.contains("`d` has no column `gmv`"), "{derived}");
        let sheet = problem(TABLES, &[], "SELECT campaign, total_gmv FROM seg").unwrap();
        assert!(sheet.contains("`total_gmv`"), "{sheet}");
    }

    #[test]
    fn shared_columns_unknown_tables_and_nested_aggregates_are_found() {
        let ambiguous =
            problem(TABLES, &[], "SELECT storefront FROM tx JOIN sku ON tx.order_id = sku.sku_code").unwrap();
        assert!(ambiguous.contains("the column `storefront` is in more than one table"), "{ambiguous}");
        let missing = problem(TABLES, &[], "SELECT x.brand FROM tx").unwrap();
        assert!(missing.contains("`x` is neither a table of this query"), "{missing}");
        let table = problem(TABLES, &[], "SELECT 1 FROM read_segment_summary").unwrap();
        assert!(table.contains("the table `read_segment_summary` does not exist"), "{table}");
        let step_output = problem(TABLES, &[], "SELECT (SELECT count(*) FROM read_seg.data.rows) AS n").unwrap();
        assert!(step_output.contains("`read_seg.data.rows` is not a table"), "{step_output}");
        let nested = problem(TABLES, &[], "SELECT sum(list(gmv)) FROM tx").unwrap();
        assert!(nested.contains("inside another aggregate"), "{nested}");
    }

    #[test]
    fn a_result_named_like_a_column_that_no_table_has_is_found() {
        // Retest 8: `segment` is the model's name for what the file calls `DF`; the table has no `segment`.
        let found = problem(
            TABLES,
            &[("per_segment", "SELECT COALESCE(NULLIF(segment, ''), NULLIF(brand, ''), 'x') AS segment, count(*) AS n FROM tx GROUP BY 1")],
            "SELECT * FROM per_segment",
        )
        .unwrap();
        assert!(
            found.contains("query `per_segment`: the result `segment` is computed from a column `segment`"),
            "{found}"
        );
        assert!(found.contains("`tx`: \"storefront\", \"brand\""), "{found}");
        assert!(found.contains("`segment_name`"), "{found}");
        // The same name, spelled with another case, and the bare form.
        assert!(problem(TABLES, &[], "SELECT Segment AS segment FROM tx").is_some());
        // Said once for a result that is read twice in its own expression.
        let twice = problem(TABLES, &[], "SELECT segment || segment AS segment FROM tx").unwrap();
        assert_eq!(twice.matches("the result `segment`").count(), 1, "{twice}");
        // A subquery's own columns are its own: the outer result may share the name.
        assert_eq!(
            problem(TABLES, &[], "SELECT upper(s.segment) AS segment FROM (SELECT brand AS segment FROM tx) s"),
            None
        );
    }

    #[test]
    fn a_subquery_inside_an_expression_is_bound_too_and_may_read_the_columns_around_it() {
        // Retest 10: the facts closed with `(SELECT list(...) FROM tx_by_country c CROSS JOIN (SELECT sum("Total TRX")
        // FROM uplift_by_campaign) u)`, and the query had renamed that column to `total_trx`.
        let found = problem(
            TABLES,
            &[("renamed", "SELECT gmv AS amount FROM tx")],
            "SELECT {'a': (SELECT list(c.amount) FROM renamed c CROSS JOIN (SELECT sum(gmv) AS g FROM renamed) u)} AS facts",
        )
        .unwrap();
        assert!(found.contains("the column `gmv` is not in the tables this query reads"), "{found}");
        // The columns of the select around it, qualified or not, are readable inside it.
        for good in [
            "SELECT t.brand, (SELECT count(*) FROM tx u WHERE u.brand = t.brand) AS n FROM tx t",
            "SELECT brand, (SELECT max(gmv) FROM tx u WHERE u.storefront = x.storefront) AS m FROM tx x",
            "SELECT {'a': (SELECT list(brand ORDER BY brand) FROM tx), 'b': (SELECT sum(gmv) FROM tx)} AS facts",
        ] {
            assert_eq!(problem(TABLES, &[], good), None, "{good}");
        }
    }

    #[test]
    fn valid_sql_and_sql_it_cannot_follow_are_left_alone() {
        for good in [
            "SELECT t.brand, sum(t.gmv) AS total, count(*) AS n FROM tx t WHERE t.gmv > 0 GROUP BY t.brand ORDER BY total DESC",
            "SELECT brand, total FROM (SELECT brand, sum(gmv) total FROM tx GROUP BY brand) WHERE total > $month",
            "WITH a AS (SELECT brand, gmv FROM tx), b AS (SELECT brand, count(*) AS n FROM a GROUP BY brand) SELECT a.brand, b.n FROM a JOIN b USING (brand)",
            "SELECT {'brands': list(brand ORDER BY brand), 'top': (SELECT max(gmv) FROM tx)} AS facts FROM tx",
            "SELECT * EXCLUDE (order_id) FROM tx",
            "SELECT list_transform(list(brand), x -> upper(x)) AS names FROM tx",
            "SELECT Campaign, \"Total GMV\" FROM seg",
            "SELECT s.campaign, row_number() OVER (ORDER BY s.campaign) AS rank FROM seg s",
            "SELECT brand, sum(gmv) FILTER (WHERE gmv > 1) AS big, strftime(CAST(now() AS DATE), '%Y-%m') AS month FROM tx GROUP BY ALL",
            "SELECT this is not sql",
            "SELECT anything FROM read_csv('x.csv')",
            "SELECT 1 FROM main.tx",
        ] {
            assert_eq!(problem(TABLES, &[], good), None, "{good}");
            if !good.contains("this is not") {
                assert!(parse(&strip_params(good)).is_some(), "the parser must read this valid SQL: {good}");
            }
        }
        // A result named like a real column it reads is fine: DuckDB reads the column.
        assert_eq!(problem(TABLES, &[], "SELECT lower(brand) AS brand, count(*) AS n FROM tx GROUP BY 1"), None);
        assert_eq!(
            problem(TABLES, &[("a", "SELECT brand AS b FROM tx")], "SELECT b FROM a"),
            None,
            "an earlier query gives the columns it selects under their names"
        );
    }
}
