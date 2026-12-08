//! The agent's brief: what the person asked for, kept per agent and sent with every change.
//!
//! A chat revision used to see only the agent's workflow document and the last message, so
//! whatever the document did not spell out (run every day at 10:00, ten businesses, a greeting
//! that differs each day, the language) was lost one revision at a time. The brief is a short
//! list of those standing requirements:
//!
//! - It is made when the agent is built: the language and the schedule come from the person's
//!   words (the app reads them), the rest from the model's `Brief:` lines after the document.
//! - Every change request carries it ([`Brief::prompt_note`]) next to the original request.
//! - It changes only when the person deliberately changes a part: the model then ends its
//!   reply with `Brief changes:` ([`parse_changes`]), or the message names another language
//!   ([`explicit_language`]). Each change is told in the reply ([`Brief::apply`]), so a
//!   requirement never disappears quietly.
//!
//! The brief lives in the agent's settings (removed with the agent); a damaged record counts as
//! none. An agent built before this existed gets a brief read from its original request.

use serde::{Deserialize, Serialize};

use super::language::{self, Language};
use crate::error::AppResult;
use crate::storage::Database;

/// Agent setting key of the saved brief.
pub(super) const SETTING_KEY: &str = "builder_brief";

/// Prefix of the line opening the brief of a build reply.
const BRIEF_PREFIX: &str = "Brief:";

/// Prefix of the line opening the brief changes of a revision reply.
const CHANGES_PREFIX: &str = "Brief changes:";

/// The parts a brief holds, in the order they are listed.
const KEYS: [&str; 6] = ["schedule", "amount", "style", "source", "channel", "provider"];

/// The key for anything else the person asked that must stay true.
const OTHER_KEY: &str = "other";

/// Most parts a brief keeps, and the longest text of one: a brief is a few lines, not a second chat.
const MAX_ITEMS: usize = 10;
const MAX_ITEM_CHARS: usize = 240;

/// Words after a key that say "take this part out of the brief".
const REMOVE_WORDS: [&str; 4] = ["remove", "(remove)", "hapus", "(hapus)"];

/// One standing requirement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct BriefItem {
    pub key: String,
    pub text: String,
}

/// What the person asked for, that every change keeps true.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Brief {
    /// [`Language::code`] of the language the agent speaks; empty while unknown.
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub items: Vec<BriefItem>,
}

/// One change to a brief: a part set to a text, or taken out (`text` is `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BriefChange {
    pub key: String,
    pub text: Option<String>,
}

impl Brief {
    /// The language the agent speaks, [`Language::Unknown`] until one is known.
    pub(super) fn language(&self) -> Language {
        Language::from_code(&self.language)
    }

    #[cfg(test)]
    fn item(&self, key: &str) -> Option<&str> {
        self.items.iter().find(|item| item.key == key).map(|item| item.text.as_str())
    }

    /// A brief for a new agent: the language and the schedule from the person's own words
    /// (the app's reading wins over the model's), the other parts from the model's lines.
    pub(super) fn for_new_agent(
        description: &str,
        language: Language,
        schedule: Option<&str>,
        model_lines: &[BriefChange],
    ) -> Self {
        let mut brief = Brief { language: language.code().to_owned(), items: Vec::new() };
        // The model's lines first, so the app's schedule replaces a guessed one.
        for change in model_lines {
            brief.set(&change.key, change.text.as_deref());
        }
        if let Some(schedule) = schedule {
            brief.set("schedule", Some(schedule));
        }
        // Keep a build that never came with `Brief:` lines honest about what it knows.
        if brief.items.is_empty() && language == Language::Unknown {
            brief.language = language::detect(description).code().to_owned();
        }
        brief
    }

    /// The brief of an agent that was built before briefs existed, read from its original request.
    pub(super) fn from_request(description: &str, schedule: Option<&str>) -> Self {
        Self::for_new_agent(description, language::detect(description), schedule, &[])
    }

