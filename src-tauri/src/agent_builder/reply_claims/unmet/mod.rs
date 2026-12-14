//! What a change asked for and the new document does not do.
//!
//! A retest asked, in two messages, to "ask me to approve the text before anything is saved or
//! emailed" and to "write it with no semicolons". The model answered with the document unchanged
//! and a line for the agent's list of requirements; the reply said the requirement was updated, and
//! the agent still had no approval step and nothing against semicolons. A requirement that is only
//! noted is not a requirement the agent keeps, and the person was not told.
//!
//! Five requests can be told from the document: an approval (a `human-input` step), no
//! semicolons (a `forbid` check of a model step's `revise`, or the word in the step's own
//! instruction), a value the message gives for the text (a link, an email address, "my name is
//! Bima": the document holds it or it does not), an input for the run form (the `start`
//! inputs changed or they did not), and a file to send (a step of a plugin that sends files is
//! there or it is not: gpt-5.4-mini answered "kirim file dan gambar" with a model step that
//! read the files). The last two come from an outreach agent whose builder
//! answered "I split it into two inputs" and "requirements updated" three times over a document
//! that had not changed. When the new document lacks one, the model is asked once more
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
    /// A link, an email address or the person's name the message gives, which the document does not hold.
    GivenValue,
    /// An input for the run form, while the `start` inputs are the ones the agent had.
    NewInput,
    /// A file or picture to send, while no step of a plugin that sends files is in the document.
    SendFile,
    /// A link or an email address the steps that write held before the change, gone after it,
    /// while the message did not ask to take anything out.
    LostValue,
}

/// Words that ask to send something.
const SEND_WORDS: &[&str] = &["kirim", "kirimkan", "kirimin", "mengirim", "send", "sends", "attach", "lampirkan"];

/// Words that make the word after them the time of a send ("jam kirim", "jadwal kirim", "send time").
const TIME_WORDS: &[&str] = &["jam", "waktu", "jadwal", "tanggal", "hari", "time", "schedule", "date"];

/// Words for a file or a picture.
const FILE_WORDS: &[&str] = &[
    "file",
    "files",
    "berkas",
    "gambar",
    "foto",
    "image",
    "images",
    "picture",
    "pictures",
    "photo",
    "pdf",
    "lampiran",
    "attachment",
    "dokumen",
    "document",
    "brosur",
    "brochure",
];

/// Parts of a plugin step's name that say it sends a file (`whatsapp-web.send_file`,
/// `telegram-bot.send_document`, `x.send_photo`).
const FILE_STEP_WORDS: &[&str] = &["file", "document", "photo", "image", "media", "attachment", "video"];

/// Whether the message asks to send a file or a picture ("saya mau kirim file juga, dan gambar
/// promo", "also send the brochure as a PDF").
fn asks_to_send_a_file(instruction: &str) -> bool {
    sentences(instruction).iter().any(|sentence| {
        let words = words(sentence);
        // "jam kirim", "send time": the time of the send, not a request to send (item 378, uc10: "taruh ... jam kirim di
        // file pengaturan" was read as "send the settings file").
        let is_time = |at: Option<usize>| {
            at.and_then(|at| words.get(at)).is_some_and(|word| TIME_WORDS.contains(&word.to_lowercase().as_str()))
        };
        let asks_to_send = words.iter().enumerate().any(|(index, word)| {
            SEND_WORDS.contains(word) && !is_time(index.checked_sub(1)) && !is_time(Some(index + 1))
        });
        asks_to_send
            && words.iter().any(|word| FILE_WORDS.contains(word))
            && !words.iter().any(|word| REMOVAL_WORDS.contains(word))
    })
}

/// Whether a plugin step of the document sends a file, by its name.
fn sends_a_file(nodes: &[Json]) -> bool {
    nodes.iter().filter_map(|node| node.get("type").and_then(Json::as_str)).any(|kind| {
        kind.split_once('.').is_some_and(|(_, operation)| {
            let parts: Vec<&str> = operation.split(['_', '-']).collect();
            parts.first().is_some_and(|verb| matches!(*verb, "send" | "post" | "upload" | "share"))
                && parts.iter().any(|part| FILE_STEP_WORDS.contains(part))
        })
    })
}

