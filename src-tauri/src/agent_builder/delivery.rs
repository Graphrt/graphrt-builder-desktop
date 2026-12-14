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
pub(super) fn covers(step_plugin: &str, channel: &Channel, channels: &[Channel]) -> bool {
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

/// The plugins of the steps of a document that send (`email` of `email.send_email`).
fn sending_plugins_of(nodes: &[Json]) -> Vec<&str> {
    nodes
        .iter()
        .filter_map(|node| node.get("type").and_then(Json::as_str))
        .filter(|kind| crate::plugins::operations::sends(kind))
        .filter_map(|kind| kind.split_once('.').map(|(plugin, _)| plugin))
        .collect()
}

/// The channels of `named` that no step of `flow_yaml` sends through: what a sentence says the agent sends through and
/// the document does not do. Empty for a chatbot (it answers where the person writes) and for a document that cannot be
/// read.
pub(super) fn channels_without_step(flow_yaml: &str, named: &[Channel], channels: &[Channel]) -> Vec<Channel> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    if nodes.iter().any(|node| node.get("type").and_then(Json::as_str) == Some("answer")) {
        return Vec::new();
    }
    let sending = sending_plugins_of(nodes);
    named.iter().filter(|channel| !sending.iter().any(|plugin| covers(plugin, channel, channels))).cloned().collect()
}

/// Whether the reply asks which account sends the email: a question (a line the app reads back under `Questions:`) that
/// names email or a provider of `channels` that sends it. The app holds an email back for the account only when the
/// reply asks; a reply that does not ask has no sending step to wait for (item 378's uc08 turn 4: no step, no question).
pub(super) fn reply_asks_email_account(reply: &str, channels: &[Channel]) -> bool {
    let mail: Vec<&Channel> = channels
        .iter()
        .filter(|channel| words_of(&channel.title).iter().any(|word| word == "email" || word == "gmail"))
        .collect();
    let mut in_questions = false;
    reply.lines().any(|line| {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Questions:") {
            in_questions = true;
            return names_a_mail_channel(rest, &mail);
        }
        in_questions && names_a_mail_channel(trimmed, &mail)
    })
}

