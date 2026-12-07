//! Two result sets of many rows are not put side by side with a `CROSS JOIN`.
//!
//! A retest wrote the closing query of a report as `FROM tx_country t ... CROSS JOIN
//! segment_customers sgm`, one row per country times one row per segment, and then listed the
//! countries and the segments from that product. Every country came out once per segment, and the
//! segment query (grouped by segment alone) gave the same customers under every country. The
//! tables DuckDB reads are right and the SQL runs, so nothing fails: the numbers are wrong. A
//! query of the step that groups its rows, cross joined with another that groups its rows, is sent
//! back with the two ways that are right.

use std::collections::BTreeMap;

use serde_json::Value as Json;
use sqlparser::ast::{GroupByExpr, JoinConstraint, JoinOperator, Select, SetExpr, TableFactor};

use super::sql_bind::{parse, strip_params};

fn lower(text: &str) -> String {
    text.trim().to_lowercase()
}

/// Whether the query is an aggregation with a `GROUP BY` (several rows, one per group).
fn is_grouped(sql: &str) -> bool {
    let Some(query) = parse(&strip_params(sql)) else { return false };
    let SetExpr::Select(select) = query.body.as_ref() else { return false };
    match &select.group_by {
        GroupByExpr::All(_) => true,
        GroupByExpr::Expressions(expressions, _) => !expressions.is_empty(),
    }
}

/// The name of a table factor that is a plain table or query name.
fn named(factor: &TableFactor) -> Option<String> {
    let TableFactor::Table { name, args: None, .. } = factor else { return None };
    let table = match name.0.last()? {
        sqlparser::ast::ObjectNamePart::Identifier(ident) => lower(&ident.value),
        sqlparser::ast::ObjectNamePart::Function(_) => return None,
    };
    Some(table)
}

/// Whether a join pairs every row with every row: `CROSS JOIN`, or a join whose condition is
/// always true (`ON 1 = 1`, `ON TRUE`), which a model writes to get the same product.
fn pairs_every_row(operator: &JoinOperator) -> bool {
    let constraint = match operator {
        JoinOperator::CrossJoin(_) => return true,
        JoinOperator::Join(constraint)
        | JoinOperator::Inner(constraint)
        | JoinOperator::Left(constraint)
        | JoinOperator::LeftOuter(constraint)
        | JoinOperator::Right(constraint)
        | JoinOperator::RightOuter(constraint)
        | JoinOperator::FullOuter(constraint) => constraint,
        _ => return false,
    };
    match constraint {
        JoinConstraint::On(condition) => {
            let written: String = condition.to_string().split_whitespace().collect::<String>().to_lowercase();
            written == "true" || written == "1=1"
        }
        _ => false,
    }
}

/// Pairs (earlier relation, cross joined relation) of the `FROM` of `select`, both named queries
/// that group their rows.
fn crossed_pairs(select: &Select, grouped: &BTreeMap<String, bool>) -> Vec<(String, String)> {
    let is_many = |name: &str| grouped.get(name).copied().unwrap_or(false);
    let mut found = Vec::new();
    let mut earlier: Vec<String> = Vec::new();
    for (position, from) in select.from.iter().enumerate() {
        if let Some(table) = named(&from.relation) {
            // A second item of a comma separated `FROM` is crossed with the ones before it.
            if position > 0 && is_many(&table) {
                found.extend(
                    earlier.iter().filter(|before| is_many(before)).map(|before| (before.clone(), table.clone())),
                );
            }
            earlier.push(table);
        }
        for join in &from.joins {
            let Some(table) = named(&join.relation) else { continue };
            if pairs_every_row(&join.join_operator) && is_many(&table) {
                found.extend(
                    earlier.iter().filter(|before| is_many(before)).map(|before| (before.clone(), table.clone())),
                );
            }
            earlier.push(table);
        }
    }
    found
}

