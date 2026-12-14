//! What the reply says about the document, checked against the document.
//!
//! A retest of long chats found the builder's reply claiming what the saved document did not
//! hold: "for you to approve first" with no approval step, "removed the approval step" while it
//! was still there, "kept the approval step as requested" next to an addition (Vietnam) that
//! never reached the document. The schedule got this check in `schedule_change`; here it
//! covers approvals, added and removed steps, and names the person asked to be added.
//!
//! The facts come from the documents ([`ChangeFacts`]). A sentence of the model's reply that
//! contradicts them is dropped, and one true sentence says what is so, so the reply never
//! claims more than the document does.

use std::collections::BTreeSet;

pub(super) mod unmet;

use super::language::Language;
use crate::flow::{FlowStep, FlowSummary};

/// Words that make a sentence say "not": an approval sentence with one is not a claim that there is one.
const NEGATIONS: &[&str] = &["no", "not", "none", "never", "without", "belum", "tidak", "tanpa", "bukan"];

/// Words that name an approval step.
const APPROVAL_WORDS: &[&str] =
    &["approval", "approve", "approved", "persetujuan", "setujui", "disetujui", "menyetujui"];

/// Words that say something was added.
const ADDED_WORDS: &[&str] = &["added", "adding", "tambah", "menambah", "menambahkan", "ditambah", "ditambahkan"];

/// Words that say something was taken out.
const REMOVED_WORDS: &[&str] = &["removed", "deleted", "dropped", "dihapus", "menghapus", "dibuang"];

/// Words that mark a verb phrase's object as a step ("added a step", "menambah langkah").
const STEP_WORDS: &[&str] = &["step", "steps", "langkah"];

/// Names the document does not need to hold for them to count as added: words that start a
/// sentence or name no thing.
const NOT_A_NAME: &[&str] = &["The", "A", "An", "It", "This", "That", "Also", "Please", "Tolong", "Juga", "Dan", "And"];

/// What the saved document does, for checking the sentences about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ChangeFacts {
    approvals_before: BTreeSet<String>,
    approvals_after: BTreeSet<String>,
    steps_added: usize,
    steps_removed: usize,
    /// Names the message asked to add that the new document does not hold.
    pub(super) missing_names: Vec<String>,
    /// Whether nothing limits the agent's data to a list (no `WHERE col IN (...)`): a name the
    /// change asked to add is then in the report already when the data has it.
    already_counted: bool,
    /// What the message asked for that the new document does not do (an approval, no semicolons).
    pub(super) unmet: Vec<unmet::Unmet>,
    /// Whether the facts describe a change (a build has no before).
    is_change: bool,
    /// The files of the agent's project the change touched; `None` for an agent that is one document.
    files: Option<Vec<crate::projects::built::ChangedFile>>,
    /// The new document, to find the data references the reply names; `None` skips that check.
    document: Option<String>,
    /// The channels the catalog can send through (plugins with a message-sending operation), to find the sentences that say
    /// the agent sends through one. Empty skips that check.
    channels: Vec<super::channels::Channel>,
}

impl ChangeFacts {
    /// The facts of a new agent.
    pub(super) fn of_build(after: &FlowSummary) -> Self {
        Self { approvals_after: approvals(after), ..Self::default() }
    }

    /// The facts of a change: `before` and `after` summaries and documents, and the message.
    pub(super) fn of_change(
        before: &FlowSummary,
        after: &FlowSummary,
        before_yaml: &str,
        after_yaml: &str,
        instruction: &str,
    ) -> Self {
        let steps_before: BTreeSet<&str> = before.steps.iter().map(|step| step.id.as_str()).collect();
        let steps_after: BTreeSet<&str> = after.steps.iter().map(|step| step.id.as_str()).collect();
        Self {
            approvals_before: approvals(before),
            approvals_after: approvals(after),
            steps_added: steps_after.difference(&steps_before).count(),
            steps_removed: steps_before.difference(&steps_after).count(),
            missing_names: names_not_added(instruction, before_yaml, after_yaml),
            already_counted: super::filter_change::limits_nothing(before_yaml),
            unmet: unmet::of_change_from(instruction, Some(before_yaml), after_yaml),
            is_change: true,
            files: None,
            document: None,
            channels: super::channels::available_channels(),
        }
    }

