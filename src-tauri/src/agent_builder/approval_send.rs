//! An approval whose button promises a send leads to a step that sends.
//!
//! Item 378's uc08 (rerun 10) and uc09 (rerun 9) came back with a `human-input` step whose approve button said "Kirim Email
//! ke Peserta" or "Approve and Send" and an edge from it to the end: the person pressed it and nothing was sent. The reply
//! said the email would go out. The document says what the agent does, so this reads the document and not the reply: for every
//! approve button whose title promises a send, a step of a channel plugin (the catalog's plugins with a message-sending
//! operation) or an `http-request` that posts must be reachable from the button. Waivable and soft ([`super::waivers`]); an
//! agent that still has such a button after that is marked not ready ([`super::readiness`]).
//!
//! The words of a button title are in `approval_send.yaml`, not in code.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value as Json;

use super::channels::Channel;

#[derive(Debug, Deserialize)]
struct Words {
    send_words: Vec<String>,
}

fn send_words() -> &'static [String] {
    static PARSED: OnceLock<Words> = OnceLock::new();
    &PARSED
        .get_or_init(|| {
            serde_saphyr::from_str::<Words>(include_str!("approval_send.yaml")).unwrap_or_else(|error| {
                log::error!("approval_send.yaml is not valid: {error}");
                Words { send_words: Vec::new() }
            })
        })
        .send_words
}

fn promises_a_send(title: &str) -> bool {
    let lowered = title.to_lowercase();
    lowered
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| !word.is_empty() && send_words().iter().any(|known| known == word))
}

/// Whether a step sends: a step of a plugin of `channels`, or an `http-request` that is not a read.
fn sends(node: &Json, channels: &[Channel]) -> bool {
    let Some(kind) = node.get("type").and_then(Json::as_str) else { return false };
    if kind == "http-request" {
        let method = node.get("method").and_then(Json::as_str).unwrap_or("get").to_lowercase();
        return !matches!(method.as_str(), "get" | "head");
    }
    kind.split_once('.').is_some_and(|(plugin, _)| {
        crate::plugins::operations::sends(kind) && channels.iter().any(|channel| channel.name == plugin)
    })
}

/// The id of each approval step of `flow_yaml` and the title of its approve button, for every button that promises a send
/// and from which no step that sends can be reached. Empty when the document cannot be read.
pub(super) fn buttons_that_send_nothing(flow_yaml: &str, channels: &[Channel]) -> Vec<(String, String)> {
    // Without the channels (the catalog is not loaded) no step can be told from one that sends: nothing is claimed.
    if channels.is_empty() {
        return Vec::new();
    }
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let edges: Vec<&Json> = document
        .pointer("/graph/edges")
        .and_then(Json::as_array)
        .map(|edges| edges.iter().collect())
        .unwrap_or_default();
    let text = |value: &Json, key: &str| value.get(key).and_then(Json::as_str).map(str::to_owned);
    let mut found = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("human-input")) {
        let (Some(id), Some(actions)) = (text(node, "id"), node.get("actions").and_then(Json::as_array)) else {
            continue;
        };
        let out: Vec<&&Json> =
            edges.iter().filter(|edge| text(edge, "source").as_deref() == Some(id.as_str())).collect();
        for action in actions.iter().filter(|action| action.get("outcome").and_then(Json::as_str) == Some("approve")) {
            let Some(title) = text(action, "title").filter(|title| promises_a_send(title)) else { continue };
            let action_id = text(action, "id").unwrap_or_default();
            // The edges of this button; a step with edges that name no button leaves by all of them.
            let named: Vec<&&&Json> =
                out.iter().filter(|edge| text(edge, "handle").as_deref() == Some(action_id.as_str())).collect();
            let starts: Vec<String> = if named.is_empty() {
                out.iter()
                    .filter(|edge| text(edge, "handle").is_none())
                    .filter_map(|edge| text(edge, "target"))
                    .collect()
            } else {
                named.iter().filter_map(|edge| text(edge, "target")).collect()
            };
            if !reaches_a_send(nodes, &edges, starts, channels) {
                found.push((id.clone(), title));
            }
        }
    }
    found
}

fn reaches_a_send(nodes: &[Json], edges: &[&Json], mut pending: Vec<String>, channels: &[Channel]) -> bool {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while let Some(next) = pending.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        if nodes
            .iter()
            .any(|node| node.get("id").and_then(Json::as_str) == Some(next.as_str()) && sends(node, channels))
        {
            return true;
        }
        pending.extend(
            edges
                .iter()
                .filter(|edge| edge.get("source").and_then(Json::as_str) == Some(next.as_str()))
                .filter_map(|edge| edge.get("target").and_then(Json::as_str).map(str::to_owned)),
        );
    }
    false
}

