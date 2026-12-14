//! Which app an agent sends through is the person's choice, not the builder's.
//!
//! "Promote catalystlabs to 10 businesses" says nothing about how: a model picked WhatsApp
//! through an invented API, or another channel, on its own. And "send it on WhatsApp" is
//! two plugins with real differences (WhatsApp Web: the person's own number, easy, but at
//! risk of a ban when writing to strangers; WhatsApp Cloud API: official, needs a Business
//! account and templates). So when the job reaches out to people without naming a channel,
//! or names one that several plugins cover, the builder is told the options and asks; and
//! when its reply does not ask, the app asks itself ([`fallback_question`]).
//!
//! Nothing here is specific to WhatsApp: the channels are the plugins (installed or in the
//! catalog) with an operation that sends.

use super::language::Language;

/// A plugin that can send or post for the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Channel {
    /// Technical name, e.g. `whatsapp-web`.
    pub name: String,
    /// What people see, e.g. "WhatsApp Web".
    pub title: String,
    pub description: String,
    /// The catalog's terms-of-service or ban warning, if any.
    pub warning: Option<String>,
}

/// Most channels listed when the job names none.
const MAX_LISTED: usize = 4;

/// Words of a plugin name that say nothing about the channel ("whatsapp-api": "api").
const GENERIC_NAME_WORDS: &[&str] = &["api", "web", "bot", "cloud", "app", "business", "smtp", "imap"];

/// Everyday short names of a channel: an Indonesian job says "WA" for WhatsApp.
const ALIASES: &[(&str, &str)] = &[("wa", "whatsapp"), ("surel", "email"), ("mail", "email")];

/// Words that say the job reaches out to people (sends, promotes, contacts), in English and
/// Indonesian. "Write a greeting" alone is writing, not sending.
const OUTREACH_WORDS: &[&str] = &[
    "send",
    "sends",
    "promote",
    "promotes",
    "promoting",
    "promotion",
    "contact",
    "outreach",
    "reach",
    "message",
    "messages",
    "post",
    "broadcast",
    "blast",
    "invite",
    "offer",
    "pitch",
    "kirim",
    "kirimkan",
    "kirimi",
    "promosi",
    "promosikan",
    "tawarkan",
    "hubungi",
    "sebarkan",
    "posting",
    "japri",
];

/// The sending channels the app can offer now: the plugins (installed, or in the catalog)
/// with at least one operation that sends, in catalog order, each once.
pub(super) fn available_channels() -> Vec<Channel> {
    let operations = crate::plugins::operations::offered_operations();
    let catalog = crate::plugins::active::current_catalog();
    channels_of(&operations, catalog.as_deref())
}

/// The sending channels of `operations` (and the titles of the `catalog` entries): [`available_channels`] without the
/// app's current plugins, so a recorded document can be checked against a catalog it is given.
pub(super) fn channels_of(
    operations: &[crate::plugins::operations::OfferedOperation],
    catalog: Option<&crate::plugins::models::CatalogIndex>,
) -> Vec<Channel> {
    let mut channels: Vec<Channel> = Vec::new();
    for operation in operations.iter().filter(|operation| operation.sends && is_messaging_operation(&operation.kind)) {
        if channels.iter().any(|channel| channel.name == operation.plugin) {
            continue;
        }
        let entry = catalog.and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == operation.plugin));
        channels.push(Channel {
            name: operation.plugin.clone(),
            title: entry.and_then(|entry| entry.display_name.clone()).unwrap_or_else(|| operation.plugin.clone()),
            description: entry.map(|entry| entry.description.clone()).unwrap_or_else(|| operation.description.clone()),
            warning: entry.and_then(|entry| entry.warning.clone()),
        });
    }
    // The everyday channels first: a job that names none is shown those.
    channels.sort_by_key(|channel| {
        COMMON_CHANNELS.iter().position(|name| *name == channel.name).unwrap_or(COMMON_CHANNELS.len())
    });
    channels
}

/// Channels most people reach businesses and customers through, listed first.
const COMMON_CHANNELS: &[&str] = &["whatsapp-web", "whatsapp-api", "email", "gmail-api", "telegram-bot", "slack"];

