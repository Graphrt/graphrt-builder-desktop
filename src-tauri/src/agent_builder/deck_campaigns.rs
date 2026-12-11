//! The slides of the best and the worst campaign of each country.
//!
//! A deck of a monthly report often has, for each country, a slide with a box for "the most performing campaign" and one
//! for "the least performing campaign": a name and a few lines (`Topic: Birthday`, `Open rate: 47.87%`, `Conversion:
//! 0.445%`). What makes a campaign the best, and what the topic of one is, is not in the data: round 24's agent
//! left those slides as last month's. They are not filled by a guess. The builder asks, once, in business words, which
//! figure puts the campaigns in order and which column of the campaign sheet is the topic (the choices are the columns
//! the sheet has); the slides stay marked as not filled until it is answered ([`question`]). The answer makes the model
//! write a step `campaign_slides` (see `guides/reports.md`), and the map then fills the boxes from it
//! ([`add_campaign_rule`]). Nothing here knows a deck, a sheet or a word of this report: the deck's own labels name
//! the boxes and the lines.

use std::collections::HashMap;

use serde_json::{json, Value as Json};

use super::deck_narrative_map::family_of;
use super::file_structure::{DeckFacts, ExampleFileInfo, SlideFacts};
use super::language::Language;

/// The step whose `value.campaign_slides` gives the best and the worst campaign of each country.
pub(super) const STEP_ID: &str = "campaign_slides";

const BEST_WORDS: &[&str] = &["most", "best", "top", "highest", "terbaik", "tertinggi", "terbanyak"];
const WORST_WORDS: &[&str] = &["least", "worst", "bottom", "lowest", "terburuk", "terendah", "tersedikit"];
const CAMPAIGN_WORDS: &[&str] = &["perform", "campaign", "kampanye", "kinerja"];

/// What the deck says of its best and worst campaign slides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Slides {
    /// The title of the slides with `{{code}}` where the country's code is.
    pub title: String,
    /// The numbers of the slides (the first of each country).
    pub numbers: Vec<usize>,
    /// The text of the label over the best campaign and over the worst one.
    pub best_label: String,
    pub worst_label: String,
    /// The heading of the box of lines (`Campaign Information:`), and the labels of its lines (`Topic`, `Open rate`).
    pub heading: String,
    pub lines: Vec<String>,
    /// How the campaign name begins in the template (a pattern over its first characters): the box is found by it.
    pub name_pattern: String,
}

fn says(text: &str, words: &[&str]) -> bool {
    let lowered = text.to_lowercase();
    let about = CAMPAIGN_WORDS.iter().any(|word| lowered.contains(word));
    about && lowered.split(|c: char| !c.is_alphanumeric()).any(|part| words.contains(&part))
}

/// `Open rate: 47.87%` as (`Open rate`, `47.87%`).
fn line_of(text: &str) -> Option<(&str, &str)> {
    let (label, value) = text.split_once(':')?;
    let label = label.trim();
    (!label.is_empty()
        && label.chars().count() <= 24
        && label.chars().next().is_some_and(char::is_alphabetic)
        && !value.trim().is_empty())
    .then_some((label, value.trim()))
}

/// The pattern over the first characters of a campaign name: its leading digits (`^\d{8}`) or its first word.
fn pattern_of(name: &str) -> String {
    let digits = name.chars().take_while(char::is_ascii_digit).count();
    if digits >= 4 {
        return format!("^\\d{{{digits}}}");
    }
    let word: String = name.chars().take_while(|c| c.is_alphanumeric()).collect();
    format!("^{}", regex::escape(&word))
}