    /// The same facts with the document the reply is about, so a data reference it names
    /// (`read_summary.data.digest`) is looked for there.
    pub(super) fn with_document(mut self, flow_yaml: &str) -> Self {
        self.document = Some(flow_yaml.to_owned());
        self
    }

    /// The same facts with the channels a sentence may say the agent sends through (a change has the app's own; a test or a
    /// replay of recorded rounds gives the catalog it checks against).
    #[cfg(test)]
    pub(super) fn with_channels(mut self, channels: Vec<super::channels::Channel>) -> Self {
        self.channels = channels;
        self
    }

    /// The same facts with the files of the project the change touched (`None`: one document).
    pub(super) fn with_files(mut self, files: Option<&[crate::projects::built::ChangedFile]>) -> Self {
        self.files = files.map(<[_]>::to_vec);
        self
    }

    fn approvals_added(&self) -> usize {
        self.approvals_after.difference(&self.approvals_before).count()
    }

    fn approvals_removed(&self) -> usize {
        self.approvals_before.difference(&self.approvals_after).count()
    }
}

/// The message that asks the model once more for names the change was to add and did not.
pub(super) fn add_request(names: &[String]) -> String {
    format!(
        "The change asks to add {names}, but the new document does not mention {them}. Add {them} where the \
         document lists or uses the others of its kind (a list, a filter, a condition, a prompt), so it really \
         changes what the agent does. Do not write a condition that is always true. Answer with the whole \
         workflow document again.",
        names = names.join(", "),
        them = if names.len() == 1 { "it" } else { "them" },
    )
}

fn approvals(summary: &FlowSummary) -> BTreeSet<String> {
    summary.steps.iter().filter(|step: &&FlowStep| step.needs_approval).map(|step| step.id.clone()).collect()
}

// ---------------------------------------------------------------------------------------
// Names the message asked to add
// ---------------------------------------------------------------------------------------

/// The names ("Vietnam") a message asks to add with "add X to ..." / "tambah X ke ..." that are
/// not in the new document, though they were not in the old one: the change did not do it.
/// Only capitalised names count: a lowercase thing to add cannot be found in a document by its word.
pub(super) fn names_not_added(instruction: &str, before_yaml: &str, after_yaml: &str) -> Vec<String> {
    let before = before_yaml.to_lowercase();
    let after = after_yaml.to_lowercase();
    requested_names(instruction)
        .into_iter()
        .filter(|name| {
            let lowered = name.to_lowercase();
            // A country is in the document by the code its column holds as well as by its name.
            let code = super::filter_change::country_code(name).map(|code| format!("'{}'", code.to_lowercase()));
            let present = |document: &str| {
                document.contains(&lowered) || code.as_ref().is_some_and(|code| document.contains(code.as_str()))
            };
            !present(&after) && !present(&before)
        })
        .collect()
}

pub(super) fn requested_names(instruction: &str) -> Vec<String> {
    let words: Vec<&str> = instruction.split_whitespace().collect();
    let mut names = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let verb = word.trim_matches(|character: char| !character.is_alphanumeric()).to_lowercase();
        if !["add", "include", "tambah", "tambahkan", "masukkan"].contains(&verb.as_str()) {
            continue;
        }
        // The phrase after the verb, up to a preposition or the end of the clause.
        let mut phrase = Vec::new();
        for next in &words[index + 1..] {
            let bare = next.trim_matches(|character: char| !character.is_alphanumeric());
            let ends_clause = next.ends_with(['.', ';', '!', '?']);
            if ["to", "into", "in", "ke", "di", "for", "untuk"].contains(&bare.to_lowercase().as_str()) {
                break;
            }
            phrase.push(*next);
            if ends_clause {
                break;
            }
        }
        for part in
            phrase.join(" ").split([',']).flat_map(|part| part.split(" and ")).flat_map(|part| part.split(" dan "))
        {
            let name = part.trim_matches(|character: char| !character.is_alphanumeric() && character != ' ').trim();
            let first = name.chars().next();
            let is_name = first.is_some_and(char::is_uppercase)
                && name.split_whitespace().count() <= 3
                && !NOT_A_NAME.contains(&name)
                && !names.iter().any(|known: &String| known == name);
            if is_name {
                names.push(name.to_owned());
            }
        }
    }
    names
}

