//! A source the step declares and no query reads.
//!
//! The twelfth retest of the report builder declared the SKU file as a table of its `duckdb.query`
//! step, and no query read it: the report had no SKU part, and nothing said so. The person attached
//! the file and the draft carries its input, its read and its hashed columns for nothing. A table of
//! the step that no SQL of that step names is an error, and the model either reads it (the reason the
//! person gave the file) or takes it out with its input.

use serde_json::Value as Json;

use super::file_reads;
use super::sql_checks::sql_texts;

/// The problem to send back when a `duckdb.query` step has a table that none of its SQL reads.
pub(super) fn unused_tables_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let Some(tables) = node.get("tables").and_then(Json::as_object) else { continue };
        // Only a file the person attached is a source of its own: a sheet read for rows may be a
        // lookup the closing `sql` or a rule reads in a way this check cannot see.
        let tables: Vec<&String> =
            tables.iter().filter(|(_, spec)| spec.get("path").is_some()).map(|(name, _)| name).collect();
        let texts = sql_texts(node);
        if texts.is_empty() {
            continue;
        }
        let plain = texts.iter().map(|sql| file_reads::plain_sql(sql)).collect::<Vec<_>>().join("\n");
        let step = node.get("id").and_then(Json::as_str).unwrap_or("?");
        // The app adds a query `<table>_blocks` for a sheet of blocks: the table is read there.
        let unused: Vec<String> = tables
            .into_iter()
            .filter(|name| {
                !file_reads::mentions(&plain, name) && !file_reads::mentions(&plain, &format!("{name}_blocks"))
            })
            .map(|name| format!("`{name}`"))
            .collect();
        if !unused.is_empty() {
            problems.push(format!(
                "step `{step}` declares the table{} {} and no query reads {}",
                if unused.len() == 1 { "" } else { "s" },
                unused.join(", "),
                if unused.len() == 1 { "it" } else { "them" }
            ));
        }
    }
    (!problems.is_empty()).then(|| {
        format!(
            "{}. A source nothing reads gives the report a part that is empty: the person gave the file for a reason. \
             Read it in a query (and in the facts) for the part of the report it is for, or take the table and the \
             `file` input that only it uses out of the document, and say in your opening sentences which part of the \
             report that leaves out",
            problems.join("; ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = r"
graph:
  nodes:
    - id: numbers
      type: duckdb.query
      tables:
        sales: { path: 'uploads/a.csv' }
        sku: { path: 'uploads/b.parquet' }
        summary: { rows: '{{#read.data.rows#}}' }
      queries:
        - name: per_country
          sql: SELECT country, count(*) AS n FROM sales GROUP BY country
        - name: summary_blocks
          sql: SELECT * FROM summary_blocks
      sql: |
        SELECT {'x': 1} AS facts FROM per_country
";

    #[test]
    fn a_declared_table_no_query_reads_is_sent_back() {
        let problem = unused_tables_problem(FLOW).unwrap();
        assert!(problem.contains("declares the table `sku` and no query reads it"), "{problem}");
        assert!(!problem.contains("`sales`") && !problem.contains("`summary`"), "{problem}");
    }

    #[test]
    fn every_table_read_passes() {
        let flow = FLOW.replace("FROM sales GROUP", "FROM sales s JOIN sku k ON k.a = s.a GROUP");
        assert_eq!(unused_tables_problem(&flow), None);
    }
}
