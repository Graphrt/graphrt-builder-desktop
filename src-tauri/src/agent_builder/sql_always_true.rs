//! SQL conditions that can never filter anything.
//!
//! Asked to "add Vietnam" to a filter, a model wrote `WHERE Country IN ('Vietnam', Country)`: the
//! column is in its own list, so every row passes and nothing was added. The check goes back to
//! the model with the condition, so the country is put in the list as a value.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value as Json;

/// `<column> IN (<list>)`, the list without nested parentheses.
static IN_LIST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"(?is)("[^"]+"|[A-Za-z_][\w.]*)\s+IN\s*\(([^()]*)\)"#).ok());

/// The message for the model when a query of a `duckdb.query` step has a column in its own `IN`
/// list; `None` when none has.
pub(super) fn always_true_problem(flow_yaml: &str) -> Option<String> {
    let document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.get("graph")?.get("nodes")?.as_array()?;
    let pattern = IN_LIST.as_ref()?;
    let mut found = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let mut texts: Vec<&str> = node.get("sql").and_then(Json::as_str).into_iter().collect();
        if let Some(queries) = node.get("queries").and_then(Json::as_array) {
            texts.extend(queries.iter().filter_map(|query| query.get("sql").and_then(Json::as_str)));
        }
        for sql in texts {
            for captures in pattern.captures_iter(sql) {
                let column = last_name(&captures[1]);
                let list = &captures[2];
                if list.split(',').any(|item| last_name(item) == column && !item.trim().starts_with('\'')) {
                    found.push(format!(
                        "step `{id}`: `{}`",
                        captures[0].split_whitespace().collect::<Vec<_>>().join(" ")
                    ));
                }
            }
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{} lists the column inside its own IN list, so the condition is true for every row and filters \
             nothing. Write the values as quoted text (for example `Country IN ('Indonesia', 'Vietnam')`)",
            found.join("; ")
        )
    })
}

/// The last part of a possibly qualified, possibly quoted name, in lowercase.
fn last_name(text: &str) -> String {
    text.trim().rsplit('.').next().unwrap_or_default().trim().trim_matches('"').to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(sql: &str) -> String {
        format!(
            "version: \"1\"\nname: t\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - id: facts\n      type: duckdb.query\n      sql: \"{sql}\"\n  edges: []\n"
        )
    }

    #[test]
    fn a_column_in_its_own_list_is_sent_back() {
        let problem = always_true_problem(&flow("SELECT * FROM t WHERE Country IN ('Vietnam', Country)")).unwrap();
        assert!(problem.contains("`facts`") && problem.contains("filters nothing"), "{problem}");
        assert!(
            always_true_problem(&flow("SELECT * FROM t WHERE t.\\\"Country\\\" IN ('Vietnam', t.Country)")).is_some()
        );
    }

    #[test]
    fn real_lists_and_other_columns_pass() {
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Country IN ('Indonesia', 'Vietnam')")), None);
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Country IN ('Country', 'Vietnam')")), None);
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Country IN (SELECT Country FROM u)")), None);
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Region IN (Country, 'X')")), None);
    }
}
