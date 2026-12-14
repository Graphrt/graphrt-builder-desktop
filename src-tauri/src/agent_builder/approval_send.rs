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

/// What a step sends through: the plugin of a step of `channels` with a message-sending operation (`Some(plugin)`), or
/// an `http-request` that is not a read (`Some("")`: the channel is not known).
fn sends_through<'a>(node: &'a Json, channels: &[Channel]) -> Option<&'a str> {
    let kind = node.get("type").and_then(Json::as_str)?;
    if kind == "http-request" {
        let method = node.get("method").and_then(Json::as_str).unwrap_or("get").to_lowercase();
        return (!matches!(method.as_str(), "get" | "head")).then_some("");
    }
    let (plugin, _) = kind.split_once('.')?;
    (crate::plugins::operations::sends(kind) && channels.iter().any(|channel| channel.name == plugin)).then_some(plugin)
}

/// An approve button whose approval tells the person something goes out and no step after the button does it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unsent {
    /// The id of the approval step.
    pub step: String,
    /// The title of its approve button.
    pub button: String,
    /// The channels the approval names (the button, the step's title or its text) that no step after the button sends
    /// through, by title ("Slack", "Email"); empty when the button promises a send and no step sends at all.
    pub channels: Vec<String>,
}

const NEGATIONS: &[&str] = &["no", "not", "none", "never", "without", "belum", "tidak", "tanpa", "bukan"];

/// The sentences of a text of the approval: a line or a sentence at a time, so a negation or a question in one does not
/// cancel what another says.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split(['.', '!', '\n', ';']).map(str::trim).filter(|sentence| !sentence.is_empty())
}

/// The channels the approval says the result goes through: those a sentence of its title, its text or its button says the
/// agent sends through, and, when the button itself promises a send, those the approval names as a route.
fn promised_channels(title: &str, prompt: &str, button: &str, channels: &[Channel]) -> Vec<Channel> {
    let button_sends = promises_a_send(button);
    let mut promised: Vec<Channel> = Vec::new();
    for sentence in sentences(title).chain(sentences(prompt)).chain(sentences(button)) {
        let found = if button_sends {
            super::channels::routes_named(sentence, NEGATIONS, channels)
        } else {
            super::channels::claimed_sends(sentence, NEGATIONS, channels)
        };
        for channel in found {
            if !promised.contains(&channel) {
                promised.push(channel);
            }
        }
    }
    promised
}

/// Every approve button of `flow_yaml` that tells the person something goes out (its title says send, or the approval says
/// the result goes to a channel) and from which no step that sends can be reached, or from which no step sends through a
/// channel the approval names. Empty when the document cannot be read.
pub(super) fn buttons_that_send_nothing(flow_yaml: &str, channels: &[Channel]) -> Vec<Unsent> {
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
        let step_title = text(node, "title").unwrap_or_default();
        let prompt = text(node, "prompt").unwrap_or_default();
        for action in actions.iter().filter(|action| action.get("outcome").and_then(Json::as_str) == Some("approve")) {
            let Some(button) = text(action, "title") else { continue };
            let promised = promised_channels(&step_title, &prompt, &button, channels);
            if !promises_a_send(&button) && promised.is_empty() {
                continue;
            }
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
            let reached = reached_sends(nodes, &edges, starts, channels);
            if reached.is_empty() {
                found.push(Unsent { step: id.clone(), button, channels: titles_of(&promised) });
                continue;
            }
            // A post whose channel is not known covers every channel; otherwise each named channel needs a step of its own.
            if reached.iter().any(String::is_empty) {
                continue;
            }
            let missing: Vec<Channel> = promised
                .into_iter()
                .filter(|channel| !reached.iter().any(|plugin| super::delivery::covers(plugin, channel, channels)))
                .collect();
            if !missing.is_empty() {
                found.push(Unsent { step: id.clone(), button, channels: titles_of(&missing) });
            }
        }
    }
    found
}

