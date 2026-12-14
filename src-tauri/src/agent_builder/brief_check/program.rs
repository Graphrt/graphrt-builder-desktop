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
    /// The run ended well and items of a step failed on the way (what the steps made is still checked): what failed, said in
    /// one sentence ([`crate::agent_builder::partial_run`]).
    Partial {
        reason: String,
    },
}

/// What the program checks read besides the run: the example files the agent was built from.
pub(crate) struct Known<'a> {
    pub files: &'a [ExampleFileInfo],
    /// Item (campaign) to its one scope (brand), read from the example files (`scope::item_scopes`).
    pub item_scopes: &'a std::collections::HashMap<String, String>,
    /// Currency code to the sum of the example files' figures labelled with it (`money_scale::ceilings`).
    pub money_ceilings: &'a std::collections::HashMap<String, f64>,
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
    // The run went to its end with items that failed: it is not "ran without an error" (item 378's uc07 showed "Agent berjalan
    // tanpa error" next to "semuanya ditandai gagal"), and the items about what it made are checked as for any run.
    if let (RunEnd::Partial { reason }, Check::RunOk) = (end, &item.check) {
        return Some(Verdict::failed(id, reason.clone()));
    }
    match &item.check {
        // A run that ended without an error but made nothing (no text, no file): item 374's round 3 had a step no edge
        // led to, and the run "succeeded" before the steps that write anything.
        Check::RunOk if result.made_nothing() => Some(Verdict::failed(
            id,
            "the run ended without an error but made nothing (no text and no file): a step it needs never ran"
                .to_owned(),
        )),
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
        Check::NoMetaText => no_meta_text(id, result, config),
        Check::Mentions { terms } => mentions(id, terms, result, config),
        Check::DeckRefreshed => deck_refreshed(id, result, known.files),
        Check::DistinctEntries => distinct_entries(id, result, known.files),
        Check::OneScope { .. } => one_scope(id, result, known.item_scopes),
        Check::MoneyFormat => money_format(id, result, config),
        Check::RateFormat => rate_format(id, result, config),
        Check::MoneyScale => money_scale(id, result, known.money_ceilings, config),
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

/// The paragraphs of `result` with leaked text (`leak_patterns`), and where the first one is.
fn leaked(result: &Evidence, config: &BriefCheckConfig) -> Vec<(String, &'static str)> {
    let leaks = config.leaks();
    let mut found = Vec::new();
    for (place, text) in result.paragraphs() {
        // The value of an end step may be the path of the file the agent saved (`deck: /…/reports/x.pptx`): a path
        // leaks only into what a person reads, a slide or a document (found by the replay of rounds 31 and 32).
        let is_value_of_a_step = place.starts_with("result of step");
        let leaks_here = |index: usize| index == 0 || !is_value_of_a_step;
        if let Some(index) =
            leaks.iter().enumerate().position(|(index, pattern)| leaks_here(index) && pattern.is_match(&text))
        {
            // What leaked is named, never quoted: a path holds the name of the person's account.
            let kind = match index {
                0 => "raw data of a step (JSON)",
                _ => "a file path",
            };
            found.push((place, kind));
        }
    }
    found
}

/// No instruction words, placeholders, raw data of a step or file path in what the agent made.
fn no_meta_text(id: &str, result: &Evidence, config: &BriefCheckConfig) -> Option<Verdict> {
    let text = result.all_text().to_lowercase();
    let phrases: Vec<&str> = config
        .meta_phrases
        .iter()
        .map(String::as_str)
        .filter(|phrase| !phrase.trim().is_empty() && text.contains(&phrase.to_lowercase()))
        .collect();
    let leaks = leaked(result, config);
    if phrases.is_empty() && leaks.is_empty() {
        return Some(Verdict::passed(id));
    }
    let mut reasons = Vec::new();
    if !phrases.is_empty() {
        reasons.push(format!("the result holds words meant for the agent: {}", quoted(&phrases)));
    }
    let mut places: Vec<String> = Vec::new();
    for (place, kind) in &leaks {
        let line = format!("{kind} on {place}");
        if !places.contains(&line) {
            places.push(line);
        }
    }
    if !places.is_empty() {
        places.truncate(4);
        reasons.push(format!("the result shows {}", places.join(", ")));
    }
    Some(Verdict::failed(id, reasons.join("; ")))
}

/// Each term (`a|b`: one of several spellings) is named as a word in what the agent made, outside leaked text.
fn mentions(id: &str, terms: &[String], result: &Evidence, config: &BriefCheckConfig) -> Option<Verdict> {
    let leaks = config.leaks();
    let clean: Vec<String> = result
        .paragraphs()
        .into_iter()
        .map(|(_, text)| text)
        .filter(|text| !leaks.iter().any(|pattern| pattern.is_match(text)))
        .collect();
    let clean = clean.join("\n");
    let named = |spelling: &str| {
        regex::RegexBuilder::new(&format!(r"\b{}\b", regex::escape(spelling.trim())))
            .case_insensitive(true)
            .build()
            .is_ok_and(|pattern| pattern.is_match(&clean))
    };
    let missing: Vec<&str> = terms
        .iter()
        .map(|term| term.trim())
        .filter(|term| {
            !term.is_empty() && !term.split('|').any(|spelling| !spelling.trim().is_empty() && named(spelling))
        })
        .collect();
    Some(if missing.is_empty() {
        Verdict::passed(id)
    } else {
        Verdict::failed(id, format!("the result does not name {} (outside raw data)", quoted(&missing)))
    })
}

/// The figures of a slide: its tokens that hold a digit, without years and periods (`2026`, `2026-10`), which change
/// with the month whatever the agent does.
fn figures_of(text: &str) -> std::collections::BTreeSet<String> {
    text.split(|character: char| character.is_whitespace() || "|()[]{}\":;".contains(character))
        .map(|token| token.trim_matches(|character: char| ",.!?*%".contains(character)))
        .filter(|token| token.chars().any(|character| character.is_ascii_digit()))
        .filter(|token| !is_period(token))
        .map(str::to_owned)
        .collect()
}

fn is_period(token: &str) -> bool {
    let digits =
        |part: &str, length: usize| part.len() == length && part.chars().all(|character| character.is_ascii_digit());
    let year = |part: &str| digits(part, 4) && (part.starts_with("19") || part.starts_with("20"));
    match token.split_once('-') {
        Some((year_part, month)) => year(year_part) && digits(month, 2),
        None => year(token),
    }
}

/// No slide of the deck the agent made still shows the template's figures: a slide whose figures are all the template
/// slide's is last period's (round 31: the contribution and the Summary slides of p1, the campaign slides of both). Nor
/// its period: a text of the template that names a month and is on the same slide unchanged (item 374's economy build
/// left "September 2026" on the title slide of October's deck; the build's own check had given up on it). The two
/// findings are two clauses of the reason, so what waits for the person's answer can be taken out of one of them.
fn deck_refreshed(id: &str, result: &Evidence, files: &[ExampleFileInfo]) -> Option<Verdict> {
    let template = template_deck(files)?;
    let Some((_, made)) = result.decks.first() else {
        return Some(Verdict::failed(id, "the run made no deck".to_owned()));
    };
    let stale: Vec<String> = template
        .slides
        .iter()
        .filter_map(|before| {
            let figures = figures_of(&evidence::slide_text(before));
            let after = made.slides.iter().find(|slide| slide.number == before.number)?;
            (!figures.is_empty() && figures == figures_of(&evidence::slide_text(after)))
                .then(|| before.number.to_string())
        })
        .collect();
    // A table the agent left as the template had it: item 374's round 2 wrote October's paragraph above September's
    // concept table, and the slide's figures as a whole were no longer the template's (Q1).
    let tables: Vec<String> = template
        .slides
        .iter()
        .filter(|before| !stale.contains(&before.number.to_string()))
        .filter_map(|before| {
            let after = made.slides.iter().find(|slide| slide.number == before.number)?;
            let kept = before.tables.iter().zip(&after.tables).any(|(old, new)| {
                let figures = figures_of(&table_text(old));
                !figures.is_empty() && figures == figures_of(&table_text(new))
            });
            kept.then(|| before.number.to_string())
        })
        .collect();
    let mut periods: Vec<(usize, String)> = Vec::new();
    for before in &template.slides {
        let Some(after) = made.slides.iter().find(|slide| slide.number == before.number) else { continue };
        let kept = before.texts.iter().find(|text| {
            crate::agent_builder::deck_stale::names_a_month(text)
                && after.texts.iter().any(|made_text| normalized(made_text) == normalized(text))
        });
        if let Some(kept) = kept {
            periods.push((before.number, kept.trim().to_owned()));
        }
    }
    let mut clauses = Vec::new();
    if !stale.is_empty() {
        clauses.push(format!("slides {} still show last period's figures", stale.join(", ")));
    }
    if !tables.is_empty() {
        let word = if tables.len() == 1 { "slide" } else { "slides" };
        clauses.push(format!("the tables of {word} {} still show last period's figures", tables.join(", ")));
    }
    if !periods.is_empty() {
        let numbers: Vec<String> = periods.iter().map(|(number, _)| number.to_string()).collect();
        let mut texts: Vec<String> = periods.iter().map(|(_, text)| format!("\"{text}\"")).collect();
        texts.dedup();
        let (word, verb) = if numbers.len() == 1 { ("slide", "names") } else { ("slides", "name") };
        clauses.push(format!("{word} {} still {verb} last period ({})", numbers.join(", "), texts.join(", ")));
    }
    Some(if clauses.is_empty() { Verdict::passed(id) } else { Verdict::failed(id, clauses.join("; ")) })
}

/// The cells of a table, row by row.
fn table_text(table: &crate::agent_builder::file_structure::TableFacts) -> String {
    table.cells.iter().map(|row| row.join(" | ")).collect::<Vec<_>>().join("\n")
}

/// Shortest paragraph that counts as an entry's own text (a footer or a label is shorter, or in the template).
const MIN_ENTRY_CHARS: usize = 60;

/// No paragraph the agent wrote (one the template does not have) is on the slides of two entries: each entry has its own
/// text (round 31's p1 put one country's paragraph on the slides of all five). The slides of one entry share a title
/// ("Concept Level - Aurora Run ID: CRM Contributions"), and one paragraph on two of them (a headline repeated in the
/// body, round 32's p1) is not a repeat across entries. A slide without a title is an entry of its own.
fn distinct_entries(id: &str, result: &Evidence, files: &[ExampleFileInfo]) -> Option<Verdict> {
    let template = template_deck(files)?;
    let (_, made) = result.decks.first()?;
    let in_template: std::collections::HashSet<String> =
        template.slides.iter().flat_map(|slide| slide.texts.iter().map(|text| normalized(text))).collect();
    let entry_of = |slide: &crate::agent_builder::file_structure::SlideFacts| {
        slide
            .title
            .as_deref()
            .map(normalized)
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| format!("#{}", slide.number))
    };
    // Each paragraph: the entries it is on, and the slides.
    let mut seen: std::collections::HashMap<String, (std::collections::BTreeSet<String>, Vec<usize>)> =
        std::collections::HashMap::new();
    for slide in &made.slides {
        for text in &slide.texts {
            let key = normalized(text);
            if key.chars().count() >= MIN_ENTRY_CHARS && !in_template.contains(&key) {
                let (entries, slides) = seen.entry(key).or_default();
                entries.insert(entry_of(slide));
                if !slides.contains(&slide.number) {
                    slides.push(slide.number);
                }
            }
        }
    }
    let mut repeated: Vec<Vec<usize>> =
        seen.into_values().filter(|(entries, _)| entries.len() > 1).map(|(_, slides)| slides).collect();
    repeated.sort();
    Some(match repeated.first() {
        None => Verdict::passed(id),
        Some(slides) => Verdict::failed(
            id,
            format!(
                "the same paragraph is on slides {} (each entry needs its own text)",
                slides.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
            ),
        ),
    })
}

