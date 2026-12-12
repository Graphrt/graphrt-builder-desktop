//! Which app an agent reads from is the person's choice when several plugins do the same job.
//!
//! "Summarize important emails and send them to Telegram at 07:00" says nothing about the mail
//! account. The builder used to pick the generic Email (SMTP & IMAP) plugin on its own, with its
//! app password and a dozen settings, although Gmail and Microsoft 365 have plugins of their own
//! that a business person connects with one sign-in. Nobody told the builder to ask, and the
//! plugin search only ranks: it does not know that three plugins are equals.
//!
//! So when a job reads a kind of thing the catalog has more than one plugin for (a [`Topic`]:
//! the mailbox, the calendar) and does not name the provider, the builder is told the options and
//! asks one short question, and the app asks it itself when the reply does not
//! ([`fallback_question`]). The options are the plugins that really are in the catalog or
//! installed, found by what their operations read ([`providers_for`]), never a fixed list.
//!
//! - A provider the job names ("my Gmail") is used without a question ([`named_note`]).
//! - Only one plugin that fits: no question.
//! - The answer is an ordinary chat change ([`selected_by`]). It is kept in the agent's brief
//!   under `provider` ([`brief_text`]), so later changes use the same plugin and never ask again.
//!
//! Nothing here is specific to email: a topic is a few words and the operations that read it.

use super::language::Language;
use crate::plugins::models::CatalogIndex;
use crate::plugins::operations::OfferedOperation;

/// A kind of thing agents read from an app, with more than one app that offers it.
#[derive(Debug)]
pub(super) struct Topic {
    /// Stable name, kept in the brief.
    pub id: &'static str,
    /// Words of a job that name the topic.
    words: &'static [&'static str],
    /// Words that tell a plugin is about the topic (its name, title or description).
    plugin_stems: &'static [&'static str],
    /// Words of an operation name that read the topic (`list_messages`, `get_message`).
    object_words: &'static [&'static str],
}

const READ_VERBS: &[&str] = &["list", "get", "read", "search", "find", "fetch", "query"];

const TOPICS: &[Topic] = &[
    Topic {
        id: "email",
        words: &["email", "emails", "mail", "mails", "inbox", "surel"],
        plugin_stems: &["mail", "inbox", "outlook"],
        object_words: &["message", "messages", "mail", "email", "thread", "threads"],
    },
    Topic {
        id: "calendar",
        words: &["calendar", "calendars", "kalender"],
        plugin_stems: &["calendar", "kalender"],
        object_words: &["event", "events", "calendar", "calendars"],
    },
];

/// Words of a job that say it reads or works through what it is given.
const READ_CUES: &[&str] = &[
    "summarize",
    "summarise",
    "summarizes",
    "read",
    "reads",
    "check",
    "checks",
    "scan",
    "triage",
    "monitor",
    "watch",
    "fetch",
    "filter",
    "find",
    "search",
    "list",
    "review",
    "digest",
    "extract",
    "parse",
    "pull",
    "inbox",
    "incoming",
    "unread",
    "from",
    "baca",
    "cek",
    "periksa",
    "rangkum",
    "ringkas",
    "pantau",
    "cari",
    "saring",
    "masuk",
    "ambil",
];

/// Words in front of a topic word that make it where something goes, not where it is read.
const DESTINATION_WORDS: &[&str] = &["to", "via", "by", "through", "into", "lewat", "melalui", "ke", "kepada"];

/// Words next to a topic word that make it a field of the data or a channel of a report ("customer emails
/// and phone numbers", "total Email + WA"), not a mailbox to work through.
const DATA_NEIGHBOURS: &[&str] = &[
    "customer",
    "customers",
    "pelanggan",
    "phone",
    "telepon",
    "nomor",
    "hp",
    "column",
    "columns",
    "kolom",
    "total",
    "channel",
    "channels",
    "kanal",
    "campaign",
    "wa",
    "whatsapp",
];

/// Words after a topic word that make it a verb ("email me", "email the report").
const VERB_FOLLOWERS: &[&str] = &[
    "me", "us", "him", "her", "them", "it", "saya", "aku", "kami", "the", "a", "an", "this", "that", "these", "those",
    "my", "our", "your", "ini", "itu",
];

/// Words after a topic word that say where something goes: "Email goes to owner@x" names a recipient, not a mailbox.
const GOES_TO: &[&str] = &["goes", "go", "gets", "sent", "delivered", "address", "dikirim"];

/// Words of a plugin name that say nothing about which provider it is.
const GENERIC_NAME_WORDS: &[&str] = &["api", "graph", "web", "bot", "cloud", "app", "business"];