fn titles_of(channels: &[Channel]) -> Vec<String> {
    channels.iter().map(|channel| channel.title.split(" (").next().unwrap_or(&channel.title).to_owned()).collect()
}

/// What the steps that can be reached from `pending` send through (see [`sends_through`]), once each.
fn reached_sends(nodes: &[Json], edges: &[&Json], mut pending: Vec<String>, channels: &[Channel]) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut reached: Vec<String> = Vec::new();
    while let Some(next) = pending.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        let through = nodes
            .iter()
            .find(|node| node.get("id").and_then(Json::as_str) == Some(next.as_str()))
            .and_then(|node| sends_through(node, channels));
        if let Some(plugin) = through {
            if !reached.iter().any(|known| known == plugin) {
                reached.push(plugin.to_owned());
            }
        }
        pending.extend(
            edges
                .iter()
                .filter(|edge| edge.get("source").and_then(Json::as_str) == Some(next.as_str()))
                .filter_map(|edge| edge.get("target").and_then(Json::as_str).map(str::to_owned)),
        );
    }
    reached
}

fn named(channels: &[String]) -> String {
    channels.join(", ")
}

/// The problem to send back to the model when an approval promises a send and none follows, or none through a channel it
/// names; `None` when every one does.
pub(super) fn problem(flow_yaml: &str, channels: &[Channel]) -> Option<String> {
    let buttons = buttons_that_send_nothing(flow_yaml, channels);
    if buttons.is_empty() {
        return None;
    }
    let listed = buttons
        .iter()
        .map(|unsent| {
            let through = if unsent.channels.is_empty() {
                String::new()
            } else {
                format!(" through {}", named(&unsent.channels))
            };
            format!("step `{}` (the button \"{}\"{through})", unsent.step, unsent.button)
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "The approval {listed} tells the person something goes out, and no step after that button sends it (no step of \
         the messaging plugin it names, no `http-request` that posts), so the person approves and it does not go out. \
         Add the step of each plugin that sends (Slack, Gmail, SMTP...) after the button, with the text the document makes, \
         or, when the job asks for no such sending, change the button and the approval's text to say what really happens \
         (\"Approve\", \"Setujui\"). If the job needs an answer first (which account), ask it under Questions instead"
    ))
}

