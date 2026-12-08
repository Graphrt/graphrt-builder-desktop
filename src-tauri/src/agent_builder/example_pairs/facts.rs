//! What can be checked in a file or an output without a model: its text (the numbers in it), the
//! columns of its tables, its sections and, for JSON, its keys.
//!
//! The person's example of the result ("this is the report I want") and what the agent made are both
//! turned into [`Facts`], so they are compared the same way whatever the format. Nothing here reads a
//! style: only the figures and the structure the person can name.

use std::path::Path;

use calamine::{open_workbook_auto, Data, Reader};
use serde_json::Value as Json;

use crate::error::{AppError, AppResult};

/// Most characters of text kept per file: a larger example is a file to look things up in, not to compare.
pub(super) const MAX_TEXT_CHARS: usize = 400_000;
/// Most columns, sections and keys kept per file.
const MAX_ITEMS: usize = 200;
/// How deep the keys of a JSON document go.
const MAX_KEY_DEPTH: usize = 4;
/// Most words of a line that can be a section heading outside Markdown.
const MAX_HEADING_WORDS: usize = 8;

/// The header of a table: the columns of a CSV, or of one sheet of a workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The sheet's name; none for a CSV.
    pub sheet: Option<String>,
    pub columns: Vec<String>,
}

/// What is checked in one file or output.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Facts {
    /// The file's name, as the person sees it.
    pub name: String,
    /// All of its text: cells joined by tabs, JSON values joined by lines.
    pub text: String,
    pub tables: Vec<Table>,
    /// Headings, in the order they are written.
    pub sections: Vec<String>,
    /// Paths of the keys of a JSON document (`totals.revenue`; an array's items are `[]`).
    pub keys: Vec<String>,
}

/// The kind of a file, from its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Delimited(char),
    Workbook,
    Json,
    /// Markdown, plain text, and the text of a document or a deck.
    Document,
}

pub(super) fn kind_of(name: &str) -> Kind {
    match extension(name).as_str() {
        "csv" => Kind::Delimited(','),
        "tsv" => Kind::Delimited('\t'),
        "xlsx" | "xlsm" | "xls" => Kind::Workbook,
        "json" => Kind::Json,
        _ => Kind::Document,
    }
}

