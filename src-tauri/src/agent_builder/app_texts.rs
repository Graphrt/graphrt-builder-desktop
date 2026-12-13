//! Text the app itself writes into an agent (titles of the steps it adds, the buttons of
//! its questions), in the language the person wrote the job in.
//!
//! The model writes the person's own steps in their language (`language`); the steps the
//! app adds or names were English ("Ask me before continuing", "Approve", "Keep the first
//! part of what was found") in an otherwise Indonesian agent. Indonesian has its own words
//! here; any other language keeps English. UI labels are not here: they follow the app's
//! language setting.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::language::Language;

/// A text the app writes into an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppText {
    /// The approve button of a question the app adds.
    Approve,
    /// The skip button of a question the app adds.
    Skip,
    /// The title of the question the app adds before a sending step: "Ask before: <step>".
    AskBefore,
    /// A step that keeps the first part of a looked-up page or plugin data.
    KeepFirstPart,
    /// A chatbot's reply step.
    SendTheReply,
    /// A closing writing step the app adds.
    WriteTheResult,
    /// The chatbot hand-over steps.
    DecideHandOver,
    HandOverToTheOwner,
    WhyTheOwnerTakesOver,
}

impl AppText {
    /// The text in `language` (Indonesian, else English).
    pub(crate) fn in_language(self, language: Language) -> &'static str {
        let indonesian = language == Language::Indonesian;
        match (self, indonesian) {
            (Self::Approve, false) => "Approve",
            (Self::Approve, true) => "Setujui",
            (Self::Skip, false) => "Skip",
            (Self::Skip, true) => "Lewati",
            (Self::AskBefore, false) => "Ask before",
            (Self::AskBefore, true) => "Tanya dulu sebelum",
            (Self::KeepFirstPart, false) => "Keep the first part of what was found",
            (Self::KeepFirstPart, true) => "Ambil bagian awal dari yang ditemukan",
            (Self::SendTheReply, false) => "Send the reply",
            (Self::SendTheReply, true) => "Kirim balasan",
            (Self::WriteTheResult, false) => "Write the result",
            (Self::WriteTheResult, true) => "Tulis hasilnya",
            (Self::DecideHandOver, false) => "Decide whether the owner takes over",
            (Self::DecideHandOver, true) => "Putuskan apakah pemilik mengambil alih",
            (Self::HandOverToTheOwner, false) => "Hand over to the owner?",
            (Self::HandOverToTheOwner, true) => "Serahkan ke pemilik?",
            (Self::WhyTheOwnerTakesOver, false) => "Why the owner takes over",
            (Self::WhyTheOwnerTakesOver, true) => "Alasan pemilik mengambil alih",
        }
    }
}

/// The title the app gives a step of `kind` that the model left untitled, in `language`;
/// `None` when the app's usual name (`flow::summary::fallback_title`, English) stays.
///
/// @example `untitled_step_title("human-input", Language::Indonesian) == Some("Tanya saya dulu sebelum lanjut")`
pub(crate) fn untitled_step_title(kind: &str, language: Language) -> Option<&'static str> {
    if language != Language::Indonesian {
        return None;
    }
    Some(match kind {
        "llm" => "Tanya model AI",
        "agent" => "Jalankan agen",
        "question-classifier" => "Pilah ke kategori",
        "parameter-extractor" => "Ambil rinciannya",
        "http-request" => "Permintaan HTTP",
        "human-input" => "Tanya saya dulu sebelum lanjut",
        "iteration" => "Untuk setiap item",
        "loop" => "Ulangi",
        "if-else" => "Cek kondisi",
        "template-transform" => "Susun teks",
        "variable-aggregator" => "Gabungkan hasil",
        "assigner" | "variable-assigner" => "Simpan nilai",
        "list-operator" => "Saring daftar",
        "answer" => "Balas",
        "tool" => "Pakai alat",
        "code" => "Jalankan kode",
        "delay" => "Tunggu sebentar",
        _ => return None,
    })
}

/// Kinds whose steps the person never sees as steps, so they need no title.
const UNSHOWN_KINDS: &[&str] = &["start", "end", "iteration-start", "loop-start"];

/// `flow_yaml` with a title in `language` on every step the model left untitled, so the
/// Steps list does not show the app's English fallback ("Ask me before continuing") in an
/// Indonesian agent. Returned as it is for other languages, or when nothing is untitled.
pub(crate) fn title_untitled_steps(flow_yaml: String, language: Language) -> String {
    if language != Language::Indonesian {
        return flow_yaml;
    }
    let Ok(mut document) = serde_saphyr::from_str::<serde_json::Value>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(serde_json::Value::as_array_mut) else {
        return flow_yaml;
    };
    let mut titled = 0;
    for node in nodes.iter_mut() {
        let Some(fields) = node.as_object_mut() else { continue };
        let kind = fields.get("type").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        let has_title =
            fields.get("title").and_then(serde_json::Value::as_str).is_some_and(|title| !title.trim().is_empty());
        if has_title || UNSHOWN_KINDS.contains(&kind.as_str()) {
            continue;
        }
        if let Some(title) = untitled_step_title(&kind, language) {
            fields.insert("title".into(), serde_json::Value::String(title.to_owned()));
            titled += 1;
        }
    }
    if titled == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&document) {
        Ok(yaml) => yaml,
        Err(error) => {
            log::warn!("could not write the document back after titling its steps: {error}");
            flow_yaml
        }
    }
}

#[derive(Debug, Deserialize)]
struct AppTitles {
    titles: BTreeMap<String, String>,
    prefixes: BTreeMap<String, String>,
}