    /// Sets (`Some`) or takes out (`None`) one part; returns whether the brief changed.
    /// Keys the brief does not know are kept under `other`, with their name in front.
    pub(super) fn set(&mut self, key: &str, text: Option<&str>) -> bool {
        let key = key.trim().to_lowercase();
        let text = text.map(|text| text.trim()).filter(|text| !text.is_empty()).map(clip);
        if key == "language" {
            let language = text.as_deref().map(language_named).unwrap_or(Language::Unknown);
            let code = language.code().to_owned();
            if text.is_some() && language == Language::Unknown || self.language == code {
                return false;
            }
            self.language = code;
            return true;
        }
        let (key, text) = if KEYS.contains(&key.as_str()) || key == OTHER_KEY {
            (key, text)
        } else {
            (OTHER_KEY.to_owned(), text.map(|text| clip(&format!("{key}: {text}"))))
        };
        let existing = self.items.iter().position(|item| item.key == key);
        match (text, existing) {
            (None, Some(index)) => {
                self.items.remove(index);
                true
            }
            (None, None) => false,
            (Some(text), Some(index)) => {
                let current = &mut self.items[index].text;
                if *current == text || (key == OTHER_KEY && current.contains(&text)) {
                    return false;
                }
                *current = if key == OTHER_KEY { clip(&format!("{current}; {text}")) } else { text };
                true
            }
            (Some(text), None) if self.items.len() < MAX_ITEMS => {
                self.items.push(BriefItem { key, text });
                true
            }
            (Some(_), None) => false,
        }
    }

    /// Applies the model's changes; returns the sentence telling the person what was saved
    /// (empty when nothing changed), in `language`.
    pub(super) fn apply(&mut self, changes: &[BriefChange], language: Language) -> String {
        let mut told = Vec::new();
        for change in changes {
            if self.set(&change.key, change.text.as_deref()) {
                told.push(describe_change(change, language));
            }
        }
        if told.is_empty() {
            return String::new();
        }
        let heading = match language {
            Language::Indonesian => "Syarat agent diperbarui",
            Language::English | Language::Unknown => "Agent requirements updated",
        };
        format!("{heading}: {}.", told.join("; "))
    }

    /// The block that goes into every change request: the original request and the brief, with
    /// the rule for changing it. `None` when there is nothing to say.
    pub(super) fn prompt_note(&self, original_request: &str, can_change: bool) -> Option<String> {
        let original_request = original_request.trim();
        if original_request.is_empty() && self.items.is_empty() && self.language().name().is_none() {
            return None;
        }
        let mut lines = Vec::new();
        if let Some(name) = self.language().name() {
            lines.push(format!("- language: {name}"));
        }
        lines.extend(self.items.iter().map(|item| format!("- {}: {}", item.key, item.text)));
        let list = if lines.is_empty() { "(none saved)".to_owned() } else { lines.join("\n") };
        let rule = if can_change {
            format!(
                "Change a requirement only when the person's message clearly changes it. Then end your reply, after \
                 the closing ```yaml fence, with `{CHANGES_PREFIX}` and one line per change, `- key: new text` (or \
                 `- key: remove`); keys: {keys}, {OTHER_KEY}. Never drop or weaken a requirement for any other reason.",
                keys = KEYS.join(", ")
            )
        } else {
            "Never drop or weaken a requirement.".to_owned()
        };
        Some(format!(
            "What the person asked for when the agent was built (their words, then the standing requirements). \
             The agent must keep every one of them true, in its steps and in the prompts of its model steps, \
             whatever the change below is about:\n<<<\n{original_request}\n>>>\n{list}\n\n{rule}"
        ))
    }
}