/// Whether a plugin operation sends a message to people (`whatsapp-web.send_message`,
/// `email.send_email`, `slack.post_message`, `x-api.send_dm`), not just any change
/// (`github.create_issue`, `stripe.send_invoice`).
///
/// @example `is_messaging_operation("telegram-bot.send_message") == true`
/// @example `is_messaging_operation("paypal.send_invoice") == false`
fn is_messaging_operation(kind: &str) -> bool {
    const VERBS: &[&str] = &["send", "post", "broadcast"];
    const MESSAGE_WORDS: &[&str] =
        &["message", "messages", "text", "email", "emails", "mail", "sms", "whatsapp", "dm", "template"];
    let Some((_, operation)) = kind.split_once('.') else { return false };
    let words: Vec<&str> = operation.split(['_', '-']).collect();
    words.first().is_some_and(|verb| VERBS.contains(verb)) && words.iter().any(|word| MESSAGE_WORDS.contains(word))
}

/// The channels the person has to choose between for `job`: the ones it names when more
/// than one plugin covers that name ("WhatsApp": Web and Cloud API), or, when it reaches out
/// to people without naming any, the first [`MAX_LISTED`] of them. Empty when the job
/// names exactly one channel, or sends nothing. A job that writes one plugin's whole name
/// ("the whatsapp-web plugin", "WhatsApp Cloud API") has chosen it, whatever other plugin shares
/// a word with it.
///
/// @example "promote my services to 10 businesses" → every channel
/// @example "send it on WhatsApp" → WhatsApp Web and WhatsApp Cloud API
/// @example "send it with the whatsapp-web plugin" → none (that plugin is named in full)
/// @example "email it to me" → none (only the email plugin is named)
pub(super) fn channels_to_choose(job: &str, channels: &[Channel]) -> Vec<Channel> {
    let words = job_words(job);
    let named: Vec<Channel> = channels
        .iter()
        .filter(|channel| channel_words(channel).iter().any(|word| words.contains(word)))
        .cloned()
        .collect();
    if named.len() > 1 && named.iter().filter(|channel| is_named_in_full(channel, &words)).count() == 1 {
        return Vec::new();
    }
    match named.len() {
        0 if words.iter().any(|word| OUTREACH_WORDS.contains(&word.as_str())) => {
            channels.iter().take(MAX_LISTED).cloned().collect()
        }
        0 | 1 => Vec::new(),
        _ => named,
    }
}

/// Words that say the next words are where something goes ("ke Slack", "to my email", "via Telegram").
const DESTINATION_CUES: &[&str] =
    &["ke", "to", "via", "lewat", "melalui", "di", "on", "kepada", "into", "channel", "kanal"];

/// Words that say the job sends, tells or posts something.
const SENDING_CUES: &[&str] = &[
    "kirim",
    "kirimkan",
    "dikirim",
    "dikirimkan",
    "mengirim",
    "mengirimkan",
    "kirimi",
    "send",
    "sends",
    "sent",
    "sending",
    "post",
    "posts",
    "posting",
    "notifikasi",
    "notif",
    "notify",
    "notification",
    "notifications",
    "kabari",
    "beritahu",
    "umumkan",
    "alert",
    "forward",
    "teruskan",
];

/// The channels the job sends its result to: each one it names right after a word that says where something goes or
/// right next to a word that sends ("kirim ... ke email saya", "post it to the #eng-weekly Slack channel"). A channel
/// the job only reads from ("baca pesan dari Slack") is not one.
///
/// @example "Kirim ke email saya dan ke channel Slack #penjualan-harian" names email and Slack
/// @example "Summarize the messages I get on Slack" names none
pub(super) fn sent_to(job: &str, channels: &[Channel]) -> Vec<Channel> {
    let words = job_words(job);
    channels
        .iter()
        .filter(|channel| {
            let names = channel_words(channel);
            words.iter().enumerate().any(|(index, word)| {
                if !names.contains(word) {
                    return false;
                }
                // "ke Slack", "to the #eng-weekly Slack channel": a word that says where, shortly before the name,
                // and a word that sends somewhere before that.
                let before = &words[index.saturating_sub(12)..index];
                let goes_to = before.iter().rev().take(5).any(|word| DESTINATION_CUES.contains(&word.as_str()));
                let sends = before.iter().any(|word| SENDING_CUES.contains(&word.as_str()));
                goes_to && sends
            })
        })
        .cloned()
        .collect()
}

/// Words right before a channel's name that make it a kind of message and not the way it is sent ("a draft email to the
/// supplier", "draf email ke pemasok"), and right after it ("email masuk", "the Slack inbox"): a channel read from.
const NOT_A_ROUTE_BEFORE: &[&str] = &["draf", "draft", "drafts", "incoming", "masuk", "inbound"];
const NOT_A_ROUTE_AFTER: &[&str] = &["masuk", "inbox", "incoming", "inbound", "baru", "unread"];

