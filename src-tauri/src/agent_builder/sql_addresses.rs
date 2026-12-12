//! A recipient's address does not belong in a query whose result is checked for personal data.
//!
//! Item 375's uc09 wrote the CFO's address into its SQL (`SELECT 'cfo@...' AS cfo_email`); the text check that forbids
//! emails in what the model reads then failed every run. The address of the person who receives the result is a
//! setting or an input of the run, not a column the data query makes.

use serde_json::Value as Json;

fn has_address(sql: &str) -> Option<String> {
    sql.split(|character: char| character.is_whitespace() || "'\",()".contains(character)).find_map(|word| {
        let (name, host) = word.split_once('@')?;
        (!name.is_empty() && host.contains('.') && host.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-'))
            .then(|| word.to_owned())
    })
}

/// The problem to send back when a `duckdb.query` writes an email address in its SQL while a `text-check` forbids emails.
pub(super) fn address_in_query_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let forbids_email = nodes.iter().any(|node| {
        node.get("type").and_then(Json::as_str) == Some("text-check")
            && node.get("forbid").is_some_and(|forbid| forbid.to_string().contains("email"))
    });
    if !forbids_email {
        return None;
    }
    let problems: Vec<String> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query"))
        .filter_map(|node| {
            let id = node.get("id").and_then(Json::as_str)?;
            let address = super::sql_checks::sql_texts(node).into_iter().find_map(has_address)?;
            Some(format!(
                "step `{id}` writes the address `{address}` in its SQL, and a `text-check` fails any email address in the data. \
                 Put the address of the person who receives the result in a setting (`env`) or a run input, and read it where \
                 the message is sent, never in a query"
            ))
        })
        .collect();
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(sql: &str, check: bool) -> String {
        let check_node = if check {
            "    - { id: guard, type: text-check, text: [q, data], forbid: [ { detect: email } ] }\n"
        } else {
            ""
        };
        format!("graph:\n  nodes:\n    - {{ id: q, type: duckdb.query, sql: \"{sql}\" }}\n{check_node}  edges: []\n")
    }

    #[test]
    fn an_address_in_a_query_that_is_checked_for_emails_goes_back() {
        let problem = address_in_query_problem(&flow("SELECT 'cfo@example.test' AS cfo_email", true)).unwrap();
        assert!(problem.contains("`cfo@example.test`") && problem.contains("step `q`"), "{problem}");
    }

    #[test]
    fn no_check_or_no_address_is_fine() {
        assert_eq!(address_in_query_problem(&flow("SELECT 'cfo@example.test' AS cfo_email", false)), None);
        assert_eq!(address_in_query_problem(&flow("SELECT total FROM sales WHERE a = 'x @ y'", true)), None);
    }
}