pub(super) fn extension(name: &str) -> String {
    Path::new(name).extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn cut(mut text: String) -> String {
    if let Some((index, _)) = text.char_indices().nth(MAX_TEXT_CHARS) {
        text.truncate(index);
    }
    text
}

impl Facts {
    /// Facts of a text that came from the file `name` (its extension tells what the text is).
    pub fn from_text(name: &str, text: &str) -> Self {
        match kind_of(name) {
            Kind::Delimited(delimiter) => Self::from_delimited(name, text, delimiter),
            Kind::Json => Self::from_json_text(name, text),
            Kind::Workbook | Kind::Document => Self::from_document(name, text),
        }
    }

    /// Facts of the value a step of a run gave: text as it is, anything else as JSON.
    pub fn from_value(name: &str, value: &Json) -> Self {
        match value {
            Json::String(text) => Self::from_text(name, text),
            other => Self::from_json(name, other),
        }
    }

    fn from_delimited(name: &str, text: &str, delimiter: char) -> Self {
        let mut lines = text.lines().filter(|line| !line.trim().is_empty());
        let columns: Vec<String> = lines
            .next()
            .map(|header| split_row(header, delimiter).into_iter().filter(|cell| !cell.is_empty()).collect())
            .unwrap_or_default();
        let tables = if columns.is_empty() { Vec::new() } else { vec![Table { sheet: None, columns }] };
        let text = cut(text.lines().map(|line| split_row(line, delimiter).join("\t")).collect::<Vec<_>>().join("\n"));
        Self { name: name.to_owned(), text, tables, sections: Vec::new(), keys: Vec::new() }
    }

    fn from_json_text(name: &str, text: &str) -> Self {
        match serde_json::from_str::<Json>(text) {
            Ok(value) => Self::from_json(name, &value),
            // A file that is not valid JSON is compared as text.
            Err(_) => Self::from_document(name, text),
        }
    }

    fn from_json(name: &str, value: &Json) -> Self {
        let mut keys = Vec::new();
        let mut lines = Vec::new();
        walk_json(value, "", 0, &mut keys, &mut lines);
        let mut seen = std::collections::HashSet::new();
        keys.retain(|key| seen.insert(key.clone()));
        keys.truncate(MAX_ITEMS);
        Self { name: name.to_owned(), text: cut(lines.join("\n")), tables: Vec::new(), sections: Vec::new(), keys }
    }

    fn from_document(name: &str, text: &str) -> Self {
        let sections: Vec<String> = text.lines().filter_map(heading_of).take(MAX_ITEMS).collect();
        Self { name: name.to_owned(), text: cut(text.to_owned()), tables: Vec::new(), sections, keys: Vec::new() }
    }

    fn from_workbook(name: &str, path: &Path) -> AppResult<Self> {
        let invalid = |error: String| AppError::InvalidInput(format!("cannot read {name}: {error}"));
        let mut workbook = open_workbook_auto(path).map_err(|error| invalid(error.to_string()))?;
        let mut facts = Self { name: name.to_owned(), ..Self::default() };
        let mut lines = Vec::new();
        for sheet in workbook.sheet_names() {
            let range = workbook.worksheet_range(&sheet).map_err(|error| invalid(error.to_string()))?;
            let mut rows = range.rows().map(|row| row.iter().map(cell_text).collect::<Vec<_>>());
            let Some(header) = rows.next() else { continue };
            let columns: Vec<String> = header.iter().filter(|cell| !cell.is_empty()).cloned().collect();
            facts.sections.push(sheet.clone());
            lines.push(header.join("\t"));
            lines.extend(rows.map(|row| row.join("\t")));
            if !columns.is_empty() {
                facts.tables.push(Table { sheet: Some(sheet), columns });
            }
        }
        facts.text = cut(lines.join("\n"));
        Ok(facts)
    }

    /// Facts of a file on disk. A workbook is read cell by cell; a document, a deck or a PDF through
    /// the text the knowledge index reads; anything else as text.
    ///
    /// # Errors
    /// `InvalidInput` when the file cannot be read, or has no text.
    pub async fn read(path: &Path) -> AppResult<Self> {
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = tokio::fs::read(path)
            .await
            .map_err(|error| AppError::InvalidInput(format!("cannot read {name}: {error}")))?;
        Self::from_bytes(&name, bytes).await
    }

    /// Facts of the content of the file `name`, as [`Facts::read`].
    ///
    /// # Errors
    /// `InvalidInput` when the content cannot be read, or has no text.
    pub async fn from_bytes(name: &str, bytes: Vec<u8>) -> AppResult<Self> {
        let invalid = |error: String| AppError::InvalidInput(format!("cannot read {name}: {error}"));
        if kind_of(name) == Kind::Workbook {
            let owned = name.to_owned();
            return tokio::task::spawn_blocking(move || {
                // The reader wants a file with the right extension, so the bytes go to one.
                let folder = tempfile::tempdir().map_err(|error| AppError::InvalidInput(error.to_string()))?;
                let path = folder.path().join(format!("workbook.{}", extension(&owned)));
                std::fs::write(&path, bytes).map_err(|error| AppError::InvalidInput(error.to_string()))?;
                Self::from_workbook(&owned, &path)
            })
            .await
            .map_err(|error| invalid(error.to_string()))?;
        }
        let text = if matches!(extension(name).as_str(), "pdf" | "docx" | "pptx") {
            let document =
                crate::knowledge::sources::LoadedDocument { bytes, mime_type: None, file_name: name.to_owned() };
            crate::knowledge::sources::extract_text(document).await.map_err(invalid)?
        } else {
            String::from_utf8(bytes).map_err(|_| invalid("it is not text".to_owned()))?
        };
        if text.trim().is_empty() {
            return Err(invalid("it has no text".to_owned()));
        }
        Ok(Self::from_text(name, &text))
    }
}

/// A row of a delimited file: cells split on `delimiter`, with quotes honoured and trimmed.
fn split_row(line: &str, delimiter: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            other if other == delimiter && !quoted => cells.push(std::mem::take(&mut cell).trim().to_owned()),
            other => cell.push(other),
        }
    }
    cells.push(cell.trim().to_owned());
    cells
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::Float(number) if number.fract() == 0.0 && number.abs() < 1e15 => format!("{number:.0}"),
        other => other.to_string().trim().to_owned(),
    }
}

/// The heading a line is, if it is one: a Markdown heading, or a short line in capitals ending
/// in nothing but the words (a title of a section of a plain document).
fn heading_of(line: &str) -> Option<String> {
    let line = line.trim();
    if let Some(heading) = line.strip_prefix('#') {
        let heading = heading.trim_start_matches('#').trim();
        return (!heading.is_empty()).then(|| heading.to_owned());
    }
    let letters = line.chars().filter(|character| character.is_alphabetic()).count();
    let shouting = letters >= 3 && line.chars().filter(|character| character.is_lowercase()).count() == 0;
    (shouting && line.split_whitespace().count() <= MAX_HEADING_WORDS && !line.ends_with(['.', ',']))
        .then(|| line.trim_end_matches(':').to_owned())
}

fn walk_json(value: &Json, path: &str, depth: usize, keys: &mut Vec<String>, lines: &mut Vec<String>) {
    match value {
        Json::Object(map) => {
            for (key, inner) in map {
                let child = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                if depth < MAX_KEY_DEPTH {
                    keys.push(child.clone());
                }
                walk_json(inner, &child, depth + 1, keys, lines);
            }
        }
        Json::Array(items) => {
            let child = format!("{path}[]");
            for item in items {
                walk_json(item, &child, depth, keys, lines);
            }
        }
        Json::String(text) => lines.push(text.clone()),
        Json::Null => {}
        other => lines.push(other.to_string()),
    }
}

#[cfg(test)]
mod tests;