/// Words that make a sentence not a plain statement that the agent sends: it is conditional or about what is to come.
const NOT_A_STATEMENT: &[&str] = &[
    "if", "once", "after", "when", "until", "unless", "later", "jika", "kalau", "bila", "setelah", "sesudah", "nanti",
    "sampai", "apabila", "yet",
];

/// The channels a sentence of the model's reply says the agent sends through, read as strictly as [`sent_to`] reads a job
/// and no more: a sentence with a negation, a question, a condition, or a channel that is a kind of message or a mailbox
/// ("draf email", "email masuk") claims none.
///
/// @example "Saya menambahkan persetujuan sebelum dikirim ke peserta melalui email." claims email
/// @example "Data tidak dikirim ke AI." claims none
pub(super) fn claimed_sends(sentence: &str, negations: &[&str], channels: &[Channel]) -> Vec<Channel> {
    let Some(words) = plain_statement_words(sentence, negations) else { return Vec::new() };
    channels
        .iter()
        .filter(|channel| {
            let kept = route_words(&words, channel);
            sent_to(&kept.join(" "), std::slice::from_ref(channel)).iter().any(|found| found.name == channel.name)
        })
        .cloned()
        .collect()
}

/// The channels a sentence names as a place something goes, wherever the verb that sends is (a button that says "Kirim"
/// and a text beside it that says "Slack dan email"): [`claimed_sends`] without the need for a verb in the sentence. A
/// sentence with a negation, a question or a condition names none, and a channel that is a kind of message or a mailbox
/// ("draf email", "email masuk") is not one.
///
/// @example "Draf ini dikirim ke Slack dan email." names Slack and email
/// @example "Saya menyiapkan draf email ke pemasok." names none
pub(super) fn routes_named(sentence: &str, negations: &[&str], channels: &[Channel]) -> Vec<Channel> {
    let Some(words) = plain_statement_words(sentence, negations) else { return Vec::new() };
    channels
        .iter()
        .filter(|channel| {
            let names = channel_words(channel);
            route_words(&words, channel).iter().any(|word| names.iter().any(|name| name == word))
        })
        .cloned()
        .collect()
}

/// The words of `sentence`, or `None` when it is not a plain statement: a question, a negation or a condition.
fn plain_statement_words(sentence: &str, negations: &[&str]) -> Option<Vec<String>> {
    if sentence.contains('?') {
        return None;
    }
    let words = job_words(sentence);
    if words.iter().any(|word| negations.contains(&word.as_str()) || NOT_A_STATEMENT.contains(&word.as_str())) {
        return None;
    }
    Some(words)
}

/// `words` as the claim about `channel` reads them: the mentions of the channel that are not a route (a draft, a mailbox)
/// are left out.
fn route_words<'a>(words: &'a [String], channel: &Channel) -> Vec<&'a str> {
    let names = channel_words(channel);
    words
        .iter()
        .enumerate()
        .filter(|(index, word)| {
            !names.contains(word)
                || !(index
                    .checked_sub(1)
                    .and_then(|before| words.get(before))
                    .is_some_and(|before| NOT_A_ROUTE_BEFORE.contains(&before.as_str()))
                    || words.get(index + 1).is_some_and(|after| NOT_A_ROUTE_AFTER.contains(&after.as_str())))
        })
        .map(|(_, word)| word.as_str())
        .collect()
}

/// Whether `job` names none of `channels`: it reaches out to people and leaves the app wholly open, so the
/// choice is between every channel there is and not between two plugins of one app.
pub(super) fn names_none(job: &str, channels: &[Channel]) -> bool {
    let words = job_words(job);
    !channels.iter().any(|channel| channel_words(channel).iter().any(|word| words.contains(word)))
}

/// The note added to a build request when the person has to choose the channel: the
/// options, so the model can say how they differ and suggest one.
pub(super) fn request_note(choices: &[Channel]) -> Option<String> {
    if choices.is_empty() {
        return None;
    }
    let listed: Vec<String> = choices
        .iter()
        .map(|channel| {
            let warning = channel.warning.as_deref().map(|warning| format!(" Warning: {warning}")).unwrap_or_default();
            format!(
                "- {} (plugin `{}`): {}.{warning}",
                channel.title,
                channel.name,
                channel.description.trim_end_matches('.')
            )
        })
        .collect();
    Some(format!(
        "Sending channel: the job does not say which app sends, or several plugins could. Do not pick one: build the \
         agent up to the messages it writes (nothing is sent yet; no sending step, and no step that asks for the \
         channel) and ask under Questions which of these to use, saying in a few words how they differ and which \
         you suggest:\n{}",
        listed.join("\n")
    ))
}

