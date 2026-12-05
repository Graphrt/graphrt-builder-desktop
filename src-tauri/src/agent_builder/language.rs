//! The language the person writes to the builder in, so the builder answers in it and the
//! agent it makes (name, step titles, questions it asks, the text its model steps write)
//! speaks it too.
//!
//! A model asked to "answer in the language of the request" drifts back to English over a
//! long English prompt (gpt-4o-mini answered an Indonesian job in English, with English step
//! titles and an English greeting). Naming the language outright works, so the builder names
//! it when it can tell: Indonesian and English by their common words. For any other language
//! the request still says to write in the language of the person's own words.
//!
//! A change typed in the chat keeps the agent's language unless the change itself is clearly
//! in another one ("ok", "10" or a step name says nothing).

/// A language the builder can name in its prompts and its own sentences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Language {
    Indonesian,
    English,
    /// Not one of the above, or too short to tell.
    Unknown,
}

/// Common Indonesian words, including the everyday forms people type in chat ("tolong",
/// "bikin", "nya" after a word is split off by `words`).
const INDONESIAN_WORDS: &[&str] = &[
    "yang",
    "dan",
    "di",
    "ke",
    "dari",
    "untuk",
    "dengan",
    "ini",
    "itu",
    "tolong",
    "bikin",
    "buat",
    "buatkan",
    "kirim",
    "setiap",
    "tiap",
    "hari",
    "jam",
    "pagi",
    "sore",
    "malam",
    "lalu",
    "kalau",
    "jika",
    "saya",
    "kamu",
    "aku",
    "kami",
    "kita",
    "harus",
    "bisa",
    "akan",
    "sudah",
    "udah",
    "tidak",
    "gak",
    "nggak",
    "jangan",
    "ya",
    "juga",
    "atau",
    "seperti",
    "secara",
    "nya",
    "dll",
    "berbeda",
    "sama",
    "mulai",
    "cari",
    "carikan",
    "tambahkan",
    "ubah",
    "ganti",
    "hapus",
    "pakai",
    "pakailah",
    "lewat",
    "agar",
    "supaya",
    "semua",
    "para",
    "bisnis",
    "pelanggan",
    "pesan",
    "ringkas",
    "ringkasan",
    "laporan",
    "bulan",
    "minggu",
    "tahun",
    "nomor",
    "alamat",
    "hasil",
    "akhir",
];

/// Common English words.
const ENGLISH_WORDS: &[&str] = &[
    "the",
    "and",
    "to",
    "of",
    "a",
    "an",
    "in",
    "for",
    "with",
    "on",
    "at",
    "from",
    "by",
    "is",
    "are",
    "it",
    "this",
    "that",
    "please",
    "make",
    "send",
    "every",
    "each",
    "day",
    "morning",
    "evening",
    "then",
    "if",
    "when",
    "i",
    "you",
    "we",
    "my",
    "our",
    "your",
    "must",
    "should",
    "can",
    "will",
    "not",
    "don't",
    "never",
    "also",
    "or",
    "like",
    "find",
    "write",
    "add",
    "change",
    "remove",
    "use",
    "via",
    "all",
    "businesses",
    "customers",
    "message",
    "summary",
    "report",
    "month",
    "week",
    "number",
    "address",
    "result",
    "final",
];

/// The fewest common words a text needs before its language counts as known.
const MIN_COMMON_WORDS: usize = 2;

/// The language the message asks the written text of the report in, when it names one next to a
/// word for the text ("Narasinya Bahasa Inggris", "write it in English"). `None` when it names none.
/// The person writes to the builder in one language and may want the report in another.
pub(crate) fn text_language(request: &str) -> Option<Language> {
    const TEXT_WORDS: &[&str] = &[
        "narasi",
        "narasinya",
        "narrative",
        "laporan",
        "report",
        "teks",
        "text",
        "tulis",
        "write",
        "written",
        "ringkasan",
        "summary",
        "insight",
    ];
    let lowered = request.to_lowercase();
    for clause in lowered.split(['.', '!', '?', '\n', ';']) {
        let words: Vec<&str> = clause.split(|character: char| !character.is_alphanumeric()).collect();
        let named =
            if clause.contains("bahasa inggris") || clause.contains("in english") || clause.contains("dalam inggris") {
                Some(Language::English)
            } else if clause.contains("bahasa indonesia") || clause.contains("in indonesian") {
                Some(Language::Indonesian)
            } else {
                None
            };
        if let Some(language) =
            named.filter(|_| words.iter().any(|word| TEXT_WORDS.iter().any(|text| word.starts_with(text))))
        {
            return Some(language);
        }
    }
    None
}

