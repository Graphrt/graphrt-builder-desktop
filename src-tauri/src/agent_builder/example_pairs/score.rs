//! Compares what the agent made with the person's example of the result, without a model.
//!
//! What counts, because a person can say it and a program can check it:
//!
//! - **figures**: every number of the example appears in what was made (rounding both ways,
//!   `1.2 million` states `1,234,567`; the comparison is graphrt's own `compare_numbers`, the one
//!   behind the `numbers` assertion of `graphrt eval` and `check: numbers`);
//! - **structure**: the columns of the example's tables, its sections (headings, sheets) and, for
//!   JSON, its keys are there.
//!
//! What does not count: wording, order of rows, extra figures or extra columns, the style. A
//! result that is in the example's spirit but says it differently is not a failure here.
//!
//! The result is a [`Report`] that says in plain words what does not match yet, in the language
//! of the person's request.

use graphrt_core::grounding::compare_numbers;
use graphrt_core::grounding::figures::NumberRules;

use super::facts::{kind_of, Facts};
use crate::agent_builder::language::Language;

/// Most items one line of the report names; the rest are counted.
const MAX_NAMED: usize = 8;
/// Fewest digits of a number that a workflow must not write out when the example holds it.
const COPIED_MIN_DIGITS: usize = 4;

/// One thing of the example that the result does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gap {
    /// The agent made nothing to compare.
    NothingMade,
    /// Numbers of the example file the result does not state.
    Numbers {
        file: String,
        missing: Vec<String>,
        total: usize,
    },
    Columns {
        file: String,
        missing: Vec<String>,
    },
    Sections {
        file: String,
        missing: Vec<String>,
    },
    Keys {
        file: String,
        missing: Vec<String>,
    },
    /// Figures of the example that the agent's own steps write out instead of working them out.
    Copied {
        figures: Vec<String>,
    },
}

/// How a result matches the example.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub gaps: Vec<Gap>,
    /// Things of the example that were checked (numbers, columns, sections, keys).
    pub checked: usize,
    /// Of those, the ones the result has.
    pub matched: usize,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.gaps.is_empty()
    }

    /// Adds the gap of figures the agent's document copies from the example.
    pub fn add_copied(&mut self, figures: Vec<String>) {
        if !figures.is_empty() {
            self.checked += 1;
            self.gaps.push(Gap::Copied { figures });
        }
    }

    /// Share of the example that the result has, 0 to 100.
    pub fn percent(&self) -> u32 {
        if self.checked == 0 {
            return 100;
        }
        u32::try_from(self.matched * 100 / self.checked).unwrap_or(100)
    }

    /// What does not match yet, one sentence per gap, in plain words.
    pub fn lines(&self, language: Language) -> Vec<String> {
        self.gaps.iter().map(|gap| gap_line(gap, language)).collect()
    }

    /// The one-line summary: how much matches, and what.
    pub fn summary(&self, language: Language) -> String {
        let lines = self.lines(language);
        let head = match (language, self.passed()) {
            (Language::Indonesian, true) => "Hasilnya cocok dengan contoh.".to_owned(),
            (_, true) => "The result matches the example.".to_owned(),
            (Language::Indonesian, false) => {
                format!("Hasilnya cocok {}% dengan contoh. Yang belum cocok:", self.percent())
            }
            (_, false) => format!("The result matches {}% of the example. Not matching yet:", self.percent()),
        };
        std::iter::once(head).chain(lines.into_iter().map(|line| format!("- {line}"))).collect::<Vec<_>>().join("\n")
    }

    /// The request to the builder that asks it to close the gaps. It says the figures are to be
    /// worked out from the input: copying them from the example makes a test that passes and an
    /// agent that is wrong on the next month's data.
    pub fn fix_request(&self, language: Language) -> String {
        let gaps = self.lines(language).into_iter().map(|line| format!("- {line}")).collect::<Vec<_>>().join("\n");
        match language {
            Language::Indonesian => format!(
                "Agent ini dijalankan pada file contoh dan hasilnya belum sama dengan contoh hasil yang diberikan.\n{gaps}\n\
                 Perbaiki langkah yang membuat hasil itu supaya hasilnya sama dengan contoh. Angka harus dihitung \
                 dari data masukan; jangan menulis angka dari contoh hasil ke dalam langkah mana pun. Jangan ubah hal lain."
            ),
            _ => format!(
                "The agent was run on the example input and its result does not match the example result yet.\n{gaps}\n\
                 Fix the steps that make that result so it matches the example. The figures must be worked out \
                 from the input data; never write a figure of the example result into a step. Change nothing else."
            ),
        }
    }
}