fn names_a_mail_channel(text: &str, mail: &[&Channel]) -> bool {
    let words = words_of(text);
    words.iter().any(|word| ["email", "mail", "surel", "smtp", "imap"].contains(&word.as_str()))
        || mail.iter().any(|channel| {
            words_of(&format!("{} {}", channel.name.replace('-', " "), channel.title)).iter().any(|word| {
                word.len() >= 4 && !["email", "smtp", "imap", "api"].contains(&word.as_str()) && words.contains(word)
            })
        })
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
    let sending_plugins = sending_plugins_of(nodes);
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

/// Words of an address or a setting name that say a service sends email.
const MAIL_WORDS: &[&str] = &["mail", "smtp", "sendgrid", "mailgun", "postmark", "brevo", "sendinblue", "mandrill"];

/// The texts of a value, keys of its objects included: a JSON body written as one string and one written as fields
/// both show `to` and `subject`.
fn texts_of(value: &Json, found: &mut Vec<String>) {
    match value {
        Json::String(text) => found.push(text.to_lowercase()),
        Json::Array(items) => items.iter().for_each(|item| texts_of(item, found)),
        Json::Object(fields) => {
            for (key, item) in fields {
                found.push(key.to_lowercase());
                texts_of(item, found);
            }
        }
        _ => {}
    }
}

/// Whether a step is an `http-request` that sends an email by hand: a post whose address or settings name a mail
/// service, or whose body has a recipient and a subject.
fn is_email_by_http(node: &Json) -> bool {
    if node.get("type").and_then(Json::as_str) != Some("http-request") {
        return false;
    }
    let method = node.get("method").and_then(Json::as_str).unwrap_or("get").to_lowercase();
    if matches!(method.as_str(), "get" | "head" | "delete") {
        return false;
    }
    let url = node.get("url").and_then(Json::as_str).unwrap_or_default().to_lowercase();
    let mut body = Vec::new();
    if let Some(value) = node.get("body") {
        texts_of(value, &mut body);
    }
    let body = body.join(" ");
    let has = |name: &str| body.contains(&format!("\"{name}\"")) || body.contains(&format!("{name}:"));
    let message = (has("to") || has("recipient") || has("recipients")) && (has("subject") || has("html"));
    // A mail service in the address (a bare `{{#env.EMAIL_API_URL#}}` too), or a body that is a message.
    MAIL_WORDS.iter().any(|word| url.contains(word)) || message
}

/// The ids and titles of the steps of `flow_yaml` that send an email with an `http-request`.
fn emails_by_http(nodes: &[Json]) -> Vec<(String, String)> {
    nodes
        .iter()
        .filter(|node| is_email_by_http(node))
        .filter_map(|node| {
            let id = node.get("id").and_then(Json::as_str)?;
            Some((id.to_owned(), node.get("title").and_then(Json::as_str).unwrap_or(id).to_owned()))
        })
        .collect()
}

/// The problem to send back when a step sends an email with an `http-request` although the catalog has plugins that
/// send it (`channels` has an email channel); `None` otherwise. Item 378's uc03 wrote the address and the key of a
/// mail API as settings the person would have to find: the account is connected once in the agent's Needs.
pub(super) fn email_by_http_problem(flow_yaml: &str, channels: &[Channel]) -> Option<String> {
    if !channels.iter().any(|channel| words_of(&channel.title).iter().any(|word| word == "email" || word == "gmail")) {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let steps = emails_by_http(document.pointer("/graph/nodes")?.as_array()?);
    if steps.is_empty() {
        return None;
    }
    let names = steps.iter().map(|(id, title)| format!("`{id}` ({title})")).collect::<Vec<_>>().join(", ");
    Some(format!(
        "The step {names} sends an email with an `http-request` and a mail API address and key the person would have \
         to find. Send it with the step of an email plugin of the catalog instead (Gmail, Outlook or SMTP), connected \
         once in the agent's Needs: its `to`, subject and text are fields of the step. Use the plugin the person \
         named, and when they named none, leave the sending step out: the app asks which account"
    ))
}

/// What the person is told when [`drop_email_by_http`] took a step out.
pub(super) fn hand_made_email_note(steps: &str, language: super::language::Language) -> String {
    match language {
        super::language::Language::Indonesian => format!(
            "Langkah {steps} saya lepas: email dikirim dengan permintaan web ke layanan email yang belum Anda pilih. \
             Sebutkan akun email pengirimnya, lalu langkah kirim dari plugin akun itu saya pasang."
        ),
        _ => format!(
            "I took out the step {steps}: it sent the email with a web request to a mail service you have not chosen. \
             Name the account that sends it and I add the sending step of that account's plugin."
        ),
    }
}

/// `flow_yaml` without the steps that send an email with an `http-request`, when the account that sends it is still to
/// be chosen (`email_open`): the person names the account in the reply to the app's question and the step of its plugin
/// comes then, so a step with a made-up API address sends nothing in the meantime. Returns the document and the
/// ids and titles of the steps taken out; `None` when there is none or the account is not open.
pub(super) fn drop_email_by_http(flow_yaml: &str, email_open: bool) -> Option<(String, Vec<(String, String)>)> {
    if !email_open {
        return None;
    }
    let mut document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let steps = emails_by_http(graph.get("nodes")?.as_array()?);
    if steps.is_empty() {
        return None;
    }
    let nodes = graph.get_mut("nodes")?.as_array_mut()?;
    nodes.retain(|node| {
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default();
        !steps.iter().any(|(gone, _)| gone == id)
    });
    for (id, _) in &steps {
        super::broken_check::join_around(graph, id);
    }
    // What the run outputs from a step that is gone is gone with it.
    let gone: Vec<&str> = steps.iter().map(|(id, _)| id.as_str()).collect();
    if let Some(nodes) = graph.get_mut("nodes").and_then(Json::as_array_mut) {
        for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("end")) {
            if let Some(outputs) = node.get_mut("outputs").and_then(Json::as_array_mut) {
                outputs.retain(|output| {
                    let source = output.pointer("/value_selector/0").and_then(Json::as_str);
                    !source.is_some_and(|source| gone.contains(&source))
                });
            }
        }
    }
    Some((serde_saphyr::to_string(&document).ok()?, steps))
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

    /// Item 378's rerun: uc03 sent its email with an `http-request` to `{{#env.EMAIL_API_URL#}}` and a bearer key.
    const UC03_RERUN_FLOW: &str = include_str!("brief_check/fixtures/item378-rerun2-uc03-flow.yaml");

    #[test]
    fn an_email_sent_with_a_web_request_is_sent_back_to_the_model_and_taken_out_while_the_account_is_open() {
        let problem = email_by_http_problem(UC03_RERUN_FLOW, &catalog()).expect("uc03 sends its email by hand");
        assert!(problem.contains("`kirim_email`") && problem.contains("email plugin"), "{problem}");
        // Nothing to send back to when no catalog plugin sends email.
        assert_eq!(email_by_http_problem(UC03_RERUN_FLOW, &[channel("slack", "Slack", "Post messages")]), None);
        // The round's own flows that send with a plugin, and a web request that only reads, are fine.
        assert_eq!(email_by_http_problem(UC03_FLOW, &catalog()), None);
        assert_eq!(email_by_http_problem(UC10_FLOW, &catalog()), None);

        let (mended, steps) = drop_email_by_http(UC03_RERUN_FLOW, true).expect("the account is open");
        assert_eq!(steps.first().map(|(id, _)| id.as_str()), Some("kirim_email"));
        assert!(!mended.contains("kirim_email") && !mended.contains("EMAIL_API"), "{mended}");
        assert!(drop_email_by_http(UC03_RERUN_FLOW, false).is_none(), "an account the person named is the model's");
        assert!(drop_email_by_http(UC03_FLOW, true).is_none());
        let told = hand_made_email_note("\"Kirim\" (kirim_email)", super::super::language::Language::Indonesian);
        assert!(told.starts_with("Langkah \"Kirim\" (kirim_email) saya lepas"), "{told}");
    }

    #[test]
    fn a_get_request_or_a_post_that_is_no_message_is_not_an_email_by_hand() {
        let get = "graph:\n  nodes:\n    - { id: a, type: http-request, method: get, url: \"https://api.mailcheck.example/x\" }\n";
        let other = "graph:\n  nodes:\n    - { id: a, type: http-request, method: post, url: \"https://api.example/items\", body: { type: json, data: \"{\\\"name\\\": 1}\" } }\n";
        assert_eq!(email_by_http_problem(get, &catalog()), None);
        assert_eq!(email_by_http_problem(other, &catalog()), None);
    }

    #[test]
    fn a_reply_holds_the_email_for_the_account_only_when_it_asks_for_it() {
        let reply = "Saya menambahkan persetujuan sebelum dikirim.\nQuestions:\n- Email-nya dikirim dari akun mana? Pilihan: Gmail, Outlook.";
        assert!(reply_asks_email_account(reply, &catalog()));
        // Item 378's uc08, turn 4: no `Questions:` at all.
        let silent = "Saya menambahkan persetujuan sebelum dikirimkan ke peserta melalui email.";
        assert!(!reply_asks_email_account(silent, &catalog()));
        // A question about something else does not hold the email.
        let other = "Selesai.\nQuestions:\n- Jam berapa agent berjalan setiap hari?";
        assert!(!reply_asks_email_account(other, &catalog()));
        let provider = "Selesai.\nQuestions:\n- Pakai Gmail atau yang lain?";
        assert!(reply_asks_email_account(provider, &catalog()));
    }

    #[test]
    fn an_email_the_job_names_is_missing_unless_the_reply_holds_it_for_the_account() {
        let job = "Setelah disetujui, kirim notulen ke peserta lewat email.";
        // The reply asks: the app holds the email (email_open). The reply stays silent: the step is missing.
        assert_eq!(missing_delivery(UC10_FLOW, job, &catalog(), true), None);
        let no_sender = "graph:\n  nodes:\n    - { id: start, type: start }\n    - { id: end, type: end }\n  edges:\n    - { source: start, target: end }\n";
        assert_eq!(missing_delivery(no_sender, job, &catalog(), true), None);
        let problem = missing_delivery(no_sender, job, &catalog(), false).expect("no step sends the email");
        assert!(problem.contains("Email (SMTP & IMAP)") && problem.contains("ask it under Questions"), "{problem}");
    }

    #[test]
    fn the_channels_a_sentence_names_are_without_a_step_when_the_document_does_not_send_through_them() {
        let slack = catalog().into_iter().filter(|channel| channel.name == "slack").collect::<Vec<_>>();
        let email = catalog().into_iter().filter(|channel| channel.name == "email").collect::<Vec<_>>();
        assert_eq!(channels_without_step(UC10_FLOW, &slack, &catalog()).len(), 1, "uc10 only mailed the suppliers");
        assert_eq!(channels_without_step(UC03_FLOW, &slack, &catalog()), []);
        assert_eq!(channels_without_step(UC03_FLOW, &email, &catalog()), []);
        assert_eq!(channels_without_step("not a document", &slack, &catalog()), []);
    }
}