/// The items (campaigns) the result names all belong to one scope (brand): round 32's p2 showed Pinewood's and
/// Tidewater's campaigns as the least performing of Aurora Run's markets. Undecided without a map of the items.
fn one_scope(id: &str, result: &Evidence, item_scopes: &std::collections::HashMap<String, String>) -> Option<Verdict> {
    if item_scopes.is_empty() {
        return None;
    }
    let text = result.all_text();
    let mut by_scope: std::collections::BTreeMap<&str, Vec<&str>> = std::collections::BTreeMap::new();
    // How often the result names each scope's items (the scope's own name counts: `scope::with_scope_names`).
    let mut mentions: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for (item, scope) in item_scopes {
        let count = text.matches(item.as_str()).count();
        if count > 0 {
            by_scope.entry(scope.as_str()).or_default().push(item.as_str());
            *mentions.entry(scope.as_str()).or_default() += count;
        }
    }
    if by_scope.len() < 2 {
        return Some(Verdict::passed(id));
    }
    // The scope the result names most is the report's; the others are named with one of their items.
    let main = mentions.iter().max_by_key(|(_, count)| **count).map(|(scope, _)| *scope).unwrap_or_default();
    let others: Vec<String> = by_scope
        .iter()
        .filter(|(scope, _)| **scope != main)
        .map(|(scope, items)| {
            let mut items = items.clone();
            items.sort_unstable();
            format!("{scope} (\"{}\")", items.first().copied().unwrap_or_default())
        })
        .collect();
    Some(Verdict::failed(id, format!("the result names items of other brands than {main}: {}", others.join(", "))))
}