fn normal(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn named(items: &[String]) -> String {
    let shown = items.iter().take(MAX_NAMED).map(|item| format!("\"{item}\"")).collect::<Vec<_>>().join(", ");
    match items.len().checked_sub(MAX_NAMED) {
        Some(more) if more > 0 => format!("{shown} (+{more})"),
        _ => shown,
    }
}

fn gap_line(gap: &Gap, language: Language) -> String {
    let id = language == Language::Indonesian;
    match gap {
        Gap::NothingMade => if id {
            "Agent tidak menghasilkan apa pun yang bisa dibandingkan dengan contoh."
        } else {
            "The agent made nothing that can be compared with the example."
        }
        .to_owned(),
        Gap::Numbers { file, missing, total } => {
            let shown = missing.iter().take(MAX_NAMED).cloned().collect::<Vec<_>>().join(", ");
            let more = missing.len().saturating_sub(MAX_NAMED);
            let more = if more > 0 { format!(" (+{more})") } else { String::new() };
            if id {
                format!("{file}: {} dari {total} angka contoh belum ada di hasil: {shown}{more}.", missing.len())
            } else {
                format!(
                    "{file}: {} of the {total} figures of the example are not in the result: {shown}{more}.",
                    missing.len()
                )
            }
        }
        Gap::Columns { file, missing } => {
            if id {
                format!("{file}: kolom yang belum ada di hasil: {}.", named(missing))
            } else {
                format!("{file}: columns missing from the result: {}.", named(missing))
            }
        }
        Gap::Sections { file, missing } => {
            if id {
                format!("{file}: bagian yang belum ada di hasil: {}.", named(missing))
            } else {
                format!("{file}: sections missing from the result: {}.", named(missing))
            }
        }
        Gap::Copied { figures } => copied_line(figures, language),
        Gap::Keys { file, missing } => {
            if id {
                format!("{file}: isian JSON yang belum ada di hasil: {}.", named(missing))
            } else {
                format!("{file}: JSON fields missing from the result: {}.", named(missing))
            }
        }
    }
}

/// All the produced facts as one, for an example that has no counterpart of its own kind.
fn merged(produced: &[Facts]) -> Facts {
    Facts {
        name: String::new(),
        text: produced.iter().map(|facts| facts.text.as_str()).collect::<Vec<_>>().join("\n"),
        tables: produced.iter().flat_map(|facts| facts.tables.clone()).collect(),
        sections: produced.iter().flat_map(|facts| facts.sections.clone()).collect(),
        keys: produced.iter().flat_map(|facts| facts.keys.clone()).collect(),
    }
}

/// The part of `produced` that stands for `expected`: the file of the same kind that states most
/// of its figures; else everything that was made, taken as one.
fn counterpart(expected: &Facts, produced: &[Facts]) -> Facts {
    let kind = kind_of(&expected.name);
    let same_kind: Vec<&Facts> = produced.iter().filter(|facts| kind_of(&facts.name) == kind).collect();
    // The same file name wins; else the one that has most of the figures.
    if let Some(same_name) = same_kind.iter().find(|facts| normal(&facts.name) == normal(&expected.name)) {
        return (*same_name).clone();
    }
    let best = same_kind
        .iter()
        .max_by_key(|facts| compare_numbers(&facts.text, &expected.text, NumberRules::default()).both.len());
    match best {
        Some(best) => (*best).clone(),
        None => merged(produced),
    }
}

/// Compares what was made with the example results.
pub fn compare(expected: &[Facts], produced: &[Facts]) -> Report {
    let mut report = Report::default();
    let anything = produced.iter().any(|facts| !facts.text.trim().is_empty());
    if !anything {
        report.gaps.push(Gap::NothingMade);
        report.checked = expected.iter().map(checked_items).sum::<usize>().max(1);
        return report;
    }
    for example in expected {
        let actual = counterpart(example, produced);
        let label = if example.name.is_empty() { "result".to_owned() } else { example.name.clone() };
        // Figures.
        let comparison = compare_numbers(&actual.text, &example.text, NumberRules::default());
        let total = comparison.reference_count();
        report.checked += total;
        report.matched += comparison.both.len();
        if !comparison.reference_only.is_empty() {
            report.gaps.push(Gap::Numbers { file: label.clone(), missing: comparison.reference_only, total });
        }
        // Structure: columns, sections and keys, each compared as written, case and spacing aside.
        let have_columns: Vec<String> =
            actual.tables.iter().flat_map(|table| table.columns.iter().map(|column| normal(column))).collect();
        let wanted_columns: Vec<String> = example.tables.iter().flat_map(|table| table.columns.clone()).collect();
        let lacking = |wanted: &[String],
                       have: &dyn Fn(&str) -> bool,
                       make: fn(String, Vec<String>) -> Gap,
                       report: &mut Report| {
            report.checked += wanted.len();
            let missing: Vec<String> = wanted.iter().filter(|item| !have(&normal(item))).cloned().collect();
            report.matched += wanted.len() - missing.len();
            if !missing.is_empty() {
                report.gaps.push(make(label.clone(), missing));
            }
        };
        lacking(
            &wanted_columns,
            &|item| have_columns.iter().any(|have| have == item),
            |file, missing| Gap::Columns { file, missing },
            &mut report,
        );
        let actual_text = normal(&actual.text);
        let have_sections: Vec<String> = actual.sections.iter().map(|section| normal(section)).collect();
        lacking(
            &example.sections,
            &|item| have_sections.iter().any(|have| have == item) || actual_text.contains(item),
            |file, missing| Gap::Sections { file, missing },
            &mut report,
        );
        let have_keys: Vec<String> = actual.keys.iter().map(|key| normal(key)).collect();
        lacking(
            &example.keys,
            &|item| have_keys.iter().any(|have| have == item),
            |file, missing| Gap::Keys { file, missing },
            &mut report,
        );
    }
    report
}

fn checked_items(facts: &Facts) -> usize {
    compare_numbers("", &facts.text, NumberRules::default()).reference_count()
        + facts.tables.iter().map(|table| table.columns.len()).sum::<usize>()
        + facts.sections.len()
        + facts.keys.len()
}

/// Figures of the example that the workflow document writes out itself (a number of four digits
/// or more, other than a year). A workflow that holds the answer passes any check and is wrong on
/// the next input, so the builder is told to calculate them instead.
pub fn copied_figures(flow_yaml: &str, expected: &[Facts]) -> Vec<String> {
    let mut copied: Vec<String> = Vec::new();
    for example in expected {
        for number in compare_numbers(flow_yaml, &example.text, NumberRules::default()).both {
            let digits = number.chars().filter(char::is_ascii_digit).count();
            let year = number.len() == 4 && (number.starts_with("19") || number.starts_with("20"));
            if digits >= COPIED_MIN_DIGITS && !year && !copied.contains(&number) {
                copied.push(number);
            }
        }
    }
    copied
}

fn copied_line(copied: &[String], language: Language) -> String {
    let shown = copied.iter().take(MAX_NAMED).cloned().collect::<Vec<_>>().join(", ");
    match language {
        Language::Indonesian => format!(
            "Angka dari contoh hasil ditulis langsung di dalam langkah agent ({shown}). Hitung dari data masukan, jangan disalin."
        ),
        _ => format!(
            "Figures of the example result are written into the agent's steps ({shown}). Work them out from the input instead of copying them."
        ),
    }
}

#[cfg(test)]
mod tests;