// ---------------------------------------------------------------------------------------
// The sentences
// ---------------------------------------------------------------------------------------

/// What to do with one sentence of the model's reply.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Keep,
    /// The sentence is wrong; `Some` says what is so instead.
    Drop(Option<String>),
}

/// Whether a line is one the app reads back (questions, trust buttons, lists), not prose.
fn is_app_line(line: &str) -> bool {
    line.starts_with("Trust ") || line.starts_with("Questions:") || line.trim_start().starts_with("- ")
}

/// `explanation` with each sentence that contradicts `facts` taken out, then one true sentence
/// for each thing taken out and for each name that was asked and not added. The true sentences
/// come before the lines the app reads back, so the questions stay last.
pub(super) fn explanation_matching(explanation: &str, facts: &ChangeFacts, language: Language) -> String {
    let mut notes: Vec<String> = Vec::new();
    let mut prose: Vec<String> = Vec::new();
    let mut app_lines: Vec<String> = Vec::new();
    for line in explanation.lines() {
        if is_app_line(line) || !app_lines.is_empty() {
            app_lines.push(line.to_owned());
            continue;
        }
        let kept: String = line
            .split_inclusive(". ")
            .filter(|sentence| match verdict(sentence, facts, language) {
                Verdict::Keep => true,
                Verdict::Drop(note) => {
                    notes.extend(note);
                    false
                }
            })
            .collect();
        if !kept.trim().is_empty() {
            prose.push(kept.trim_end().to_owned());
        }
    }
    notes.extend(facts.missing_names.iter().map(|name| {
        if facts.already_counted {
            already_counted_sentence(name, language)
        } else {
            not_added_sentence(name, language)
        }
    }));
    notes.extend(facts.unmet.iter().map(|item| unmet::sentence(*item, language)));
    let mut seen = BTreeSet::new();
    notes.retain(|note| seen.insert(note.clone()));
    if notes.is_empty() && prose.join("\n") == explanation.lines().take(prose.len()).collect::<Vec<_>>().join("\n") {
        return explanation.to_owned();
    }
    let mut lines = prose;
    lines.extend(notes);
    lines.extend(app_lines);
    lines.join("\n").trim().to_owned()
}

