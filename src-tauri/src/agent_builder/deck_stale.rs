//! A deck filled by a map keeps every text the map does not reach, and that text is last month's.
//!
//! The twelfth retest filled 10 slides of 19. The title still said "September 2026", the headline
//! of each country said 486 customers over a narrative that said 461, the campaign slides and the
//! summary were not touched, and the run reported no flag: the plugin flags what a map names that
//! the deck lacks, not what the map leaves alone. The example deck's texts are known here (see
//! [`super::file_structure::DeckFacts`]), so two things are found when the draft is checked:
//!
//! - **Stale text** ([`stale_problem`]): a text the map does not fill that names a month or a year,
//!   or, on a slide the map does fill, holds figures. It is sent back, and given up like the other
//!   checks ([`super::waivers`]) when the deck really keeps it (a footer).
//! - **Slides left out** ([`question`]): the slides the map does not reach at all, listed with their
//!   titles, so the person says which numbers belong there.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value as Json;

use super::deck_map::{found_box, matches_start, slide_matches, text_of};
use super::file_structure::{ExampleFileInfo, SlideFacts};
use super::language::Language;

const FILL: &str = "pptx-template.fill";
/// Most texts and slides named in a message.
const LISTED: usize = 6;

fn is_notice(lowered: &str) -> bool {
    // "© 2026 Company" is a notice, not the period of the report.
    lowered.starts_with('©') || lowered.starts_with("(c)") || lowered.starts_with("copyright")
}

fn month_pattern() -> Option<&'static Regex> {
    static MONTH: OnceLock<Option<Regex>> = OnceLock::new();
    MONTH
        .get_or_init(|| {
            Regex::new(
                r"(?i)\b(?:january|february|march|april|june|july|august|september|october|november|december|januari|februari|maret|juni|juli|agustus|oktober|desember|(?:jan|feb|mar|apr|may|mei|jun|jul|aug|agu|sep|sept|oct|okt|nov|dec|des)\.?\s+20\d\d)\b",
            )
            .ok()
        })
        .as_ref()
}

/// A month by its full name (English, Indonesian), or a short one before a year: a text about a period.
pub(super) fn names_a_period(text: &str) -> bool {
    static YEAR: OnceLock<Option<Regex>> = OnceLock::new();
    let lowered = text.trim().to_lowercase();
    if is_notice(&lowered) {
        return false;
    }
    let year = YEAR.get_or_init(|| Regex::new(r"\b20\d\d\b").ok()).as_ref();
    [month_pattern(), year].into_iter().flatten().any(|pattern| pattern.is_match(&lowered))
}

/// A text that names a month ("September 2026", "Sep 2026"), not only a year: what a deck of last month still says
/// when its period was not filled.
pub(crate) fn names_a_month(text: &str) -> bool {
    let lowered = text.trim().to_lowercase();
    !is_notice(&lowered) && month_pattern().is_some_and(|pattern| pattern.is_match(&lowered))
}

/// A text with figures: three digits or more, a decimal or a percent.
fn holds_figures(text: &str) -> bool {
    static FIGURES: OnceLock<Option<Regex>> = OnceLock::new();
    let lowered = text.trim().to_lowercase();
    if lowered.starts_with('©') {
        return false;
    }
    FIGURES
        .get_or_init(|| Regex::new(r"\d{3,}|\d+[.,]\d+|\d\s*%").ok())
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(&lowered))
}

/// What a map fills of a deck: the texts (slide index, text index) and the slides it reaches.
#[derive(Default)]
struct Reach {
    texts: BTreeSet<(usize, usize)>,
    slides: BTreeSet<usize>,
}

/// The texts of `slide` that `find` names, one by one.
fn texts_found(slide: &SlideFacts, find: &Json) -> Vec<usize> {
    (0..slide.texts.len())
        .filter(|index| {
            let alone = SlideFacts { texts: vec![slide.texts[*index].clone()], ..SlideFacts::default() };
            found_box(&alone, find)
        })
        .collect()
}

