//! Where an agent's input data comes from is the person's choice, asked before it is assumed.
//!
//! "Check the list of overdue invoices and write a reminder" says what to do with a list but
//! not where the list is: pasted by hand, a file, an email, an API, a spreadsheet, WhatsApp.
//! A model picked "paste it" on its own, and offered to send the reminders although the job
//! said not to. So the builder is told what the job says about its source ([`Source`]):
//!
//! - [`Source::Open`]: the job names input data but no source. A new build is drafted with
//!   the pasted input as its default and the chat opens with the question ([`opening_line`]);
//!   a chat change asks first and changes nothing ([`revision_question`]), once.
//! - [`Source::Paste`]: the job says the person pastes it. Nothing stops; the chat opens with
//!   one line that names the source and offers the others.
//! - [`Source::Named`]: another source is named ("from this file", "from my email"). The chat
//!   opens with a line that names it; no alternatives are offered.
//! - [`Source::None`]: the job has no input data to place.
//!
//! The answer is an ordinary chat change: [`answer_note`] tells the builder to make the first
//! step read from it, so the plugin it needs appears in the agent's Needs (not connected
//! until the person sets it up). Whether the job sends anything is a separate question:
//! [`forbids_sending`] keeps the sending options out when the job says "do not send".

use super::language::Language;

/// What a job says about where its input data comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    /// The job has no input data to place.
    None,
    /// The job names input data but not where it comes from.
    Open,
    /// The person pastes it each run.
    Paste,
    /// A source other than pasting is named.
    Named(Kind),
}

/// A named source of input data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    File,
    Email,
    Api,
    Spreadsheet,
    Whatsapp,
}

impl Kind {
    fn label(self, language: Language) -> &'static str {
        match (self, language) {
            (Kind::File, Language::Indonesian) => "file",
            (Kind::File, _) => "a file",
            (Kind::Email, Language::Indonesian) => "email",
            (Kind::Email, _) => "email",
            (Kind::Api, _) => "an API",
            (Kind::Spreadsheet, Language::Indonesian) => "spreadsheet",
            (Kind::Spreadsheet, _) => "a spreadsheet",
            (Kind::Whatsapp, _) => "WhatsApp",
        }
    }

    /// What the builder should make the first step read it with.
    fn step_hint(self) -> &'static str {
        match self {
            Kind::File => {
                "a `file` start input (the person picks the file each run), read with the matching file or Excel/CSV \
                 plugin"
            }
            Kind::Email => "the email plugin's read operation (installed or in the catalog)",
            Kind::Api => "an `http` step (or the plugin of that service) with its key under `env`",
            Kind::Spreadsheet => {
                "the spreadsheet plugin's read operation (Google Sheets, Excel...), installed or in the catalog"
            }
            Kind::Whatsapp => {
                "the WhatsApp plugin's read operation, if one is listed; otherwise say so under Questions"
            }
        }
    }
}

/// Words of a request that fetch or check a body of data.
const INTAKE_WORDS: &[&str] = &[
    "ambil",
    "ambilkan",
    "cek",
    "periksa",
    "kumpulkan",
    "tarik",
    "get",
    "fetch",
    "check",
    "collect",
    "gather",
    "pull",
    "import",
    "retrieve",
    "load",
    "review",
];

/// Words for the body of data an intake word applies to.
const DATA_WORDS: &[&str] = &[
    "data",
    "daftar",
    "list",
    "lists",
    "tagihan",
    "invoice",
    "invoices",
    "order",
    "orders",
    "pesanan",
    "pelanggan",
    "customer",
    "customers",
    "transaksi",
    "transaction",
    "transactions",
    "record",
    "records",
    "rows",
    "baris",
    "stok",
    "inventory",
    "absensi",
    "attendance",
    "tiket",
    "ticket",
    "tickets",
    "leads",
    "piutang",
    "payments",
    "pembayaran",
];

