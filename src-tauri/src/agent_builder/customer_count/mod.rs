//! "Customers" must be counted from who ordered, not from the order number.
//!
//! A retest with a strong model wrote `count(DISTINCT increment_id) AS unique_customers`: the
//! number of orders, reported as customers (1,608 "unique customers"). A customer who orders
//! twice is two orders, so the number is too high, and nobody reading the report knows. The
//! example files say which column holds the person (an email, a customer id): the count must use
//! it, and an email is hashed (`hash_columns`), never dropped, so it stays countable and unreadable.
//! When the files hold only an order number, the number is called orders, and the reply says so.

use regex::Regex;
use serde_json::Value as Json;

use super::file_structure::{is_customer_identity_column, is_order_number_column, ExampleFileInfo};
use super::sql_checks::sql_texts;

/// Words in a name that say a number counts people.
const PEOPLE_WORDS: &[&str] = &["customer", "customers", "pelanggan", "buyer", "buyers", "shopper", "shoppers"];

/// The problem to send back when a `duckdb.query` step counts an order number under a name that
/// says customers; `None` otherwise.
pub(super) fn customers_counted_by_order(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let counted = Regex::new(r#"(?is)count\s*\(\s*distinct\s+(.+?)\)\s*(?:as\s+)?"?(\w+)"?"#).ok()?;
    let mut wrong: Vec<(String, String, String)> = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let step = node.get("id").and_then(Json::as_str).unwrap_or("?");
        for sql in sql_texts(node) {
            for found in counted.captures_iter(sql) {
                let (expression, alias) = (&found[1], &found[2]);
                let says_people = alias.to_lowercase().split('_').any(|word| PEOPLE_WORDS.contains(&word));
                let column = counted_column(expression);
                if says_people && column.as_deref().is_some_and(is_order_number_column) {
                    let entry = (step.to_owned(), alias.to_owned(), column.unwrap_or_default());
                    if !wrong.contains(&entry) {
                        wrong.push(entry);
                    }
                }
            }
        }
    }
    if wrong.is_empty() {
        return None;
    }
    let identity: Vec<String> = files
        .iter()
        .flat_map(|file| &file.columns)
        .filter(|column| is_customer_identity_column(column))
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let counts = wrong
        .iter()
        .map(|(step, alias, column)| format!("`{alias}` in step `{step}` counts the order number `{column}`"))
        .collect::<Vec<_>>()
        .join("; ");
    let way_out = if identity.is_empty() {
        "The attached files have no column for the customer, so these numbers are orders: name them `orders` \
         (`unique_orders`) and say in your opening sentences that customers cannot be counted from these files, \
         or ask which column identifies a customer"
            .to_owned()
    } else {
        format!(
            "Count distinct the column of the customer instead ({}), and put it in the table's `hash_columns` (never \
             `drop_columns`: hashed, it stays countable and nobody can read it)",
            identity.iter().map(|column| format!("`{column}`")).collect::<Vec<_>>().join(", ")
        )
    };
    Some(format!(
        "{counts}: one value per order, so a customer who ordered twice is counted twice and the report calls \
         orders customers. {way_out}"
    ))
}

/// The column a `count(DISTINCT ...)` counts: the plain column, or the one after `THEN` in a
/// `CASE WHEN ... THEN col END`, without its table name.
fn counted_column(expression: &str) -> Option<String> {
    let lowered = expression.to_lowercase();
    let core = match lowered.rfind(" then ") {
        Some(at) => &expression[at + " then ".len()..],
        None => expression,
    };
    let core = core.trim().trim_end_matches(|character: char| character.is_whitespace());
    let core = core.strip_suffix("END").or_else(|| core.strip_suffix("end")).unwrap_or(core).trim();
    let name = core.rsplit('.').next()?.trim().trim_matches('"');
    (!name.is_empty() && name.chars().all(|character| character.is_alphanumeric() || character == '_'))
        .then(|| name.to_owned())
}

#[cfg(test)]
mod tests;
