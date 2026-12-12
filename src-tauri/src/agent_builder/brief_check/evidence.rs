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

    /// Whether the run made no text and no file at all.
    pub(crate) fn made_nothing(&self) -> bool {
        self.texts.iter().all(|piece| piece.text.trim().is_empty()) && self.decks.is_empty() && self.files.is_empty()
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

    /// What the judge reads: the text results and the slides, personal data masked, within `max_chars`. Spreadsheets
    /// are named, not read. Each part (a text result, a slide) keeps its heading and gets a fair share of the room
    /// ([`share_out`]): round 33's text result took the first 10,000 characters, the cut fell on slide 3 of 19, and the
    /// judge failed "the concept table and the uplift of each country" because it saw them for Indonesia only.
    pub(crate) fn for_judge(&self, max_chars: usize) -> String {
        let mut parts = Vec::new();
        for piece in self.texts.iter().filter(|piece| !piece.source.starts_with("table ")) {
            parts.push((format!("## {}", piece.source), mask(&piece.text)));
        }
        for (name, deck) in &self.decks {
            for slide in &deck.slides {
                let title = slide.title.as_deref().unwrap_or("");
                parts.push((format!("## {name}, slide {} {title}", slide.number), mask(&slide_text(slide))));
            }
        }
        let tables: Vec<&String> = self.files.iter().filter(|name| is_spreadsheet(name)).collect();
        if !tables.is_empty() {
            parts.push((
                "## Tables written (not shown)".to_owned(),
                tables.iter().map(|name| name.as_str()).collect::<Vec<_>>().join(", "),
            ));
        }
        if parts.is_empty() {
            return "(the run made no text and no file)".to_owned();
        }
        share_out(&parts, max_chars)
    }
}

/// The least share of a part worth reading; below it the parts are shown in order and cut once.
const MIN_SHARE: usize = 200;

/// The mark at the end of a part the judge does not see whole. The judge's instruction names it.
pub(crate) const CUT_MARK: &str = "[cut:";

/// `parts` (heading, body) joined within about `max_chars`: every heading whole, and each body its fair share of the
/// rest. A body shorter than the share is whole and its unused room goes to the longer ones; a longer one is cut at the
/// end of a line where it can be, with `[cut: N more characters]`. When a share would be under [`MIN_SHARE`], the parts
/// are shown in order and cut once at `max_chars`.
pub(crate) fn share_out(parts: &[(String, String)], max_chars: usize) -> String {
    let count = |text: &str| text.chars().count();
    // Headings, the blank lines between parts and the marks of the cut ones.
    let overhead: usize = parts.iter().map(|(heading, _)| count(heading) + 3 + CUT_MARK.len() + 24).sum();
    let mut room = max_chars.saturating_sub(overhead);
    // Too little room for a share worth reading (the builder's short look at the output): the parts in order, cut once.
    if room / parts.len().max(1) < MIN_SHARE {
        let joined = parts.iter().map(|(heading, body)| format!("{heading}\n{body}")).collect::<Vec<_>>().join("\n\n");
        return cut_at_line(&joined, max_chars);
    }
    let mut lengths: Vec<(usize, usize)> = parts.iter().map(|(_, body)| count(body)).enumerate().collect();
    lengths.sort_by_key(|(_, length)| *length);
    let mut allowed = vec![0usize; parts.len()];
    let mut left = parts.len();
    for (index, length) in lengths {
        let share = room / left.max(1);
        let given = length.min(share);
        allowed[index] = given;
        room -= given;
        left -= 1;
    }
    parts
        .iter()
        .zip(allowed)
        .map(|((heading, body), allowed)| format!("{heading}\n{}", cut_at_line(body, allowed)))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// `text` within `max_chars`, cut at the end of a line when one ends in the second half of the room, with the mark.
fn cut_at_line(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    let Some((index, _)) = text.char_indices().nth(max_chars) else { return text.to_owned() };
    let head = text.get(..index).unwrap_or(text);
    let head = match head.rfind('\n') {
        Some(line_end) if head.get(..line_end).is_some_and(|kept| kept.chars().count() * 2 >= max_chars) => {
            head.get(..line_end).unwrap_or(head)
        }
        _ => head,
    };
    let more = total - head.chars().count();
    format!("{} {CUT_MARK} {more} more characters]", head.trim_end())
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