/// Words that say the person pastes it (as prefixes: "menempelkan", "pasted").
const PASTE_PREFIXES: &[&str] = &["tempel", "menempel", "ditempel", "paste", "pasting"];

/// Words that start "from <source>". "via", "lewat" and "in" are not here: "send it via
/// email" names where the result goes, not where the data comes from.
const FROM_WORDS: &[&str] = &["dari", "from"];

/// Words between "from" and the source: "from the file", "dari file ini".
const FILLER_WORDS: &[&str] = &["the", "a", "an", "my", "our", "this", "that", "saya", "kami", "ini", "itu", "sebuah"];

/// Words that name a source of each kind.
const SOURCE_WORDS: &[(&str, Kind)] = &[
    ("file", Kind::File),
    ("csv", Kind::File),
    ("excel", Kind::File),
    ("xlsx", Kind::File),
    ("email", Kind::Email),
    ("surel", Kind::Email),
    ("inbox", Kind::Email),
    ("api", Kind::Api),
    ("spreadsheet", Kind::Spreadsheet),
    ("sheet", Kind::Spreadsheet),
    ("sheets", Kind::Spreadsheet),
    ("whatsapp", Kind::Whatsapp),
    ("wa", Kind::Whatsapp),
];

/// Words that say a file is attached: its source is that file.
const ATTACHED_WORDS: &[&str] = &["attached", "lampiran", "terlampir", "diunggah", "uploaded", "upload", "unggah"];

/// Words that negate what follows ("jangan kirim", "do not send").
const NEGATIONS: &[&str] =
    &["jangan", "jgn", "tidak", "gak", "nggak", "ga", "tanpa", "not", "never", "dont", "don't", "no", "without"];

/// Words that send something to people.
const SENDING_WORDS: &[&str] =
    &["kirim", "kirimkan", "kirimi", "mengirim", "send", "sending", "post", "broadcast", "share", "forward"];

/// Marker of the question the app asks about the source, in each language, to find out
/// whether the chat already asked it.
const QUESTION_MARKERS: &[&str] = &["Data masukannya dari mana?", "Where does the input data come from?"];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !(character.is_alphanumeric() || character == '\''))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn source_kind(word: &str) -> Option<Kind> {
    SOURCE_WORDS.iter().find(|(name, _)| *name == word).map(|(_, kind)| *kind)
}

fn is_paste(word: &str) -> bool {
    PASTE_PREFIXES.iter().any(|prefix| word.starts_with(prefix))
}

/// The kind of source the words name after "from", or an attached file.
fn named_kind(words: &[String]) -> Option<Kind> {
    if words.iter().any(|word| ATTACHED_WORDS.contains(&word.as_str())) {
        return Some(Kind::File);
    }
    words.iter().enumerate().filter(|(_, word)| FROM_WORDS.contains(&word.as_str())).find_map(|(index, _)| {
        words[index + 1..]
            .iter()
            .skip_while(|word| FILLER_WORDS.contains(&word.as_str()))
            .take(2)
            .find_map(|word| source_kind(word))
    })
}

/// What `job` says about where its input data comes from. `has_files` is true when the
/// person attached example files: their source is plain, so nothing is asked.
///
/// @example "Cek daftar tagihan, tulis pengingat" is [`Source::Open`]
/// @example "Minta saya menempelkan daftar tagihan" is [`Source::Paste`]
/// @example "Check the invoices from this file" is [`Source::Named`] (a file)
/// @example "Summarize today's weather" is [`Source::None`]
pub(super) fn detect(job: &str, has_files: bool) -> Source {
    let words = words(job);
    if words.iter().any(|word| is_paste(word)) {
        return Source::Paste;
    }
    if let Some(kind) = named_kind(&words) {
        return Source::Named(kind);
    }
    // Example files are attached: the files are the source, nothing to ask or say.
    if has_files {
        return Source::None;
    }
    let intake = words.iter().any(|word| INTAKE_WORDS.contains(&word.as_str()));
    let data = words.iter().any(|word| DATA_WORDS.contains(&word.as_str()));
    if intake && data {
        Source::Open
    } else {
        Source::None
    }
}