/// No money amount a person reads is more than `money_ceiling_factor` times the sum of the example files' figures in
/// its currency: item 373's small-model build wrote Indonesia's rupiah as "USD 720,695,525.30". `None` when the files
/// label no figures with a currency the config knows.
fn money_scale(
    id: &str,
    result: &Evidence,
    ceilings: &std::collections::HashMap<String, f64>,
    config: &BriefCheckConfig,
) -> Option<Verdict> {
    if ceilings.is_empty() || config.money_ceiling_factor <= 0.0 {
        return None;
    }
    for (place, text) in result.paragraphs() {
        // A value of a step and a table the agent wrote for itself are not what a person reads.
        if place.starts_with("result of step") || place.starts_with("table ") {
            continue;
        }
        let Some(found) = super::money_scale::too_large(
            &text,
            &config.money_currencies,
            &config.money_multipliers,
            ceilings,
            config.money_ceiling_factor,
        ) else {
            continue;
        };
        return Some(Verdict::failed(
            id,
            format!(
                "\"{}\" on {place} is more than all {code} figures of the example files add up to ({code} {:.0}): the \
                 amount is in another currency (the market's own money?) and must not be labelled {code}",
                found.written,
                found.ceiling,
                code = found.code
            ),
        ));
    }
    Some(Verdict::passed(id))
}

