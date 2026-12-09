//! A `$name` of a `duckdb.query` that the step does not pass.
//!
//! Rounds 22 and 23 built agents whose queries read `$month`, `$brand` and `$countries` while the step had no `params`
//! (or none of those names): the run stopped at the first query with "the SQL uses $month but `params` has no `month`",
//! after the build said it was ready. The names are all in the document, so the check is made here and goes back to
//! the model with the names and where to put them.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value as Json;

static NAME: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\$([A-Za-z_][A-Za-z0-9_]*)").ok());

/// The SQL with its quoted text taken out: a `$` inside `'...'` or `"..."` is not a parameter.
fn without_quoted(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut quote: Option<char> = None;
    for character in sql.chars() {
        match (quote, character) {
            (None, '\'' | '"') => quote = Some(character),
            (Some(open), close) if open == close => quote = None,
            (None, other) => out.push(other),
            _ => {}
        }
    }
    out
}

/// The message for the model when a query of a `duckdb.query` step reads a `$name` that the step's `params` lacks;
/// `None` when every name is passed.
pub(super) fn unbound_params_problem(flow_yaml: &str) -> Option<String> {
    let document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.get("graph")?.get("nodes")?.as_array()?;
    let name = NAME.as_ref()?;
    let mut found = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let passed: BTreeSet<&str> = node
            .get("params")
            .and_then(Json::as_object)
            .into_iter()
            .flat_map(|params| params.keys().map(String::as_str))
            .collect();
        let mut texts: Vec<&str> = node.get("sql").and_then(Json::as_str).into_iter().collect();
        if let Some(queries) = node.get("queries").and_then(Json::as_array) {
            texts.extend(queries.iter().filter_map(|query| query.get("sql").and_then(Json::as_str)));
        }
        let mut missing = BTreeSet::new();
        for sql in texts {
            let plain = without_quoted(sql);
            for captures in name.captures_iter(&plain) {
                let wanted = &captures[1];
                if !passed.contains(wanted) {
                    missing.insert(wanted.to_owned());
                }
            }
        }
        if !missing.is_empty() {
            let names: Vec<String> = missing.iter().map(|name| format!("`${name}`")).collect();
            found.push(format!(
                "step `{id}` reads {} and its `params` does not pass {}",
                names.join(", "),
                if missing.len() == 1 { "it" } else { "them" }
            ));
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{}: the run would stop at the first query. Add each name under the step's `params` with its value, for \
             example `params: {{ month: \"{{{{#start.month#}}}}\" }}`",
            found.join("; ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(step: &str) -> String {
        format!("version: \"1\"\nname: t\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n{step}\n  edges: []\n")
    }

    #[test]
    fn a_name_the_step_does_not_pass_goes_back_to_the_model() {
        let step = r#"    - id: scope
      type: duckdb.query
      queries:
        - { name: a, sql: "SELECT $month AS m, upper($countries) AS c" }
        - { name: b, sql: "SELECT 1 WHERE $brand = 'x'" }"#;
        let problem = unbound_params_problem(&flow(step)).unwrap();
        assert!(
            problem.contains("`$month`") && problem.contains("`$countries`") && problem.contains("`$brand`"),
            "{problem}"
        );
        assert!(problem.contains("step `scope`") && problem.contains("params"), "{problem}");
    }

    #[test]
    fn passed_names_and_quoted_dollars_are_fine() {
        let step = r#"    - id: scope
      type: duckdb.query
      params: { month: "{{#start.month#}}" }
      sql: "SELECT $month AS m, '$not_a_name' AS q FROM t""#;
        assert_eq!(unbound_params_problem(&flow(step)), None);
        let other = r#"    - { id: x, type: code, sql: "$month" }"#;
        assert_eq!(unbound_params_problem(&flow(other)), None, "only duckdb.query steps are read");
    }
}