/// What an answer to the source question says: the source it names, anywhere in the text
/// ("email", "dari file ini", "tempel manual").
pub(super) fn answer(text: &str) -> Source {
    let words = words(text);
    if words.iter().any(|word| is_paste(word)) {
        return Source::Paste;
    }
    named_kind(&words).or_else(|| words.iter().find_map(|word| source_kind(word))).map_or(Source::None, Source::Named)
}

/// Whether the job says not to send anything ("jangan kirim ke mana pun", "do not send").
///
/// @example `forbids_sending("Jangan kirim ke mana pun, cukup tampilkan drafnya")` is true
/// @example `forbids_sending("Send a reminder to each customer")` is false
pub(super) fn forbids_sending(job: &str) -> bool {
    let words = words(job);
    words.iter().enumerate().any(|(index, word)| {
        NEGATIONS.contains(&word.as_str())
            && words[index + 1..].iter().take(3).any(|next| SENDING_WORDS.contains(&next.as_str()))
    })
}

/// The question about the source, in the person's language.
fn question(language: Language) -> String {
    match language {
        Language::Indonesian => "Data masukannya dari mana? Pilihan: tempel manual, file (CSV/Excel), email, API, \
                                 spreadsheet, WhatsApp, atau yang lain. Sampai kamu memilih, agen ini meminta kamu \
                                 menempelkannya."
            .to_owned(),
        Language::English | Language::Unknown => "Where does the input data come from? Options: paste it by hand, a \
                                                  file (CSV/Excel), email, an API, a spreadsheet, WhatsApp, or \
                                                  something else. Until you choose, the agent asks you to paste it."
            .to_owned(),
    }
}

/// The line that opens the builder's first reply for a job with this `source`; `None` when
/// the job has no input data to place.
pub(super) fn opening_line(source: Source, language: Language) -> Option<String> {
    match (source, language) {
        (Source::None, _) => None,
        (Source::Open, language) => Some(question(language)),
        (Source::Paste, Language::Indonesian) => {
            Some("Sumber data: tempel manual tiap run. Mau ambil dari email, file, API, atau WhatsApp saja?".to_owned())
        }
        (Source::Paste, _) => Some(
            "Data source: pasted by hand each run. Want it from email, a file, an API or WhatsApp instead?".to_owned(),
        ),
        (Source::Named(kind), Language::Indonesian) => Some(format!("Sumber data: {}.", kind.label(language))),
        (Source::Named(kind), _) => Some(format!("Data source: {}.", kind.label(language))),
    }
}

/// `explanation` under the source line of a first reply.
pub(super) fn with_opening_line(explanation: &str, line: Option<String>) -> String {
    match line {
        Some(line) => format!("{line}\n\n{}", explanation.trim_start()).trim().to_owned(),
        None => explanation.to_owned(),
    }
}

/// The note added to a build request: how to draft with this source.
pub(super) fn request_note(source: Source) -> Option<String> {
    match source {
        Source::None => None,
        Source::Open => Some(
            "Data source: the job names input data but not where it comes from, and the app asks the person. Do not \
             ask about it yourself and do not pick a service: draft the first step as a start input the person \
             pastes each run, and do not offer or suggest any other source in your reply."
                .to_owned(),
        ),
        Source::Paste => Some(
            "Data source: the person pastes the data each run, so the first step is a start input for it. The app \
             confirms the source in the chat: do not ask about it or suggest other sources in your reply."
                .to_owned(),
        ),
        Source::Named(kind) => Some(format!(
            "Data source: the job names it ({}). Make the first step read from it: {}. Do not ask where the data \
             comes from.",
            kind.label(Language::English),
            kind.step_hint()
        )),
    }
}

