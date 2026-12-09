//! A `rule-check` rule must not fail with an error when its value has no value.
//!
//! Round 19's p1 run stopped with `rule empty_countries: when failed: cannot calculate length of value of type none`.
//! The rule was `facts.countries | length == 0`, written to flag an empty list; but `list(...)` of a query that
//! returns no rows is NULL, not an empty list, and `length` of none is an error: the run stopped with an expression
//! error instead of the flag the rule is for. graphrt's rule-check treats a key the facts do not have as undefined
//! (a test like `is number` guards it, a list is empty), and a value that is there and null as none; changing
//! `length` to read none as empty would change every template of every agent, so the app checks the rules instead.
//! Each rule's `when` is run here, with the same expression engine, against facts whose every key is null; an error
//! is a problem for the model, with the rule, its expression and how to guard it. The facts of a SQL step are not
//! checked: the app writes their lists as empty lists ([`super::sql_mends`]).

use std::sync::Arc;

use minijinja::value::{Object, Value};
use minijinja::{Environment, UndefinedBehavior};
use serde_json::Value as Json;

/// Facts whose every key is there and null: `facts.countries` is none, as a query with no rows gives.
#[derive(Debug)]
struct EveryKeyNone;

impl Object for EveryKeyNone {
    fn get_value(self: &Arc<Self>, _key: &Value) -> Option<Value> {
        Some(Value::from(()))
    }
}

/// The values of a rule-check: each one is [`EveryKeyNone`], whatever its name.
#[derive(Debug)]
struct EveryValue;

impl Object for EveryValue {
    fn get_value(self: &Arc<Self>, _key: &Value) -> Option<Value> {
        Some(Value::from_object(EveryKeyNone))
    }
}

/// The problem to send back when a rule's `when` (one with no `for_each`, which reads the values directly) raises an
/// error against null facts; `None` when none does, or the document has no rule-check.
pub(super) fn rule_fails_on_empty_facts(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut environment = Environment::new();
    environment.set_undefined_behavior(UndefinedBehavior::Chainable);
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let Some(values) = node.get("values").and_then(Json::as_object) else { continue };
        // A fact that a SQL step writes as a list is an empty list over no rows ([`super::sql_mends`] writes it so),
        // not none, and the keys of a model step's structured answer are required by its schema: their rules are
        // safe, and the report guide's own guard (`facts.x | length == 0`) is one of them.
        let from_sql = values.values().all(|selector| {
            let source = selector.as_array().and_then(|path| path.first()).and_then(Json::as_str);
            nodes.iter().any(|other| {
                other.get("id").and_then(Json::as_str) == source
                    && matches!(other.get("type").and_then(Json::as_str), Some("duckdb.query" | "llm"))
            })
        });
        if from_sql {
            continue;
        }
        let Some(rules) = node.get("rules").and_then(Json::as_array) else { continue };
        let context = Value::from_object(EveryValue);
        for rule in rules.iter().filter(|rule| rule.get("for_each").is_none()) {
            let Some(when) = rule.get("when").and_then(Json::as_str) else { continue };
            let Ok(expression) = environment.compile_expression(when) else { continue };
            if let Err(error) = expression.eval(context.clone()) {
                let rule_id = rule.get("id").and_then(Json::as_str).unwrap_or("?");
                problems.push(format!(
                    "step `{id}`, rule `{rule_id}`: `{when}` raises an error when its value has no value ({error}), and a \
                     query with no rows gives null, not an empty list: the run would stop with that error instead of \
                     the flag the rule is for. Test for no value first, for example `<value> is none or <the test>`, \
                     or use a test that accepts none (`is number`, `is string`)"
                ));
            }
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests;