/// The question the app asks itself when the builder's own `questions` do not mention any
/// of the `choices`; `None` when they do, or there is nothing to choose.
pub(super) fn fallback_question(choices: &[Channel], questions: &[String], language: Language) -> Option<String> {
    if choices.is_empty() {
        return None;
    }
    let asked = questions
        .iter()
        .map(|question| job_words(question))
        .any(|words| choices.iter().any(|channel| channel_words(channel).iter().any(|word| words.contains(word))));
    if asked {
        return None;
    }
    let titles: Vec<String> = choices
        .iter()
        .map(|channel| match (&channel.warning, language) {
            (Some(_), Language::Indonesian) => {
                format!("{} (berisiko diblokir kalau kirim ke banyak orang asing)", channel.title)
            }
            (Some(_), _) => format!("{} (risk of a ban when writing to many strangers)", channel.title),
            (None, _) => channel.title.clone(),
        })
        .collect();
    Some(match language {
        Language::Indonesian => format!(
            "Pesannya mau dikirim lewat mana? Pilihan: {}. Sampai kamu pilih, agen ini cuma menulis pesannya.",
            titles.join(", ")
        ),
        Language::English | Language::Unknown => format!(
            "Which app should send the messages? Options: {}. Until you choose, the agent only writes them.",
            titles.join(", ")
        ),
    })
}

/// Whether the job's `words` hold the whole name of `channel`, word after word: its technical
/// name (`whatsapp-web`) or its title ("WhatsApp Web").
fn is_named_in_full(channel: &Channel, words: &[String]) -> bool {
    let holds = |name: Vec<String>| name.len() > 1 && words.windows(name.len()).any(|window| window == name);
    holds(job_words(&channel.name.replace('-', " "))) || holds(job_words(&channel.title))
}

/// The words that name `channel`: its name's telling words ("whatsapp" of "whatsapp-web")
/// and its title's ("gmail" of "Gmail").
fn channel_words(channel: &Channel) -> Vec<String> {
    let mut words: Vec<String> = job_words(&channel.name.replace('-', " "));
    words.extend(job_words(&channel.title));
    words.retain(|word| word.len() >= 3 && !GENERIC_NAME_WORDS.contains(&word.as_str()));
    words.sort();
    words.dedup();
    words
}