fn reach_of(map: &Json, deck: &[SlideFacts]) -> Reach {
    let mut reach = Reach::default();
    for rule in map.get("slides").and_then(Json::as_array).into_iter().flatten() {
        for (at, slide) in deck.iter().enumerate().filter(|(_, slide)| slide_matches(slide, rule)) {
            let boxed = super::deck_summary::lines_of_the_box(rule, slide);
            reach.texts.extend(boxed.into_iter().map(|index| (at, index)));
            for spec in rule.get("shapes").and_then(Json::as_array).into_iter().flatten() {
                let Some(find) = spec.get("find") else { continue };
                let found = texts_found(slide, find);
                if !found.is_empty() {
                    reach.slides.insert(at);
                }
                reach.texts.extend(found.into_iter().map(|index| (at, index)));
                for paragraph in spec.get("paragraphs").and_then(Json::as_array).into_iter().flatten() {
                    let Some(label) =
                        ["after", "starts_with", "section"].iter().find_map(|key| text_of(paragraph, key))
                    else {
                        continue;
                    };
                    for (index, text) in slide.texts.iter().enumerate().filter(|(_, text)| matches_start(label, text)) {
                        reach.slides.insert(at);
                        reach.texts.insert((at, index));
                        // The paragraphs under a label belong to it until the next label.
                        reach.texts.extend(
                            slide
                                .texts
                                .iter()
                                .enumerate()
                                .skip(index + 1)
                                .take_while(|(_, next)| !next.trim().ends_with(':'))
                                .map(|(next, _)| (at, next)),
                        );
                        let _ = text;
                    }
                }
            }
            if rule.get("tables").and_then(Json::as_array).is_some_and(|tables| !tables.is_empty())
                && !slide.tables.is_empty()
            {
                reach.slides.insert(at);
            }
        }
    }
    reach
}

fn excerpt(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = flat.chars().take(48).collect();
    if flat.chars().count() > 48 {
        format!("{cut}...")
    } else {
        cut
    }
}

/// The fill steps of the draft that have a map written as an object, with the facts of their deck.
fn mapped_decks<'a>(nodes: &'a [Json], files: &'a [ExampleFileInfo]) -> Vec<(&'a str, &'a Json, &'a ExampleFileInfo)> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL))
        .filter_map(|step| {
            let map = step.get("map").filter(|map| map.is_object())?;
            let deck = super::deck_places::deck_of(step, nodes, files)?;
            deck.deck_facts.as_ref()?;
            Some((step.get("id").and_then(Json::as_str).unwrap_or("?"), map, deck))
        })
        .collect()
}

/// The problem to send back when the map leaves a text of the deck that names a period (or, on a
/// slide it fills, figures) as the template has it; `None` otherwise.
pub(super) fn stale_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for (id, map, deck) in mapped_decks(nodes, files) {
        let slides = &deck.deck_facts.as_ref()?.slides;
        let reach = reach_of(map, slides);
        let mut stale: Vec<(usize, String)> = Vec::new();
        for (at, slide) in slides.iter().enumerate() {
            for (index, text) in slide.texts.iter().enumerate() {
                if reach.texts.contains(&(at, index)) {
                    continue;
                }
                let figures = reach.slides.contains(&at) && holds_figures(text);
                if names_a_period(text) || figures {
                    stale.push((slide.number, excerpt(text)));
                }
            }
        }
        if stale.is_empty() {
            continue;
        }
        let numbers: BTreeSet<usize> = stale.iter().map(|(number, _)| *number).collect();
        let shown = stale
            .iter()
            .take(LISTED)
            .map(|(number, text)| format!("slide {number} \"{text}\""))
            .collect::<Vec<_>>()
            .join("; ");
        let more = stale.len().saturating_sub(LISTED);
        problems.push(format!(
            "the map of step `{id}` leaves texts of the deck `{}` that keep last month's text or figures: {shown}{} (slides: {})",
            deck.name,
            if more > 0 { format!("; and {more} more") } else { String::new() },
            numbers.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
        ));
    }
    (!problems.is_empty()).then(|| {
        format!(
            "{}. The deck would show two periods at once (a title of September over the numbers of October). Add a \
             `shapes` rule with `find` and `text` for each of them (the period in the title, the headline, the \
             narrative, the campaign, the summary), reading a value of the step, or say in your opening sentences \
             which texts stay as the template has them",
            problems.join("; ")
        )
    })
}

