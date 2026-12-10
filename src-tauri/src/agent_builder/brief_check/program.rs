//! The checks the app makes itself on what a run made, with no model: each value named, slides changed, no zero money,
//! no instruction words, the file written.

use super::checklist::{Check, Item};
use super::config::BriefCheckConfig;
use super::evidence::{self, Evidence};
use crate::agent_builder::file_structure::{DeckFacts, ExampleFileInfo};

/// Whether an item passed, and why not in one short line (personal data masked: it goes to the builder).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Verdict {
    pub id: String,
    pub pass: bool,
    #[serde(default)]
    pub reason: String,
}

impl Verdict {
    fn passed(id: &str) -> Self {
        Self { id: id.to_owned(), pass: true, reason: String::new() }
    }

    fn failed(id: &str, reason: String) -> Self {
        Self { id: id.to_owned(), pass: false, reason: evidence::cut(&evidence::mask(&reason), 300) }
    }
}

/// How the run ended, for the run item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RunEnd {
    Succeeded,
    /// A step failed: its id and its error.
    Failed {
        step: String,
        error: String,
    },
}

/// What the program checks read besides the run: the example files the agent was built from.
pub(crate) struct Known<'a> {
    pub files: &'a [ExampleFileInfo],
}

/// The verdict of a program item, `None` when the app cannot decide it (a column or a slide it does not find): the item
/// is then judged.
pub(crate) fn check(
    item: &Item,
    end: &RunEnd,
    result: &Evidence,
    known: &Known<'_>,
    config: &BriefCheckConfig,
) -> Option<Verdict> {
    let id = item.id.as_str();
    if let RunEnd::Failed { step, error } = end {
        // Nothing after the failed step was made: only the run item can be decided, and it fails.
        return match item.check {
            Check::RunOk => Some(Verdict::failed(id, format!("step `{step}` failed: {error}"))),
            _ => None,
        };
    }
    match &item.check {
        Check::RunOk => Some(Verdict::passed(id)),
        Check::EachValue { column } => each_value(id, column, result, known.files),
        Check::SlidesChanged { slides } => slides_changed(id, slides, result, known.files),
        Check::NoZeroMoney => {
            let pattern = config.zero_money()?;
            let text = result.all_text();
            Some(match pattern.find(&text) {
                Some(found) => Verdict::failed(
                    id,
                    format!("a money amount is zero: \"{}\"", around(&text, found.start(), found.end())),
                ),
                None => Verdict::passed(id),
            })
        }
        Check::NoMetaText => {
            let text = result.all_text().to_lowercase();
            let found: Vec<&str> = config
                .meta_phrases
                .iter()
                .map(String::as_str)
                .filter(|phrase| !phrase.trim().is_empty() && text.contains(&phrase.to_lowercase()))
                .collect();
            Some(if found.is_empty() {
                Verdict::passed(id)
            } else {
                Verdict::failed(id, format!("the result holds words meant for the agent: {}", quoted(&found)))
            })
        }
        Check::OutputFile { extension } => {
            let wanted = extension.trim().trim_start_matches('.').to_lowercase();
            let made = result.files.iter().any(|name| name.to_lowercase().ends_with(&format!(".{wanted}")));
            Some(if made {
                Verdict::passed(id)
            } else if result.files.is_empty() {
                Verdict::failed(id, format!("no .{wanted} file was written (the run wrote no file)"))
            } else {
                Verdict::failed(id, format!("no .{wanted} file was written (it wrote {})", result.files.join(", ")))
            })
        }
        Check::Judge => None,
    }
}

fn quoted(items: &[&str]) -> String {
    items.iter().map(|item| format!("\"{item}\"")).collect::<Vec<_>>().join(", ")
}

/// A few words on each side of `text[start..end]`, on one line.
fn around(text: &str, start: usize, end: usize) -> String {
    let before: String =
        text.get(..start).unwrap_or_default().chars().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect();
    let after: String = text.get(end..).unwrap_or_default().chars().take(20).collect();
    let found = text.get(start..end).unwrap_or_default();
    format!("{before}{found}{after}").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every value of `column` (a column of the example files whose values the app read, such as the markets) is named in
/// the result.
fn each_value(id: &str, column: &str, result: &Evidence, files: &[ExampleFileInfo]) -> Option<Verdict> {
    let wanted = column.trim().to_lowercase();
    let values: Vec<&String> = files
        .iter()
        .flat_map(|file| file.value_columns.iter())
        .find(|found| found.column.trim().to_lowercase() == wanted)
        .map(|found| found.values.iter().filter(|value| !value.trim().is_empty()).collect())?;
    if values.is_empty() {
        return None;
    }
    let text = result.all_text().to_lowercase();
    let missing: Vec<&str> =
        values.iter().map(|value| value.trim()).filter(|value| !text.contains(&value.to_lowercase())).collect();
    Some(if missing.is_empty() {
        Verdict::passed(id)
    } else {
        Verdict::failed(id, format!("the result does not name {} of column {column}", quoted(&missing)))
    })
}

/// The template deck of the example files (the first deck among them).
fn template_deck(files: &[ExampleFileInfo]) -> Option<&DeckFacts> {
    files.iter().find_map(|file| file.deck_facts.as_ref())
}

/// The number of the template slide `name` names: its number, or a slide whose title holds it.
fn slide_number(deck: &DeckFacts, name: &str) -> Option<usize> {
    let name = name.trim();
    if let Ok(number) = name.trim_start_matches(['#', ' ']).parse::<usize>() {
        return deck.slides.iter().any(|slide| slide.number == number).then_some(number);
    }
    let wanted = name.to_lowercase();
    deck.slides
        .iter()
        .find(|slide| {
            slide.title.as_deref().is_some_and(|title| title.to_lowercase().contains(&wanted))
                || slide.texts.first().is_some_and(|text| text.to_lowercase().contains(&wanted))
        })
        .map(|slide| slide.number)
}

/// The named slides of the template hold other text in the deck the agent made.
fn slides_changed(id: &str, slides: &[String], result: &Evidence, files: &[ExampleFileInfo]) -> Option<Verdict> {
    let template = template_deck(files)?;
    let named: Vec<(&str, usize)> =
        slides.iter().filter_map(|name| slide_number(template, name).map(|number| (name.as_str(), number))).collect();
    if named.is_empty() {
        return None;
    }
    let Some((_, made)) = result.decks.first() else {
        return Some(Verdict::failed(id, "the run made no deck".to_owned()));
    };
    let text_of = |deck: &DeckFacts, number: usize| {
        deck.slides.iter().find(|slide| slide.number == number).map(evidence::slide_text).unwrap_or_default()
    };
    let unchanged: Vec<&str> = named
        .iter()
        .filter(|(_, number)| {
            let before = text_of(template, *number);
            let after = text_of(made, *number);
            after.trim().is_empty() || normalized(&before) == normalized(&after)
        })
        .map(|(name, _)| *name)
        .collect();
    Some(if unchanged.is_empty() {
        Verdict::passed(id)
    } else {
        Verdict::failed(id, format!("these slides still hold the template's text: {}", quoted(&unchanged)))
    })
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}