/// The problem to send back to the model when a button promises a send and none follows; `None` when every one does.
pub(super) fn problem(flow_yaml: &str, channels: &[Channel]) -> Option<String> {
    let buttons = buttons_that_send_nothing(flow_yaml, channels);
    if buttons.is_empty() {
        return None;
    }
    let listed = buttons
        .iter()
        .map(|(id, title)| format!("step `{id}` (the button \"{title}\")"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "The approval {listed} promises a send, and no step after that button sends anything (no step of a messaging \
         plugin, no `http-request` that posts), so the person approves and nothing goes out. Add the step of the plugin that \
         sends (Slack, Gmail, SMTP...) after the button, with the text the document makes, or, when the job asks for no \
         sending, give the button a title that says what it does (\"Approve\", \"Setujui\"). If the job needs an answer \
         first (which account), ask it under Questions instead"
    ))
}

/// The sentence to the person for an agent whose button promises a send and none follows.
pub(crate) fn words(buttons: &[(String, String)], language: super::language::Language) -> String {
    let titles = buttons.iter().map(|(_, title)| format!("\"{title}\"")).collect::<Vec<_>>().join(", ");
    match language {
        super::language::Language::Indonesian => format!(
            "Belum siap: tombol {titles} menjanjikan pengiriman, tetapi belum ada langkah pengirim sesudahnya. Pilih akun \
             atau saluran pengirimnya di chat, lalu langkah kirimnya dipasang."
        ),
        _ => format!(
            "Not ready: the button {titles} promises a send, but no step after it sends. Name the account or channel that \
             sends in the chat and the sending step is added."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channels() -> Vec<Channel> {
        let catalog = crate::plugins::tests::mail_and_chat_catalog();
        let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
        super::super::channels::channels_of(&operations, Some(&catalog))
    }

    const UC08_R10: &str = include_str!("brief_check/fixtures/item378-rerun10-uc08-flow.yaml");
    const UC09_R9: &str = include_str!("brief_check/fixtures/item378-rerun9-uc09-flow.yaml");
    const UC03_R10: &str = include_str!("brief_check/fixtures/item378-rerun10-uc03-flow.yaml");
    const UC07_R10: &str = include_str!("brief_check/fixtures/item378-rerun10-uc07-flow.yaml");

    #[test]
    fn a_send_button_that_leads_to_the_end_is_found_in_the_flows_of_uc08_and_uc09() {
        let found = buttons_that_send_nothing(UC08_R10, &channels());
        assert_eq!(found, [("review_output".to_owned(), "Kirim Email ke Peserta".to_owned())]);
        let found = buttons_that_send_nothing(UC09_R9, &channels());
        assert_eq!(found, [("approve_on_failure".to_owned(), "Approve and Send".to_owned())]);
        let problem = problem(UC08_R10, &channels()).expect("a button sends nothing");
        assert!(problem.contains("`review_output`") && problem.contains("promises a send"), "{problem}");
        assert!(super::super::waivers::waivable_in(&problem, &[]).contains(&super::super::waivers::APPROVAL_SEND));
    }

    #[test]
    fn a_send_button_followed_by_a_step_that_sends_is_fine() {
        assert_eq!(buttons_that_send_nothing(UC03_R10, &channels()), []);
        assert_eq!(buttons_that_send_nothing(UC07_R10, &channels()), []);
        assert_eq!(problem(UC03_R10, &channels()), None);
    }

    #[test]
    fn a_button_that_promises_no_send_or_a_document_that_cannot_be_read_is_not_a_problem() {
        // "Approve" and "Fetch pages" promise nothing: uc09's other two approvals and uc07's first one.
        let plain = UC08_R10.replace("Kirim Email ke Peserta", "Setujui");
        assert_eq!(buttons_that_send_nothing(&plain, &channels()), []);
        assert_eq!(buttons_that_send_nothing("not: [a workflow", &channels()), []);
        assert_eq!(buttons_that_send_nothing("graph: {}", &channels()), []);
    }

    #[test]
    fn a_post_request_after_the_button_counts_as_a_send_and_a_read_does_not() {
        let flow = |method: &str| {
            format!(
                "graph:\n  nodes:\n    - {{ id: ask, type: human-input, actions: [{{ id: go, title: Send it, outcome: approve }}] }}\n    - {{ id: call, type: http-request, method: {method}, url: \"https://hooks.example.test/x\" }}\n    - {{ id: end, type: end }}\n  edges:\n    - {{ source: ask, handle: go, target: call }}\n    - {{ source: call, target: end }}\n"
            )
        };
        assert_eq!(buttons_that_send_nothing(&flow("post"), &channels()), []);
        assert_eq!(buttons_that_send_nothing(&flow("get"), &channels()).len(), 1);
    }
}