/// The sentence to the person for an agent whose approval promises a send and none follows (or none through a channel it names).
pub(crate) fn words(buttons: &[Unsent], language: super::language::Language) -> String {
    let titles = buttons.iter().map(|unsent| format!("\"{}\"", unsent.button)).collect::<Vec<_>>().join(", ");
    let mut channels: Vec<String> = Vec::new();
    for title in buttons.iter().flat_map(|unsent| &unsent.channels) {
        if !channels.contains(title) {
            channels.push(title.clone());
        }
    }
    match (language, channels.is_empty()) {
        (super::language::Language::Indonesian, true) => format!(
            "Belum siap: tombol {titles} menjanjikan pengiriman, tetapi belum ada langkah pengirim sesudahnya. Pilih akun \
             atau saluran pengirimnya di chat, lalu langkah kirimnya dipasang."
        ),
        (super::language::Language::Indonesian, false) => format!(
            "Belum siap: persetujuan {titles} menjanjikan pengiriman lewat {}, tetapi belum ada langkah sesudahnya yang \
             mengirim lewat saluran itu. Pilih akun atau saluran pengirimnya di chat, lalu langkah kirimnya dipasang.",
            named(&channels)
        ),
        (_, true) => format!(
            "Not ready: the button {titles} promises a send, but no step after it sends. Name the account or channel that \
             sends in the chat and the sending step is added."
        ),
        (_, false) => format!(
            "Not ready: the approval {titles} promises a send through {}, but no step after it sends through that \
             channel. Name the account or channel that sends in the chat and the sending step is added.",
            named(&channels)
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
        let seen = |found: Vec<Unsent>| -> Vec<(String, String)> {
            found.into_iter().map(|unsent| (unsent.step, unsent.button)).collect()
        };
        assert_eq!(seen(found), [("review_output".to_owned(), "Kirim Email ke Peserta".to_owned())]);
        let found = buttons_that_send_nothing(UC09_R9, &channels());
        assert_eq!(seen(found), [("approve_on_failure".to_owned(), "Approve and Send".to_owned())]);
        let problem = problem(UC08_R10, &channels()).expect("a button sends nothing");
        assert!(
            problem.contains("`review_output`") && problem.contains("tells the person something goes out"),
            "{problem}"
        );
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

    const UC10_R11_T1: &str = include_str!("brief_check/fixtures/item378-rerun11-uc10-flow-t1.yaml");
    const UC10_R11: &str = include_str!("brief_check/fixtures/item378-rerun11-uc10-flow.yaml");

    fn missing_of(flow: &str) -> Vec<(String, Vec<String>)> {
        buttons_that_send_nothing(flow, &channels())
            .into_iter()
            .map(|unsent| (unsent.button, unsent.channels))
            .collect()
    }

    /// Item 378's rerun 11, uc10: the approval says the draft "akan dikirim ke Slack dan email", the document sends to Slack
    /// only. The button check of #543 saw a sending step after the button and passed.
    #[test]
    fn an_approval_that_names_a_channel_no_step_sends_through_is_found_in_uc10_of_rerun_11() {
        // The first draft: a button with no send word ("Setujui Notifikasi") and a text that names the channels.
        assert_eq!(missing_of(UC10_R11_T1), [("Setujui Notifikasi".to_owned(), vec!["Email".to_owned()])]);
        // The last: the button says "Kirim" and the text names "Slack/email gudang".
        assert_eq!(missing_of(UC10_R11), [("Setujui dan Kirim".to_owned(), vec!["Email".to_owned()])]);
        let problem = problem(UC10_R11_T1, &channels()).expect("email is promised, no step sends it");
        assert!(problem.contains("through Email") && problem.contains("`approve_notification`"), "{problem}");
        let words =
            words(&buttons_that_send_nothing(UC10_R11_T1, &channels()), super::super::language::Language::English);
        assert!(words.contains("through Email"), "{words}");
    }

    #[test]
    fn an_approval_whose_every_named_channel_has_a_step_after_the_button_is_fine() {
        let with_email = UC10_R11_T1.replace(
            "  edges:",
            "  edges:\n  - source: approve_notification\n    handle: approve\n    target: send_email_too",
        );
        let with_email = with_email.replace(
            "  nodes:",
            "  nodes:\n  - id: send_email_too\n    type: email.send_email\n    to: someone@example.test\n    subject: Stok\n    body: Stok",
        );
        assert_eq!(missing_of(&with_email), []);
    }

    #[test]
    fn a_text_that_only_mentions_a_channel_without_sending_through_it_is_not_a_promise() {
        let said = |prompt: &str| {
            UC10_R11_T1.replace(
                "Berikut draf notifikasi barang di bawah stok minimum yang akan dikirim ke Slack\n      dan email.",
                prompt,
            )
        };
        for text in [
            "Berikut draf notifikasi yang akan dikirim ke Slack. Email tidak dikirim.",
            "Berikut draf notifikasi yang akan dikirim ke Slack. Saya menyiapkan draf email ke pemasok.",
            "Berikut draf notifikasi yang akan dikirim ke Slack. Apakah email masuk perlu dibaca?",
            "Berikut draf notifikasi yang akan dikirim ke Slack. Email masuk dibaca lebih dulu.",
        ] {
            assert_eq!(missing_of(&said(text)), [], "{text}");
        }
        // The same button titled "Approve", a text that names no route: nothing is promised.
        assert_eq!(missing_of(&said("Berikut draf notifikasi barang di bawah stok minimum.")), []);
    }
}
