//! PowerPoint decks (.pptx): slide count, and per slide its title (cut like every name, see
//! [`clean_name`]), the `{{marks}}` in its
//! texts, its text boxes and its tables (rows x columns).
//!
//! A deck is a zip of XML parts. Slides are listed in the order of `ppt/presentation.xml`
//! (falling back to their file numbers), and every part is read with a size cap, so a
//! crafted deck cannot make this read gigabytes.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;

use serde::{Deserialize, Serialize};

use super::clean_name;

/// Largest XML part read from a deck.
const MAX_PART_BYTES: u64 = 8 * 1024 * 1024;
/// Most slides described.
const MAX_SLIDES: usize = 40;
/// Most box names listed per slide.
const MAX_BOXES: usize = 8;
/// Most marks listed per slide.
const MAX_MARKS: usize = 20;

/// Most text boxes paragraphs, tables, rows and columns kept per slide as the deck's facts.
const FACT_TEXTS: usize = 16;
const FACT_TABLES: usize = 4;
const FACT_ROWS: usize = 16;
const FACT_COLUMNS: usize = 16;
/// Longest text kept in a deck's facts.
const FACT_TEXT_CHARS: usize = 200;
const FACT_CELL_CHARS: usize = 48;

type Deck = zip::ZipArchive<File>;

