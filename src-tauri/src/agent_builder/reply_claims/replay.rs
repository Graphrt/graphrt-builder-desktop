//! Item 378's reruns 4 to 11, measured with no model: what the checks of "the reply says the agent sends, and the document
//! does not" find in the sessions a paid round recorded (`<round>/raw/<uc>/graphrt-auto/<uc>-a1/`: `transcript.md`,
//! `flow-t<N>.yaml` for the document after turn N and `flow.yaml` for the last one).
//!
//! It runs the app's own code on the recorded texts and documents: the sentence check of [`super::explanation_matching`], the
//! approval check of [`crate::agent_builder::approval_send`] and the hole of `delivery::missing_delivery` that let an email
//! through while the reply did not ask for the account. The channels are those of the test catalog (email, Gmail, Outlook,
//! Telegram, Slack), not the network's.
//!
//! `GRAPHRT_RCA_ROUNDS=~/.cache/graphrt-rounds cargo test --lib agent_builder::reply_claims::replay -- --ignored --nocapture`

use std::path::{Path, PathBuf};

use super::{explanation_matching, ChangeFacts};
use crate::agent_builder::language::Language;

/// One turn of a recorded chat: what the person wrote and what the builder said.
struct Turn {
    number: usize,
    user: String,
    reply: String,
}

fn turns_of(transcript: &str) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    let mut current: Option<(usize, bool)> = None;
    for line in transcript.lines() {
        if let Some(head) = line.strip_prefix("### TURN ") {
            let mut parts = head.split_whitespace();
            let number = parts.next().and_then(|number| number.parse::<usize>().ok()).unwrap_or(0);
            let is_user = parts.next() == Some("USER");
            if is_user {
                turns.push(Turn { number, user: String::new(), reply: String::new() });
            }
            current = Some((number, is_user));
            continue;
        }
        let Some((number, is_user)) = current else { continue };
        let Some(turn) = turns.iter_mut().find(|turn| turn.number == number) else { continue };
        let slot = if is_user { &mut turn.user } else { &mut turn.reply };
        slot.push_str(line);
        slot.push('\n');
    }
    for turn in &mut turns {
        if let Some((reply, _)) = turn.reply.split_once("\nSUMMARY:") {
            turn.reply = reply.to_owned();
        }
        turn.reply = turn.reply.trim().to_owned();
        turn.user = turn.user.trim().to_owned();
    }
    turns
}

fn sessions(rounds: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    for round in 4..=11 {
        let raw = rounds.join(format!("round-item378-rerun{round}")).join("raw");
        let Ok(entries) = std::fs::read_dir(&raw) else { continue };
        let mut cases: Vec<String> =
            entries.filter_map(Result::ok).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        cases.sort();
        for case in cases.into_iter().filter(|case| case != "uc02") {
            let dir = raw.join(&case).join("graphrt-auto").join(format!("{case}-a1"));
            if dir.join("transcript.md").exists() && dir.join("flow.yaml").exists() {
                found.push((format!("rerun{round} {case}"), dir));
            }
        }
    }
    found
}

/// The ids of the steps and of the approval steps (`human-input`) of a document.
fn steps_and_approvals(document: &str) -> (std::collections::BTreeSet<String>, std::collections::BTreeSet<String>) {
    let parsed: serde_json::Value = serde_saphyr::from_str(document).unwrap_or_default();
    let nodes = parsed.pointer("/graph/nodes").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    let id = |node: &serde_json::Value| node.get("id").and_then(serde_json::Value::as_str).map(str::to_owned);
    let steps = nodes.iter().filter_map(id).collect();
    let approvals = nodes
        .iter()
        .filter(|node| node.get("type").and_then(serde_json::Value::as_str) == Some("human-input"))
        .filter_map(id)
        .collect();
    (steps, approvals)
}

/// What each check finds in one session: the turns whose reply says it sends where the document does not, and the approve
/// buttons that promise a send with none after them, and the turns the delivery check would send back.
#[derive(Default)]
struct Found {
    sentences: Vec<usize>,
    buttons: Vec<String>,
    delivery_before: Vec<usize>,
    delivery_after: Vec<usize>,
}

