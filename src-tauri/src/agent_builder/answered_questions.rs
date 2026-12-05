//! Questions the builder asks that the person already answered.
//!
//! The prompt says never to ask what the attached files show or what a start input collects at
//! each run, and a retest still got "which file is the CRM summary" (two example files with their
//! names in front of the model), "is the transactions export raw-transactions.csv" and "what
//! month should the report cover" (the agent has a `month` input). Such a question is dropped
//! before the person reads it; a question that only they can answer (which channel to send
//! through, which brands, how long a text may be) stays.
//!
//! The person's own message answers too: "layout like last month's deck" says which deck is the
//! template, and a fifth retest still asked "is the September deck really the template?". A question
//! that only asks to confirm what a file is for, about a kind of file the message itself speaks of
//! and gives that role, is dropped.

use serde_json::Value as Json;

/// Words that make a question about a file, a workbook or a tab.
const FILE_WORDS: &[&str] = &[
    "file",
    "berkas",
    "excel",
    "workbook",
    "csv",
    "parquet",
    "sheet",
    "tab",
    "spreadsheet",
    "export",
    "ekspor",
    "deck",
    "dokumen",
    "lampiran",
    "attachment",
];

/// Phrases that ask which file is which ("which file", "file mana", "or another file").
const WHICH_FILE: &[&str] = &[
    "which file",
    "what file",
    "which one",
    "which of",
    "file mana",
    "file apa",
    "yang mana",
    "mana yang",
    "atau file lain",
    "or another",
    "or other",
    "or is there",
    "or are there",
    "atau ada",
    "main data source",
    "main source",
    "primary source",
    "sumber utama",
    "sumber data utama",
    "is it",
    "itu yang",
    "itu file",
    "are these",
    "is this",
    "kah file",
    "yang dipakai",
    "should be used",
    "should i use",
    "should i read",
    "harus dipakai",
    "dipakai untuk",
];

/// Words that make a question about the month or period of a run.
const PERIOD_PHRASES: &[&str] = &[
    "which month",
    "what month",
    "month should",
    "month to",
    "bulan apa",
    "bulan berapa",
    "bulan mana",
    "which period",
    "what period",
    "periode apa",
    "periode mana",
    "period should",
    "what date range",
    "which date range",
];

/// Names of start inputs that hold the period of a run.
const PERIOD_INPUTS: &[&str] = &["month", "bulan", "period", "periode"];

/// Words of a question the person alone can answer: where to send, to whom, with what key. (Not
/// "email" or "whatsapp": a check of "Email + WA totals" is about data.)
const THEIR_CHOICE: &[&str] = &[
    "send",
    "sent",
    "kirim",
    "dikirim",
    "channel",
    "kanal",
    "key",
    "token",
    "password",
    "recipient",
    "penerima",
    "schedule",
    "jadwal",
];

/// What the model has in front of it that answers a question.
pub(super) struct Known {
    /// The attached example files' names.
    pub file_names: Vec<String>,
    /// The names and labels of the inputs the draft's `start` step asks at each run.
    pub inputs: Vec<String>,
    /// What the person wrote (lowercase): the job, and later the changes.
    pub request: String,
}

impl Known {
    /// What `flow_yaml` asks at each run, with the example files' names.
    pub(super) fn of(flow_yaml: &str, file_names: Vec<String>) -> Self {
        let inputs = serde_saphyr::from_str::<Json>(flow_yaml)
            .ok()
            .and_then(|document| document.pointer("/graph/nodes").and_then(Json::as_array).cloned())
            .unwrap_or_default()
            .iter()
            .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
            .filter_map(|node| node.get("variables").and_then(Json::as_array).cloned())
            .flatten()
            .flat_map(|variable| {
                ["variable", "label"]
                    .into_iter()
                    .filter_map(|key| variable.get(key).and_then(Json::as_str).map(str::to_lowercase))
                    .collect::<Vec<_>>()
            })
            .collect();
        Known { file_names, inputs, request: String::new() }
    }