/// What a template map is written from: the texts of a deck's slides. Kept with the example file,
/// so a revision reads the same deck the build did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckFacts {
    pub slides: Vec<SlideFacts>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlideFacts {
    pub number: usize,
    pub title: Option<String>,
    /// The paragraphs of the text boxes (the title included), in order.
    pub texts: Vec<String>,
    pub tables: Vec<TableFacts>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableFacts {
    /// The text of each cell, row by row.
    pub cells: Vec<Vec<String>>,
}

/// An email address or a phone number: never quoted from a deck, whatever column it is in.
fn looks_personal(text: &str) -> bool {
    text.contains('@') || text.chars().filter(char::is_ascii_digit).count() >= 7
}

fn cut(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

impl TableFacts {
    /// The column whose body cells are the row names (`Total`, `Email`): the first of the first
    /// three whose cells below the header are mostly words, not numbers, and that has a name in most rows. A column
    /// that names the block once (`AuroraRun.id` on the first row of a New vs Existing table, blank below) is not
    /// the row names: round 22 took it for them and mapped one row of three.
    pub fn label_column(&self) -> Option<usize> {
        let body_rows = self.cells.len().saturating_sub(1);
        (0..3).find(|column| {
            let body: Vec<&str> = self
                .cells
                .iter()
                .skip(1)
                .filter_map(|row| row.get(*column))
                .map(String::as_str)
                .filter(|cell| !cell.is_empty())
                .collect();
            !body.is_empty()
                && body.len() * 2 > body_rows
                && body.iter().filter(|cell| cell.chars().any(char::is_alphabetic)).count() * 2 > body.len()
        })
    }

    /// The row names, from the label column down.
    pub fn row_labels(&self) -> Vec<&str> {
        let Some(column) = self.label_column() else { return Vec::new() };
        self.cells
            .iter()
            .skip(1)
            .filter_map(|row| row.get(column))
            .map(String::as_str)
            .filter(|cell| !cell.is_empty() && !looks_personal(cell))
            .collect()
    }
}

/// The facts of a deck, `None` when it cannot be read.
pub(super) fn facts(path: &Path) -> Option<DeckFacts> {
    let file = File::open(path).ok()?;
    let mut deck = zip::ZipArchive::new(file).ok()?;
    let mut slides = Vec::new();
    for (index, part) in slide_parts_in_order(&mut deck).iter().take(MAX_SLIDES).enumerate() {
        let Some(Ok(slide)) = read_part(&mut deck, part).map(|xml| parse_slide(&xml)) else { continue };
        slides.push(SlideFacts {
            number: index + 1,
            title: slide.title.as_deref().map(|title| cut(title, FACT_TEXT_CHARS)),
            texts: slide.texts.iter().take(FACT_TEXTS).map(|text| cut(text, FACT_TEXT_CHARS)).collect(),
            tables: slide
                .tables
                .iter()
                .take(FACT_TABLES)
                .map(|table| TableFacts {
                    cells: table
                        .cells
                        .iter()
                        .take(FACT_ROWS)
                        .map(|row| row.iter().take(FACT_COLUMNS).map(|cell| cut(cell, FACT_CELL_CHARS)).collect())
                        .collect(),
                })
                .collect(),
        });
    }
    Some(DeckFacts { slides })
}

/// The structure lines of a deck.
///
/// # Errors
/// A short reason when the file is not a readable deck.
pub(super) fn structure(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut deck = zip::ZipArchive::new(file).map_err(|_| "not a PowerPoint file".to_owned())?;
    let slide_parts = slide_parts_in_order(&mut deck);
    if slide_parts.is_empty() {
        return Err("no slides found".into());
    }
    let mut lines = vec![format!("- PowerPoint deck, {} slides", slide_parts.len())];
    let mut any_mark = false;
    let mut seen_tables: Vec<String> = Vec::new();
    // The slides of a deck repeat (one per market): a slide with the layout of an earlier one is named in one line
    // with it, and not described again, so the slides that do not repeat (the summary, the closing ones) are seen.
    let mut layouts: Vec<(String, usize, Vec<usize>)> = Vec::new();
    let mut described: Vec<(usize, String)> = Vec::new();
    for (index, part) in slide_parts.iter().take(MAX_SLIDES).enumerate() {
        match read_part(&mut deck, part).map(|xml| parse_slide(&xml)) {
            Some(Ok(slide)) => {
                any_mark |= !slide.marks.is_empty();
                let layout = layout_of(&slide);
                match layouts.iter_mut().find(|(seen, ..)| *seen == layout) {
                    Some((_, _, repeats)) if slide.tables.iter().all(|table| table.rows > 0) => {
                        repeats.push(index + 1);
                    }
                    _ => {
                        layouts.push((layout, index + 1, Vec::new()));
                        described.push((index + 1, slide_line(index + 1, &slide, &mut seen_tables)));
                    }
                }
            }
            Some(Err(_)) | None => described.push((index + 1, format!("- Slide {}: could not be read", index + 1))),
        }
    }
    for (number, line) in described {
        lines.push(line);
        if let Some((_, _, repeats)) = layouts.iter().find(|(_, first, _)| *first == number) {
            if !repeats.is_empty() {
                let list: Vec<String> = repeats.iter().map(usize::to_string).collect();
                lines.push(format!(
                    "- Slides {} have the same boxes, tables and labels as slide {number} (the titles name the other markets)",
                    list.join(", ")
                ));
            }
        }
    }
    if slide_parts.len() > MAX_SLIDES {
        lines.push(format!("- and {} more slides", slide_parts.len() - MAX_SLIDES));
    }
    if !any_mark {
        lines.push("- no {{marks}} in this deck: it needs a template map naming the slides and boxes".into());
    }
    Ok(lines.join("\n"))
}

/// Every `{{mark}}` of the deck's slides (each once, in order), `None` when the deck cannot be read.
pub(super) fn marks(path: &Path) -> Option<Vec<String>> {
    let file = File::open(path).ok()?;
    let mut deck = zip::ZipArchive::new(file).ok()?;
    let mut found: Vec<String> = Vec::new();
    for part in slide_parts_in_order(&mut deck) {
        let Some(Ok(slide)) = read_part(&mut deck, &part).map(|xml| parse_slide(&xml)) else { continue };
        for mark in slide.marks {
            if !found.contains(&mark) {
                found.push(mark);
            }
        }
    }
    Some(found)
}

/// What makes two slides the same layout: their boxes, the size of their tables and their labels, not the title.
fn layout_of(slide: &Slide) -> String {
    let tables: Vec<String> = slide.tables.iter().map(|table| format!("{}x{}", table.rows, table.columns)).collect();
    let labels: Vec<&String> =
        slide.texts.iter().filter(|text| text.ends_with(':') && text.chars().count() <= 40).collect();
    format!("{:?}|{}|{:?}", slide.boxes, tables.join(","), labels)
}

fn slide_line(number: usize, slide: &Slide, seen_tables: &mut Vec<String>) -> String {
    let mut parts = Vec::new();
    match &slide.title {
        Some(title) => parts.push(format!("title \"{}\"", clean_name(title))),
        None => parts.push("no title".to_owned()),
    }
    if !slide.marks.is_empty() {
        let marks: Vec<String> = slide.marks.iter().take(MAX_MARKS).map(|mark| clean_name(mark)).collect();
        parts.push(format!("marks {}", marks.join(" ")));
    }
    if !slide.boxes.is_empty() {
        let boxes: Vec<String> =
            slide.boxes.iter().take(MAX_BOXES).map(|name| format!("\"{}\"", clean_name(name))).collect();
        parts.push(format!("boxes {}", boxes.join(", ")));
    }
    for table in &slide.tables {
        let mut text = format!("table \"{}\" {} rows x {} columns", clean_name(&table.name), table.rows, table.columns);
        let facts = TableFacts { cells: table.cells.clone() };
        if let Some(header) = facts.cells.first().filter(|row| row.iter().any(|cell| !cell.is_empty())) {
            let header: Vec<String> = header.iter().take(FACT_COLUMNS).map(|cell| cut(cell, FACT_CELL_CHARS)).collect();
            let labels: Vec<&str> = facts.row_labels().into_iter().take(FACT_ROWS).collect();
            let layout = format!("(header: {}; row names: {})", header.join(" | "), labels.join(" | "));
            // The slides of a deck repeat (one per country): a layout seen before is not written again.
            match seen_tables.iter().position(|seen| *seen == layout) {
                Some(_) => text.push_str(" (same header and rows as an earlier table)"),
                None => {
                    text.push(' ');
                    text.push_str(&layout);
                    seen_tables.push(layout);
                }
            }
        }
        parts.push(text);
    }
    let labels: Vec<String> = slide
        .texts
        .iter()
        .filter(|text| text.ends_with(':') && text.chars().count() <= 40)
        .take(8)
        .map(|text| format!("\"{}\"", cut(text, 40)))
        .collect();
    if !labels.is_empty() {
        parts.push(format!("labelled paragraphs {}", labels.join(", ")));
    }
    format!("- Slide {number}: {}", parts.join("; "))
}

/// The slide parts (`ppt/slides/slide1.xml`) in presentation order.
fn slide_parts_in_order(deck: &mut Deck) -> Vec<String> {
    let in_presentation = read_part(deck, "ppt/presentation.xml")
        .zip(read_part(deck, "ppt/_rels/presentation.xml.rels"))
        .map(|(presentation, relationships)| presentation_order(&presentation, &relationships))
        .unwrap_or_default();
    let in_presentation: Vec<String> =
        in_presentation.into_iter().filter(|part| deck.index_for_name(part).is_some()).collect();
    if !in_presentation.is_empty() {
        return in_presentation;
    }
    let mut numbered: Vec<(u32, String)> = deck
        .file_names()
        .filter_map(|name| {
            let name = name.ok()?;
            let number = name.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()?;
            Some((number, name.into_owned()))
        })
        .collect();
    numbered.sort();
    numbered.into_iter().map(|(_, name)| name).collect()
}

/// Slide part names in the order of the presentation's slide list.
fn presentation_order(presentation: &str, relationships: &str) -> Vec<String> {
    let mut targets: HashMap<String, String> = HashMap::new();
    let mut reader = Reader::from_str(relationships);
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(element) | Event::Empty(element) if element.local_name().as_ref() == "Relationship" => {
                if let (Some(id), Some(target)) = (attribute(&element, "Id"), attribute(&element, "Target")) {
                    targets.insert(id, target);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let mut parts = Vec::new();
    let mut reader = Reader::from_str(presentation);
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(element) | Event::Empty(element) if element.local_name().as_ref() == "sldId" => {
                if let Some(target) = relationship_id(&element).and_then(|id| targets.get(&id)) {
                    parts.push(part_name(target));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    parts
}

/// The `r:id` of a `p:sldId` (its plain `id` is a number, not a relationship).
fn relationship_id(element: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        let key = attribute.key.as_ref();
        (key.ends_with(":id") && key != "id").then(|| attribute.value.into_owned())
    })
}

/// `ppt/slides/slide2.xml` for the relationship target `slides/slide2.xml` (or `/ppt/...`).
fn part_name(target: &str) -> String {
    match target.strip_prefix('/') {
        Some(absolute) => absolute.to_owned(),
        None => format!("ppt/{target}"),
    }
}

fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .map(|attribute| attribute.value.into_owned())
}

fn read_part(deck: &mut Deck, name: &str) -> Option<String> {
    let part = deck.by_name(name).ok()?;
    let mut bytes = Vec::new();
    part.take(MAX_PART_BYTES).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What the note says about one slide.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Slide {
    pub title: Option<String>,
    pub marks: Vec<String>,
    pub boxes: Vec<String>,
    pub tables: Vec<Table>,
    /// The paragraphs of the slide's text boxes, in order (what a template map finds a box by).
    pub texts: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Table {
    pub name: String,
    pub rows: usize,
    pub columns: usize,
    /// The text of each cell, row by row.
    pub cells: Vec<Vec<String>>,
}

/// The shape being read: its name, whether it is the title placeholder, its text so far.
#[derive(Debug, Default)]
struct Shape {
    name: String,
    is_title: bool,
    text: String,
}

/// Reads one slide's XML.
///
/// # Errors
/// When the XML is malformed.
pub(super) fn parse_slide(xml: &str) -> Result<Slide, quick_xml::Error> {
    let mut slide = Slide::default();
    let mut reader = Reader::from_str(xml);
    let mut shape: Option<Shape> = None;
    let mut first_text: Option<String> = None;
    let mut frame_name = String::new();
    let mut table: Option<Table> = None;
    let mut paragraph = String::new();
    let mut in_text = false;
    let mut row: Vec<String> = Vec::new();
    let mut cell: Option<String> = None;
    loop {
        match reader.read_event()? {
            Event::Start(element) => match element.local_name().as_ref() {
                "sp" => shape = Some(Shape::default()),
                "graphicFrame" => frame_name.clear(),
                "tbl" => table = Some(Table { name: frame_name.clone(), rows: 0, columns: 0, cells: Vec::new() }),
                "tr" => {
                    row.clear();
                    if let Some(table) = table.as_mut() {
                        table.rows += 1;
                    }
                }
                "tc" if table.is_some() => cell = Some(String::new()),
                "p" => paragraph.clear(),
                "t" => in_text = true,
                "cNvPr" => note_name(&element, &mut shape, &mut frame_name),
                "ph" => note_placeholder(&element, &mut shape),
                _ => {}
            },
            Event::Empty(element) => match element.local_name().as_ref() {
                "cNvPr" => note_name(&element, &mut shape, &mut frame_name),
                "ph" => note_placeholder(&element, &mut shape),
                "gridCol" => {
                    if let Some(table) = table.as_mut() {
                        table.columns += 1;
                    }
                }
                _ => {}
            },
            Event::Text(text) if in_text => paragraph.push_str(&text),
            Event::GeneralRef(reference) if in_text => {
                if let Some(character) = entity_character(&reference) {
                    paragraph.push(character);
                }
            }
            Event::End(element) => match element.local_name().as_ref() {
                "t" => in_text = false,
                "tc" => {
                    if let Some(text) = cell.take() {
                        row.push(text.trim().to_owned());
                    }
                }
                "tr" => {
                    if let Some(table) = table.as_mut() {
                        table.cells.push(std::mem::take(&mut row));
                    }
                }
                "p" => {
                    collect_marks(&paragraph, &mut slide.marks);
                    if let Some(text) = cell.as_mut() {
                        if !paragraph.trim().is_empty() {
                            if !text.is_empty() {
                                text.push(' ');
                            }
                            text.push_str(paragraph.trim());
                        }
                    }
                    if shape.is_some() && !paragraph.trim().is_empty() {
                        slide.texts.push(paragraph.trim().to_owned());
                    }
                    if let Some(shape) = shape.as_mut() {
                        if !paragraph.trim().is_empty() {
                            if !shape.text.is_empty() {
                                shape.text.push(' ');
                            }
                            shape.text.push_str(paragraph.trim());
                        }
                    }
                }
                "sp" => {
                    if let Some(finished) = shape.take() {
                        finish_shape(finished, &mut slide, &mut first_text);
                    }
                }
                "tbl" => {
                    if let Some(finished) = table.take() {
                        slide.tables.push(finished);
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    if slide.title.is_none() {
        slide.title = first_text;
    }
    Ok(slide)
}

fn finish_shape(shape: Shape, slide: &mut Slide, first_text: &mut Option<String>) {
    if shape.text.is_empty() {
        return;
    }
    if shape.is_title && slide.title.is_none() {
        slide.title = Some(shape.text.clone());
    } else if first_text.is_none() {
        *first_text = Some(shape.text.clone());
    }
    if !shape.name.is_empty() && !slide.boxes.contains(&shape.name) {
        slide.boxes.push(shape.name);
    }
}

fn note_name(element: &quick_xml::events::BytesStart<'_>, shape: &mut Option<Shape>, frame_name: &mut String) {
    let Some(name) = attribute(element, "name") else { return };
    match shape.as_mut() {
        Some(shape) if shape.name.is_empty() => shape.name = name,
        Some(_) => {}
        None => *frame_name = name,
    }
}

fn note_placeholder(element: &quick_xml::events::BytesStart<'_>, shape: &mut Option<Shape>) {
    let is_title = matches!(attribute(element, "type").as_deref(), Some("title" | "ctrTitle"));
    if let Some(shape) = shape.as_mut() {
        shape.is_title |= is_title;
    }
}

/// The character of `&amp;`, `&#38;` and the other references XML text may hold.
fn entity_character(reference: &quick_xml::events::BytesRef<'_>) -> Option<char> {
    if let Ok(Some(character)) = reference.resolve_char_ref() {
        return Some(character);
    }
    match reference.as_ref() {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

/// Adds the `{{...}}` marks of a paragraph (each once, in order).
fn collect_marks(paragraph: &str, marks: &mut Vec<String>) {
    let mut rest = paragraph;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let inner = after[..end].trim();
        if !inner.is_empty() && inner.len() <= 60 && !inner.contains('{') {
            let mark = format!("{{{{{inner}}}}}");
            if !marks.contains(&mark) {
                marks.push(mark);
            }
        }
        rest = &after[end + 2..];
    }
}

#[cfg(test)]
mod label_tests {
    use super::TableFacts;

    fn table(rows: &[&[&str]]) -> TableFacts {
        TableFacts { cells: rows.iter().map(|row| row.iter().map(|cell| (*cell).to_owned()).collect()).collect() }
    }

    #[test]
    fn a_column_that_names_the_block_once_is_not_the_row_names() {
        // The New vs Existing table: the block's name is on the first row only, the row names are in the second column.
        let new_vs_existing = table(&[
            &["DF", "Type", "Total customer", "Total Converted", "%Converted Proportion"],
            &["AuroraRun.id", "Total Customer", "2,676", "486", ""],
            &["", "New Purchases", "1,077", "186", "38.27%"],
            &["", "Existing Purchases", "1,599", "300", "61.73%"],
        ]);
        assert_eq!(new_vs_existing.label_column(), Some(1));
        assert_eq!(new_vs_existing.row_labels(), ["Total Customer", "New Purchases", "Existing Purchases"]);
        // A table whose first column holds the names is read as before; so is one whose first column is a number.
        let crm = table(&[&["No", "Concept", "Open Rate"], &["1", "Total", "46%"], &["2", "Email", "46%"]]);
        assert_eq!(crm.label_column(), Some(1));
        let plain = table(&[&["Concept", "Open Rate"], &["Total", "46%"], &["Email", "44%"]]);
        assert_eq!(plain.label_column(), Some(0));
    }
}
