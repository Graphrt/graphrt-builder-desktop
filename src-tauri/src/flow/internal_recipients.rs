//! The recipients the person says belong to their own team (Settings › Runner › Internal
//! recipients): a message that reaches only them needs no approval before it. A message to anyone
//! else still does.
//!
//! The list is the person's own setting, never part of a workflow document, so a draft written by
//! the builder model (or text injected into one) cannot make a customer "internal". It is published
//! for the whole app, like the MCP servers. It changes only the approval check
//! ([`super::approval`]): such a step still sends, so a trial run still leaves it out.
//!
//! Entries: a team email domain (`acme.com`, never a public mail service), one email address, a chat
//! channel (`#finance`, or a Slack id), a phone number (`+62812…`) or a Telegram chat id. A step is
//! inside only when every one of its recipients is written out in the step and listed; a recipient
//! taken from an input, a file or an earlier step is unknown, so it asks first.

use std::sync::{Arc, RwLock};

use serde_json::{Map, Value as Json};

/// Email steps and the fields that name who gets the message.
const EMAIL_KINDS: &[&str] = &[
    "gmail-api.send_message",
    "email.send_email",
    "microsoft-graph.send_mail",
    "resend.send_email",
    "sendgrid.send_mail",
];
const EMAIL_FIELDS: &[&str] = &["to", "cc", "bcc"];
/// Chat steps and the field with their one destination.
const CHAT_KINDS: &[(&str, &str)] = &[
    ("slack.post_message", "channel"),
    ("whatsapp-api.send_text", "to"),
    ("whatsapp-api.send_template", "to"),
    ("whatsapp-api.send_media", "to"),
    ("telegram-bot.send_message", "chat_id"),
    ("telegram-bot.send_photo", "chat_id"),
    ("telegram-bot.send_document", "chat_id"),
];
/// Mail services anyone can sign up to: their domain says nothing about a team.
const PUBLIC_MAIL_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "icloud.com",
    "me.com",
    "aol.com",
    "proton.me",
    "protonmail.com",
    "mail.com",
    "msn.com",
    "ymail.com",
    "rocketmail.com",
    "zoho.com",
];
/// Public services with one domain per country (`yahoo.co.id`).
const PUBLIC_MAIL_NAMES: &[&str] = &["yahoo", "hotmail", "outlook", "live", "gmx", "yandex"];

static ACTIVE: RwLock<Option<Arc<InternalRecipients>>> = RwLock::new(None);

/// Normalized entries: domains as `@acme.com`, addresses and channels in lower case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InternalRecipients {
    entries: Vec<String>,
}

