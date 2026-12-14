//! Checks run on every draft before the builder says it is done.
//!
//! A long chat of changes showed three slips that compiled and reached the person:
//! raw template text (`{% if start.promo_pdf %} ... {% endif %}`) inside an approval card,
//! an address the model made up (`fd00:aa:bb:2250::acd9:7404`), and a saved schedule that
//! was not the one asked for ("every hour" for "every day at 10"). Each check here returns a
//! sentence for the model, which the repair rounds already know how to act on, or, for the
//! schedule (stored outside the document), a plain note for the person.

use std::net::IpAddr;

use graphrt_core::Graph;
use serde_json::Value as Json;

use super::language::Language;
use super::schedule_change;
use crate::storage::models::BuilderMessageRole;
use crate::storage::Database;

pub(crate) use dead_steps::selectors_read;
pub(super) use dead_steps::unused_result_problem;

/// Node kinds whose text the person reads as written: an approval card, a chat answer, a
/// run's result. graphrt renders `{{#…#}}` there and nothing else.
const USER_TEXT_KINDS: &[&str] = &["human-input", "answer", "end"];

/// Hostnames that only exist inside a network or on this computer.
const LOCAL_HOST_SUFFIXES: &[&str] = &[".local", ".internal", ".lan", ".home", ".corp", ".intranet"];

/// What is wrong with the draft's user-facing text and addresses, as one message for the
/// model, or `None` when nothing is. The document must already compile.
pub(super) fn draft_problem(graph: &Graph) -> Option<String> {
    let mut problems = raw_template_problems(graph);
    problems.extend(address_problems(graph));
    (!problems.is_empty()).then(|| problems.join("; "))
}

// ---------------------------------------------------------------------------------------
// Raw template text in what the person reads
// ---------------------------------------------------------------------------------------

fn raw_template_problems(graph: &Graph) -> Vec<String> {
    let mut problems = Vec::new();
    for node in graph.nodes() {
        if !USER_TEXT_KINDS.contains(&&*node.kind) {
            continue;
        }
        let mut found = Vec::new();
        collect_raw_templates(&Json::Object(node.doc.config.clone()), &mut found);
        if let Some(sample) = found.first() {
            problems.push(format!(
                "step `{id}` shows the person template code as plain text (`{sample}`): graphrt fills only \
                 `{{{{#step.output#}}}}` values there and never runs `{{% if %}}`, `{{% for %}}` or `{{{{ name }}}}`. \
                 Write the text without it, or branch with an `if-else` step and give each branch its own text",
                id = node.id
            ));
        }
    }
    problems
}

fn collect_raw_templates(value: &Json, found: &mut Vec<String>) {
    match value {
        Json::String(text) => {
            if let Some(sample) = raw_template_sample(text) {
                found.push(sample);
            }
        }
        Json::Array(items) => items.iter().for_each(|item| collect_raw_templates(item, found)),
        Json::Object(fields) => fields.values().for_each(|field| collect_raw_templates(field, found)),
        _ => {}
    }
}

/// The first Jinja statement or expression in `text`: `{% … %}`, `{# … #}` or `{{ name }}`.
/// graphrt's own `{{#step.output#}}` is not one.
fn raw_template_sample(text: &str) -> Option<String> {
    for (opening, closing) in [("{%", "%}"), ("{{", "}}")] {
        let mut rest = text;
        while let Some(start) = rest.find(opening) {
            let after = &rest[start + opening.len()..];
            // `{{#…#}}` is a graphrt reference.
            let is_reference = opening == "{{" && after.starts_with('#');
            if !is_reference {
                let end = after.find(closing).map_or(after.len().min(40), |end| end + closing.len());
                let sample: String = format!("{opening}{}", &after[..end.min(after.len())]).chars().take(48).collect();
                return Some(sample.trim().to_owned());
            }
            rest = after;
        }
    }
    None
}

// ---------------------------------------------------------------------------------------
// Addresses the model made up or that point inside a network
// ---------------------------------------------------------------------------------------

fn address_problems(graph: &Graph) -> Vec<String> {
    let mut problems = Vec::new();
    for node in graph.nodes() {
        if &*node.kind != "http-request" {
            continue;
        }
        let Some(url) = node.doc.config.get("url").and_then(Json::as_str) else { continue };
        if let Some(host) = literal_host(url).filter(|host| points_inside_a_network(host)) {
            problems.push(format!(
                "step `{id}` calls `{host}`, an address inside a network or on this computer (private, \
                 loopback, link-local or an IP number the user never gave). It is invented. Use a plugin step \
                 that covers the service, or the service's public API, or read the address from an `env` value \
                 the user fills in; never write an address you are not sure of",
                id = node.id
            ));
        }
    }
    problems
}

