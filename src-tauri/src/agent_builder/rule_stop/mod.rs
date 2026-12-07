//! A rule that guards empty facts must stop the run.
//!
//! The report guide says facts that come out empty must stop the run instead of filling a deck
//! with nothing, and asks for a `rule-check` rule of `severity: error` for it. The graphrt
//! `rule-check` only stops the run with `on_fail: error`; its default, `on_fail: output`, reports
//! the flags in the outputs and goes on. The report example of the prompt had `on_fail: output`,
//! models copied it, and a retest run "succeeded" with a flag that said "No country data was
//! found" and a deck built from nothing.
//!
//! `on_fail` belongs to the whole step, so the app picks the smallest fix that is safe:
//! - Every `severity: error` rule of the step guards empty facts (`facts.x | length == 0`): the app
//!   writes `on_fail: error` itself. Nobody wants a run that goes on after such a rule fires.
//! - The step also has an error rule of another kind (a total that does not match): the person may
//!   want that one shown at the approval, so the draft goes back to the model, which moves the
//!   empty-facts rule into its own `rule-check` with `on_fail: error` before this one.
//! - A `severity: warning` rule never stops a run and is left alone.

use regex::Regex;
use serde_json::Value as Json;

/// Whether `rule` raises when a list of the facts is empty: an error rule over the whole facts
/// (no `for_each`) whose `when` compares a length with zero.
pub(super) fn is_empty_guard(rule: &Json) -> bool {
    if rule.get("severity").and_then(Json::as_str) != Some("error") || rule.get("for_each").is_some() {
        return false;
    }
    let Some(when) = rule.get("when").and_then(Json::as_str) else { return false };
    let Ok(pattern) = Regex::new(r"length\s*(==|<=|<)\s*[01]\b|\bnot\s+[\w.]+\s*$") else { return false };
    pattern.is_match(when.trim())
}

fn is_rule_check(node: &Json) -> bool {
    node.get("type").and_then(Json::as_str) == Some("rule-check")
}

fn stops_on_error(node: &Json) -> bool {
    node.get("on_fail").and_then(Json::as_str) == Some("error")
}

fn error_rules(node: &Json) -> Vec<&Json> {
    node.get("rules")
        .and_then(Json::as_array)
        .map(|rules| rules.iter().filter(|rule| rule.get("severity").and_then(Json::as_str) == Some("error")).collect())
        .unwrap_or_default()
}

/// `on_fail: error` on every `rule-check` whose error rules all guard empty facts and that does
/// not stop yet. The document is returned as it is when nothing changes or it cannot be read.
pub(super) fn stop_on_empty_facts(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut mended = 0;
    for node in nodes.iter_mut().filter(|node| is_rule_check(node) && !stops_on_error(node)) {
        let errors = error_rules(node);
        if errors.is_empty() || !errors.iter().all(|rule| is_empty_guard(rule)) {
            continue;
        }
        if let Some(fields) = node.as_object_mut() {
            fields.insert("on_fail".to_owned(), Json::String("error".to_owned()));
            mended += 1;
        }
    }
    if mended == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{mended} rule check(s) that guard empty facts now stop the run");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after making a rule check stop: {error}");
            flow_yaml
        }
    }
}

/// Whether the rule compares two numbers of the facts with each other (`facts.a != facts.b`,
/// `item.a != item.b`): a check that the sources agree, not a guard of empty facts.
fn compares_two_numbers(rule: &Json) -> bool {
    let Some(when) = rule.get("when").and_then(Json::as_str) else { return false };
    let Some((left, right)) = when.split_once("!=").or_else(|| when.split_once("<>")) else { return false };
    let reads = |side: &str| Regex::new(r"\b[A-Za-z_]\w*\.\w+").is_ok_and(|pattern| pattern.is_match(side));
    // `facts.countries | length != 5` compares one number with a fixed one.
    reads(left) && reads(right) && !left.contains("length") && !right.contains("length")
}

/// A rule that says two sources disagree is a warning shown at the approval, not an error that stops the run:
/// the person asked to be told, and the sources of a real month rarely agree to the unit (retest 7: the check
/// of Email + WA against the CRM total stopped every run, and the person could read nothing of the report).
/// An error rule that guards empty facts, or compares a number with a fixed one, stays an error.
pub(super) fn warn_on_source_mismatch(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut softened = 0;
    for node in nodes.iter_mut().filter(|node| is_rule_check(node)) {
        for rule in node.get_mut("rules").and_then(Json::as_array_mut).into_iter().flatten() {
            if rule.get("severity").and_then(Json::as_str) == Some("error")
                && !is_empty_guard(rule)
                && compares_two_numbers(rule)
            {
                rule["severity"] = Json::String("warning".to_owned());
                softened += 1;
            }
        }
    }
    if softened == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{softened} rule(s) that compare two sources now warn instead of stopping the run");
            yaml
        }
        Err(_) => flow_yaml,
    }
}

/// A message for the model when a `rule-check` mixes an empty-facts rule with another error rule
/// and does not stop: the one `on_fail` cannot be right for both.
pub(super) fn mixed_error_rules_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| is_rule_check(node) && !stops_on_error(node)) {
        let errors = error_rules(node);
        let (guards, others): (Vec<&Json>, Vec<&Json>) = errors.into_iter().partition(|rule| is_empty_guard(rule));
        if guards.is_empty() || others.is_empty() {
            continue;
        }
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let named = |rules: &[&Json]| {
            rules
                .iter()
                .filter_map(|rule| rule.get("id").and_then(Json::as_str))
                .map(|id| format!("`{id}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        problems.push(format!(
            "`{id}` is a `rule-check` with `on_fail: output`, so the run goes on after its error rule(s) {} \
             (empty facts) and fills the deck with nothing. Move those into their own `rule-check` before `{id}` with \
             `on_fail: error` (it stops the run), and keep {} in `{id}` so they show in the result",
            named(&guards),
            named(&others)
        ));
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests;