/// Lowercase words of `text`, with everyday short names ("WA") read as the channel's name.
fn job_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            ALIASES
                .iter()
                .find(|(alias, _)| *alias == word)
                .map_or_else(|| word.to_owned(), |(_, name)| (*name).to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(name: &str, title: &str, warning: Option<&str>) -> Channel {
        Channel {
            name: name.into(),
            title: title.into(),
            description: format!("{title} plugin"),
            warning: warning.map(Into::into),
        }
    }

    fn catalog() -> Vec<Channel> {
        vec![
            channel("email", "Email (SMTP & IMAP)", None),
            channel("gmail-api", "Gmail", None),
            channel("telegram-bot", "Telegram Bot", None),
            channel("whatsapp-api", "WhatsApp Cloud API", None),
            channel(
                "whatsapp-web",
                "WhatsApp Web",
                Some("Unofficial: WhatsApp may ban numbers that message strangers."),
            ),
        ]
    }

    fn names(channels: &[Channel]) -> Vec<&str> {
        channels.iter().map(|channel| channel.name.as_str()).collect()
    }

    #[test]
    fn only_operations_that_message_people_make_a_channel() {
        for kind in [
            "whatsapp-web.send_message",
            "whatsapp-api.send_text",
            "email.send_email",
            "slack.post_message",
            "x-api.send_dm",
            "line-messaging.broadcast_message",
            "qontak.send_whatsapp_template",
        ] {
            assert!(is_messaging_operation(kind), "{kind}");
        }
        for kind in [
            "github.create_issue",
            "paypal.send_invoice",
            "zerobounce.send_file",
            "redis.publish",
            "email",
            "anthropic.create_message",
        ] {
            assert!(!is_messaging_operation(kind), "{kind}");
        }
    }

    #[test]
    fn a_job_that_reaches_out_without_naming_a_channel_lists_every_channel() {
        let owner_job = "Setiap jam 10 pagi tolong scrape 10 bisnis di bandar lampung. Lalu kamu bikin sapaan yang \
                         soft untuk promote secara halus jasa catalsytlabs, web nya https://catalystlabs.id";
        assert_eq!(names(&channels_to_choose(owner_job, &catalog())).len(), MAX_LISTED);
        assert_eq!(
            names(&channels_to_choose("Send a thank-you note to each new customer", &catalog())).len(),
            MAX_LISTED
        );
    }

    #[test]
    fn a_channel_several_plugins_cover_lists_those_plugins() {
        assert_eq!(
            names(&channels_to_choose("Kirim promo lewat WA ke pelanggan", &catalog())),
            ["whatsapp-api", "whatsapp-web"]
        );
        assert_eq!(names(&channels_to_choose("Send it on WhatsApp", &catalog())), ["whatsapp-api", "whatsapp-web"]);
    }

    /// The app's own "Maps to WhatsApp" template says "with the whatsapp-web plugin (my personal
    /// WhatsApp, linked by QR)"; the builder was still told not to pick and built no sending step.
    #[test]
    fn a_job_that_names_one_plugin_in_full_has_chosen_it() {
        let template = "Send only the messages I approve, one at a time, with the whatsapp-web plugin (my personal \
                        WhatsApp, linked by QR), to the phone number with its country code.";
        assert!(channels_to_choose(template, &catalog()).is_empty());
        assert!(channels_to_choose("Kirim promo lewat WA Web ke pelanggan", &catalog()).is_empty());
        assert!(channels_to_choose("Send it through the WhatsApp Cloud API", &catalog()).is_empty());
        // Both named in full is still a choice to make.
        assert_eq!(
            names(&channels_to_choose("Send it on WhatsApp Web or the WhatsApp Cloud API", &catalog())),
            ["whatsapp-api", "whatsapp-web"]
        );
    }

    #[test]
    fn a_job_that_names_one_channel_or_sends_nothing_has_nothing_to_choose() {
        assert!(channels_to_choose("Email me a summary of the news every morning", &catalog()).is_empty());
        assert!(channels_to_choose("Send a Telegram message with the weather", &catalog()).is_empty());
        assert!(channels_to_choose("Summarize the notes I paste", &catalog()).is_empty());
        assert!(channels_to_choose("Send it on WhatsApp", &[]).is_empty());
    }

    #[test]
    fn the_request_note_lists_the_options_with_their_warning() {
        let note = request_note(&channels_to_choose("Send it on WhatsApp", &catalog())).unwrap();
        assert!(note.contains("- WhatsApp Web (plugin `whatsapp-web`)"), "{note}");
        assert!(note.contains("Warning: Unofficial"), "{note}");
        assert!(note.contains("ask under Questions"), "{note}");
        assert_eq!(request_note(&[]), None);
    }

    #[test]
    fn the_app_asks_in_the_persons_language_only_when_the_builder_did_not() {
        let choices = channels_to_choose("Kirim lewat WA", &catalog());
        let question = fallback_question(&choices, &[], Language::Indonesian).unwrap();
        assert!(question.starts_with("Pesannya mau dikirim lewat mana?"), "{question}");
        assert!(question.contains("WhatsApp Web (berisiko diblokir"), "{question}");
        let english = fallback_question(&choices, &[], Language::English).unwrap();
        assert!(english.starts_with("Which app should send the messages?"), "{english}");
        let asked = vec!["Mau pakai WhatsApp Web atau WhatsApp Cloud API?".to_owned()];
        assert_eq!(fallback_question(&choices, &asked, Language::Indonesian), None);
        assert_eq!(fallback_question(&[], &[], Language::Indonesian), None);
    }

    fn named(name: &str, title: &str) -> Channel {
        Channel { name: name.into(), title: title.into(), description: String::new(), warning: None }
    }

    const NOT_SAYING: &[&str] = &["no", "not", "none", "never", "without", "belum", "tidak", "tanpa", "bukan"];

    #[test]
    fn a_sentence_that_says_the_agent_sends_through_a_channel_claims_it() {
        let channels = [named("email", "Email (SMTP & IMAP)"), named("slack", "Slack")];
        let claimed = |text: &str| -> Vec<String> {
            claimed_sends(text, NOT_SAYING, &channels).into_iter().map(|channel| channel.name).collect()
        };
        assert_eq!(claimed("Hasilnya dikirimkan ke peserta melalui email."), ["email"]);
        assert_eq!(
            claimed("The report posts to the #ops Slack channel and is sent to your email."),
            ["email", "slack"]
        );
        for not_a_claim in [
            "Data pribadi tidak dikirim ke AI.",
            "Agent membaca email masuk.",
            "Saya menyiapkan draf email ke pemasok.",
            "A draft email to the supplier is written.",
            "Jam kirim ada di file pengaturan.",
            "Is the report sent to email?",
            "Setelah Anda memilih akun, hasilnya dikirim ke email.",
        ] {
            assert_eq!(claimed(not_a_claim), Vec::<String>::new(), "{not_a_claim}");
        }
    }
}
