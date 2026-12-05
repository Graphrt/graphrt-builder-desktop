//! What a change asked for and the new document does not do.
//!
//! A retest asked, in two messages, to "ask me to approve the text before anything is saved or
//! emailed" and to "write it with no semicolons". The model answered with the document unchanged
//! and a line for the agent's list of requirements; the reply said the requirement was updated, and
//! the agent still had no approval step and nothing against semicolons. A requirement that is only
//! noted is not a requirement the agent keeps, and the person was not told.
//!
//! Two requests can be told from the document: an approval (a `human-input` step) and no
//! semicolons (a `forbid` check of a model step's `revise`, or the word in the step's own
//! instruction). When the new document lacks one, the model is asked once more
//! ([`request`]); what is still lacking is said in the reply, apart from what was done
//! ([`sentence`]), so "noted" is never mistaken for "made".

use serde_json::Value as Json;

use crate::agent_builder::language::Language;

/// Words of a message that ask for an approval.
const APPROVAL_WORDS: &[&str] =
    &["approve", "approval", "approved", "persetujuan", "setujui", "setujuin", "disetujui", "menyetujui", "acc"];

/// Words that turn such a request into its opposite.
const REMOVAL_WORDS: &[&str] = &[
    "remove",
    "without",
    "skip",
    "drop",
    "stop",
    "hapus",
    "tanpa",
    "hilangkan",
    "hentikan",
    "tidak",
    "no",
    "not",
    "dont",
    "don't",
    "gak",
    "nggak",
    "jangan",
];

/// Something the message asks for that the document does not do yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::agent_builder) enum Unmet {
    /// An approval step before anything is saved or sent.
    Approval,
    /// A rule that keeps semicolons out of the text the model writes.
    NoSemicolons,
}

/// The clauses of a message: a "no" in one ("no semicolons") is not about the next ("approve the text").
fn sentences(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(" and ", ",")
        .replace(" dan ", ",")
        .replace(" lalu ", ",")
        .split(['.', '!', '?', '\n', ',', ';'])
        .map(str::to_owned)
        .collect()
}

fn words(sentence: &str) -> Vec<&str> {
    sentence
        .split(|character: char| !(character.is_alphanumeric() || character == '\''))
        .filter(|word| !word.is_empty())
        .collect()
}

fn asks_for_approval(instruction: &str) -> bool {
    sentences(instruction).iter().any(|sentence| {
        let words = words(sentence);
        words.iter().any(|word| APPROVAL_WORDS.contains(word)) && !words.iter().any(|word| REMOVAL_WORDS.contains(word))
    })
}

fn asks_for_no_semicolons(instruction: &str) -> bool {
    sentences(instruction).iter().any(|sentence| {
        let named =
            sentence.contains("semicolon") || sentence.contains("titik koma") || sentence.contains("titik-koma");
        named
            && words(sentence).iter().any(|word| REMOVAL_WORDS.contains(word) || *word == "avoid" || *word == "hindari")
    })
}

fn nodes(flow_yaml: &str) -> Vec<Json> {
    serde_saphyr::from_str::<Json>(flow_yaml)
        .ok()
        .and_then(|document| document.pointer("/graph/nodes").and_then(Json::as_array).cloned())
        .unwrap_or_default()
}

fn has_approval_step(nodes: &[Json]) -> bool {
    nodes.iter().any(|node| node.get("type").and_then(Json::as_str) == Some("human-input"))
}

/// Whether a model step forbids semicolons: a `forbid` check on `;`, or its instruction names them.
fn keeps_semicolons_out(nodes: &[Json]) -> bool {
    nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")).any(|node| {
        let text = node.to_string().to_lowercase();
        let forbids = node
            .pointer("/revise/checks/forbid")
            .and_then(Json::as_array)
            .is_some_and(|checks| checks.iter().any(|check| check.get("text").and_then(Json::as_str) == Some(";")));
        forbids || text.contains("semicolon") || text.contains("titik koma")
    })
}

/// What `instruction` asks for that `after_yaml` does not do; what `before_yaml` already did is
/// not asked again. Empty when the message asks for neither or the document cannot be read.
pub(in crate::agent_builder) fn of_change(instruction: &str, after_yaml: &str) -> Vec<Unmet> {
    let nodes = nodes(after_yaml);
    if nodes.is_empty() {
        return Vec::new();
    }
    let mut unmet = Vec::new();
    if asks_for_approval(instruction) && !has_approval_step(&nodes) {
        unmet.push(Unmet::Approval);
    }
    if asks_for_no_semicolons(instruction) && !keeps_semicolons_out(&nodes) {
        unmet.push(Unmet::NoSemicolons);
    }
    unmet
}

/// The message that asks the model once more for what the document lacks.
pub(in crate::agent_builder) fn request(unmet: &[Unmet]) -> String {
    let mut asks = Vec::new();
    for item in unmet {
        asks.push(match item {
            Unmet::Approval => {
                "The change asks the person to approve something first, but the new document has no `human-input` step. \
                 Add one right before the step that saves, sends or fills the final result, with a `text` that shows what \
                 is to be approved (a `{{#step.output#}}` reference to the text), and connect the edges. Do not only note \
                 it in the requirements"
            }
            Unmet::NoSemicolons => {
                "The change asks for no semicolons, but nothing in the document keeps them out. On every `llm` step that \
                 writes the text add `revise: { max_rounds: 2, checks: { forbid: [{ name: semicolon, text: \";\", message: \
                 \"split the sentence with a full stop\" }] } }`, and say it in the step's instruction too"
            }
        });
    }
    format!("{}. Answer with the whole workflow document again.", asks.join(". Also: "))
}

/// The true sentence for something asked and not made: it was noted, nothing was made.
pub(in crate::agent_builder) fn sentence(item: Unmet, language: Language) -> String {
    match (item, language == Language::Indonesian) {
        (Unmet::Approval, true) => "Persetujuan hanya saya catat sebagai persyaratan, belum ada langkah persetujuan: \
                                    agent tetap berjalan tanpa meminta Anda menyetujui dulu. Sebut langkah mana yang \
                                    harus didahului persetujuan, lalu saya buatkan."
            .to_owned(),
        (Unmet::Approval, false) => "I only noted the approval as a requirement and made no approval step: the agent \
                                     still runs without asking you to approve first. Tell me which step it should \
                                     come before and I will add it."
            .to_owned(),
        (Unmet::NoSemicolons, true) => "Aturan tanpa titik koma hanya saya catat, belum ada pengecekan di langkah \
                                        yang menulis teks: teksnya masih bisa memuat titik koma."
            .to_owned(),
        (Unmet::NoSemicolons, false) => "I only noted the rule against semicolons and made no check for it: the text \
                                         can still contain them."
            .to_owned(),
    }
}

#[cfg(test)]
mod tests;