/// Everyday names of a provider that its plugin's name and title do not hold, by plugin.
const ALIASES: &[(&str, &[&str])] =
    &[("microsoft-graph", &["outlook", "hotmail", "office365", "o365", "m365", "office"])];

/// Words that choose a provider but would be too loose to count as the job naming it.
const ANSWER_ONLY_WORDS: &[(&str, &[&str])] = &[("email", &["lain", "lainnya", "other", "another", "else"])];

/// How people know a plugin, when its title is a product name ("Microsoft 365 (Graph)") or a
/// protocol ("Email (SMTP & IMAP)"). Only used to word the question; the options are the
/// plugins found in the catalog.
const FRIENDLY_TITLES: &[(&str, &str)] =
    &[("gmail-api", "Gmail"), ("microsoft-graph", "Outlook or Microsoft 365"), ("email", "another provider over IMAP")];

/// Most options listed in a question.
const MAX_OPTIONS: usize = 4;

/// What the builder knows of one plugin: enough to tell what it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PluginFacts {
    pub name: String,
    pub title: String,
    pub description: String,
    /// Operation names without the plugin, e.g. `list_messages`.
    pub operations: Vec<String>,
}

/// One plugin the person can choose for a topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Provider {
    pub plugin: String,
    pub title: String,
    pub description: String,
}

/// A topic the job reads without naming the app, with the plugins to choose between.
#[derive(Debug)]
pub(super) struct Choice {
    pub topic: &'static Topic,
    pub providers: Vec<Provider>,
}

/// The provider the person picked for a topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Selection {
    pub topic: &'static str,
    pub provider: Provider,
}

/// The plugins the app knows now (installed, then the catalog's), with what they read.
pub(super) fn available_facts() -> Vec<PluginFacts> {
    facts_of(&crate::plugins::operations::offered_operations(), crate::plugins::active::current_catalog().as_deref())
}

/// [`available_facts`] with every node kind of the catalog besides: an operation the plans leave out because a
/// required field is a list or an object (the recipients `to` of `gmail-api.send_message`) is still something the
/// plugin does. Which plugins send email is read here, not from the plans' operations: once the details of the
/// catalog arrive, the sending operations of Gmail and Outlook have such fields, and the question about the account
/// that sends was no longer asked.
pub(super) fn all_facts() -> Vec<PluginFacts> {
    with_catalog_kinds(available_facts(), crate::plugins::active::current_catalog().as_deref())
}

/// `facts` with the node kinds of `catalog` that they do not hold yet.
pub(super) fn with_catalog_kinds(mut facts: Vec<PluginFacts>, catalog: Option<&CatalogIndex>) -> Vec<PluginFacts> {
    for entry in catalog.map(|catalog| catalog.plugins.as_slice()).unwrap_or_default() {
        let kinds = entry.nodes.iter().filter_map(|node| node.kind.split_once('.').map(|(_, name)| name.to_owned()));
        match facts.iter_mut().find(|facts| facts.name == entry.name) {
            Some(existing) => {
                for kind in kinds {
                    if !existing.operations.contains(&kind) {
                        existing.operations.push(kind);
                    }
                }
            }
            None => facts.push(PluginFacts {
                name: entry.name.clone(),
                title: entry.display_name.clone().unwrap_or_else(|| entry.name.clone()),
                description: entry.description.clone(),
                operations: kinds.collect(),
            }),
        }
    }
    facts
}

/// [`available_facts`] over given operations and catalog.
pub(super) fn facts_of(operations: &[OfferedOperation], catalog: Option<&CatalogIndex>) -> Vec<PluginFacts> {
    let mut facts: Vec<PluginFacts> = Vec::new();
    for operation in operations {
        let Some((_, name)) = operation.kind.split_once('.') else { continue };
        if let Some(existing) = facts.iter_mut().find(|facts| facts.name == operation.plugin) {
            existing.operations.push(name.to_owned());
            continue;
        }
        let entry = catalog.and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == operation.plugin));
        facts.push(PluginFacts {
            name: operation.plugin.clone(),
            title: entry.and_then(|entry| entry.display_name.clone()).unwrap_or_else(|| operation.plugin.clone()),
            description: entry.map(|entry| entry.description.clone()).unwrap_or_else(|| operation.description.clone()),
            operations: vec![name.to_owned()],
        });
    }
    facts
}