/// `changes` without the removals the message did not ask for. A retest saw one revision turn
/// take out the amount, the style, the data source and the rest of the brief together, because
/// the model listed them as "removed" while the person only asked to add a country. A part of the
/// brief goes only when the message says something should go; setting a part to a new text is a
/// change the model chose to make and tell, and stays.
pub(super) fn deliberate_changes(changes: Vec<BriefChange>, instruction: &str) -> Vec<BriefChange> {
    let asked = super::keep::asks_to_remove(instruction);
    changes
        .into_iter()
        .filter(|change| {
            let keeps = change.text.is_some() || asked;
            if !keeps {
                log::info!("the brief part `{}` was not removed: the message did not ask for it", change.key);
            }
            keeps
        })
        .collect()
}

/// `changes` with the clauses that say a step the change did not touch was removed, renamed or added left out.
///
/// The model writes the requirements it changed as one line (`removed the orphan `check` step; style = short`). Round 18
/// told a person that a step was removed while it was still in the document, untouched. A clause (the parts of the
/// line between `;`) that names a step of the new document by its id, when none of the steps it names changed, says
/// something the document does not show: it is left out, so the reply and the saved brief only keep what happened.
pub(super) fn without_untrue_step_claims(
    changes: Vec<BriefChange>,
    document_ids: &[String],
    changed_ids: &[String],
) -> Vec<BriefChange> {
    changes
        .into_iter()
        .filter_map(|change| {
            let Some(text) = change.text.as_deref() else { return Some(change) };
            let kept: Vec<&str> = text
                .split(';')
                .filter(|clause| {
                    let named: Vec<&String> = document_ids
                        .iter()
                        .filter(|id| {
                            id.contains('_')
                                && clause
                                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                                    .any(|word| word == id.as_str())
                        })
                        .collect();
                    let untrue = !named.is_empty() && named.iter().all(|id| !changed_ids.contains(id));
                    if untrue {
                        log::info!("a claim about the untouched step(s) {named:?} was left out of the brief: {clause}");
                    }
                    !untrue
                })
                .collect();
            if kept.len() == text.split(';').count() {
                return Some(change);
            }
            let rest = kept.join(";").trim().to_owned();
            (!rest.is_empty()).then_some(BriefChange { key: change.key, text: Some(rest) })
        })
        .collect()
}

/// The language a text names ("English", "bahasa indonesia", "id"); unknown otherwise.
fn language_named(text: &str) -> Language {
    let lowered = text.trim().to_lowercase();
    if lowered == "id" || lowered.contains("indonesia") {
        Language::Indonesian
    } else if lowered == "en" || lowered.contains("english") || lowered.contains("inggris") {
        Language::English
    } else {
        Language::Unknown
    }
}

fn clip(text: &str) -> String {
    text.chars().take(MAX_ITEM_CHARS).collect()
}

fn label(key: &str, language: Language) -> &'static str {
    match (key, language) {
        ("schedule", Language::Indonesian) => "jadwal",
        ("schedule", _) => "schedule",
        ("amount", Language::Indonesian) => "jumlah",
        ("amount", _) => "amount",
        ("style", Language::Indonesian) => "gaya",
        ("style", _) => "style",
        ("source", Language::Indonesian) => "sumber data",
        ("source", _) => "data source",
        ("channel", Language::Indonesian) => "kanal kirim",
        ("channel", _) => "send channel",
        ("provider", Language::Indonesian) => "akun yang dibaca",
        ("provider", _) => "account read from",
        ("language", Language::Indonesian) => "bahasa",
        ("language", _) => "language",
        (_, Language::Indonesian) => "lainnya",
        _ => "other",
    }
}

fn describe_change(change: &BriefChange, language: Language) -> String {
    let label = label(&change.key.trim().to_lowercase(), language);
    match (&change.text, language) {
        // "other" is the app's own bucket, not a word of the person's: the text alone says it.
        (Some(text), _) if label == "other" || label == "lainnya" => text.clone(),
        (None, Language::Indonesian) if label == "lainnya" => "satu syarat lain dihapus".to_owned(),
        (None, _) if label == "other" => "another requirement removed".to_owned(),
        (Some(text), _) => format!("{label} = {text}"),
        (None, Language::Indonesian) => format!("{label} dihapus"),
        (None, _) => format!("{label} removed"),
    }
}