/// The note added to a chat change that answers the source question, so the first step and
/// the agent's Needs follow the answer.
pub(super) fn answer_note(source: Source) -> Option<String> {
    match source {
        Source::None | Source::Open => None,
        Source::Paste => Some(
            "Data source: the person chose to paste the data each run. Keep the first step a start input for it."
                .to_owned(),
        ),
        Source::Named(kind) => Some(format!(
            "Data source: the person chose {}. Replace the pasted start input of the first step by {}, so the \
             plugin it needs shows in the agent's Needs until it is connected. Keep the other steps working on the \
             same fields.",
            kind.label(Language::English),
            kind.step_hint()
        )),
    }
}

/// The note added to a request whose job says not to send: no sending options.
pub(super) fn no_sending_note() -> String {
    "Sending: the job says not to send anything anywhere. Do not offer, suggest or ask about sending (WhatsApp, email \
     or any channel), and add no step that sends: the agent only shows what it writes."
        .to_owned()
}

/// Whether an earlier builder reply (as saved in the chat) already asked the source question.
pub(super) fn was_asked(earlier_replies: &[String]) -> bool {
    earlier_replies.iter().any(|reply| QUESTION_MARKERS.iter().any(|marker| reply.contains(marker)))
}

/// The question a chat change gets instead of a change, when its instruction names input
/// data without a source, the agent's own job names none either and the chat has not asked.
///
/// @example "Cek daftar tagihan lebih dari 30 hari" on an agent whose job has no source asks
pub(super) fn revision_question(
    instruction: &str,
    agent_description: &str,
    earlier_replies: &[String],
    language: Language,
) -> Option<String> {
    if detect(instruction, false) != Source::Open {
        return None;
    }
    if !matches!(detect(agent_description, false), Source::None | Source::Open) || was_asked(earlier_replies) {
        return None;
    }
    Some(question(language))
}