impl InternalRecipients {
    /// The entries, normalized and without duplicates; empty ones are left out.
    ///
    /// # Errors
    /// A plain sentence naming the first entry that is not a recipient or would cover strangers.
    pub fn parse<I, S>(entries: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut normalized: Vec<String> = Vec::new();
        for entry in entries {
            let entry = entry.as_ref().trim();
            if entry.is_empty() {
                continue;
            }
            let entry = normalize(entry)?;
            if !normalized.contains(&entry) {
                normalized.push(entry);
            }
        }
        Ok(Self { entries: normalized })
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether this step reaches only listed recipients (see the module docs).
    pub fn stays_inside(&self, kind: &str, config: &Map<String, Json>) -> bool {
        if EMAIL_KINDS.contains(&kind) {
            return config.contains_key("to") && self.every_address_listed(config);
        }
        CHAT_KINDS.iter().find(|(chat_kind, _)| *chat_kind == kind).is_some_and(|(_, field)| {
            let destination = match config.get(*field) {
                Some(Json::String(text)) => text.trim().to_owned(),
                Some(Json::Number(number)) => number.to_string(),
                _ => return false,
            };
            // A domain or an address in the list is for email only.
            normalize(&destination).is_ok_and(|entry| !entry.contains('@') && self.lists(&entry))
        })
    }

    fn every_address_listed(&self, config: &Map<String, Json>) -> bool {
        let mut count = 0;
        for value in EMAIL_FIELDS.iter().filter_map(|field| config.get(*field)) {
            let Some(addresses) = addresses_of(value) else { return false };
            if !addresses.iter().all(|address| self.lists_address(address)) {
                return false;
            }
            count += addresses.len();
        }
        count > 0
    }

    fn lists_address(&self, address: &str) -> bool {
        let address = address.to_lowercase();
        let Some((local, domain)) = address.split_once('@') else { return false };
        let plain = !local.is_empty()
            && is_domain(domain)
            && !address.contains(|character: char| character.is_whitespace() || "<>\"{}#".contains(character));
        plain && (self.lists(&address) || self.lists(&format!("@{domain}")))
    }

    fn lists(&self, entry: &str) -> bool {
        self.entries.iter().any(|listed| listed == entry)
    }
}

/// The addresses of a `to` / `cc` / `bcc` value: a text (comma or semicolon separated) or a list of
/// texts. `None` for any other shape, such as a reference to an earlier step's output.
fn addresses_of(value: &Json) -> Option<Vec<&str>> {
    let texts: Vec<&str> = match value {
        Json::String(text) => vec![text.as_str()],
        Json::Array(items) => items.iter().map(Json::as_str).collect::<Option<_>>()?,
        _ => return None,
    };
    Some(texts.iter().flat_map(|text| text.split([',', ';'])).map(str::trim).filter(|part| !part.is_empty()).collect())
}

fn normalize(entry: &str) -> Result<String, String> {
    let lowered = entry.trim().to_lowercase();
    if let Some(channel) = lowered.strip_prefix('#') {
        return if !channel.is_empty() && channel.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
            Ok(lowered)
        } else {
            Err(format!("{entry} is not a channel name"))
        };
    }
    if let Some(domain) = lowered.strip_prefix('@') {
        return team_domain(domain, entry);
    }
    if let Some((local, domain)) = lowered.split_once('@') {
        return if !local.is_empty() && is_domain(domain) && !local.contains(char::is_whitespace) {
            Ok(lowered)
        } else {
            Err(format!("{entry} is not an email address"))
        };
    }
    if let Some(number) = lowered.strip_prefix('+') {
        let digits: String = number.chars().filter(|c| !" -()".contains(*c)).collect();
        return if (8..=15).contains(&digits.len()) && digits.chars().all(|c| c.is_ascii_digit()) {
            Ok(format!("+{digits}"))
        } else {
            Err(format!("{entry} is not a phone number"))
        };
    }
    if is_telegram_id(&lowered) || is_slack_id(entry.trim()) {
        return Ok(lowered);
    }
    if is_domain(&lowered) {
        return team_domain(&lowered, entry);
    }
    Err(format!("{entry} is not an email domain, an email address, a #channel or a phone number"))
}

fn team_domain(domain: &str, entry: &str) -> Result<String, String> {
    if !is_domain(domain) {
        return Err(format!("{entry} is not an email domain"));
    }
    let name = domain.split('.').next().unwrap_or_default();
    if PUBLIC_MAIL_DOMAINS.contains(&domain) || PUBLIC_MAIL_NAMES.contains(&name) {
        return Err(format!("{domain} is a public mail service anyone can use: write the whole address instead"));
    }
    Ok(format!("@{domain}"))
}

fn is_domain(text: &str) -> bool {
    let labels: Vec<&str> = text.split('.').collect();
    labels.len() > 1
        && labels.iter().all(|label| !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-'))
        && labels.last().is_some_and(|top| top.chars().any(char::is_alphabetic))
}

fn is_telegram_id(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    digits.len() >= 5 && digits.chars().all(|c| c.is_ascii_digit())
}

/// A Slack channel, group or user id as Slack writes it (`C024BE91L`).
fn is_slack_id(text: &str) -> bool {
    text.len() >= 9
        && text.starts_with(['C', 'G', 'D', 'U'])
        && text.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// The list published for the whole app; empty until the settings are read.
pub fn current() -> Arc<InternalRecipients> {
    let active = match ACTIVE.read() {
        Ok(active) => active.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    active.unwrap_or_default()
}

/// Publishes the person's list (at start-up and whenever the setting changes).
pub fn publish(recipients: InternalRecipients) {
    let recipients = Some(Arc::new(recipients));
    match ACTIVE.write() {
        Ok(mut active) => *active = recipients,
        Err(poisoned) => *poisoned.into_inner() = recipients,
    }
}

#[cfg(test)]
mod tests;