/// The language `text` is written in, by its common words.
///
/// @example `detect("Setiap jam 10 pagi tolong scrape 10 bisnis") == Language::Indonesian`
/// @example `detect("Every day at 10 am find ten cafes") == Language::English`
/// @example `detect("ok") == Language::Unknown`
pub(crate) fn detect(text: &str) -> Language {
    let lowered = text.to_lowercase();
    let words: Vec<&str> = lowered
        .split(|character: char| !(character.is_alphanumeric() || character == '\''))
        .filter(|word| !word.is_empty())
        .collect();
    // "sekiranya", "web nya": the `-nya` suffix is Indonesian whatever the stem.
    let suffixed = words.iter().filter(|word| word.len() > 4 && word.ends_with("nya")).count();
    let indonesian = words.iter().filter(|word| INDONESIAN_WORDS.contains(word)).count() + suffixed;
    let english = words.iter().filter(|word| ENGLISH_WORDS.contains(word)).count();
    if indonesian.max(english) < MIN_COMMON_WORDS {
        return Language::Unknown;
    }
    // Indonesian requests borrow English words ("scrape", "landing page", "chatbot"); the
    // reverse is rare, so a tie goes to Indonesian.
    if indonesian >= english {
        Language::Indonesian
    } else {
        Language::English
    }
}

/// The language of a change typed in the chat: its own when it is clear, else the agent's
/// (from the job it was built from).
pub(crate) fn of_change(instruction: &str, agent_description: &str) -> Language {
    match detect(instruction) {
        Language::Unknown => detect(agent_description),
        known => known,
    }
}