fn app_titles() -> &'static AppTitles {
    static PARSED: OnceLock<AppTitles> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<AppTitles>(include_str!("app_titles.yaml")).unwrap_or_else(|error| {
            log::error!("app_titles.yaml is not valid: {error}");
            AppTitles { titles: BTreeMap::new(), prefixes: BTreeMap::new() }
        })
    })
}

/// The Indonesian title of a step the app added, when `title` is the English one it wrote.
fn indonesian_app_title(title: &str) -> Option<String> {
    let known = app_titles();
    if let Some(indonesian) = known.titles.get(title) {
        return Some(indonesian.clone());
    }
    known.prefixes.iter().find_map(|(english, indonesian)| {
        title.strip_prefix(english.as_str()).filter(|rest| !rest.is_empty()).map(|rest| format!("{indonesian}{rest}"))
    })
}

/// How many steps of `flow_yaml` still have the English title of a step the app adds: what an Indonesian agent
/// ([`localize_app_titles`]) should have none of (the measure of `live_eval::rca_replay`).
#[cfg(test)]
pub(crate) fn english_app_titles(flow_yaml: &str) -> usize {
    let Ok(document) = serde_saphyr::from_str::<serde_json::Value>(flow_yaml) else { return 0 };
    document
        .pointer("/graph/nodes")
        .and_then(serde_json::Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|node| node.get("title").and_then(serde_json::Value::as_str))
                .filter(|title| indonesian_app_title(title).is_some())
                .count()
        })
        .unwrap_or_default()
}

/// `flow_yaml` with the English titles of the steps the app adds (`app_titles.yaml`) in Indonesian, for an Indonesian
/// agent: the model wrote the person's steps in their language and the app's own stayed English in the same list (item 378's
/// rerun 6, uc03: "Make sure every number of the text is in the facts" between steps in Indonesian). Returned as it is for
/// other languages, or when nothing is English.
pub(crate) fn localize_app_titles(flow_yaml: String, language: Language) -> String {
    if language != Language::Indonesian {
        return flow_yaml;
    }
    let Ok(mut document) = serde_saphyr::from_str::<serde_json::Value>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(serde_json::Value::as_array_mut) else {
        return flow_yaml;
    };
    let mut changed = 0;
    for node in nodes.iter_mut() {
        let Some(fields) = node.as_object_mut() else { continue };
        let Some(indonesian) = fields.get("title").and_then(serde_json::Value::as_str).and_then(indonesian_app_title)
        else {
            continue;
        };
        fields.insert("title".into(), serde_json::Value::String(indonesian));
        changed += 1;
    }
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&document) {
        Ok(yaml) => yaml,
        Err(error) => {
            log::warn!("could not write the document back after translating the titles of the app's steps: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNTITLED: &str = "version: \"1\"
name: t
graph:
  nodes:
    - id: start
      type: start
      variables: []
    - id: write
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: Tulis sapaan }
    - id: check
      type: human-input
      prompt: \"Kirim? {{#write.text#}}\"
      actions:
        - { id: send, title: Kirim }
    - id: end
      type: end
      outputs: []
  edges:
    - { source: start, target: write }
    - { source: write, target: check }
    - { source: check, target: end, handle: send }
";

    #[test]
    fn untitled_steps_of_an_indonesian_agent_get_indonesian_titles() {
        let titled = title_untitled_steps(UNTITLED.to_owned(), Language::Indonesian);
        let summary = crate::flow::summarize_flow(&titled).unwrap();
        let titles: Vec<&str> = summary.steps.iter().map(|step| step.title.as_str()).collect();
        assert_eq!(titles, ["Tanya model AI", "Tanya saya dulu sebelum lanjut"]);
        assert!(!titled.contains("title: start"), "start and end stay untitled");
    }

    #[test]
    fn other_languages_and_titled_steps_are_left_alone() {
        assert_eq!(title_untitled_steps(UNTITLED.to_owned(), Language::English), UNTITLED);
        assert_eq!(title_untitled_steps(UNTITLED.to_owned(), Language::Unknown), UNTITLED);
        let titled = UNTITLED
            .replace("    - id: write\n      type: llm\n", "    - id: write\n      type: llm\n      title: Tulis\n");
        let again = title_untitled_steps(titled, Language::Indonesian);
        assert!(again.contains("title: Tulis"));
    }

    #[test]
    fn app_texts_have_indonesian_words() {
        assert_eq!(AppText::Approve.in_language(Language::Indonesian), "Setujui");
        assert_eq!(AppText::Approve.in_language(Language::English), "Approve");
        assert_eq!(AppText::KeepFirstPart.in_language(Language::Unknown), "Keep the first part of what was found");
    }

    #[test]
    fn the_steps_the_app_adds_have_indonesian_titles_in_an_indonesian_agent_and_the_models_titles_stay() {
        let flow = "graph:\n  nodes:\n    - { id: a, type: text-check, title: Make sure no email or phone number is left }\n    - { id: b, type: excel-csv.read, title: Read the tab Ringkasan }\n    - { id: c, type: llm, title: Make sure the model is happy }\n    - { id: d, type: llm, title: Tulis rekap }\n  edges: []\n";
        assert_eq!(english_app_titles(flow), 2);
        let localized = localize_app_titles(flow.to_owned(), Language::Indonesian);
        assert!(localized.contains("Pastikan tidak ada email atau nomor telepon yang tersisa"), "{localized}");
        assert!(localized.contains("Baca tab Ringkasan"), "{localized}");
        // A title the model wrote that is not one of the app's is not touched, and the document is the same afterwards.
        assert!(localized.contains("Make sure the model is happy") && localized.contains("Tulis rekap"), "{localized}");
        assert_eq!(english_app_titles(&localized), 0);
        assert_eq!(localize_app_titles(localized.clone(), Language::Indonesian), localized);
        assert_eq!(localize_app_titles(flow.to_owned(), Language::English), flow);
    }
}