/// The host written out in `url`, or `None` when a reference builds it (`{{#env.URL#}}`).
fn literal_host(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.contains("{{") && trimmed.split("{{").next().is_none_or(|before| !before.contains("://")) {
        return None;
    }
    let without_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    let authority = without_scheme.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = match authority.strip_prefix('[') {
        // `[fd00::1]:8080`
        Some(bracketed) => bracketed.split(']').next()?.to_owned(),
        None if authority.matches(':').count() > 1 => authority.to_owned(), // bare IPv6
        None => authority.split(':').next()?.to_owned(),
    };
    (!host.is_empty() && !host.contains("{{")).then(|| host.to_ascii_lowercase())
}

/// Any bare IP number (private, loopback, link-local, unique-local or public: a model never
/// knows the number of a real service, so it is always made up) and names that only resolve
/// inside a network.
fn points_inside_a_network(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok()
        || host == "localhost"
        || host.ends_with(".localhost")
        || !host.contains('.')
        || LOCAL_HOST_SUFFIXES.iter().any(|suffix| host.ends_with(suffix))
}

// ---------------------------------------------------------------------------------------
// The saved schedule against what the person asked for
// ---------------------------------------------------------------------------------------

/// A sentence for the person when the agent's saved schedule is not the one the person asked for, or `None` (no schedule
/// asked, none saved, or they match). What was asked is read over the whole chat, newest last: the request that built the
/// agent, the changes asked before and `request`, the one now (item 378's rerun 11: "Senin sampai Sabtu" asked in turn 3
/// was called a mismatch with "setiap hari" of the first request in turns 4 and 5). The builder never changes a schedule
/// by itself: the person decides, so the note says what is saved and what was asked.
pub(super) fn schedule_note(db: &Database, agent_id: &str, request: &str, language: Language) -> Option<String> {
    let mut messages: Vec<String> = Vec::new();
    match db.get_agent(agent_id) {
        Ok(agent) => messages.push(agent.description),
        Err(error) => log::warn!("could not read agent {agent_id} for the schedule check: {error}"),
    }
    match db.list_builder_messages(agent_id) {
        Ok(chat) => messages.extend(
            chat.into_iter().filter(|message| message.role == BuilderMessageRole::User).map(|message| message.text),
        ),
        Err(error) => log::warn!("could not read the chat of agent {agent_id} for the schedule check: {error}"),
    }
    messages.push(request.to_owned());
    let messages: Vec<&str> = messages.iter().map(String::as_str).collect();
    // What cron cannot hold, or an hour alone, is not a schedule to compare.
    let asked = schedule_change::asked_over(&messages, language)?;
    // "monthly" with no day is read as the 1st by a build: a default, not an ask. Round 22: a saved `0 0 8 W#2 * *`
    // was called a mismatch with "on the 1st of every month" taken from the word "monthly" of the first request.
    if asked.default_day {
        return None;
    }
    let (expected_cron, asked_words) = (asked.cron, asked.words);
    let triggers = match db.list_triggers(Some(agent_id)) {
        Ok(triggers) => triggers,
        Err(error) => {
            log::warn!("could not read the schedule of agent {agent_id} for the check: {error}");
            return None;
        }
    };
    if triggers.is_empty() || triggers.iter().any(|trigger| same_cron(&trigger.cron_expression, &expected_cron)) {
        return None;
    }
    let saved = triggers.first().map(|trigger| trigger.cron_expression.clone()).unwrap_or_default();
    Some(match language {
        Language::Indonesian => format!(
            "Perhatian: jadwal yang tersimpan (`{saved}`) tidak sama dengan yang Anda minta ({asked_words}). \
             Saya tidak mengubah jadwal sendiri; ubah di halaman Jadwal, atau minta saya menyesuaikannya."
        ),
        _ => format!(
            "Heads up: the saved schedule (`{saved}`) does not match what you asked for ({asked_words}). \
             I did not change it myself; change it on the Schedule page, or ask me to adjust it."
        ),
    })
}

fn same_cron(left: &str, right: &str) -> bool {
    left.split_whitespace().eq(right.split_whitespace())
}

mod dead_steps;

#[cfg(test)]
mod tests;
