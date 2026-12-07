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

/// `JOIN <table> [alias] ON false` and the other joins on a constant (`ON 1 = 0`, `ON true`).
static CONSTANT_JOIN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)\bjoin\s+(?:"[^"]+"|[\w.]+)(?:\s+(?:as\s+)?[A-Za-z_]\w*)?\s+on\s+(false|true|[01]\s*=\s*[01])\b"#,
    )
    .ok()
});

/// The message for the model when a query of a `duckdb.query` step has a column in its own `IN`
/// list or a join on a constant; `None` when none has.
pub(super) fn always_true_problem(flow_yaml: &str) -> Option<String> {
    let document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.get("graph")?.get("nodes")?.as_array()?;
    let pattern = IN_LIST.as_ref()?;
    let mut found = Vec::new();
    let mut constant_joins = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let mut texts: Vec<&str> = node.get("sql").and_then(Json::as_str).into_iter().collect();
        if let Some(queries) = node.get("queries").and_then(Json::as_array) {
            texts.extend(queries.iter().filter_map(|query| query.get("sql").and_then(Json::as_str)));
        }
        for sql in texts {
            if let Some(join) = CONSTANT_JOIN.as_ref() {
                for captures in join.captures_iter(sql) {
                    constant_joins.push(format!(
                        "step `{id}`: `{}`",
                        captures[0].split_whitespace().collect::<Vec<_>>().join(" ")
                    ));
                }
            }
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
    let mut problems = Vec::new();
    if !found.is_empty() {
        problems.push(format!(
            "{} lists the column inside its own IN list, so the condition is true for every row and filters \
             nothing. Write the values as quoted text (for example `Country IN ('Indonesia', 'Vietnam')`)",
            found.join("; ")
        ));
    }
    if !constant_joins.is_empty() {
        problems.push(format!(
            "{} joins on a constant, so it ties no rows together: a full or cross join like that gives every row of \
             one side next to a NULL row of the other (the lists built from it repeat and fill with empty entries). \
             Read each result set in a subquery of its own (`'segments': (SELECT list({{...}}) FROM segment_summary)`) \
             or join the two on a real key",
            constant_joins.join("; ")
        ));
    }
    (!problems.is_empty()).then(|| problems.join("; "))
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
    fn a_join_on_a_constant_is_sent_back() {
        for join in ["FULL OUTER JOIN seg s ON false", "left join seg ON 1 = 0", "JOIN seg AS s ON TRUE"] {
            let problem = always_true_problem(&flow(&format!("SELECT 1 FROM t {join}"))).unwrap();
            assert!(problem.contains("joins on a constant") && problem.contains("`facts`"), "{problem}");
        }
        assert_eq!(always_true_problem(&flow("SELECT 1 FROM t JOIN seg s ON s.country = t.country")), None);
        assert_eq!(always_true_problem(&flow("SELECT 1 FROM t JOIN seg s ON s.flag = false")), None);
    }

    #[test]
    fn real_lists_and_other_columns_pass() {
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Country IN ('Indonesia', 'Vietnam')")), None);
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Country IN ('Country', 'Vietnam')")), None);
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Country IN (SELECT Country FROM u)")), None);
        assert_eq!(always_true_problem(&flow("SELECT * FROM t WHERE Region IN (Country, 'X')")), None);
    }
}
