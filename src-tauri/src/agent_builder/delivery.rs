//! A result the job sends to a channel it names reaches a step that sends there.
//!
//! Item 375's uc10 was asked to notify Slack #gudang and the owner's email every morning and came back with a flow
//! that only wrote a report and drafted emails to suppliers: nothing told the person who asked. The agent ran on a
//! schedule and told nobody. When the job says it sends to Slack, to email or to another channel the catalog has a
//! plugin for, and no step of the document sends through a plugin of that channel, the draft goes back to the model
//! once ([`super::waivers::DELIVERY`]).
//!
//! Nothing here is about one channel: the channels are the plugins with a message-sending operation
//! ([`super::channels`]), and a step covers a channel when its plugin is that channel's or says its name.

use serde_json::Value as Json;

use super::channels::{self, Channel};

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether a plugin `step_plugin` of the document sends to `channel`: it is that plugin, or its title or description
/// names it (Gmail and Outlook are channels of "email").
fn covers(step_plugin: &str, channel: &Channel, channels: &[Channel]) -> bool {
    if step_plugin == channel.name {
        return true;
    }
    let Some(plugin) = channels.iter().find(|candidate| candidate.name == step_plugin) else { return false };
    let said = words_of(&format!("{} {} {}", plugin.name.replace('-', " "), plugin.title, plugin.description));
    let wanted = words_of(&format!("{} {}", channel.name.replace('-', " "), channel.title));
    wanted
        .iter()
        .filter(|word| word.len() >= 4 && !["smtp", "imap", "api", "cloud", "web", "bot"].contains(&word.as_str()))
        .any(|word| said.contains(word))
}

/// The problem to send back when `request` sends to channels (of `channels`) that no step of `flow_yaml` sends
/// through; `None` when every one has a step, the job sends nowhere, the agent is a chatbot, or the account of the
/// email is still to be chosen (`email_open`).
pub(super) fn missing_delivery(
    flow_yaml: &str,
    request: &str,
    channels: &[Channel],
    email_open: bool,
) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    // A chatbot answers where the person writes: its channel is not a step.
    if nodes.iter().any(|node| node.get("type").and_then(Json::as_str) == Some("answer")) {
        return None;
    }
    let sending_plugins: Vec<&str> = nodes
        .iter()
        .filter_map(|node| node.get("type").and_then(Json::as_str))
        .filter(|kind| crate::plugins::operations::sends(kind))
        .filter_map(|kind| kind.split_once('.').map(|(plugin, _)| plugin))
        .collect();
    let missing: Vec<&Channel> = channels::sent_to(request, channels)
        .iter()
        .filter(|channel| {
            !(email_open && words_of(&channel.title).iter().any(|word| word == "email" || word == "gmail"))
        })
        .filter(|channel| !sending_plugins.iter().any(|plugin| covers(plugin, channel, channels)))
        .filter_map(|channel| channels.iter().find(|known| known.name == channel.name))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let names = missing
        .iter()
        .map(|channel| format!("{} (plugin `{}`)", channel.title, channel.name))
        .collect::<Vec<_>>()
        .join(", ");
    let them = if missing.len() == 1 { "it" } else { "them" };
    Some(format!(
        "The request says the agent sends its result to {names}, and no step of the document sends through {them}. \
         Add the step of that plugin that sends a message, after the step that writes the message (after the \
         person's approval when the request asks for one), with the text the writing step makes. If the job needs \
         an answer first (which account, which channel), ask it under Questions instead"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(name: &str, title: &str, description: &str) -> Channel {
        Channel { name: name.into(), title: title.into(), description: description.into(), warning: None }
    }

    fn catalog() -> Vec<Channel> {
        vec![
            channel("email", "Email (SMTP & IMAP)", "Send and read email over SMTP and IMAP"),
            channel("gmail-api", "Gmail", "Send email with a Gmail account"),
            channel("slack", "Slack", "Post messages to Slack channels"),
            channel("telegram-bot", "Telegram Bot", "Send Telegram messages"),
        ]
    }

    const UC10_JOB: &str = "Saya punya warung grosir dengan gudang kecil. Data stok ada di Excel (contoh terlampir, sheet Stok dan sheet Supplier). Saya mau tiap pagi jam 7 agent mengecek barang yang stoknya di bawah minimum, lalu mengirim notifikasi ke Slack #gudang dan ke email saya berisi daftar barang, stok, minimum, dan supplier-nya.";
    const UC03_JOB: &str = "Saya mau tiap pagi jam 8 ada rekap penjualan kemarin. Kirim ke email saya dan ke channel Slack #penjualan-harian.";
    const UC04_JOB: &str = "We run customer support for Meridian Logistics. The shared inbox support@meridian-logistics.example.test gets a few hundred emails a day. I want an agent that reads new emails, puts each into a category, drafts a reply for the ones a person can answer, and logs every email into our triage sheet.";
    const UC05_JOB: &str = "Our team tracks its work in GitHub issues. Every Monday at 9am I want a weekly summary. Post it to the #eng-weekly Slack channel and email it to me.";

    /// The flows of the round: uc10 only mailed the suppliers, uc03 sends to both, uc05 lost its Slack post.
    const UC10_FLOW: &str = include_str!("brief_check/fixtures/item375-uc10-flow.yaml");
    const UC03_FLOW: &str = include_str!("brief_check/fixtures/item375-uc03-flow.yaml");
    const UC05_FLOW: &str = include_str!("brief_check/fixtures/item375-uc05-flow.yaml");

    #[test]
    fn a_job_that_notifies_slack_and_an_email_is_sent_back_when_nothing_sends_to_slack() {
        let problem = missing_delivery(UC10_FLOW, UC10_JOB, &catalog(), false).expect("uc10 sends nothing to Slack");
        assert!(problem.contains("Slack (plugin `slack`)"), "{problem}");
        let problem = missing_delivery(UC05_FLOW, UC05_JOB, &catalog(), false);
        assert!(problem.is_some_and(|problem| problem.contains("Slack (plugin `slack`)")), "uc05 lost its Slack post");
    }

    #[test]
    fn a_flow_that_sends_to_every_channel_the_job_names_is_fine() {
        assert_eq!(missing_delivery(UC03_FLOW, UC03_JOB, &catalog(), false), None);
    }

    #[test]
    fn a_channel_the_job_reads_from_or_an_email_account_still_to_choose_is_not_missing() {
        assert_eq!(missing_delivery(UC10_FLOW, UC04_JOB, &catalog(), false), None, "a mailbox that is read");
        assert_eq!(
            missing_delivery(UC10_FLOW, "Summarize the messages I get on Slack every morning", &catalog(), false),
            None
        );
        // The account of the email is asked in the reply: only Slack is wanted.
        let problem = missing_delivery(UC10_FLOW, UC10_JOB, &catalog(), true).unwrap();
        assert!(problem.contains("Slack") && !problem.contains("Email (SMTP"), "{problem}");
        assert_eq!(missing_delivery("not a document", UC10_JOB, &catalog(), false), None);
    }

    #[test]
    fn a_chatbot_has_no_step_to_send_through() {
        let chatbot = "graph:\\n  nodes:\\n    - { id: start, type: start }\\n    - { id: reply, type: answer, answer: hi }\\n  edges:\\n    - { source: start, target: reply }\\n";
        assert_eq!(missing_delivery(chatbot, "Balas pelanggan lewat Slack", &catalog(), false), None);
    }
}