/// The slides of the deck of the draft that the map does not reach and that have text of their own (the campaign
/// slides are asked about by `deck_campaigns`), with the deck; `None` when there is none or no map.
fn left_slides<'a>(
    flow_yaml: &str,
    files: &'a [ExampleFileInfo],
) -> Option<(&'a ExampleFileInfo, Vec<&'a SlideFacts>)> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let (_, map, mapped) = mapped_decks(nodes, files).into_iter().next()?;
    // The same file, borrowed from `files` and not through the document read here.
    let deck = files.iter().find(|file| std::ptr::eq(*file, mapped))?;
    let slides = &deck.deck_facts.as_ref()?.slides;
    let reach = reach_of(map, slides);
    // A title slide or a closing slide has one text and nothing to fill.
    // The slides of the best and the worst campaign have a question of their own (`deck_campaigns`).
    let campaigns = super::deck_campaigns::slide_numbers(files);
    let left: Vec<&SlideFacts> = slides
        .iter()
        .enumerate()
        .filter(|(at, slide)| {
            !reach.slides.contains(at)
                && !campaigns.contains(&slide.number)
                && slide.texts.iter().filter(|text| !text.trim().is_empty()).count() > 1
                && !only_a_period(slide)
        })
        .map(|(_, slide)| slide)
        .collect();
    if left.is_empty() {
        return None;
    }
    Some((deck, left))
}

/// A slide whose texts besides its title and its notices only name the period ("Aurora Run MBR", "September 2026",
/// "© 2026 ..."): its month is the run's, which the agent has, and the stale text check sends it back to the builder;
/// the person is not asked about it (item 374's economy build waited for an answer about its title slide).
fn only_a_period(slide: &SlideFacts) -> bool {
    let title = slide.title.as_deref().map(str::trim).unwrap_or_default();
    let mut rest = slide
        .texts
        .iter()
        .map(|text| text.trim())
        .filter(|text| !text.is_empty() && *text != title && !is_notice(&text.to_lowercase()))
        .peekable();
    rest.peek().is_some() && rest.all(|text| names_a_month(text) && text.chars().count() <= 40)
}

/// The numbers of the slides the person is still asked about ([`question`]).
pub(super) fn pending_slides(flow_yaml: &str, files: &[ExampleFileInfo]) -> Vec<usize> {
    left_slides(flow_yaml, files).map(|(_, left)| left.iter().map(|slide| slide.number).collect()).unwrap_or_default()
}

/// The question about the slides the map does not reach at all: they keep the template's text and
/// numbers. `None` when every slide with text of its own is reached or the draft has no map.
pub(super) fn question(flow_yaml: &str, files: &[ExampleFileInfo], language: Language) -> Option<String> {
    let (deck, left) = left_slides(flow_yaml, files)?;
    let mut titles: Vec<String> = Vec::new();
    for slide in &left {
        let title = slide.title.clone().unwrap_or_else(|| format!("slide {}", slide.number));
        if !titles.contains(&title) {
            titles.push(title);
        }
    }
    let numbers = left.iter().take(LISTED).map(|slide| slide.number.to_string()).collect::<Vec<_>>().join(", ");
    let more = left.len().saturating_sub(LISTED);
    let shown = titles.iter().take(4).map(|title| format!("\"{title}\"")).collect::<Vec<_>>().join(", ");
    Some(match language {
        Language::Indonesian => format!(
            "Slide {numbers}{} di `{}` ({shown}) tidak diisi agen dan tetap berisi teks dan angka bulan lalu. Angka atau \
             teks mana yang masuk ke slide itu?",
            if more > 0 { format!(" dan {more} lainnya") } else { String::new() },
            deck.name
        ),
        _ => format!(
            "Slides {numbers}{} of `{}` ({shown}) are not filled by the agent and keep last month's text and figures. \
             Which numbers or text belong on them?",
            if more > 0 { format!(" and {more} more") } else { String::new() },
            deck.name
        ),
    })
}

#[cfg(test)]
mod tests;