/// The plugins that read `topic`: about it by their words and with an operation that reads it.
pub(super) fn providers_for(topic: &Topic, facts: &[PluginFacts]) -> Vec<Provider> {
    let mut providers: Vec<Provider> = facts
        .iter()
        .filter(|plugin| {
            let text = format!("{} {} {}", plugin.name, plugin.title, plugin.description).to_lowercase();
            topic.plugin_stems.iter().any(|stem| text.contains(stem)) && reads_topic_with(topic, plugin)
        })
        .map(|plugin| Provider {
            plugin: plugin.name.clone(),
            title: plugin.title.clone(),
            description: plugin.description.clone(),
        })
        .collect();
    // The easiest to connect first, the generic protocol plugin last; the rest in catalog order.
    providers.sort_by_key(|provider| {
        FRIENDLY_TITLES.iter().position(|(plugin, _)| *plugin == provider.plugin).unwrap_or(FRIENDLY_TITLES.len())
    });
    providers
}

fn reads_topic_with(topic: &Topic, plugin: &PluginFacts) -> bool {
    plugin.operations.iter().any(|operation| {
        let words: Vec<&str> = operation.split(['_', '-']).collect();
        words.first().is_some_and(|verb| READ_VERBS.contains(verb))
            && words.iter().skip(1).any(|word| topic.object_words.contains(word))
    })
}

/// Whether `job` reads `topic` (a mailbox to work through), as opposed to only sending to it
/// ("send it by email", "email me a summary").
///
/// @example "Summarize important emails and send them to Telegram" reads email
/// @example "Summarize the news and send it to my email" does not
pub(super) fn reads(job: &str, topic: &Topic) -> bool {
    let words = words(job);
    let mut source = false;
    for (index, word) in words.iter().enumerate() {
        if !topic.words.contains(&word.as_str()) {
            continue;
        }
        let before = &words[index.saturating_sub(3)..index];
        let after = words.get(index + 1).map(String::as_str);
        let verb = index == 0 || after.is_some_and(|next| VERB_FOLLOWERS.contains(&next));
        // "kirim email ke saya", "send an email": an email the job sends is where it writes, not a mailbox it reads.
        let destination = before
            .iter()
            .any(|earlier| DESTINATION_WORDS.contains(&earlier.as_str()) || SEND_CUES.contains(&earlier.as_str()));
        let near = |words: &[String]| words.iter().any(|word| DATA_NEIGHBOURS.contains(&word.as_str()));
        let after_words = &words[index + 1..(index + 4).min(words.len())];
        let data = near(before) || near(after_words);
        let goes_to = after.is_some_and(|next| GOES_TO.contains(&next));
        if !verb && !destination && !data && !goes_to {
            source = true;
        }
    }
    source && words.iter().any(|word| READ_CUES.contains(&word.as_str()))
}

/// The topics `job` reads that have several plugins to choose from and no provider named in
/// `job`. A topic is settled when `settled` (plugin names the agent already uses or the person
/// chose) holds one of its plugins.
pub(super) fn choices_to_ask(job: &str, facts: &[PluginFacts], settled: &[String]) -> Vec<Choice> {
    TOPICS
        .iter()
        .filter(|topic| reads(job, topic))
        .filter_map(|topic| {
            let providers = providers_for(topic, facts);
            let open = providers.len() > 1
                && named_in(job, topic, &providers).is_empty()
                && !providers.iter().any(|provider| settled.contains(&provider.plugin));
            open.then_some(Choice { topic, providers })
        })
        .collect()
}

/// The providers of `providers` that `text` names ("Gmail", "Outlook", "IMAP").
fn named_in<'a>(text: &str, topic: &Topic, providers: &'a [Provider]) -> Vec<&'a Provider> {
    let words = words(text);
    providers.iter().filter(|provider| naming_words(provider, topic).iter().any(|word| words.contains(word))).collect()
}

/// The words that name a provider: its name's and title's telling words, and its everyday names.
fn naming_words(provider: &Provider, topic: &Topic) -> Vec<String> {
    let mut found = words(&provider.plugin.replace('-', " "));
    found.extend(words(&provider.title));
    if let Some((_, aliases)) = ALIASES.iter().find(|(plugin, _)| *plugin == provider.plugin) {
        found.extend(aliases.iter().map(|alias| (*alias).to_owned()));
    }
    found.retain(|word| {
        word.len() >= 3 && !GENERIC_NAME_WORDS.contains(&word.as_str()) && !topic.words.contains(&word.as_str())
    });
    found.sort();
    found.dedup();
    found
}

/// Words of a job that say it sends something.
const SEND_CUES: &[&str] =
    &["send", "sends", "sending", "notify", "kirim", "kirimkan", "kirimi", "mengirim", "kabari", "beritahu"];
/// How people know a plugin that sends email, when its title is a product name or a protocol: in English, then in
/// Indonesian.
const FRIENDLY_SENDERS: &[(&str, &str, &str)] = &[
    ("gmail-api", "Gmail", "Gmail"),
    ("microsoft-graph", "Outlook or Microsoft 365", "Outlook atau Microsoft 365"),
    ("email", "another provider over SMTP", "penyedia lain lewat SMTP"),
];