    /// The same, with what the person wrote.
    pub(super) fn with_request(self, request: &str) -> Self {
        Known { request: request.to_lowercase(), ..self }
    }
}

/// Kinds of file, by the words that name them (a question and a message speak of the same kind
/// when they share a word of one group).
const FILE_KINDS: &[&[&str]] = &[
    &["deck", "pptx", "powerpoint", "slide", "slides", "presentasi"],
    &["excel", "xlsx", "workbook", "spreadsheet"],
    &["csv", "tsv", "export", "ekspor", "transaksi", "transactions"],
    &["parquet"],
];

/// Words of a question that asks to confirm what a file is for.
const CONFIRMS: &[&str] =
    &["apakah", "memang", "benar", "betul", "is it", "is this", "is that", "really", "should be the"];

/// Words of a question about a file's role (the template, what is filled in).
const ROLE_WORDS: &[&str] = &[
    "template",
    "diisi",
    "isi lagi",
    "dipakai lagi",
    "format",
    "layout",
    "filled",
    "fill",
    "reuse",
    "dipakai sebagai",
];

/// Words of a message that say how a file is to be used again ("layout like last month's").
const ROLE_CUES: &[&str] = &[
    "layout",
    "template",
    "format",
    "sama kayak",
    "sama seperti",
    "same as",
    "same layout",
    "bulan lalu",
    "last month",
    "previous",
    "sebelumnya",
    "kayak",
    "seperti",
    "like the",
];

/// Whether `question` only asks to confirm the role of a kind of file that the person's own message
/// already gives that role to.
fn role_stated_in_request(question: &str, spoken: &[String], request: &str) -> bool {
    if request.is_empty() || !CONFIRMS.iter().any(|phrase| question.contains(phrase)) {
        return false;
    }
    if !ROLE_WORDS.iter().any(|word| question.contains(word)) || !ROLE_CUES.iter().any(|cue| request.contains(cue)) {
        return false;
    }
    let request_words = words(request);
    FILE_KINDS.iter().any(|kind| {
        kind.iter().any(|word| spoken.iter().any(|spoken| spoken == word))
            && kind.iter().any(|word| request_words.iter().any(|spoken| spoken == word))
    })
}