/// The lines under `header` in the text after the workflow document: `- key: text`.
fn parse_lines(text: &str, header: &str) -> Vec<BriefChange> {
    let mut changes = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        let line = line.trim().trim_matches(|character| character == '*' || character == '_').trim();
        if let Some(rest) = strip_prefix_ignore_case(line, header) {
            in_block = true;
            if !rest.trim().is_empty() {
                changes.extend(parse_line(rest));
            }
            continue;
        }
        if !in_block {
            continue;
        }
        // Another header ("Questions:" or a fence) ends the block.
        if line.starts_with("```") || strip_prefix_ignore_case(line, "Questions:").is_some() {
            break;
        }
        changes.extend(parse_line(line));
    }
    changes
}

fn parse_line(line: &str) -> Option<BriefChange> {
    let line = line.trim().trim_start_matches(['-', '*', '•']).trim();
    let (key, text) = line.split_once(':')?;
    let key = key.trim().trim_matches(|character| character == '`' || character == '*').to_lowercase();
    let text = text.trim().trim_matches('`').trim();
    let is_placeholder = text.starts_with('<') && text.ends_with('>');
    if key.is_empty() || key.contains(' ') || is_placeholder {
        return None;
    }
    let removes = REMOVE_WORDS.contains(&text.to_lowercase().as_str());
    Some(BriefChange { key, text: if removes || text.is_empty() { None } else { Some(text.to_owned()) } })
}

fn strip_prefix_ignore_case<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let head = line.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &line[prefix.len()..])
}

/// What follows the last closing fence of a reply: where the brief lines are written, after
/// the workflow document, so the opening sentences and questions are read as before.
fn after_document(reply: &str) -> &str {
    match reply.rfind("```") {
        Some(index) => &reply[index + 3..],
        None => "",
    }
}

/// The brief lines of a build reply (`Brief:`), `- key: text` each.
pub(super) fn parse_build_lines(reply: &str) -> Vec<BriefChange> {
    parse_lines(after_document(reply), BRIEF_PREFIX).into_iter().filter(|change| change.text.is_some()).collect()
}

/// The brief changes of a revision reply (`Brief changes:`).
pub(super) fn parse_changes(reply: &str) -> Vec<BriefChange> {
    parse_lines(after_document(reply), CHANGES_PREFIX)
}

/// The language a chat message asks for by name ("translate it to English", "pakai bahasa
/// Indonesia"); `None` when it does not. Only this changes an agent's language.
///
/// @example `explicit_language("tolong ganti ke bahasa inggris") == Some(Language::English)`
/// @example `explicit_language("also add the phone number") == None`
pub(super) fn explicit_language(instruction: &str) -> Option<Language> {
    let lowered = instruction.to_lowercase();
    let mentions = |phrases: &[&str]| phrases.iter().any(|phrase| lowered.contains(phrase));
    let english = mentions(&["bahasa inggris", "in english", "to english", "into english", "ke english", "inggris"]);
    let indonesian =
        mentions(&["bahasa indonesia", "in indonesian", "to indonesian", "into indonesian", "ke indonesia"]);
    match (english, indonesian) {
        (true, false) => Some(Language::English),
        (false, true) => Some(Language::Indonesian),
        _ => None,
    }
}

/// The brief of `agent_id`: the saved one, or one read from `description` for an agent built
/// before briefs existed. A damaged record is logged and counts as missing.
///
/// # Errors
/// Storage errors.
pub(super) fn load(db: &Database, agent_id: &str, description: &str, schedule: Option<&str>) -> AppResult<Brief> {
    if let Some(value) = db.get_agent_setting(agent_id, SETTING_KEY)? {
        match serde_json::from_value::<Brief>(value) {
            Ok(brief) => return Ok(brief),
            Err(error) => log::warn!("the saved brief of agent {agent_id} is damaged: {error}"),
        }
    }
    Ok(Brief::from_request(description, schedule))
}