/// The plugins to choose between for a job that sends by email without saying from which account, when more
/// than one plugin of the catalog sends email: Gmail, Outlook and the generic SMTP plugin are equals, and the
/// builder used to take SMTP on its own or to write the email and never send it. Empty when the job does not
/// send by email, names its provider, also reads the mailbox (that question settles the account), or one
/// plugin fits.
///
/// @example "email me when the rate is above 16,500" with three email plugins gives the three
/// @example "send it from my Gmail" gives none
pub(super) fn email_senders_to_ask(job: &str, facts: &[PluginFacts]) -> Vec<Provider> {
    let Some(topic) = TOPICS.iter().find(|topic| topic.id == "email") else { return Vec::new() };
    let job_words = words(job);
    let about_email = job_words.iter().any(|word| topic.words.contains(&word.as_str()));
    let sends = job_words.iter().enumerate().any(|(index, word)| {
        SEND_CUES.contains(&word.as_str())
            // "email me", "email the report": the topic word as the verb.
            || (topic.words.contains(&word.as_str())
                && job_words.get(index + 1).is_some_and(|next| VERB_FOLLOWERS.contains(&next.as_str())))
    });
    if !about_email || !sends || reads(job, topic) {
        return Vec::new();
    }
    let mut senders: Vec<Provider> = facts
        .iter()
        .filter(|plugin| {
            let text = format!("{} {} {}", plugin.name, plugin.title, plugin.description).to_lowercase();
            topic.plugin_stems.iter().any(|stem| text.contains(stem))
                && plugin.operations.iter().any(|operation| {
                    let parts: Vec<&str> = operation.split(['_', '-']).collect();
                    parts.first() == Some(&"send") && parts.iter().skip(1).any(|part| topic.object_words.contains(part))
                })
        })
        .map(|plugin| Provider {
            plugin: plugin.name.clone(),
            title: plugin.title.clone(),
            description: plugin.description.clone(),
        })
        .collect();
    senders.sort_by_key(|provider| {
        FRIENDLY_SENDERS.iter().position(|(plugin, _, _)| *plugin == provider.plugin).unwrap_or(FRIENDLY_SENDERS.len())
    });
    if senders.len() < 2 || !named_in(job, topic, &senders).is_empty() {
        return Vec::new();
    }
    senders
}

/// The question about which account sends the email, with the options of [`email_senders_to_ask`].
pub(super) fn email_sender_question(senders: &[Provider], language: Language) -> Option<String> {
    if senders.is_empty() {
        return None;
    }
    let options: Vec<String> = senders
        .iter()
        .take(MAX_OPTIONS)
        .map(|provider| {
            FRIENDLY_SENDERS.iter().find(|(plugin, _, _)| *plugin == provider.plugin).map_or_else(
                || provider.title.clone(),
                |(_, english, indonesian)| match language {
                    Language::Indonesian => (*indonesian).to_owned(),
                    _ => (*english).to_owned(),
                },
            )
        })
        .collect();
    let options = options.join(", ");
    Some(match language {
        Language::Indonesian => format!("Email-nya dikirim dari akun mana? Pilihan: {options}."),
        _ => format!("Which email account should send it? Options: {options}."),
    })
}

/// The note added to a build request that is not held back for the account that sends its email (a job with example
/// files): the draft goes as far as the message and leaves the sending to the account the person names in the reply.
pub(super) fn sender_note(senders: &[Provider]) -> Option<String> {
    if senders.is_empty() {
        return None;
    }
    Some(
        "Sending email: the job sends by email without saying from which account, and several plugins could. Do not \
         pick one of them and add no email sending step yet: write the message and keep its approval, and say in your \
         opening sentence that the email is sent once the person names the account. The app asks which one."
            .to_owned(),
    )
}

/// The question the app adds to the reply of a build that was not held back for [`email_sender_question`], unless the
/// questions already name two of the options.
pub(super) fn sender_fallback_question(
    senders: &[Provider],
    questions: &[String],
    language: Language,
) -> Option<String> {
    let asked = |text: &String| {
        let lowered = text.to_lowercase();
        let named = ["gmail", "outlook", "microsoft 365", "smtp"].iter().filter(|name| lowered.contains(*name)).count();
        named >= 2
    };
    if questions.iter().any(asked) {
        return None;
    }
    email_sender_question(senders, language)
}