/// The slides of the deck that show a best and a worst campaign for each country, found by their labels.
pub(super) fn slides_of(deck: &DeckFacts) -> Option<Slides> {
    let family = family_of(deck)?;
    let mut first: Option<(&SlideFacts, usize, usize)> = None;
    let mut numbers = Vec::new();
    for slide in &deck.slides {
        let best = slide.texts.iter().position(|text| says(text, BEST_WORDS) && !says(text, WORST_WORDS));
        let worst = slide.texts.iter().position(|text| says(text, WORST_WORDS) && !says(text, BEST_WORDS));
        if let (Some(best), Some(worst)) = (best, worst) {
            numbers.push(slide.number);
            first.get_or_insert((slide, best, worst));
        }
    }
    let (slide, best, worst) = first?;
    let title = slide.title.as_deref()?;
    // The code of the country in the title, as the narrative's slides write it.
    let code = family
        .codes
        .iter()
        .find(|code| title.split(|c: char| !c.is_alphanumeric()).any(|word| word == code.as_str()))?;
    let title_template = title
        .split_inclusive(|c: char| !c.is_alphanumeric())
        .map(|part| {
            let word = part.trim_end_matches(|c: char| !c.is_alphanumeric());
            if word == code {
                part.replacen(word, "{{code}}", 1)
            } else {
                part.to_owned()
            }
        })
        .collect::<String>();
    // Under the best label: the name, the heading of the lines, the lines.
    let after: Vec<&String> =
        slide.texts.iter().enumerate().filter(|(at, _)| *at != best && *at != worst).map(|(_, text)| text).collect();
    let heading_at = after
        .iter()
        .position(|text| text.trim_end().ends_with(':') && line_of(text).is_none() && text.chars().count() <= 40)?;
    let heading = after[heading_at].trim().to_owned();
    let name = after
        .iter()
        .take(heading_at)
        .rev()
        .find(|text| !text.contains(' ') || text.chars().filter(|c| c.is_ascii_digit()).count() >= 4)?;
    let lines: Vec<String> =
        after.iter().skip(heading_at + 1).map_while(|text| line_of(text).map(|(label, _)| label.to_owned())).collect();
    if lines.is_empty() {
        return None;
    }
    Some(Slides {
        title: title_template,
        numbers,
        best_label: slide.texts[best].trim().to_owned(),
        worst_label: slide.texts[worst].trim().to_owned(),
        heading,
        lines,
        name_pattern: pattern_of(name),
    })
}

/// The key a deck's line label gives the model: `Open rate` is `open_rate`.
pub(super) fn key_of(label: &str) -> String {
    let words: Vec<String> =
        label.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    words.join("_")
}

/// The words of a column that counts or sums campaigns, not one that names them (`Total Campaign`, `Jumlah campaign`).
const COUNT_WORDS: &[&str] = &["total", "jumlah", "count", "number", "num", "sum", "n "];
/// Words of the columns of a sheet of campaigns: what a campaign sent and what it got.
const CAMPAIGN_FIGURES: &[&str] =
    &["recipient", "open", "click", "ctr", "convert", "delivered", "send", "sent", "trx", "gmv", "control"];

/// The column of `columns` that names a campaign (`Campaign`, `Campaign name`, `Name`, `Nama`), as how sure it is
/// (2 for the exact words, 1 for another column that has `campaign` and does not count them) and the column.
fn name_column(columns: &[String]) -> Option<(u8, &String)> {
    columns
        .iter()
        .filter_map(|column| {
            let lowered = column.trim().to_lowercase();
            let exact = matches!(lowered.as_str(), "name" | "nama" | "campaign" | "campaign name" | "nama campaign");
            let counts = COUNT_WORDS.iter().any(|word| lowered.starts_with(word));
            if exact {
                Some((2, column))
            } else if lowered.contains("campaign") && !counts {
                Some((1, column))
            } else {
                None
            }
        })
        .max_by_key(|(sure, _)| *sure)
}

/// The sheet of the example workbooks that lists campaigns: one with a column that names the campaign and at least two
/// more columns, and the most columns of what a campaign sends and gets. Its columns, but the name's, are what the
/// person picks from. Round 30's question sent the person to the summary sheet of the CRM workbook, whose `Total
/// Campaign` counts campaigns, and not to the sheet of the campaigns. The sheet with the most columns named as the lines of
/// the slides (`lines`: `Open rate`, `CTR`) comes first: round 33's question offered the segment sheet of a campaign
/// workbook (seven columns of opens, clicks and transactions, none a line of the slide) over `campaign_detail` with `Open
/// Rate`, `CTR` and `Subject`, and the person's answer named columns the builder could not find.
fn campaign_sheet<'a>(files: &'a [ExampleFileInfo], lines: &[String]) -> Option<(&'a str, &'a str, Vec<&'a str>)> {
    files
        .iter()
        .flat_map(|file| file.sheet_columns.iter().map(move |sheet| (file, sheet)))
        .filter_map(|(file, sheet)| {
            let (sure, name) = name_column(&sheet.columns)?;
            let others: Vec<&str> = sheet
                .columns
                .iter()
                .filter(|column| *column != name && !column.is_empty())
                .map(String::as_str)
                .collect();
            let figures = others
                .iter()
                .filter(|column| CAMPAIGN_FIGURES.iter().any(|word| column.to_lowercase().contains(word)))
                .count();
            let named = lines
                .iter()
                .filter(|line| others.iter().any(|column| column.trim().eq_ignore_ascii_case(line.trim())))
                .count();
            (others.len() >= 2).then_some(((named, sure, figures), (file.name.as_str(), sheet.sheet.as_str(), others)))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, found)| found)
}