/// `questions` without the ones `known` answers.
pub(super) fn without_answered(questions: Vec<String>, known: &Known) -> Vec<String> {
    questions
        .into_iter()
        .filter(|question| {
            let answered = is_answered(question, known);
            if answered {
                log::info!("a question the files or inputs already answer was left out: {question}");
            }
            !answered
        })
        .collect()
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn is_answered(question: &str, known: &Known) -> bool {
    let lowered = question.to_lowercase();
    let spoken = words(question);
    if THEIR_CHOICE.iter().any(|word| spoken.iter().any(|spoken| spoken == word)) {
        return false;
    }
    let asks_period = PERIOD_PHRASES.iter().any(|phrase| lowered.contains(phrase));
    if asks_period && known.inputs.iter().any(|input| PERIOD_INPUTS.iter().any(|name| input.contains(name))) {
        return true;
    }
    if role_stated_in_request(&lowered, &spoken, &known.request) {
        return true;
    }
    let about_a_file = FILE_WORDS.iter().any(|word| spoken.iter().any(|spoken| spoken == word))
        || known.file_names.iter().any(|name| lowered.contains(&name.to_lowercase()));
    let asks_which = WHICH_FILE.iter().any(|phrase| lowered.contains(phrase));
    about_a_file && asks_which && !known.file_names.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Known {
        Known {
            file_names: vec!["template-detail-report.xlsx".into(), "raw-transactions.csv".into()],
            inputs: vec!["month".into(), "month (yyyy-mm)".into(), "raw_transactions".into()],
            request: String::new(),
        }
    }

    fn kept(questions: &[&str]) -> Vec<String> {
        without_answered(questions.iter().map(|q| (*q).to_owned()).collect(), &known())
    }

    #[test]
    fn the_questions_of_the_retest_that_the_files_and_inputs_answer_are_dropped() {
        let asked = [
            "Untuk pengiriman akhir, Anda mau pakai WhatsApp Web, WhatsApp Cloud API, atau Email? Saya sarankan Email.",
            "File Excel ringkasan CRM per negara itu yang mana: template-detail-report.xlsx, monthly-segment-campaign.xlsx, atau file lain yang belum disebut?",
            "Export transaksi mentah yang dipakai untuk cek total Email + WA itu raw-transactions.csv, atau ada sumber lain juga?",
            "Which file should be the main data source for the country report: the Excel workbook with country numbers, or the CSV/Parquet files too?",
            "What month should the report cover?",
        ];
        assert_eq!(kept(&asked), [asked[0]]);
    }

    #[test]
    fn what_only_the_person_knows_stays() {
        let asked = [
            "Where should the finished deck be sent?",
            "Which brands go in the report?",
            "Do you want the report filled into the PowerPoint deck, or just a summary result from the data?",
            "Should the narrative be in English or Indonesian?",
        ];
        assert_eq!(kept(&asked), asked);
    }

    #[test]
    fn a_month_question_stays_when_the_agent_has_no_input_for_it_and_a_file_question_when_no_file_is_attached() {
        let no_inputs = Known { file_names: known().file_names, inputs: vec!["brand".into()], request: String::new() };
        let month = vec!["What month should the report cover?".to_owned()];
        assert_eq!(without_answered(month.clone(), &no_inputs), month);
        let no_files = Known { file_names: Vec::new(), inputs: known().inputs, request: String::new() };
        let which = vec!["Which file holds the CRM summary?".to_owned()];
        assert_eq!(without_answered(which.clone(), &no_files), which);
    }

    #[test]
    fn inputs_are_read_from_the_start_step() {
        let flow = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: report_month, type: text-input, label: \"Month (YYYY-MM)\" }\n        - { variable: deck, type: file, label: Last deck }\n";
        let known = Known::of(flow, vec!["a.csv".into()]);
        assert_eq!(known.inputs, ["report_month", "month (yyyy-mm)", "deck", "last deck"]);
    }

    const P1_REQUEST: &str =
        "Hasil akhirnya deck PowerPoint dengan layout sama kayak deck bulan lalu, plus file ringkasan.";
    const P1_QUESTION: &str =
        "Untuk deck bulan lalu, apakah aurora-mbr-2026-09.pptx memang template yang harus diisi lagi bulan ini?";

    #[test]
    fn a_confirmation_the_message_already_gives_is_dropped() {
        let known = Known { request: P1_REQUEST.to_lowercase(), ..known() };
        assert!(without_answered(vec![P1_QUESTION.to_owned()], &known).is_empty());
        assert!(without_answered(vec!["Is the deck really the template to fill?".to_owned()], &known).is_empty());
    }

    #[test]
    fn a_confirmation_the_message_does_not_give_stays() {
        // No request, or a message that says nothing of the deck being reused.
        assert_eq!(kept(&[P1_QUESTION]), [P1_QUESTION]);
        let other = Known { request: "send me the numbers every monday".into(), ..known() };
        assert_eq!(without_answered(vec![P1_QUESTION.to_owned()], &other), [P1_QUESTION]);
        // The message speaks of a spreadsheet's layout, the question is about the deck.
        let excel = Known { request: "keep the layout of the excel summary".into(), ..known() };
        assert_eq!(without_answered(vec![P1_QUESTION.to_owned()], &excel), [P1_QUESTION]);
        // A question that is not a confirmation of a role is not dropped on the message's words.
        let which = "Which slide of the deck should hold the layout of the summary?".to_owned();
        let known = Known { request: P1_REQUEST.to_lowercase(), ..known() };
        assert_eq!(without_answered(vec![which.clone()], &known), [which]);
    }
}