/// The note for a request whose job names the one provider among several: use that plugin.
pub(super) fn named_note(job: &str, facts: &[PluginFacts]) -> Option<String> {
    let notes: Vec<String> = TOPICS
        .iter()
        .filter(|topic| reads(job, topic))
        .filter_map(|topic| {
            let providers = providers_for(topic, facts);
            let named = named_in(job, topic, &providers);
            (providers.len() > 1 && named.len() == 1).then(|| {
                format!(
                    "Provider ({}): the job names {}. Read it with the plugin `{}` and no other plugin for this.",
                    topic.id,
                    shown_title(named[0]),
                    named[0].plugin
                )
            })
        })
        .collect();
    (!notes.is_empty()).then(|| notes.join("\n"))
}

/// The note added to a build request when the person has to choose the provider: the options,
/// and what to draft meanwhile.
pub(super) fn request_note(choices: &[Choice]) -> Option<String> {
    if choices.is_empty() {
        return None;
    }
    let sections: Vec<String> = choices
        .iter()
        .map(|choice| {
            let listed: Vec<String> = choice
                .providers
                .iter()
                .take(MAX_OPTIONS)
                .map(|provider| {
                    format!(
                        "- {} (plugin `{}`): {}.",
                        shown_title(provider),
                        provider.plugin,
                        provider.description.trim_end_matches('.')
                    )
                })
                .collect();
            format!(
                "Provider ({}): the job does not say which app it reads from, and several plugins could. Do not \
                 pick one and use none of them in a step yet: the first step is a start input the person pastes, \
                 and under Questions you ask which one to use, saying in a few words how they differ (which is \
                 easiest to connect) and which you suggest:\n{}",
                choice.topic.id,
                listed.join("\n")
            )
        })
        .collect();
    Some(sections.join("\n"))
}

/// The question the app asks itself when the builder's own `questions` do not name at least two
/// of the options of each open choice; `None` when they do, or there is nothing to choose.
pub(super) fn fallback_question(choices: &[Choice], questions: &[String], language: Language) -> Option<String> {
    let open: Vec<&Choice> = choices.iter().filter(|choice| !is_asked_in(choice, questions)).collect();
    let first = open.first()?;
    // One short question per reply: the next topic is asked after this one is answered.
    let options: Vec<String> =
        first.providers.iter().take(MAX_OPTIONS).map(|provider| shown_title_in(provider, language)).collect();
    let options = options.join(", ");
    Some(match (first.topic.id, language) {
        ("email", Language::Indonesian) => format!(
            "Email-nya dibaca dari akun mana? Pilihan: {options}. Sampai kamu memilih, kamu menempelkan isi email sendiri."
        ),
        ("email", _) => format!(
            "Which email account should the agent read from? Options: {options}. Until you choose, you paste the \
             emails yourself."
        ),
        (_, Language::Indonesian) => format!(
            "{} mana yang dibaca? Pilihan: {options}. Sampai kamu memilih, kamu menempelkan datanya sendiri.",
            capitalized(first.topic.id)
        ),
        (_, _) => format!(
            "Which {} should the agent read from? Options: {options}. Until you choose, you paste the data yourself.",
            first.topic.id
        ),
    })
}

/// Whether some of `texts` already names two or more of the choice's options.
fn is_asked_in(choice: &Choice, texts: &[String]) -> bool {
    texts.iter().any(|text| named_in(text, choice.topic, &choice.providers).len() >= 2)
}

/// The choices, among `choices`, that an earlier reply of the chat already asked.
pub(super) fn already_asked<'a>(choices: &'a [Choice], earlier_replies: &[String]) -> Vec<&'a Choice> {
    choices.iter().filter(|choice| is_asked_in(choice, earlier_replies)).collect()
}

/// What `instruction` picks among the options of the `asked` choices: the one provider it names.
/// Two named, or none, picks nothing (the person is asked again by the model, or goes on).
///
/// @example "Gmail" picks `gmail-api`; "Outlook aja" picks `microsoft-graph`
pub(super) fn selected_by(instruction: &str, asked: &[&Choice]) -> Vec<Selection> {
    let words = words(instruction);
    asked
        .iter()
        .filter_map(|choice| {
            let mut named: Vec<&Provider> = named_in(instruction, choice.topic, &choice.providers);
            if named.is_empty() {
                // "another provider", "yang lain": the plugin that takes any provider.
                let extra =
                    ANSWER_ONLY_WORDS.iter().find(|(topic, _)| *topic == choice.topic.id).map(|(_, words)| *words);
                if extra.is_some_and(|extra| extra.iter().any(|word| words.iter().any(|said| said == word))) {
                    named = choice.providers.iter().filter(|provider| provider.plugin == "email").collect();
                }
            }
            match named.as_slice() {
                [only] => Some(Selection { topic: choice.topic.id, provider: (*only).clone() }),
                _ => None,
            }
        })
        .collect()
}