/// Every money amount is written as a report shows it (`bad_money_patterns`): round 32's p2 wrote "IDR 720,695,525.3".
fn money_format(id: &str, result: &Evidence, config: &BriefCheckConfig) -> Option<Verdict> {
    let patterns: Vec<regex::Regex> =
        config.bad_money_patterns.iter().filter_map(|pattern| regex::Regex::new(pattern).ok()).collect();
    if patterns.is_empty() {
        return None;
    }
    for (place, text) in result.paragraphs() {
        // A value of a step (a file path, a number for a table) is not what a person reads.
        if place.starts_with("result of step") || place.starts_with("table ") {
            continue;
        }
        if let Some(found) = patterns.iter().find_map(|pattern| pattern.find(&text)) {
            let amount = found.as_str().trim_end_matches(|character: char| !character.is_alphanumeric());
            return Some(Verdict::failed(
                id,
                format!("a money amount is not written as a report shows it: \"{amount}\" on {place}"),
            ));
        }
    }
    if let Some((cell, header, place)) = raw_money_cell(result, config) {
        return Some(Verdict::failed(
            id,
            format!("a money amount is not written as a report shows it: \"{cell}\" under \"{header}\" on {place}"),
        ));
    }
    Some(Verdict::passed(id))
}

/// A cell of a deck's table under a column whose heading names a currency (`CRM Sales (USD)`) that holds an amount
/// as stored: four digits or more with no thousand separator, or one stray decimal. Item 374's economy build wrote
/// "45043.47" in the column the template wrote "USD 53,088" in; the cell has no currency of its own, so the patterns
/// of `bad_money_patterns` did not see it.
fn raw_money_cell(result: &Evidence, config: &BriefCheckConfig) -> Option<(String, String, String)> {
    static RAW: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    let raw =
        RAW.get_or_init(|| regex::Regex::new(r"^[-+]?(?:\d{4,}(?:\.\d+)?|\d{1,3}(?:,\d{3})*\.\d)$").ok()).as_ref()?;
    for (name, deck) in &result.decks {
        for slide in &deck.slides {
            for table in &slide.tables {
                let Some((header_at, header)) = table.cells.iter().enumerate().find(|(_, row)| {
                    row.iter()
                        .any(|cell| super::money_scale::currency_of_label(cell, &config.money_currencies).is_some())
                }) else {
                    continue;
                };
                let money_columns: Vec<usize> = header
                    .iter()
                    .enumerate()
                    .filter(|(_, cell)| super::money_scale::currency_of_label(cell, &config.money_currencies).is_some())
                    .map(|(column, _)| column)
                    .collect();
                for row in table.cells.iter().skip(header_at + 1) {
                    for &column in &money_columns {
                        let Some(cell) = row.get(column) else { continue };
                        // The currency written in the cell ("USD 45043.47") is the patterns' case; a bare amount is
                        // this one's.
                        let amount = cell.trim();
                        if raw.is_match(amount) {
                            return Some((
                                amount.to_owned(),
                                header[column].trim().to_owned(),
                                format!("slide {} of {name}", slide.number),
                            ));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Every rate a person reads is a percentage (`bad_rate_patterns`): item 374's round 2 wrote "Open rate: 0.295" and
/// "CTR: 0.0235" on its campaign slides, under a template that wrote "47.87%".
fn rate_format(id: &str, result: &Evidence, config: &BriefCheckConfig) -> Option<Verdict> {
    let patterns: Vec<regex::Regex> =
        config.bad_rate_patterns.iter().filter_map(|pattern| regex::Regex::new(pattern).ok()).collect();
    if patterns.is_empty() {
        return None;
    }
    for (place, text) in result.paragraphs() {
        // A value of a step and a table the agent wrote for itself are not what a person reads.
        if place.starts_with("result of step") || place.starts_with("table ") {
            continue;
        }
        if let Some(found) = patterns.iter().find_map(|pattern| pattern.find(&text)) {
            return Some(Verdict::failed(
                id,
                format!(
                    "a rate is written as a raw ratio, not as a percentage: \"{}\" on {place}",
                    found.as_str().trim()
                ),
            ));
        }
    }
    Some(Verdict::passed(id))
}