fn look_at(dir: &Path, channels: &[crate::agent_builder::channels::Channel]) -> Found {
    use crate::agent_builder::{approval_send, delivery, provider_choice};
    let mut found = Found::default();
    let (Ok(transcript), Ok(last)) =
        (std::fs::read_to_string(dir.join("transcript.md")), std::fs::read_to_string(dir.join("flow.yaml")))
    else {
        return found;
    };
    found.buttons = approval_send::buttons_that_send_nothing(&last, channels)
        .into_iter()
        .map(|unsent| format!("{} [{}]", unsent.button, unsent.channels.join("+")))
        .collect();
    let turns = turns_of(&transcript);
    let first = turns.first().map(|turn| turn.user.clone()).unwrap_or_default();
    let catalog = crate::plugins::tests::mail_and_chat_catalog();
    let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
    let facts_of_catalog = provider_choice::facts_of(&operations, Some(&catalog));
    for turn in turns.iter().filter(|turn| turn.number > 1 && !turn.reply.is_empty()) {
        let document =
            std::fs::read_to_string(dir.join(format!("flow-t{}.yaml", turn.number))).unwrap_or_else(|_| last.clone());
        // The facts of the change as the app has them: the steps and the approvals the document of the turn before and the one
        // of this turn hold (the recorded documents hold steps the test catalog does not know, so they are read as plain YAML).
        let before_document = std::fs::read_to_string(dir.join(format!("flow-t{}.yaml", turn.number - 1))).ok();
        let (steps_before, approvals_before) = before_document.as_deref().map(steps_and_approvals).unwrap_or_default();
        let (steps_after, approvals_after) = steps_and_approvals(&document);
        let facts = ChangeFacts {
            approvals_before,
            approvals_after,
            steps_added: steps_after.difference(&steps_before).count(),
            steps_removed: steps_before.difference(&steps_after).count(),
            is_change: true,
            ..ChangeFacts::default()
        }
        .with_document(&document)
        .with_channels(channels.to_vec());
        let said = explanation_matching(&turn.reply, &facts, Language::Indonesian);
        if said.contains("Belum ada langkah di agent ini yang mengirim lewat") {
            found.sentences.push(turn.number);
        }
        // The delivery check on the job as it stood at the turn, with the account still to choose.
        let job = format!("{first}\n{}", turn.user);
        let email_open = !provider_choice::email_senders_to_ask(&job, &facts_of_catalog).is_empty();
        if delivery::missing_delivery(&document, &job, channels, email_open).is_some() {
            found.delivery_before.push(turn.number);
        }
        let asks = delivery::reply_asks_email_account(&turn.reply, channels);
        if delivery::missing_delivery(&document, &job, channels, email_open && asks).is_some() {
            found.delivery_after.push(turn.number);
        }
    }
    found
}

#[test]
#[ignore = "needs the recorded rounds of item 378 (reruns 4 to 11); no model, no network"]
fn rca_channel_claims_replay() {
    let rounds = match std::env::var("GRAPHRT_RCA_ROUNDS") {
        Ok(path) => PathBuf::from(path),
        Err(_) => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/graphrt-rounds"),
    };
    let catalog = crate::plugins::tests::mail_and_chat_catalog();
    let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
    let channels = crate::agent_builder::channels::channels_of(&operations, Some(&catalog));
    let all = sessions(&rounds);
    let (mut by_sentence, mut by_button, mut by_either) = (0, 0, 0);
    for (name, dir) in &all {
        let found = look_at(dir, &channels);
        let hit_sentence = !found.sentences.is_empty();
        let hit_button = !found.buttons.is_empty();
        by_sentence += usize::from(hit_sentence);
        by_button += usize::from(hit_button);
        by_either += usize::from(hit_sentence || hit_button);
        if hit_sentence || hit_button || found.delivery_before != found.delivery_after {
            println!(
                "REPLAY {name}: sentence turns {:?}, buttons {:?}, delivery turns before {:?} after {:?}",
                found.sentences, found.buttons, found.delivery_before, found.delivery_after
            );
        }
    }
    println!(
        "REPLAY sessions {}: sentence check {by_sentence}, button check {by_button}, either {by_either}",
        all.len()
    );
}