/// Saves the brief of `agent_id`.
///
/// # Errors
/// Storage errors.
pub(super) fn save(db: &Database, agent_id: &str, brief: &Brief) -> AppResult<()> {
    db.set_agent_setting(agent_id, SETTING_KEY, &serde_json::to_value(brief)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(key: &str, text: Option<&str>) -> BriefChange {
        BriefChange { key: key.into(), text: text.map(str::to_owned) }
    }

    #[test]
    fn build_lines_after_the_document_become_parts_of_the_brief() {
        let reply = "Siap.\nAgent name: Sapaan Bisnis\n```yaml\ngraph:\n  nodes: []\n```\nBrief:\n- schedule: \
                     setiap hari pukul 10:00\n- amount: 10 bisnis di Bandar Lampung\n- style: <short>\n- style: \
                     lembut dan hangat, beda tiap hari\n";
        let lines = parse_build_lines(reply);
        assert_eq!(lines.len(), 3, "{lines:?}");
        let brief = Brief::for_new_agent("x", Language::Indonesian, None, &lines);
        assert_eq!(brief.item("amount"), Some("10 bisnis di Bandar Lampung"));
        assert_eq!(brief.item("style"), Some("lembut dan hangat, beda tiap hari"));
        assert_eq!(brief.language(), Language::Indonesian);
    }

    #[test]
    fn the_apps_schedule_replaces_a_guessed_one() {
        let guessed = [change("schedule", Some("setiap jam"))];
        let brief = Brief::for_new_agent("x", Language::Indonesian, Some("setiap hari pukul 10:00"), &guessed);
        assert_eq!(brief.item("schedule"), Some("setiap hari pukul 10:00"));
    }

    #[test]
    fn a_change_is_told_and_nothing_else_moves() {
        let mut brief = Brief::for_new_agent("x", Language::English, Some("every day at 10:00"), &[]);
        brief.set("amount", Some("10 businesses"));
        let said = brief.apply(&[change("amount", Some("20 businesses")), change("style", None)], Language::English);
        assert_eq!(said, "Agent requirements updated: amount = 20 businesses.");
        assert_eq!(brief.item("schedule"), Some("every day at 10:00"));
        assert_eq!(brief.apply(&[change("amount", Some("20 businesses"))], Language::English), "");
        let removed = brief.apply(&[change("amount", None)], Language::Indonesian);
        assert_eq!(removed, "Syarat agent diperbarui: jumlah dihapus.");
    }

    #[test]
    fn unknown_keys_are_kept_under_other_and_the_brief_stays_small() {
        let mut brief = Brief::default();
        assert!(brief.set("tone", Some("warm")));
        assert_eq!(brief.item("other"), Some("tone: warm"));
        for index in 0..20 {
            brief.set("other", Some(&format!("rule {index}")));
        }
        assert!(brief.items.len() <= MAX_ITEMS);
        assert!(brief.item("other").is_some_and(|text| text.chars().count() <= MAX_ITEM_CHARS));
    }

    #[test]
    fn a_language_line_sets_the_language_and_a_bad_one_changes_nothing() {
        let mut brief = Brief::default();
        assert!(brief.set("language", Some("English")));
        assert_eq!(brief.language(), Language::English);
        assert!(!brief.set("language", Some("Klingon")));
        assert_eq!(brief.language(), Language::English);
    }

    #[test]
    fn revision_changes_are_read_after_the_document() {
        let reply = "Done.\n```yaml\ngraph: {}\n```\nBrief changes:\n- amount: 20 bisnis\n- style: remove\n";
        let changes = parse_changes(reply);
        assert_eq!(changes, vec![change("amount", Some("20 bisnis")), change("style", None)]);
        assert!(parse_changes("Done.\n```yaml\ngraph: {}\n```\n").is_empty());
    }

    #[test]
    fn a_part_of_the_brief_goes_only_when_the_message_says_so() {
        let all_gone =
            vec![change("amount", None), change("style", None), change("other", None), change("style", Some("short"))];
        let kept = deliberate_changes(all_gone.clone(), "Add Vietnam to the countries and move the schedule to 9");
        assert_eq!(kept, vec![change("style", Some("short"))]);
        assert_eq!(deliberate_changes(all_gone.clone(), "remove the style rule").len(), 4);
        assert_eq!(deliberate_changes(all_gone, "hapus aturan gaya").len(), 4);
    }

    #[test]
    fn only_a_named_language_counts_as_a_request_to_switch() {
        assert_eq!(explicit_language("tolong ganti ke bahasa inggris"), Some(Language::English));
        assert_eq!(explicit_language("Translate the greeting to English"), Some(Language::English));
        assert_eq!(explicit_language("pakai bahasa Indonesia ya"), Some(Language::Indonesian));
        assert_eq!(explicit_language("add the phone number to the result"), None);
        assert_eq!(explicit_language("tambahkan nomor telepon bisnis"), None);
    }

    #[test]
    fn the_note_carries_the_request_the_parts_and_the_rule() {
        let mut brief = Brief::for_new_agent("x", Language::Indonesian, Some("setiap hari pukul 10:00"), &[]);
        brief.set("amount", Some("10 bisnis"));
        let note = brief.prompt_note("Setiap jam 10 pagi scrape 10 bisnis", true).unwrap();
        assert!(note.contains("Setiap jam 10 pagi scrape 10 bisnis"), "{note}");
        assert!(note.contains("- language: Indonesian"), "{note}");
        assert!(note.contains("- schedule: setiap hari pukul 10:00"), "{note}");
        assert!(note.contains("Brief changes:"), "{note}");
        let without_rule = brief.prompt_note("x", false).unwrap();
        assert!(!without_rule.contains("Brief changes:"), "{without_rule}");
    }

    #[test]
    fn the_apps_other_bucket_is_not_shown_to_the_person_as_a_field_name() {
        let mut brief = Brief::default();
        let change = |key: &str, text: &str| BriefChange { key: key.into(), text: Some(text.into()) };
        let said =
            brief.apply(&[change("other", "added an approval step"), change("style", "short")], Language::English);
        assert_eq!(said, "Agent requirements updated: added an approval step; style = short.");
        let mut indonesian = Brief::default();
        let said = indonesian.apply(&[change("other", "ada langkah persetujuan")], Language::Indonesian);
        assert_eq!(said, "Syarat agent diperbarui: ada langkah persetujuan.");
    }

    #[test]
    fn a_clause_about_a_step_the_change_did_not_touch_is_left_out_of_the_brief() {
        // Round 18's p2, turn 4: "removed ... fill_deck_deck_check" while that step stayed as it was.
        let ids: Vec<String> =
            ["fill_deck", "fill_deck_deck_check", "check_no_pii_numbers", "write_narrative"].map(String::from).to_vec();
        let changed: Vec<String> = vec!["check_no_pii_numbers".into(), "write_narrative".into()];
        let line = change(
            "other",
            Some("renamed check_no_pii to check_no_pii_numbers for clarity; removed orphaned fill_deck_deck_check rule-check node; no semicolons"),
        );

        let kept = without_untrue_step_claims(vec![line], &ids, &changed);

        assert_eq!(kept.len(), 1);
        let text = kept[0].text.as_deref().unwrap();
        assert!(!text.contains("fill_deck_deck_check"), "{text}");
        assert!(
            text.contains("renamed check_no_pii to check_no_pii_numbers") && text.contains("no semicolons"),
            "{text}"
        );
        // A line that is only such a claim goes whole, and a removal of a requirement is not touched.
        let only = change("other", Some("removed fill_deck_deck_check"));
        assert!(without_untrue_step_claims(vec![only], &ids, &changed).is_empty());
        let removal = BriefChange { key: "style".into(), text: None };
        assert_eq!(without_untrue_step_claims(vec![removal], &ids, &changed).len(), 1);
    }
}
