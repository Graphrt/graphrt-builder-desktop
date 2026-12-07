//! What a report's narrative step is told about its entries.
//!
//! A fifth retest asked for a narrative "per country and per segment". The report came back with
//! one general entry for the segments, entries titled with codes (`ID`, `PH`) and a block label
//! (`AuroraRun.id`). A model fills `items` with whatever title is nearest in the facts unless it is
//! told what a title is, and it writes one entry per thing only when its instruction names each
//! thing the person asked for. The request says which things (`per country`, `per segment`), so
//! the app reads them from it and adds one sentence, once, to the step's last user message:
//! an entry for each thing the instruction does not name yet, and a title in words.
//!
//! The sentence is written once and recognised by its words in any later round (also when a model
//! reworded it), so rounds and revisions never stack it. It joins the paragraph of the coverage line
//! of `block_checks` when that is the last one, so a step has one helper paragraph, not two.

use regex::Regex;
use serde_json::{json, Value as Json};

use super::language::Language;
use super::sql_checks::read_paths;

/// A kind of entry a request can name, in both languages.
struct Unit {
    english: &'static str,
    indonesian: &'static str,
    /// Words of the request that name it (singular and plural).
    words: &'static [&'static str],
}

const UNITS: &[Unit] = &[
    Unit { english: "country", indonesian: "negara", words: &["country", "countries", "negara"] },
    Unit { english: "segment", indonesian: "segmen", words: &["segment", "segments", "segmen"] },
    Unit { english: "brand", indonesian: "merek", words: &["brand", "brands", "merek"] },
    Unit { english: "storefront", indonesian: "storefront", words: &["storefront", "storefronts"] },
    Unit { english: "store", indonesian: "toko", words: &["store", "stores", "toko"] },
];

const DISTRIBUTIVE: &str = r"(?:per|each|every|by|tiap|setiap|masing-masing)";

impl Unit {
    fn name(&self, language: Language) -> &'static str {
        match language {
            Language::Indonesian => self.indonesian,
            _ => self.english,
        }
    }

    fn pattern(&self) -> String {
        format!(r"\b{DISTRIBUTIVE}\s+(?:{})\b", self.words.join("|"))
    }

    /// Whether `request` asks for something per this kind of entry ("per segment", "tiap negara").
    fn asked_in(&self, request: &str) -> bool {
        Regex::new(&self.pattern()).is_ok_and(|pattern| pattern.is_match(request))
    }

    /// Whether the instruction (lowercase) already names an entry for each of this kind.
    fn named_in(&self, instruction: &str) -> bool {
        let words = self.words.join("|");
        Regex::new(&format!(
            r"\b{DISTRIBUTIVE}\s+(?:\w+\s+)?(?:{words})\b|\bone\s+\w+\s+(?:for|per)\s+(?:each|every)\s+(?:{words})\b"
        ))
        .is_ok_and(|pattern| pattern.is_match(instruction))
    }
}

/// Words of a title instruction, in either language, that a rewording keeps.
const TITLE_MARKERS: &[&str] = &[
    "spelled out",
    "spell out",
    "readable name",
    "title in words",
    "nama yang mudah dibaca",
    "dieja",
    "judul dalam kata",
];

/// Words of the sentence about a name list that holds blocks of another brand, in either language.
const OTHER_BRAND_MARKERS: &[&str] = &["another brand", "merek lain"];

/// Words of the sentence that puts a country's segments next to the country, in either language.
/// Words by which the sentence about what a `status` is is recognised, in either language.
const STATUS_MARKERS: &[&str] = &["plain sentences", "kalimat biasa"];

/// Words of a request that ask for a recommendation at the end of each part.
const ADVICE_WORDS: &[&str] = &["recommendation", "advice", "suggestion", "saran", "rekomendasi", "usulan"];

const NESTED_MARKERS: &[&str] = &["right after that country", "tepat setelah negara itu"];

/// The words by which the app's coverage paragraph (`block_checks`) is recognised.
const COVERAGE_MARKERS: &[&str] = &["one entry for each of these names", "satu entri untuk setiap nama ini"];

fn units_asked(request: &str) -> Vec<&'static Unit> {
    let lowered = request.to_lowercase();
    UNITS.iter().filter(|unit| unit.asked_in(&lowered)).collect()
}

/// Whether the step writes `items` with a `title` each: the narrative of a report.
fn writes_titled_items(step: &Json) -> bool {
    step.pointer("/structured_output/schema/properties")
        .and_then(Json::as_object)
        .is_some_and(|properties| properties.values().any(|field| field.pointer("/items/properties/title").is_some()))
}

fn join_names(names: &[&str], language: Language) -> String {
    let and = match language {
        Language::Indonesian => "dan",
        _ => "and",
    };
    match names {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} {and} {last}", rest.join(", ")),
    }
}

