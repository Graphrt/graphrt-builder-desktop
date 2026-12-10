//! What a trial run of the agent made, read for the checks: the text of its results, the slides of the decks it wrote
//! and the names of its files.
//!
//! The app's own checks read all of it on this computer. The judge model gets [`Evidence::for_judge`] only: the text
//! results and the slide texts with personal data masked (the detector of graphrt's `pii_guard`), and of a spreadsheet
//! only its name. The cells of the person's example files are never part of it.

use serde_json::Value as Json;

use crate::agent_builder::example_pairs::facts::Facts;
use crate::agent_builder::file_structure::{self, DeckFacts};

/// One text the agent made: the value of an end step, or the text of a document it wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub source: String,
    pub text: String,
}

/// What one run made.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Evidence {
    pub texts: Vec<Piece>,
    /// The decks it wrote, by file name.
    pub decks: Vec<(String, DeckFacts)>,
    /// The names of every file it wrote.
    pub files: Vec<String>,
}

fn extension(name: &str) -> String {
    std::path::Path::new(name).extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_spreadsheet(name: &str) -> bool {
    matches!(extension(name).as_str(), "xlsx" | "xlsm" | "xls" | "csv" | "tsv" | "parquet")
}

/// The texts of a JSON value: its strings, one per line.
fn strings_of(value: &Json, into: &mut Vec<String>) {
    match value {
        Json::String(text) if !text.trim().is_empty() => into.push(text.trim().to_owned()),
        Json::Array(items) => items.iter().for_each(|item| strings_of(item, into)),
        Json::Object(fields) => fields.values().for_each(|item| strings_of(item, into)),
        _ => {}
    }
}

impl Evidence {
    /// Reads what a run made: the outputs of its end steps (`end_outputs`, by step id) and the files it wrote.
    pub(crate) async fn read(end_outputs: &[(String, Json)], files: &[(String, Vec<u8>)]) -> Self {
        let mut evidence = Self::default();
        for (id, value) in end_outputs {
            let mut lines = Vec::new();
            strings_of(value, &mut lines);
            if !lines.is_empty() {
                evidence.texts.push(Piece { source: format!("result of step {id}"), text: lines.join("\n") });
            }
        }
        for (name, bytes) in files {
            evidence.files.push(name.clone());
            if extension(name) == "pptx" {
                if let Some(deck) = deck_of(bytes) {
                    evidence.decks.push((name.clone(), deck));
                }
                continue;
            }
            if is_spreadsheet(name) {
                // Kept for the app's checks only (a value named in a table counts); never sent to the judge.
                if let Ok(facts) = Facts::from_bytes(name, bytes.clone()).await {
                    evidence.texts.push(Piece { source: format!("table {name}"), text: facts.text });
                }
                continue;
            }
            match Facts::from_bytes(name, bytes.clone()).await {
                Ok(facts) => evidence.texts.push(Piece { source: format!("file {name}"), text: facts.text }),
                Err(error) => log::info!("the check against the request skips {name}: {error}"),
            }
        }
        evidence
    }

    /// Every paragraph the run made, with where it is (`slide 3 of report.pptx`, `result of step write`).
    pub(crate) fn paragraphs(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for piece in &self.texts {
            found.extend(
                piece
                    .text
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(|line| (piece.source.clone(), line.to_owned())),
            );
        }
        for (name, deck) in &self.decks {
            for slide in &deck.slides {
                let place = format!("slide {} of {name}", slide.number);
                found.extend(
                    slide.texts.iter().filter(|text| !text.trim().is_empty()).map(|text| (place.clone(), text.clone())),
                );
                for table in &slide.tables {
                    found.extend(table.cells.iter().map(|row| (place.clone(), row.join(" | "))));
                }
            }
        }
        found
    }

    /// Every text the run made, the slides included, for the app's own checks.
    pub(crate) fn all_text(&self) -> String {
        let mut parts: Vec<String> = self.texts.iter().map(|piece| piece.text.clone()).collect();
        for (_, deck) in &self.decks {
            for slide in &deck.slides {
                parts.push(slide_text(slide));
            }
        }
        parts.join("\n")
    }

    /// What the judge reads: the text results and the slides, personal data masked, cut to `max_chars`. Spreadsheets
    /// are named, not read.
    pub(crate) fn for_judge(&self, max_chars: usize) -> String {
        let mut parts = Vec::new();
        for piece in self.texts.iter().filter(|piece| !piece.source.starts_with("table ")) {
            parts.push(format!("## {}\n{}", piece.source, piece.text));
        }
        for (name, deck) in &self.decks {
            for slide in &deck.slides {
                let title = slide.title.as_deref().unwrap_or("");
                parts.push(format!("## {name}, slide {} {title}\n{}", slide.number, slide_text(slide)));
            }
        }
        let tables: Vec<&String> = self.files.iter().filter(|name| is_spreadsheet(name)).collect();
        if !tables.is_empty() {
            parts.push(format!(
                "## Tables written (not shown)\n{}",
                tables.iter().map(|name| name.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
        if parts.is_empty() {
            return "(the run made no text and no file)".to_owned();
        }
        cut(&mask(&parts.join("\n\n")), max_chars)
    }
}

/// The text of a slide: its boxes, then its tables row by row.
pub(crate) fn slide_text(slide: &file_structure::SlideFacts) -> String {
    let mut lines: Vec<String> = slide.texts.clone();
    for table in &slide.tables {
        lines.extend(table.cells.iter().map(|row| row.join(" | ")));
    }
    lines.join("\n")
}

fn deck_of(bytes: &[u8]) -> Option<DeckFacts> {
    let folder = tempfile::tempdir().ok()?;
    let path = folder.path().join("deck.pptx");
    std::fs::write(&path, bytes).ok()?;
    file_structure::deck_facts_of(&path)
}

/// `text` with every piece of personal data graphrt's `pii_guard` finds replaced by its type (`[EMAIL]`).
pub(crate) fn mask(text: &str) -> String {
    let mut masked = String::with_capacity(text.len());
    let mut at = 0;
    for finding in graphrt_core::pii::scan(text) {
        if finding.start < at || finding.end > text.len() {
            continue;
        }
        masked.push_str(text.get(at..finding.start).unwrap_or_default());
        masked.push_str(&format!("[{}]", finding.kind.name().to_uppercase()));
        at = finding.end;
    }
    masked.push_str(text.get(at..).unwrap_or_default());
    masked
}

/// `text` cut to `max_chars`, with a mark when it was cut.
pub(crate) fn cut(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((index, _)) => format!("{} [...]", text.get(..index).unwrap_or(text)),
        None => text.to_owned(),
    }
}