/// The note added to a chat change that answers the question: the first step follows it.
pub(super) fn selection_note(selections: &[Selection]) -> Option<String> {
    if selections.is_empty() {
        return None;
    }
    let lines: Vec<String> = selections
        .iter()
        .map(|selection| {
            format!(
                "Provider ({}): the person chose {} (plugin `{}`). Replace the pasted start input of the first step \
                 by a step of that plugin that reads it, so the plugin shows in the agent's Needs until it is \
                 connected, and use no other plugin for this. Keep the other steps working on the same fields.",
                selection.topic,
                shown_title(&selection.provider),
                selection.provider.plugin
            )
        })
        .collect();
    Some(lines.join("\n"))
}

/// The text of the brief part `provider` for a choice: kept with the agent, read back by
/// [`chosen_plugins`].
pub(super) fn brief_text(selection: &Selection) -> String {
    format!("{}: {} (plugin `{}`)", selection.topic, shown_title(&selection.provider), selection.provider.plugin)
}

/// The brief text after `selections`: what the brief held (one `topic: ...` part per topic,
/// parts joined by `; `) with each selected topic set to its new choice.
pub(super) fn merged_brief_text(existing: Option<&str>, selections: &[Selection]) -> String {
    let mut parts: Vec<String> = existing
        .unwrap_or_default()
        .split("; ")
        .filter(|part| !part.trim().is_empty())
        .filter(|part| !selections.iter().any(|selection| part.starts_with(&format!("{}:", selection.topic))))
        .map(str::to_owned)
        .collect();
    parts.extend(selections.iter().map(brief_text));
    parts.join("; ")
}

/// The plugin names a saved `provider` brief text holds.
pub(super) fn chosen_plugins(brief_text: &str) -> Vec<String> {
    brief_text.split('`').skip(1).step_by(2).map(str::to_owned).collect()
}

/// What a chat change that reads a topic without a provider gets instead of a change, when no
/// plugin for it is settled and the chat has not asked: the question, once.
pub(super) fn revision_question(
    instruction: &str,
    facts: &[PluginFacts],
    settled: &[String],
    earlier_replies: &[String],
    language: Language,
) -> Option<String> {
    let choices = choices_to_ask(instruction, facts, settled);
    let new: Vec<Choice> = choices.into_iter().filter(|choice| !is_asked_in(choice, earlier_replies)).collect();
    fallback_question(&new, &[], language)
}

/// The summary of a chat change that stopped to ask: nothing changed yet.
pub(super) fn waiting_summary(language: Language) -> &'static str {
    match language {
        Language::Indonesian => "Belum ada perubahan: menunggu pilihanmu soal akun yang dibaca",
        Language::English | Language::Unknown => "No changes yet: waiting for your choice of account to read from",
    }
}

fn shown_title(provider: &Provider) -> String {
    FRIENDLY_TITLES
        .iter()
        .find(|(plugin, _)| *plugin == provider.plugin)
        .map_or_else(|| provider.title.clone(), |(_, title)| (*title).to_owned())
}

/// [`shown_title`] for a question the person reads, in their language.
fn shown_title_in(provider: &Provider, language: Language) -> String {
    match (provider.plugin.as_str(), language) {
        ("microsoft-graph", Language::Indonesian) => "Outlook atau Microsoft 365".to_owned(),
        ("email", Language::Indonesian) => "penyedia lain lewat IMAP".to_owned(),
        _ => shown_title(provider),
    }
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map(|first| first.to_uppercase().collect::<String>() + characters.as_str()).unwrap_or_default()
}