fn verdict(sentence: &str, facts: &ChangeFacts, language: Language) -> Verdict {
    let lowered = sentence.to_lowercase();
    let words: Vec<&str> =
        lowered.split(|character: char| !character.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let has = |list: &[&str]| words.iter().any(|word| list.contains(word));
    let removal = has(REMOVED_WORDS) || has(&["without", "tanpa"]);
    if has(APPROVAL_WORDS) {
        if removal && facts.is_change && facts.approvals_removed() == 0 {
            let note = if facts.approvals_after.is_empty() { Approval::NoneExists } else { Approval::StillThere };
            return Verdict::Drop(Some(approval_note(&note, language)));
        }
        if !removal && facts.approvals_after.is_empty() && !has(NEGATIONS) {
            return Verdict::Drop(Some(approval_note(&Approval::NoneExists, language)));
        }
        if !removal
            && has(ADDED_WORDS)
            && facts.is_change
            && !facts.approvals_after.is_empty()
            && facts.approvals_added() == 0
        {
            return Verdict::Drop(Some(approval_note(&Approval::AlreadyThere, language)));
        }
    }
    if facts.is_change && has(STEP_WORDS) {
        let indonesian = language == Language::Indonesian;
        if has(REMOVED_WORDS) && facts.steps_removed == 0 {
            let note = if indonesian { "Tidak ada langkah yang dihapus." } else { "No step was removed." };
            return Verdict::Drop(Some(note.to_owned()));
        }
        if has(ADDED_WORDS) && facts.steps_added == 0 {
            let note = if indonesian {
                "Tidak ada langkah baru; langkah yang ada diubah."
            } else {
                "No new step was added; existing steps were changed."
            };
            return Verdict::Drop(Some(note.to_owned()));
        }
    }
    if let Some(note) = file_claim_note(sentence, &words, facts, language) {
        return Verdict::Drop(Some(note));
    }
    if let Some(note) = reference_claim_note(sentence, facts, language) {
        return Verdict::Drop(Some(note));
    }
    if let Some(note) = channel_claim_note(sentence, facts, language) {
        return Verdict::Drop(Some(note));
    }
    // A sentence about a name that was asked and not added: the true sentence is added once.
    if facts.missing_names.iter().any(|name| lowered.contains(&name.to_lowercase())) {
        return Verdict::Drop(None);
    }
    Verdict::Keep
}

/// Words that say a file was changed.
const CHANGED_WORDS: &[&str] = &[
    "changed",
    "updated",
    "edited",
    "rewrote",
    "rewritten",
    "modified",
    "diubah",
    "diperbarui",
    "mengubah",
    "memperbarui",
];

/// Words that name a file of a project.
const FILE_WORDS: &[&str] = &["file", "files", "berkas"];

/// A sentence that says a file of the project was changed when it was not, or names a file
/// the change did not touch: the true sentence says what was changed. `None` for any other
/// sentence, and for an agent that is one document.
fn file_claim_note(sentence: &str, words: &[&str], facts: &ChangeFacts, language: Language) -> Option<String> {
    let files = facts.files.as_ref().filter(|_| facts.is_change)?;
    let named: Vec<&str> = sentence
        .split(|character: char| character.is_whitespace() || "`'\"(),;".contains(character))
        .map(|word| word.trim_end_matches('.'))
        .filter(|word| word.contains('/') && (word.ends_with(".sql") || word.ends_with(".md")))
        .collect();
    let says_changed = words.iter().any(|word| CHANGED_WORDS.contains(word) || ADDED_WORDS.contains(word));
    let names_a_file = !named.is_empty() || words.iter().any(|word| FILE_WORDS.contains(word));
    if !says_changed || !names_a_file {
        return None;
    }
    let touched = |path: &str| files.iter().any(|file| file.path == path);
    if !named.is_empty() && named.iter().all(|path| touched(path)) {
        return None;
    }
    if named.is_empty() && !files.is_empty() {
        return None;
    }
    Some(match (files.is_empty(), language == Language::Indonesian) {
        (true, true) => "Tidak ada berkas yang diubah.".to_owned(),
        (true, false) => "No file was changed.".to_owned(),
        (false, _) => super::project_note::changed_files_sentence(files, language),
    })
}

/// Extensions of the files a reply names; a name with one of them is a file, not a data reference.
const FILE_EXTENSIONS: &[&str] = &["sql", "md", "yaml", "yml", "json", "csv", "xlsx", "xls", "pptx", "parquet", "txt"];

/// The data references a sentence names in backticks (`read_summary.data.digest`, `.names`,
/// `{{#read_summary.data.digest#}}`), written without the braces.
fn named_references(sentence: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (index, part) in sentence.split('`').enumerate() {
        if index % 2 == 0 {
            continue;
        }
        let name = part.trim().trim_start_matches("{{#").trim_end_matches("#}}").trim();
        let bare = name.strip_prefix('.').unwrap_or(name);
        let is_path = !bare.is_empty()
            && name.contains('.')
            && bare.split('.').all(|piece| {
                !piece.is_empty() && piece.chars().all(|character| character.is_alphanumeric() || character == '_')
            });
        let is_file = name.rsplit('.').next().is_some_and(|extension| FILE_EXTENSIONS.contains(&extension));
        if is_path && !is_file {
            found.push(name.to_owned());
        }
    }
    found
}

/// Whether `document` holds the data reference `name`: as a template (`{{#a.data.digest#}}`)
/// or as a selector (`[a, data, digest]`, or the list a YAML writes over lines). A bare
/// `.field` counts when a reference of the document ends in it.
fn document_reads(document: &str, name: &str) -> bool {
    let lowered = document.to_lowercase();
    let (suffix_only, path) = match name.strip_prefix('.') {
        Some(rest) => (true, rest.to_lowercase()),
        None => (false, name.to_lowercase()),
    };
    let pieces: Vec<String> = path.split('.').map(regex::escape).collect();
    let joined = pieces.join("[^a-z0-9_]+");
    // A bare `.field` is looked for after a dot, comma or dash, not as a word of the prompt's prose.
    let start = if suffix_only { r"[.,\-]\s*" } else { r"(?:^|[^a-z0-9_])" };
    regex::Regex::new(&format!(r"{start}{joined}(?:[^a-z0-9_]|$)")).is_ok_and(|pattern| pattern.is_match(&lowered))
}

/// A sentence that says a step now reads a value (`the message reads `read_summary.data.digest``)
/// the document does not read: the true sentence says the references were not changed. `None`
/// for any other sentence, and when the document is not known.
fn reference_claim_note(sentence: &str, facts: &ChangeFacts, language: Language) -> Option<String> {
    let document = facts.document.as_deref()?;
    let missing: Vec<String> =
        named_references(sentence).into_iter().filter(|name| !document_reads(document, name)).collect();
    if missing.is_empty() {
        return None;
    }
    let names = missing.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
    Some(match language {
        Language::Indonesian => format!(
            "Saya tidak menemukan {names} di agent ini, jadi rujukan data langkah itu belum diubah; \
             langkahnya masih membaca nilai seperti sebelumnya."
        ),
        _ => format!(
            "The agent does not read {names}: the data references of that step were not changed, so it \
             still reads the value it did before."
        ),
    })
}

/// A sentence of a change that says the agent sends through a channel (email, Slack...) no step of the document sends through:
/// the true sentence says there is no such step yet. `None` for any other sentence, for a build (its replies tell what the
/// agent will do once the person has chosen) and when the document or the channels are not known. The channels are the
/// plugins of the catalog with a message-sending operation and the sentence is read as strictly as a job is
/// ([`super::channels::claimed_sends`]); the words are not about one channel.
fn channel_claim_note(sentence: &str, facts: &ChangeFacts, language: Language) -> Option<String> {
    let document = facts.document.as_deref().filter(|_| facts.is_change && !facts.channels.is_empty())?;
    let claimed = super::channels::claimed_sends(sentence, NEGATIONS, &facts.channels);
    if claimed.is_empty() {
        return None;
    }
    let missing = super::delivery::channels_without_step(document, &claimed, &facts.channels);
    if missing.is_empty() {
        return None;
    }
    let titles: Vec<String> =
        missing.iter().map(|channel| channel.title.split(" (").next().unwrap_or(&channel.title).to_owned()).collect();
    Some(super::claims::channel_claim_note(&titles, language))
}

enum Approval {
    NoneExists,
    StillThere,
    AlreadyThere,
}

fn approval_note(kind: &Approval, language: Language) -> String {
    match (kind, language == Language::Indonesian) {
        (Approval::NoneExists, true) => "Agent ini belum punya langkah persetujuan.".to_owned(),
        (Approval::NoneExists, false) => "This agent has no approval step.".to_owned(),
        (Approval::StillThere, true) => "Langkah persetujuan tidak dihapus; masih ada.".to_owned(),
        (Approval::StillThere, false) => "The approval step was not removed; it is still there.".to_owned(),
        (Approval::AlreadyThere, true) => {
            "Langkah persetujuan sudah ada sebelumnya; tidak ada yang ditambah.".to_owned()
        }
        (Approval::AlreadyThere, false) => "The approval step was already there; none was added.".to_owned(),
    }
}

/// Why a name asked to add changed nothing, when no filter limits the report to a list: the
/// report groups by every value of the file, so the name is in it when the file has it.
fn already_counted_sentence(name: &str, language: Language) -> String {
    match language {
        Language::Indonesian => format!(
            "Saya tidak mengubah apa pun untuk {name}: tidak ada filter yang membatasi daftarnya, jadi semua nilai di \
             data Anda sudah terhitung, termasuk {name} bila ada di file. Bila {name} tidak muncul di laporan, \
             periksa apakah ada di file contoh."
        ),
        _ => format!(
            "I changed nothing for {name}: no filter limits the list, so every value in your data is already \
             counted, {name} included when the file has it. If {name} does not show in the report, check that the \
             example file has it."
        ),
    }
}

fn not_added_sentence(name: &str, language: Language) -> String {
    match language {
        Language::Indonesian => format!(
            "Saya belum bisa menambahkan {name}: langkah-langkahnya tidak menyebutnya. Sebut di langkah mana {name} harus masuk."
        ),
        _ => format!("I could not add {name}: the steps do not mention it. Tell me which step it belongs in."),
    }
}

#[cfg(test)]
mod replay;
#[cfg(test)]
mod tests;