/// The links, email addresses and the name ("nama saya Bima", "my name is Bima") a message gives,
/// as written. A clause that takes something out ("hapus link ...") gives nothing.
///
/// @example "Nama saya Bima, selalu kasih link https://catalystlabs.id" gives
/// `["https://catalystlabs.id", "Bima"]`.
pub(in crate::agent_builder) fn given_values(instruction: &str) -> Vec<String> {
    use std::sync::OnceLock;
    static LINK: OnceLock<regex::Regex> = OnceLock::new();
    static EMAIL: OnceLock<regex::Regex> = OnceLock::new();
    static NAME: OnceLock<regex::Regex> = OnceLock::new();
    let link = LINK.get_or_init(|| regex::Regex::new(r#"https?://[^\s,;)"'<>]+"#).expect("link pattern is valid"));
    let email =
        EMAIL.get_or_init(|| regex::Regex::new(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+").expect("email pattern is valid"));
    let name = NAME.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(?:nama saya|nama aku|nama gue|my name is)\s+(\p{Lu}[\p{L}'-]+)")
            .expect("name pattern is valid")
    });
    let mut values: Vec<String> = Vec::new();
    for clause in instruction.split(['\n', '!', '?', ';']).flat_map(|line| line.split(". ")) {
        let lowered = clause.to_lowercase();
        if words(&lowered).iter().any(|word| TAKE_OUT_WORDS.contains(word)) {
            continue;
        }
        let found = link
            .find_iter(clause)
            .map(|found| found.as_str().trim_end_matches(['.', ',']).to_owned())
            .chain(email.find_iter(clause).map(|found| found.as_str().trim_end_matches('.').to_owned()))
            .chain(name.captures_iter(clause).map(|captures| captures[1].to_owned()));
        for value in found {
            if !values.contains(&value) {
                values.push(value);
            }
        }
    }
    values
}

/// The links and email addresses in the prompts of the model steps of a document, as written.
fn written_values(nodes: &[Json]) -> Vec<String> {
    let mut values: Vec<String> = Vec::new();
    for node in nodes {
        if !matches!(node.get("type").and_then(Json::as_str), Some("llm" | "agent")) {
            continue;
        }
        // The values of a prompt are links and addresses, never a name: `given_values` reads those.
        for value in given_values(&node.to_string().replace("\\n", " ").replace('"', " ")) {
            if (value.contains("://") || value.contains('@')) && !values.contains(&value) {
                values.push(value);
            }
        }
    }
    values
}

/// The links and email addresses the model steps of `before_yaml` held that `after_yaml` holds
/// nowhere, when `instruction` does not ask to take something out. Seen 2026-12-10: a change that
/// split the writing step in two (analyse, then write) lost the link and the address the person
/// had asked for two messages earlier.
///
/// @example a prompt with `https://catalystlabs.id` before and none after, for "analyse the
/// business first", gives `["https://catalystlabs.id"]`; for "hapus link itu", nothing.
pub(in crate::agent_builder) fn values_lost(instruction: &str, before_yaml: &str, after_yaml: &str) -> Vec<String> {
    let lowered = instruction.to_lowercase();
    if words(&lowered).iter().any(|word| TAKE_OUT_WORDS.contains(word)) {
        return Vec::new();
    }
    let after = after_yaml.to_lowercase();
    written_values(&nodes(before_yaml)).into_iter().filter(|value| !after.contains(&value.to_lowercase())).collect()
}

/// Words that say something is taken out of the text.
const TAKE_OUT_WORDS: &[&str] = &["remove", "delete", "drop", "hapus", "hilangkan", "buang"];

/// The values of [`given_values`] the document does not hold anywhere.
fn values_not_in(instruction: &str, after_yaml: &str) -> Vec<String> {
    let document = after_yaml.to_lowercase();
    given_values(instruction).into_iter().filter(|value| !document.contains(&value.to_lowercase())).collect()
}

/// The names of the `start` inputs.
fn input_names(nodes: &[Json]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .filter_map(|variable| variable.get("variable").and_then(Json::as_str).map(str::to_owned))
        .collect()
}

/// Whether the message talks about an input of the run form without asking to take one out
/// ("bikin 2 input aja", "masih belum ada input gambarnya", "add an input for the picture").
fn asks_for_an_input(instruction: &str) -> bool {
    sentences(instruction).iter().any(|sentence| {
        let words = words(sentence);
        words.iter().any(|word| matches!(*word, "input" | "inputs" | "inputnya" | "inputan"))
            && !words.iter().any(|word| TAKE_OUT_WORDS.contains(word))
    })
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
#[cfg(test)]
pub(in crate::agent_builder) fn of_change(instruction: &str, after_yaml: &str) -> Vec<Unmet> {
    of_change_from(instruction, None, after_yaml)
}

/// [`of_change`] with the document before the change, when there is one: an input the message
/// asks for counts as missing only when the inputs are the ones the agent had.
pub(in crate::agent_builder) fn of_change_from(
    instruction: &str,
    before_yaml: Option<&str>,
    after_yaml: &str,
) -> Vec<Unmet> {
    let nodes = nodes(after_yaml);
    if nodes.is_empty() {
        return Vec::new();
    }
    let mut unmet = Vec::new();
    if !values_not_in(instruction, after_yaml).is_empty() {
        unmet.push(Unmet::GivenValue);
    }
    if before_yaml.is_some_and(|before| !values_lost(instruction, before, after_yaml).is_empty()) {
        unmet.push(Unmet::LostValue);
    }
    let same_inputs = before_yaml.is_some_and(|before| input_names(&self::nodes(before)) == input_names(&nodes));
    if same_inputs && asks_for_an_input(instruction) {
        unmet.push(Unmet::NewInput);
    }
    if asks_to_send_a_file(instruction) && !sends_a_file(&nodes) {
        unmet.push(Unmet::SendFile);
    }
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
            Unmet::GivenValue => {
                "The message gives values the text must carry (a link, an email address, the person's name), and the                  new document does not hold them. Write each of them, word for word, into the prompt of the step that                  writes the text (who the sender is, the link and the address to end with), not only into the                  requirements"
            }
            Unmet::LostValue => {
                "The prompts of the document you were given held a link or an email address that the new document \
                 holds nowhere, and the message did not ask to take it out: the person asked for it in an earlier \
                 message. Compare the two documents and write each of them back, word for word, into the prompt of \
                 the step that writes the text now"
            }
            Unmet::SendFile => {
                "The message asks to send a file or a picture, and no step of the new document sends one: a model \
                 step that reads a file does not send it. After the approval, add the sending plugin's step that \
                 takes a file (for example `whatsapp-web.send_file`), one step per file, each behind an `if-else` \
                 when the file is optional, and give it the picked file as its line says \
                 (`{{#sys.run_dir#}}/uploads/{{#start.<input>#}}` for a plugin with a folder setting). Remove a step \
                 that only reads the file for the model. When no listed plugin has a step that sends a file, reply \
                 with `No change:` and say plainly that the agent cannot send files"
            }
            Unmet::NewInput => {
                "The message is about an input of the run form, and the new document has the same `start` inputs as                  before. Add the input it asks for (a `file` input for a file or a picture, one input per thing) and                  the step that uses it, or, when no listed step can use it, reply with `No change:` and say plainly                  what the agent cannot do. Never say an input was added or split when the `start` inputs are the same"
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
        (Unmet::GivenValue, true) => "Nama, link, atau alamat email yang Anda sebut belum saya tulis ke langkah yang \
                                      menulis teksnya, jadi belum tentu muncul di hasilnya."
            .to_owned(),
        (Unmet::GivenValue, false) => "The name, link or email address you gave is not written into the step that \
                                       writes the text yet, so the result may not carry it."
            .to_owned(),
        (Unmet::LostValue, true) => "Link atau alamat email yang sebelumnya ada di teks agen hilang dalam perubahan \
                                     ini, padahal Anda tidak memintanya dihapus. Sebutkan lagi dan saya tulis kembali."
            .to_owned(),
        (Unmet::LostValue, false) => "A link or an email address the agent's text held before is gone after this \
                                      change, although you did not ask to remove it. Name it again and I will put it \
                                      back."
            .to_owned(),
        (Unmet::SendFile, true) => "File atau gambar yang Anda minta dikirim belum dikirim oleh langkah mana pun: \
                                    belum ada langkah pengirim file di agen ini."
            .to_owned(),
        (Unmet::SendFile, false) => "No step sends the file or picture you asked to send: the agent has no step that \
                                     sends a file yet."
            .to_owned(),
        (Unmet::NewInput, true) => "Input di formulir run masih sama seperti sebelumnya: belum ada input baru yang \
                                    saya tambahkan."
            .to_owned(),
        (Unmet::NewInput, false) => {
            "The inputs of the run form are the same as before: I did not add a new one.".to_owned()
        }
    }
}

#[cfg(test)]
mod tests;