/// The list `campaign_slides` anywhere in what its step gave (`data.value.campaign_slides`, or a row of it).
fn entries_in(value: &Json) -> Option<&Vec<Json>> {
    match value {
        Json::Object(fields) => match fields.get(STEP_ID) {
            Some(Json::Array(entries)) => Some(entries),
            _ => fields.values().find_map(entries_in),
        },
        Json::Array(items) => items.iter().find_map(entries_in),
        _ => None,
    }
}

/// The problem to send back when the step of the campaigns, tried on the example files, has entries for some markets of
/// the deck and not for others: their slides would keep last month's campaigns. Round 30's campaigns of Indonesia were
/// named `... AUR DF_...` with no code of a market, so the query that read the code from the name left them all out.
/// `None` when the step did not run, gave nothing at all (the checks of an empty report say that) or covers every market.
pub(super) fn coverage_problem(outputs: &HashMap<String, Json>, files: &[ExampleFileInfo]) -> Option<String> {
    let entries = entries_in(outputs.get(STEP_ID)?)?;
    let (deck, _) = deck_slides(files)?;
    let family = family_of(deck.deck_facts.as_ref()?)?;
    let covered: Vec<String> =
        entries.iter().filter_map(|entry| entry.get("code").and_then(Json::as_str)).map(str::to_uppercase).collect();
    let missing: Vec<&str> =
        family.codes.iter().filter(|code| !covered.contains(&code.to_uppercase())).map(String::as_str).collect();
    (!covered.is_empty() && !missing.is_empty()).then(|| {
        format!(
            "step `{STEP_ID}` has no entry for {} when it runs on the example files, so their campaign slides would keep \
             last month's campaigns. A campaign whose name carries no code of a market needs its market from somewhere \
             else: a column of the campaign sheet, or another attached file that names the market of each campaign (a \
             transactions export with a campaign and a country column, joined on the campaign's name). Give one entry \
             for each market of the deck: {}",
            missing.join(", "),
            family.codes.join(", ")
        )
    })
}

/// Whether the draft has the step that gives the campaigns of each country.
fn has_step(flow_yaml: &str) -> bool {
    serde_saphyr::from_str::<Json>(flow_yaml)
        .ok()
        .and_then(|document| document.pointer("/graph/nodes").and_then(Json::as_array).cloned())
        .is_some_and(|nodes| nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(STEP_ID)))
}

/// The deck of the draft that has such slides.
fn deck_slides(files: &[ExampleFileInfo]) -> Option<(&ExampleFileInfo, Slides)> {
    files.iter().find_map(|file| Some((file, slides_of(file.deck_facts.as_ref()?)?)))
}

/// The numbers of the campaign slides of the deck, which the question about them takes over from the general one.
pub(super) fn slide_numbers(files: &[ExampleFileInfo]) -> Vec<usize> {
    deck_slides(files).map(|(_, slides)| slides.numbers).unwrap_or_default()
}

/// The campaign slides the person is still asked about: all of them until the draft has the step that answers the
/// question ([`question`]), none after.
pub(super) fn pending_slides(flow_yaml: &str, files: &[ExampleFileInfo]) -> Vec<usize> {
    if has_step(flow_yaml) {
        return Vec::new();
    }
    slide_numbers(files)
}

/// The note of a change that answers the question about the campaign slides ([`question`]) of an agent that has no step
/// `campaign_slides` yet: the step to write, so the app can fill the slides. `None` for any other change. Item 374's
/// round 2: the economy agent's answer put the ranking by CTR into its query of figures, no step `campaign_slides` was
/// written, and the deck kept September's campaigns.
pub(super) fn answer_note(flow_yaml: &str, files: &[ExampleFileInfo], instruction: &str) -> Option<String> {
    if has_step(flow_yaml) || slide_numbers(files).is_empty() {
        return None;
    }
    let lowered = instruction.to_lowercase();
    if !["campaign", "kampanye"].iter().any(|word| lowered.contains(word)) {
        return None;
    }
    let numbers = slide_numbers(files).iter().take(6).map(usize::to_string).collect::<Vec<_>>().join(", ");
    Some(format!(
        "This change answers the question about the campaign slides ({numbers}). Add the `duckdb.query` step \
         `{STEP_ID}` with the output `{STEP_ID}` as the reports guide shows it (one entry for each country: `code`, \
         `best` and `worst`, each with `name`, `topic` and the slides' lines), ordered by the figure the person named \
         and with the topic from the column they named. The app fills the slides from it; a ranking inside another \
         step leaves them as last month's."
    ))
}