/// The sentence for `step`, or `None` when its instruction already says all of it.
fn sentence(step: &Json, request: &str, language: Language) -> Option<String> {
    let told = step.get("prompt_template").map(Json::to_string).unwrap_or_default().to_lowercase();
    let asked = units_asked(request);
    let missing: Vec<&Unit> = asked.iter().copied().filter(|unit| !unit.named_in(&told)).collect();
    let covered_already = asked.len() > missing.len();
    let mut parts: Vec<String> = Vec::new();
    if !missing.is_empty() {
        let names: Vec<&str> = missing.iter().map(|unit| unit.name(language)).collect();
        parts.push(match (language, covered_already) {
            (Language::Indonesian, true) => {
                format!("Tulis juga satu entri untuk setiap {}, tidak ada yang terlewat.", join_names(&names, language))
            }
            (Language::Indonesian, false) => {
                format!("Tulis satu entri untuk setiap {}, tidak ada yang terlewat.", join_names(&names, language))
            }
            (_, true) => format!("Also write one entry for each {}, none left out.", join_names(&names, language)),
            (_, false) => format!("Write one entry for each {}, none left out.", join_names(&names, language)),
        });
    }
    let both = asked.iter().any(|unit| unit.english == "country") && asked.iter().any(|unit| unit.english == "segment");
    if both && !NESTED_MARKERS.iter().any(|marker| told.contains(marker)) {
        parts.push(match language {
            Language::Indonesian => "Taruh entri segmen sebuah negara tepat setelah negara itu, dan sebut negaranya di judul tiap segmen.".to_owned(),
            _ => "Put the entries for the segments of a country right after that country's entry, and name the country in each segment's title.".to_owned(),
        });
    }
    let reads_names = told.contains(".data.names#") || told.contains(".data.digest#");
    let asks_country = asked.iter().any(|unit| unit.english == "country");
    if asks_country && reads_names && !OTHER_BRAND_MARKERS.iter().any(|marker| told.contains(marker)) {
        parts.push(match language {
            Language::Indonesian => "Daftar nama bisa memuat blok merek lain: tulis entri hanya untuk nama yang negara di fakta, dan hitung jumlah negara dari fakta, bukan dari daftar nama.".to_owned(),
            _ => "The list of names can hold the blocks of another brand: write an entry only for a name that is a country of the facts, and count the countries from the facts, not from the list of names.".to_owned(),
        });
    }
    if !TITLE_MARKERS.iter().any(|marker| told.contains(marker)) {
        let kinds: Vec<&str> = asked.iter().map(|unit| unit.name(language)).collect();
        parts.push(match language {
            Language::Indonesian => {
                let kind = if kinds.is_empty() { "nama".to_owned() } else { join_names(&kinds, language) };
                format!("Beri tiap entri judul berupa {kind} yang dieja lengkap, bukan kode atau label dari sheet.")
            }
            _ => {
                let kind = if kinds.is_empty() { "name".to_owned() } else { kinds.join(" or ") };
                format!("Give each entry a title in words (the {kind} spelled out), never a code or a label copied from a sheet.")
            }
        });
    }
    if !STATUS_MARKERS.iter().any(|marker| told.contains(marker)) {
        let advice = {
            let lowered = request.to_lowercase();
            ADVICE_WORDS.iter().any(|word| lowered.contains(word))
        };
        parts.push(match (language, advice) {
            (Language::Indonesian, true) => "Tulis `status` tiap entri dalam kalimat biasa yang dibaca manajer, angkanya ditulis dengan angka persis seperti di fakta dan apa yang dihitung disebut dengan kata (bukan nama kolom dengan garis bawah), dan akhiri dengan satu kalimat saran konkret yang hanya bersandar pada fakta. `summary` berisi temuan utama laporan beserta angkanya, bukan daftar pengecekan yang dilakukan.".to_owned(),
            (Language::Indonesian, false) => "Tulis `status` tiap entri dalam kalimat biasa yang dibaca manajer, angkanya ditulis dengan angka persis seperti di fakta dan apa yang dihitung disebut dengan kata (bukan nama kolom dengan garis bawah). `summary` berisi temuan utama laporan beserta angkanya, bukan daftar pengecekan yang dilakukan.".to_owned(),
            (_, true) => "Write the `status` of each entry in plain sentences a manager reads, writing each number as digits exactly as in the facts and naming what it counts in words (never a column name with an underscore), and end it with one sentence of concrete advice that rests on the facts only. The `summary` gives the main findings of the report with their numbers, never a list of the checks that were done.".to_owned(),
            (_, false) => "Write the `status` of each entry in plain sentences a manager reads, writing each number as digits exactly as in the facts and naming what it counts in words (never a column name with an underscore). The `summary` gives the main findings of the report with their numbers, never a list of the checks that were done.".to_owned(),
        });
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// What a title is told to be, in both languages, as the model's own sentence about it: the block
/// name of the tab (`AuroraRun.id`), which is the opposite of the title in words the app asks for.
fn conflicting_title_patterns() -> &'static [(Regex, bool)] {
    static PATTERNS: std::sync::LazyLock<Vec<(Regex, bool)>> = std::sync::LazyLock::new(|| {
        // The flag says the match starts a sentence-like clause ("Title each entry ...") and not a noun ("a title ...").
        [
            (r"(?i)\ba title (?:that )?(?:matches|matching|equal to|equals|is the same as|same as|identical to|taken from)(?: exactly)? (?:the )?(?:block|tab|sheet|label)(?: name| label| title| heading)?s?", false),
            (r"(?i)\btitle(?:d)? each entry (?:with|by|using) the (?:raw )?(?:block|tab|sheet|label) (?:name|label|title)s?", true),
            (r"(?i)\buse the (?:block|tab|sheet) names? as (?:the )?titles?", true),
            (r"(?i)\bjudul(?: tiap entri)? (?:yang )?(?:sama dengan|sesuai dengan|cocok dengan|mengikuti) nama (?:blok|tab|sheet)", false),
        ]
        .iter()
        .filter_map(|(pattern, clause)| Regex::new(pattern).ok().map(|regex| (regex, *clause)))
        .collect()
    });
    &PATTERNS
}

/// The model's own wording that makes a title the block name, replaced by the title in words (the
/// fix of one rule: a sentence for the block name and another for the words made the model follow
/// the first, and entries came back titled `AuroraRun.id`).
fn reword_conflicting_titles(text: &str, request: &str, language: Language) -> String {
    let kinds: Vec<&str> = units_asked(request).iter().map(|unit| unit.name(language)).collect();
    let kind = if kinds.is_empty() {
        None
    } else {
        Some(kinds.join(match language {
            Language::Indonesian => " atau ",
            _ => " or ",
        }))
    };
    let mut text = text.to_owned();
    for (pattern, clause) in conflicting_title_patterns() {
        let replacement = match (language, kind.as_deref(), clause) {
            (Language::Indonesian, Some(kind), _) => {
                format!("judul dalam kata ({kind} dieja lengkap, bukan nama blok)")
            }
            (Language::Indonesian, None, _) => "judul dalam kata (nama dieja lengkap, bukan nama blok)".to_owned(),
            (_, Some(kind), true) => {
                format!("Title each entry in words (the {kind} spelled out, never the block name)")
            }
            (_, None, true) => "Title each entry in words (the name spelled out, never the block name)".to_owned(),
            (_, Some(kind), false) => format!("a title in words (the {kind} spelled out, never the block name)"),
            (_, None, false) => "a title in words (the name spelled out, never the block name)".to_owned(),
        };
        text = pattern.replace_all(&text, replacement.as_str()).into_owned();
    }
    text
}

/// `flow_yaml` with the sentence added to the last user message of each `llm` step that writes
/// titled `items` from the facts of a data step (`duckdb.query`, `excel-csv.*`).
pub(super) fn add_entry_lines(flow_yaml: String, request: &str, language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let sources: Vec<String> = nodes
        .iter()
        .filter(|node| {
            node.get("type")
                .and_then(Json::as_str)
                .is_some_and(|kind| kind == "duckdb.query" || kind.starts_with("excel-csv."))
        })
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    let mut added = 0;
    for step in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        if !writes_titled_items(step) {
            continue;
        }
        let Some(messages) = step.get("prompt_template").and_then(Json::as_array) else { continue };
        let told = Json::Array(messages.clone());
        if !sources.iter().any(|id| !read_paths(&told, id).is_empty()) {
            continue;
        }
        // One rule for titles: the model's "title that matches the block name" goes.
        let mut reworded = false;
        if let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) {
            for message in messages.iter_mut() {
                let Some(text) = message.get("text").and_then(Json::as_str) else { continue };
                let mended = reword_conflicting_titles(text, request, language);
                if mended != text {
                    message["text"] = json!(mended);
                    reworded = true;
                }
            }
        }
        if reworded {
            added += 1;
        }
        let Some(line) = sentence(step, request, language) else { continue };
        let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) else { continue };
        let last_user =
            messages.iter_mut().rev().find(|message| message.get("role").and_then(Json::as_str) == Some("user"));
        match last_user {
            Some(message) => {
                let text = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
                let last_paragraph = text.rsplit("\n\n").next().unwrap_or_default().to_lowercase();
                let joins_coverage = COVERAGE_MARKERS.iter().any(|marker| last_paragraph.contains(marker));
                message["text"] =
                    json!(if joins_coverage { format!("{text} {line}") } else { format!("{text}\n\n{line}") });
            }
            None => messages.push(json!({ "role": "user", "text": line })),
        }
        added += 1;
    }
    if added == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} narrative step(s) now say what their entries and titles are");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the entry lines: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