/// The summary of a chat change that stopped to ask: nothing changed yet.
pub(super) fn waiting_summary(language: Language) -> &'static str {
    match language {
        Language::Indonesian => "Belum ada perubahan: menunggu jawabanmu soal sumber data",
        Language::English | Language::Unknown => "No changes yet: waiting for your answer about the data source",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BILLING: &str = "Pengingat tagihan. Di awal setiap run, minta saya menempelkan daftar tagihan dengan kolom \
                           nama pelanggan, nomor tagihan, jumlah, tanggal jatuh tempo. Cari yang lewat jatuh tempo, \
                           tulis draf pesan pengingat sopan Bahasa Indonesia. Jangan kirim ke mana pun, cukup \
                           tampilkan drafnya.";
    const BILLING_NO_SOURCE: &str = "Pengingat tagihan. Cek daftar tagihan pelanggan, cari yang lewat jatuh tempo, \
                                     tulis draf pesan pengingat sopan Bahasa Indonesia. Jangan kirim ke mana pun, \
                                     cukup tampilkan drafnya.";

    #[test]
    fn a_job_that_says_the_person_pastes_it_is_paste() {
        assert_eq!(detect(BILLING, false), Source::Paste);
        assert_eq!(detect("Summarize the notes I paste", false), Source::Paste);
    }

    #[test]
    fn a_job_with_input_data_and_no_source_is_open() {
        assert_eq!(detect(BILLING_NO_SOURCE, false), Source::Open);
        assert_eq!(detect("Collect the list of overdue invoices and write reminders", false), Source::Open);
    }

    #[test]
    fn a_named_source_is_named_and_not_asked_again() {
        assert_eq!(detect("Cek daftar tagihan dari file ini, tulis pengingat", false), Source::Named(Kind::File));
        assert_eq!(detect("Check the invoices from my email inbox", false), Source::Named(Kind::Email));
        assert_eq!(detect("Check the invoices from the Google Sheet", false), Source::Named(Kind::Spreadsheet));
        assert_eq!(detect("Cek daftar tagihan, tulis pengingat", true), Source::None);
    }

    #[test]
    fn a_job_without_input_data_has_no_source_to_place() {
        assert_eq!(detect("Summarize today's weather in Jakarta", false), Source::None);
        assert_eq!(detect("Write a list of blog ideas", false), Source::None);
        assert_eq!(detect("Check the weather every morning", false), Source::None);
    }

    #[test]
    fn an_output_channel_is_not_a_source() {
        assert_eq!(detect("Cek daftar tagihan lalu kirim ringkasannya lewat email", false), Source::Open);
    }

    #[test]
    fn a_short_answer_names_its_source() {
        assert_eq!(answer("email"), Source::Named(Kind::Email));
        assert_eq!(answer("Dari WhatsApp saja"), Source::Named(Kind::Whatsapp));
        assert_eq!(answer("tempel manual aja"), Source::Paste);
        assert_eq!(answer("bebas"), Source::None);
    }

    #[test]
    fn a_job_that_says_do_not_send_forbids_sending() {
        assert!(forbids_sending(BILLING));
        assert!(forbids_sending("Write the drafts, do not send them anywhere"));
        assert!(forbids_sending("Draft replies but don't send"));
        assert!(!forbids_sending("Kirim pengingat ke pelanggan lewat WhatsApp"));
        assert!(!forbids_sending("Send a reminder to each customer"));
    }

    #[test]
    fn the_first_reply_opens_with_the_line_of_the_source() {
        let ask = opening_line(Source::Open, Language::Indonesian).unwrap();
        assert!(ask.starts_with("Data masukannya dari mana?"), "{ask}");
        assert!(ask.contains("tempel manual, file (CSV/Excel), email, API, spreadsheet, WhatsApp"), "{ask}");
        assert_eq!(
            opening_line(Source::Paste, Language::Indonesian).unwrap(),
            "Sumber data: tempel manual tiap run. Mau ambil dari email, file, API, atau WhatsApp saja?"
        );
        let named = opening_line(Source::Named(Kind::File), Language::English).unwrap();
        assert_eq!(named, "Data source: a file.");
        assert!(!named.contains("instead"), "{named}");
        assert_eq!(opening_line(Source::None, Language::English), None);
        assert_eq!(
            with_opening_line("Agen ini bekerja.", Some("Sumber data: file.".into())),
            "Sumber data: file.\n\nAgen ini bekerja."
        );
    }

    #[test]
    fn a_change_asks_the_source_once_and_only_without_one() {
        let ask = |instruction: &str, description: &str, earlier: &[String]| {
            revision_question(instruction, description, earlier, Language::Indonesian)
        };
        assert!(ask("Cek daftar tagihan lebih dari 30 hari", "Pengingat tagihan", &[]).is_some());
        // Not twice.
        let earlier = vec![format!("{}\n\n- Satu lagi", question(Language::Indonesian))];
        assert_eq!(ask("Cek daftar tagihan lebih dari 30 hari", "Pengingat tagihan", &earlier), None);
        // The agent's own job already has a source.
        assert_eq!(ask("Cek daftar tagihan lebih dari 30 hari", BILLING, &[]), None);
        // The change names its source, or has no input data.
        assert_eq!(ask("Cek daftar tagihan dari email", "Pengingat tagihan", &[]), None);
        assert_eq!(ask("Buat pesannya lebih sopan", "Pengingat tagihan", &[]), None);
    }

    #[test]
    fn the_notes_follow_the_source() {
        assert!(request_note(Source::Open).unwrap().contains("pastes each run"));
        assert!(request_note(Source::Named(Kind::Email)).unwrap().contains("email plugin"));
        assert_eq!(request_note(Source::None), None);
        assert!(answer_note(Source::Named(Kind::Spreadsheet)).unwrap().contains("Needs"));
        assert!(answer_note(Source::Paste).unwrap().contains("start input"));
        assert_eq!(answer_note(Source::None), None);
        assert!(no_sending_note().contains("Do not offer"));
    }
}