/// The question about the best and the worst campaign, until the draft has the step that answers it; `None` when the
/// deck has no such slides or the draft has the step.
pub(super) fn question(flow_yaml: &str, files: &[ExampleFileInfo], language: Language) -> Option<String> {
    if has_step(flow_yaml) {
        return None;
    }
    let (deck, slides) = deck_slides(files)?;
    let numbers = slides.numbers.iter().take(6).map(usize::to_string).collect::<Vec<_>>().join(", ");
    let (file, sheet, columns) = campaign_sheet(files, &slides.lines)
        .map_or((None, None, Vec::new()), |(file, sheet, columns)| (Some(file), Some(sheet), columns));
    let choices = columns.iter().take(12).map(|column| format!("`{column}`")).collect::<Vec<_>>().join(", ");
    let lines = slides.lines.iter().map(|line| format!("`{line}`")).collect::<Vec<_>>().join(", ");
    let from = match (file, sheet) {
        (Some(file), Some(sheet)) => format!(" (the sheet `{sheet}` of `{file}` has: {choices})"),
        _ => String::new(),
    };
    Some(match language {
        Language::Indonesian => {
            let from = match (file, sheet) {
                (Some(file), Some(sheet)) => format!(" (sheet `{sheet}` di `{file}` punya: {choices})"),
                _ => String::new(),
            };
            format!(
                "Slide {numbers} dari `{}` menampilkan kampanye terbaik dan terburuk tiap negara. Kampanye diurutkan menurut angka apa{from}? \
                 Dan kolom mana yang menjadi topiknya? Baris {lines} diisi dari kolom yang sama namanya. Sampai Anda menjawab, slide itu \
                 tetap berisi teks bulan lalu dan tidak saya isi dengan tebakan.",
                deck.name
            )
        }
        _ => format!(
            "Slides {numbers} of `{}` show the best and the worst campaign of each country. Which figure puts the campaigns in order{from}? \
             And which column is the topic? The lines {lines} are taken from the column of the same name. Until you answer, those slides keep \
             last month's text and I do not fill them with a guess.",
            deck.name
        ),
    })
}

/// `flow_yaml` with a rule of the map that fills the campaign boxes from the step `campaign_slides`, for each fill step
/// whose map is an object and whose deck has such slides; as it is when the draft has no such step or the rule is there.
pub(super) fn add_campaign_rule(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    if !has_step(&flow_yaml) {
        return flow_yaml;
    }
    let Some((_, slides)) = deck_slides(files) else { return flow_yaml };
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut changed = false;
    for step in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("pptx-template.fill")) {
        let Some(rules) = step.pointer_mut("/map/slides").and_then(Json::as_array_mut) else { continue };
        if rules.iter().any(|rule| rule.get("name").and_then(Json::as_str) == Some(RULE_NAME)) {
            continue;
        }
        rules.push(rule_of(&slides));
        if let Some(values) = step.get_mut("values").and_then(Json::as_object_mut) {
            values.insert(STEP_ID.to_owned(), json!(format!("{{{{#{STEP_ID}.data.value.{STEP_ID}#}}}}")));
        }
        changed = true;
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

const RULE_NAME: &str = "best and worst campaign of each country";

fn rule_of(slides: &Slides) -> Json {
    let boxes = |side: &str, label: &str| -> Vec<Json> {
        let lines: Vec<Json> = slides
            .lines
            .iter()
            .map(|line| {
                json!({ "after": format!("{line}:"), "text": format!("{{{{{side}.{}}}}}", key_of(line)), "optional": true })
            })
            .collect();
        vec![
            json!({ "find": { "pattern": slides.name_pattern, "near": { "starts_with": label } }, "text": format!("{{{{{side}.name}}}}"), "optional": true }),
            json!({ "find": { "starts_with": slides.heading, "near": { "starts_with": label } }, "paragraphs": lines }),
        ]
    };
    let mut shapes = boxes("best", &slides.best_label);
    shapes.extend(boxes("worst", &slides.worst_label));
    json!({
        "name": RULE_NAME,
        "for_each": STEP_ID,
        "label": "{{code}}",
        "match": { "title": slides.title, "contains": slides.best_label },
        "required": false,
        "shapes": shapes
    })
}

#[cfg(test)]
mod tests;