impl Language {
    /// The short code a saved plan keeps: "id", "en", or "" when unknown.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Language::Indonesian => "id",
            Language::English => "en",
            Language::Unknown => "",
        }
    }

    /// The language of a [`Self::code`]; anything else is unknown.
    pub(crate) fn from_code(code: &str) -> Self {
        match code {
            "id" => Language::Indonesian,
            "en" => Language::English,
            _ => Language::Unknown,
        }
    }

    /// The language's English name, as the prompts name it.
    pub(crate) fn name(self) -> Option<&'static str> {
        match self {
            Language::Indonesian => Some("Indonesian"),
            Language::English => Some("English"),
            Language::Unknown => None,
        }
    }

    /// The line added to a build or change request that says which language to write in.
    ///
    /// @example `Language::Indonesian.request_line()` names Indonesian for the reply and the agent.
    #[cfg(test)]
    pub(crate) fn request_line(self) -> String {
        self.request_line_for(None)
    }

    /// [`request_line`](Self::request_line) when the person asked for the text the model steps write
    /// in `text` (see [`text_language`]): the prompts of those steps are written in it, so what they
    /// write and what they are told agree, and the rest stays in the person's own language.
    pub(crate) fn request_line_for(self, text: Option<Language>) -> String {
        let text_line = match (text.filter(|text| *text != self && *text != Language::Unknown), self.name()) {
            (Some(text), Some(own)) => format!(
                " The person asked for the text the model steps write (the report, the messages) in {text}: write \
                 the prompts of those steps, every instruction in them and the instruction files they use, in {text}, \
                 not in {own}, and name {text} in them. Everything else a person reads stays in {own}.",
                text = text.name().unwrap_or_default()
            ),
            _ => String::new(),
        };
        let language = match self.name() {
            Some(name) => format!("{name}, the language the person wrote in"),
            None => "the language the person wrote the request in".to_owned(),
        };
        format!(
            "Language: write everything a person reads in {language}: your opening sentences and questions, the \
             agent name, step titles, input labels, approval texts and buttons, and the prompts of model steps (say \
             the language in them, so what the agent writes is in it too). Technical names stay in English: ids, \
             `env` names, output names and YAML keys.{text_line}"
        )
    }

    /// The line added to a planning request (the guided path) that says which language to write in.
    pub(crate) fn plan_line(self) -> String {
        match self.name() {
            Some(name) => format!(
                "Language: the person wrote in {name}. Write the summary, name, questions, labels, titles and \
                 approval questions in {name}, and end every \"write\" instruction with \"Write in {name}.\""
            ),
            None => "Language: write the summary, name, questions, labels, titles and approval questions in the \
                     language of the job, and say that language in every \"write\" instruction."
                .to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER_JOB: &str = "Setiap jam 10 pagi tolong scrape 10 bisnis di bandar lampung yang sekira nya butuh \
                             digitalisasi mulai dari landing page, chatbot dll. Lalu kamu bikin sapaan yang soft dan \
                             warm dan bukan ai slop untuk promote secara halus jasa catalsytlabs, web nya \
                             https://catalystlabs.id Setiap hari harus berbeda beda ya jadi tidak sama";

    #[test]
    fn an_indonesian_job_with_english_words_is_indonesian() {
        assert_eq!(detect(OWNER_JOB), Language::Indonesian);
        assert_eq!(detect("Ringkas berita teknologi tiap pagi"), Language::Indonesian);
        assert_eq!(detect("Tambahkan juga nomor telepon bisnisnya di hasil akhir."), Language::Indonesian);
    }

    #[test]
    fn an_english_job_is_english() {
        assert_eq!(
            detect("Every day at 10 am please find 10 businesses in Bandar Lampung and write a warm greeting"),
            Language::English
        );
        assert_eq!(detect("Also add the business phone number to the final result."), Language::English);
    }

    #[test]
    fn short_or_other_text_is_unknown() {
        assert_eq!(detect("ok"), Language::Unknown);
        assert_eq!(detect("10"), Language::Unknown);
        assert_eq!(detect(""), Language::Unknown);
        assert_eq!(detect("Envía un resumen cada mañana"), Language::Unknown);
    }

    #[test]
    fn a_change_keeps_the_agents_language_unless_it_is_clearly_another() {
        assert_eq!(of_change("ok", OWNER_JOB), Language::Indonesian);
        assert_eq!(of_change("Also add the phone number to the result", OWNER_JOB), Language::English);
        assert_eq!(of_change("lebih singkat ya", "Send me a summary every morning"), Language::English);
        assert_eq!(of_change("tolong bikin lebih singkat ya", "Send me a summary every morning"), Language::Indonesian);
    }

    #[test]
    fn the_language_of_the_text_is_read_next_to_a_word_for_the_text() {
        let p1 = "Narasinya Bahasa Inggris, per negara dan per segmen, gaya singkat dan yakin. Semua angka dari data";
        assert_eq!(text_language(p1), Some(Language::English));
        assert_eq!(text_language("Write it in English, no semicolons"), Some(Language::English));
        assert_eq!(text_language("Laporannya dalam bahasa Indonesia ya"), Some(Language::Indonesian));
        assert_eq!(text_language("Kirim lewat email setiap pagi"), None);
        assert_eq!(text_language("Tampilkan nama negara dalam bahasa inggris di kolom"), None);
    }

    #[test]
    fn a_text_in_another_language_than_the_persons_is_named_in_the_request_line() {
        let line = Language::Indonesian.request_line_for(Some(Language::English));
        assert!(
            line.contains("text the model steps write") && line.contains("in English, not in Indonesian"),
            "{line}"
        );
        assert_eq!(
            Language::Indonesian.request_line_for(Some(Language::Indonesian)),
            Language::Indonesian.request_line()
        );
        assert_eq!(Language::Indonesian.request_line_for(None), Language::Indonesian.request_line());
    }

    #[test]
    fn the_request_line_names_the_language_and_keeps_technical_names_english() {
        let indonesian = Language::Indonesian.request_line();
        assert!(indonesian.contains("in Indonesian, the language the person wrote in"), "{indonesian}");
        assert!(indonesian.contains("prompts of model steps"), "{indonesian}");
        assert!(indonesian.contains("`env` names"), "{indonesian}");
        assert!(Language::Indonesian.plan_line().contains("\"Write in Indonesian.\""));
        let unknown = Language::Unknown.request_line();
        assert!(unknown.contains("the language the person wrote the request in"), "{unknown}");
    }
}