/// The problem to send back when a `duckdb.query` step cross joins two of its queries that each
/// give many rows; `None` otherwise (also for SQL that cannot be read).
pub(super) fn cross_joined_groups(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let id = step.get("id").and_then(Json::as_str).unwrap_or("?");
        let mut grouped: BTreeMap<String, bool> = BTreeMap::new();
        let mut texts: Vec<(String, &str)> = Vec::new();
        for query in step.get("queries").and_then(Json::as_array).into_iter().flatten() {
            if let (Some(name), Some(sql)) =
                (query.get("name").and_then(Json::as_str), query.get("sql").and_then(Json::as_str))
            {
                grouped.insert(lower(name), is_grouped(sql));
                texts.push((name.to_owned(), sql));
            }
        }
        if let Some(sql) = step.get("sql").and_then(Json::as_str) {
            texts.push((String::new(), sql));
        }
        for (name, sql) in texts {
            let Some(query) = parse(&strip_params(sql)) else { continue };
            let SetExpr::Select(select) = query.body.as_ref() else { continue };
            let place = if name.is_empty() {
                format!("step `{id}`, closing `sql`")
            } else {
                format!("step `{id}`, query `{name}`")
            };
            for (left, right) in crossed_pairs(select, &grouped) {
                problems.push(format!(
                    "{place}: `{left}` and `{right}` are put side by side with a CROSS JOIN, and each gives one row \
                     for every group, so every row of one comes out once for each row of the other (each country is \
                     listed once per segment, and a segment's customers are the same under every country). Keep one \
                     row per country and take the segments of that country from a subquery on its country \
                     (`(SELECT list({{...}} ORDER BY segment) FROM {right} g WHERE g.country = t.country) AS \
                     segments`, with `country` in the `GROUP BY` of `{right}`), or build the two lists apart \
                     (`(SELECT list(...) FROM {left}) AS countries, (SELECT list(...) FROM {right}) AS segments`). \
                     A CROSS JOIN is for a query that gives one row"
                ));
            }
        }
    }
    problems.dedup();
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(queries: &[(&str, &str)], sql: &str) -> String {
        let queries: String = queries
            .iter()
            .map(|(name, sql)| format!("        - {{ name: {name}, sql: \"{}\" }}\n", sql.replace('"', "\\\"")))
            .collect();
        format!(
            "graph:\n  nodes:\n    - id: numbers\n      type: duckdb.query\n      queries:\n{queries}      sql: \"{}\"\n",
            sql.replace('"', "\\\"")
        )
    }

    const PER_COUNTRY: (&str, &str) = ("tx_country", "SELECT country, count(*) AS n FROM tx GROUP BY country");
    const PER_SEGMENT: (&str, &str) = ("segment_customers", "SELECT segment, count(*) AS n FROM tx GROUP BY 1");

    #[test]
    fn two_queries_of_many_rows_cross_joined_are_sent_back() {
        let draft = flow(
            &[PER_COUNTRY, PER_SEGMENT],
            "SELECT {'c': list(t.country), 's': list(g.segment)} AS value FROM tx_country t CROSS JOIN segment_customers g",
        );
        let problem = cross_joined_groups(&draft).unwrap();
        assert!(problem.contains("step `numbers`, closing `sql`: `tx_country` and `segment_customers`"), "{problem}");
        assert!(problem.contains("a subquery on its country"), "{problem}");
        // The comma form is the same join.
        let comma = flow(&[PER_COUNTRY, PER_SEGMENT], "SELECT 1 FROM tx_country t, segment_customers g");
        assert!(cross_joined_groups(&comma).is_some());
        // A join that is always true is the same product.
        let always =
            flow(&[PER_COUNTRY, PER_SEGMENT], "SELECT 1 FROM tx_country r LEFT JOIN segment_customers s ON 1 = 1");
        assert!(cross_joined_groups(&always).is_some());
        let on_true = flow(&[PER_COUNTRY, PER_SEGMENT], "SELECT 1 FROM tx_country r JOIN segment_customers s ON TRUE");
        assert!(cross_joined_groups(&on_true).is_some());
        // A query that reads the two is judged as well.
        let named = flow(
            &[PER_COUNTRY, PER_SEGMENT, ("both", "SELECT * FROM tx_country CROSS JOIN segment_customers")],
            "SELECT 1",
        );
        assert!(cross_joined_groups(&named).unwrap().contains("query `both`"));
    }

    #[test]
    fn a_query_of_one_row_may_be_cross_joined() {
        let totals = ("totals", "SELECT count(*) AS n FROM tx");
        let draft = flow(&[PER_COUNTRY, totals], "SELECT t.country, o.n FROM tx_country t CROSS JOIN totals o");
        assert_eq!(cross_joined_groups(&draft), None);
        let other_way =
            flow(&[totals, PER_SEGMENT], "SELECT o.n, g.segment FROM totals o CROSS JOIN segment_customers g");
        assert_eq!(cross_joined_groups(&other_way), None);
    }

    #[test]
    fn joins_on_a_key_and_sql_that_cannot_be_read_are_left_alone() {
        let on_key = flow(
            &[PER_COUNTRY, ("sku_country", "SELECT country, sum(x) AS s FROM sku GROUP BY country")],
            "SELECT * FROM tx_country t LEFT JOIN sku_country s ON s.country = t.country",
        );
        assert_eq!(cross_joined_groups(&on_key), None);
        assert_eq!(cross_joined_groups(&flow(&[PER_COUNTRY], "SELECT this is not sql")), None);
        assert_eq!(cross_joined_groups("not: a flow"), None);
    }
}