/// Lowercase words of `text`.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(name: &str, title: &str, description: &str, operations: &[&str]) -> PluginFacts {
        PluginFacts {
            name: name.into(),
            title: title.into(),
            description: description.into(),
            operations: operations.iter().map(|operation| (*operation).to_owned()).collect(),
        }
    }

    fn mail_plugins() -> Vec<PluginFacts> {
        vec![
            facts(
                "email",
                "Email (SMTP & IMAP)",
                "Send email over SMTP and read, flag and move messages over IMAP (Gmail, Outlook or any provider)",
                &["send_email", "list_messages", "read_message"],
            ),
            facts(
                "gmail-api",
                "Gmail",
                "Gmail API: search and read messages and threads",
                &["list_messages", "get_message"],
            ),
            facts(
                "microsoft-graph",
                "Microsoft 365 (Graph)",
                "Microsoft Graph: Outlook mail (list, read, send), calendar events and users",
                &["list_messages", "get_message", "send_mail", "list_events"],
            ),
            facts("google-calendar", "Google Calendar", "Google Calendar API", &["list_events", "create_event"]),
            facts(
                "telegram-bot",
                "Telegram Bot",
                "Telegram Bot API: read updates, send messages",
                &["send_message", "get_updates"],
            ),
        ]
    }

    fn names(providers: &[Provider]) -> Vec<&str> {
        providers.iter().map(|provider| provider.plugin.as_str()).collect()
    }

    const OWNER_JOB: &str = "Summarize important emails and send them to Telegram at 07:00";

    #[test]
    fn the_plugins_that_read_email_are_found_by_what_they_read() {
        let email = &TOPICS[0];
        assert_eq!(names(&providers_for(email, &mail_plugins())), ["gmail-api", "microsoft-graph", "email"]);
        assert_eq!(names(&providers_for(&TOPICS[1], &mail_plugins())), ["microsoft-graph", "google-calendar"]);
    }

    #[test]
    fn a_plugin_that_only_sends_mail_is_not_an_option() {
        let only_sends = vec![
            facts("email", "Email", "Send email over SMTP", &["send_email"]),
            facts("gmail-api", "Gmail", "Gmail API", &["list_messages"]),
        ];
        assert_eq!(names(&providers_for(&TOPICS[0], &only_sends)), ["gmail-api"]);
    }

    #[test]
    fn a_job_reading_email_without_a_provider_asks() {
        let choices = choices_to_ask(OWNER_JOB, &mail_plugins(), &[]);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].topic.id, "email");
        assert_eq!(names(&choices[0].providers), ["gmail-api", "microsoft-graph", "email"]);
        let indonesian = "Rangkum email penting setiap pagi dan kirim ke Telegram";
        assert_eq!(choices_to_ask(indonesian, &mail_plugins(), &[]).len(), 1);
    }

    #[test]
    fn a_provider_the_job_names_is_not_asked() {
        for job in [
            "Summarize important Gmail emails and send them to Telegram",
            "Check my Outlook inbox every morning",
            "Baca email lewat IMAP dan rangkum",
            "Read unread emails from my Microsoft 365 account",
        ] {
            assert!(choices_to_ask(job, &mail_plugins(), &[]).is_empty(), "{job}");
        }
    }

    #[test]
    fn a_named_provider_is_the_plugin_the_builder_is_told_to_use() {
        let note = named_note("Summarize my Gmail emails and send them to Telegram", &mail_plugins()).unwrap();
        assert!(note.contains("plugin `gmail-api`"), "{note}");
        let outlook = named_note("Check my Outlook inbox", &mail_plugins()).unwrap();
        assert!(outlook.contains("plugin `microsoft-graph`"), "{outlook}");
        assert_eq!(named_note(OWNER_JOB, &mail_plugins()), None);
    }

    #[test]
    fn email_as_where_something_goes_is_not_reading_it() {
        for job in [
            "Summarize the news and send it to my email every morning",
            "Email me a summary of the weather",
            "Kirim laporan harian lewat email",
            "Send the invoice by email to each customer",
            "Email the report to the team",
        ] {
            assert!(choices_to_ask(job, &mail_plugins(), &[]).is_empty(), "{job}");
        }
    }

    #[test]
    fn email_as_a_field_or_a_channel_of_the_data_is_not_a_mailbox() {
        for job in [
            "Check the export of transactions that holds customer emails and phone numbers every month",
            "Cek total Email + WA harus sama dengan total CRM",
            "Baca export transaksi mentah yang isinya email dan nomor HP pelanggan",
        ] {
            assert!(choices_to_ask(job, &mail_plugins(), &[]).is_empty(), "{job}");
        }
        // A mailbox to work through still is one.
        assert_eq!(choices_to_ask("Check my email every morning and summarize it", &mail_plugins(), &[]).len(), 1);
    }

    /// Item 375's uc07 and uc09: "Email goes to owner@x" and "do not email the workbook" send, they do not read.
    #[test]
    fn an_email_the_job_sends_or_names_as_a_recipient_is_not_a_mailbox_to_read() {
        for job in [
            "Report only changes compared with the last run. Email goes to owner@gadgetgarasi.example.test. In real runs fetch the URLs in the CSV.",
            "If any of checks 1 to 5 fails, do not email the workbook to the CFO automatically: ask me to approve it first.",
        ] {
            assert!(choices_to_ask(job, &mail_plugins(), &[]).is_empty(), "{job}");
        }
    }

    #[test]
    fn one_plugin_that_fits_is_not_a_choice() {
        let one: Vec<PluginFacts> = mail_plugins()
            .into_iter()
            .filter(|plugin| plugin.name == "gmail-api" || plugin.name == "telegram-bot")
            .collect();
        assert!(choices_to_ask(OWNER_JOB, &one, &[]).is_empty());
        assert!(choices_to_ask(OWNER_JOB, &[], &[]).is_empty());
    }

    #[test]
    fn a_plugin_the_agent_already_uses_settles_the_topic() {
        assert!(choices_to_ask(OWNER_JOB, &mail_plugins(), &["gmail-api".to_owned()]).is_empty());
        assert_eq!(choices_to_ask(OWNER_JOB, &mail_plugins(), &["telegram-bot".to_owned()]).len(), 1);
    }

    #[test]
    fn the_rule_is_not_only_about_email() {
        let choices = choices_to_ask("Check my calendar every morning and list today's meetings", &mail_plugins(), &[]);
        assert_eq!(choices.len(), 1);
        assert_eq!(names(&choices[0].providers), ["microsoft-graph", "google-calendar"]);
        assert!(choices_to_ask("Check my Google Calendar every morning", &mail_plugins(), &[]).is_empty());
    }

    #[test]
    fn the_question_lists_the_catalogs_options_in_the_persons_language() {
        let choices = choices_to_ask(OWNER_JOB, &mail_plugins(), &[]);
        let english = fallback_question(&choices, &[], Language::English).unwrap();
        assert!(english.starts_with("Which email account should the agent read from?"), "{english}");
        assert!(english.contains("Gmail, Outlook or Microsoft 365"), "{english}");
        assert!(english.contains("another provider over IMAP"), "{english}");
        assert!(!english.contains("SMTP"), "{english}");
        let indonesian = fallback_question(&choices, &[], Language::Indonesian).unwrap();
        assert!(indonesian.starts_with("Email-nya dibaca dari akun mana?"), "{indonesian}");
        assert!(indonesian.contains("Gmail, Outlook atau Microsoft 365, penyedia lain lewat IMAP"), "{indonesian}");
        assert!(!english.contains('\u{2192}') && !indonesian.contains('\u{2192}'));
    }

    #[test]
    fn the_app_asks_only_when_the_builder_did_not_name_the_options() {
        let choices = choices_to_ask(OWNER_JOB, &mail_plugins(), &[]);
        let asked = vec!["Mau pakai Gmail atau Outlook?".to_owned()];
        assert_eq!(fallback_question(&choices, &asked, Language::Indonesian), None);
        let vague = vec!["Which email account?".to_owned()];
        assert!(fallback_question(&choices, &vague, Language::English).is_some());
        assert_eq!(fallback_question(&[], &[], Language::English), None);
    }

    #[test]
    fn the_request_note_lists_options_and_says_not_to_pick() {
        let note = request_note(&choices_to_ask(OWNER_JOB, &mail_plugins(), &[])).unwrap();
        assert!(note.contains("- Gmail (plugin `gmail-api`)"), "{note}");
        assert!(note.contains("(plugin `email`)") && note.contains("(plugin `microsoft-graph`)"), "{note}");
        assert!(note.contains("Do not pick one"), "{note}");
        assert_eq!(request_note(&[]), None);
    }

    #[test]
    fn an_answer_picks_the_provider_it_names() {
        let choices = choices_to_ask(OWNER_JOB, &mail_plugins(), &[]);
        let asked: Vec<&Choice> = choices.iter().collect();
        for (answer, plugin) in [
            ("Gmail", "gmail-api"),
            ("pakai outlook aja", "microsoft-graph"),
            ("Microsoft 365", "microsoft-graph"),
            ("IMAP", "email"),
            ("penyedia lain", "email"),
        ] {
            let picked = selected_by(answer, &asked);
            assert_eq!(picked.len(), 1, "{answer}");
            assert_eq!(picked[0].provider.plugin, plugin, "{answer}");
        }
        assert!(selected_by("bebas", &asked).is_empty());
        assert!(selected_by("Gmail atau Outlook", &asked).is_empty());
    }

    #[test]
    fn the_choice_is_kept_as_brief_text_and_read_back() {
        let choices = choices_to_ask(OWNER_JOB, &mail_plugins(), &[]);
        let selection = selected_by("Gmail", &choices.iter().collect::<Vec<_>>()).remove(0);
        let text = brief_text(&selection);
        assert_eq!(text, "email: Gmail (plugin `gmail-api`)");
        assert_eq!(chosen_plugins(&text), ["gmail-api"]);
        assert!(selection_note(&[selection]).unwrap().contains("use no other plugin"));
    }

    #[test]
    fn a_change_that_reads_email_asks_once() {
        let asked = revision_question("Also read my emails every hour", &mail_plugins(), &[], &[], Language::English);
        assert!(asked.is_some_and(|question| question.starts_with("Which email account")));
        let earlier = vec!["Which email account? Options: Gmail, Outlook, IMAP".to_owned()];
        assert_eq!(
            revision_question("Also read my emails every hour", &mail_plugins(), &[], &earlier, Language::English),
            None
        );
        assert_eq!(revision_question("Make it shorter", &mail_plugins(), &[], &[], Language::English), None);
    }
}
