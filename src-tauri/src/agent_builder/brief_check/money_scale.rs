//! Whether a money amount is in the currency it is written in, read on this computer (item 374). Item 373's small-model
//! builds wrote Indonesia's rupiah sales as "USD 720,695,525.30" and Vietnam's dong as "USD 326,836,535": the format is
//! right (`money_format` passes it), the currency is not. The example files hold figures labelled with a currency
//! (a column "CRM Sales (USD)"); all of them added up are more than any amount of that currency a report of the same
//! data can state. An amount far above that sum is in another currency. Nothing here reaches a model.
//!
//! The currencies, the words that label them and the margin are in `brief_check.yaml` (`money_currencies`,
//! `money_multipliers`, `money_ceiling_factor`).

use std::collections::HashMap;
use std::path::Path;

use calamine::{open_workbook_auto, Data, Reader};
use regex::Regex;
use serde::Deserialize;

use super::scope::fields;

/// Largest example file read, in bytes; most rows of a CSV read.
const MAX_BYTES: u64 = 50 * 1024 * 1024;
const MAX_ROWS: usize = 500_000;

/// A currency the check knows: how a text writes it and how a column or row of the example files names it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct MoneyCurrency {
    /// The code the reason names (`USD`).
    pub code: String,
    /// What is written next to an amount of it, before or after (`usd`, `us$`, `$`); case ignored.
    pub written: Vec<String>,
    /// Words of a column or row label of the example files that say its figures are in it (`usd`).
    pub labels: Vec<String>,
}

/// Lowercase words of `text`, split at anything that is not a letter or digit.
fn label_words(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The currency whose label `text` holds, when exactly one does.
pub(crate) fn currency_of_label<'a>(text: &str, currencies: &'a [MoneyCurrency]) -> Option<&'a MoneyCurrency> {
    let words = label_words(text);
    let mut found = currencies
        .iter()
        .filter(|currency| currency.labels.iter().any(|label| words.iter().any(|word| word == &label.to_lowercase())));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// A cell of a sheet, as the scan needs it.
enum Cell {
    Number(f64),
    Text(String),
    Empty,
}

fn cell_of(data: &Data) -> Cell {
    match data {
        Data::Int(value) => Cell::Number(*value as f64),
        Data::Float(value) => Cell::Number(*value),
        Data::String(text) if !text.trim().is_empty() => Cell::Text(text.clone()),
        _ => Cell::Empty,
    }
}

/// Adds to `sums` the figures of each currency in `rows`: for a text cell that names one currency, the numbers below it
/// in its column and right of it in its row, each up to the next text cell (a sheet with its header on row 3, a
/// metrics column with "Total sales (USD)" on a row).
fn add_grid(rows: &[Vec<Cell>], currencies: &[MoneyCurrency], sums: &mut HashMap<String, f64>) {
    for (row_index, row) in rows.iter().enumerate() {
        for (column_index, cell) in row.iter().enumerate() {
            let Cell::Text(text) = cell else { continue };
            let Some(currency) = currency_of_label(text, currencies) else { continue };
            let mut total = 0.0;
            for below in rows.iter().skip(row_index + 1) {
                match below.get(column_index) {
                    Some(Cell::Number(value)) => total += value.abs(),
                    Some(Cell::Text(_)) => break,
                    _ => {}
                }
            }
            for right in row.iter().skip(column_index + 1) {
                match right {
                    Cell::Number(value) => total += value.abs(),
                    Cell::Text(_) => break,
                    Cell::Empty => {}
                }
            }
            *sums.entry(currency.code.clone()).or_default() += total;
        }
    }
}

fn workbook_grids(path: &Path) -> Vec<Vec<Vec<Cell>>> {
    let mut workbook = match open_workbook_auto(path) {
        Ok(workbook) => workbook,
        Err(error) => {
            log::info!("the currency check skips {}: {error}", path.display());
            return Vec::new();
        }
    };
    let mut grids = Vec::new();
    for sheet in workbook.sheet_names() {
        match workbook.worksheet_range(&sheet) {
            Ok(range) => grids.push(range.rows().map(|row| row.iter().map(cell_of).collect()).collect()),
            Err(error) => log::info!("the currency check skips sheet {sheet} of {}: {error}", path.display()),
        }
    }
    grids
}

fn csv_grid(path: &Path) -> Vec<Vec<Cell>> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    text.lines()
        .take(MAX_ROWS)
        .map(|line| {
            fields(line)
                .into_iter()
                .map(|field| {
                    let field = field.trim();
                    match field.parse::<f64>() {
                        Ok(value) if value.is_finite() => Cell::Number(value),
                        _ if field.is_empty() => Cell::Empty,
                        _ => Cell::Text(field.to_owned()),
                    }
                })
                .collect()
        })
        .collect()
}

/// Currency code to the sum of every figure the example files at `paths` label with it (CSV files and workbooks;
/// others are skipped). A currency no file labels is absent: amounts in it cannot be checked.
pub(crate) fn ceilings(paths: &[String], currencies: &[MoneyCurrency]) -> HashMap<String, f64> {
    let mut sums = HashMap::new();
    if currencies.is_empty() {
        return sums;
    }
    for path in paths {
        let path = Path::new(path.trim());
        if path.metadata().map_or(true, |meta| meta.len() > MAX_BYTES) {
            continue;
        }
        let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase());
        match extension.as_deref() {
            Some("csv") => add_grid(&csv_grid(path), currencies, &mut sums),
            Some("xlsx" | "xlsm" | "xls") => {
                for grid in workbook_grids(path) {
                    add_grid(&grid, currencies, &mut sums);
                }
            }
            _ => {}
        }
    }
    sums.retain(|_, total| *total > 0.0);
    sums
}

/// The value of an amount as written: "720,695,525.30", "720.695.525,30", "4.4", "1.250" (one separator followed by
/// three digits is a thousand separator).
pub(crate) fn parse_amount(written: &str) -> Option<f64> {
    let last_dot = written.rfind('.');
    let last_comma = written.rfind(',');
    let decimal = match (last_dot, last_comma) {
        (Some(dot), Some(comma)) => Some(if dot > comma { '.' } else { ',' }),
        (Some(_), None) | (None, Some(_)) => {
            let separator = if last_dot.is_some() { '.' } else { ',' };
            let mut parts = written.split(separator);
            let count = written.matches(separator).count();
            let after = parts.next_back().unwrap_or_default();
            (count == 1 && after.len() != 3).then_some(separator)
        }
        (None, None) => None,
    };
    let plain: String = written
        .chars()
        .filter_map(|character| match character {
            '0'..='9' => Some(character),
            separator if Some(separator) == decimal => Some('.'),
            _ => None,
        })
        .collect();
    plain.parse::<f64>().ok()
}

/// The patterns of an amount of `currency`: written before it ("USD 4.4M", "$ 12") or after it ("720,695,525 USD").
/// Group `n` is the number and `m` a multiplier word of `multipliers`.
fn amount_patterns(currency: &MoneyCurrency, multipliers: &HashMap<String, f64>) -> Vec<Regex> {
    let mut written: Vec<String> = currency.written.iter().map(|word| regex::escape(word)).collect();
    // The longest first, so "us$" is not read as "$".
    written.sort_by_key(|word| std::cmp::Reverse(word.len()));
    if written.is_empty() {
        return Vec::new();
    }
    let mut words: Vec<String> = multipliers.keys().map(|word| regex::escape(word)).collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.len()));
    let words = if words.is_empty() { String::new() } else { format!(r"(?:\s?(?P<m>{}))?", words.join("|")) };
    let written = written.join("|");
    let number = r"(?P<n>\d(?:[\d.,]*\d)?)";
    let edge = r"(?:[^\p{L}\p{N}]|$)";
    [
        format!(r"(?i)(?:^|[^\p{{L}}\p{{N}}])(?:{written})\s?{number}{words}{edge}"),
        format!(r"(?i)(?:^|[^\p{{L}}\p{{N}}]){number}\s?(?:{written}){edge}"),
    ]
    .iter()
    .filter_map(|pattern| {
        Regex::new(pattern)
            .map_err(|error| log::error!("brief_check.yaml money currency {} makes no pattern: {error}", currency.code))
            .ok()
    })
    .collect()
}

/// An amount of a text that is far above what the example files hold in its currency.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TooLarge {
    /// The amount as written ("USD 720,695,525.30").
    pub written: String,
    pub code: String,
    /// The sum of the example files' figures in that currency.
    pub ceiling: f64,
}

/// The first amount of `text` in a currency of `ceilings` that is more than `factor` times its ceiling.
pub(crate) fn too_large(
    text: &str,
    currencies: &[MoneyCurrency],
    multipliers: &HashMap<String, f64>,
    ceilings: &HashMap<String, f64>,
    factor: f64,
) -> Option<TooLarge> {
    let lowered_multipliers: HashMap<String, f64> =
        multipliers.iter().map(|(word, value)| (word.to_lowercase(), *value)).collect();
    for currency in currencies {
        let Some(ceiling) = ceilings.get(&currency.code).copied() else { continue };
        for pattern in amount_patterns(currency, multipliers) {
            for found in pattern.captures_iter(text) {
                let Some(value) = found.name("n").and_then(|number| parse_amount(number.as_str())) else { continue };
                let times = found
                    .name("m")
                    .and_then(|word| lowered_multipliers.get(&word.as_str().to_lowercase()).copied())
                    .unwrap_or(1.0);
                if value * times > ceiling * factor {
                    let whole = found.get(0).map_or("", |all| all.as_str());
                    let written =
                        whole.trim_matches(|character: char| !character.is_alphanumeric() && character != '$');
                    return Some(TooLarge { written: written.to_owned(), code: currency.code.clone(), ceiling });
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usd() -> Vec<MoneyCurrency> {
        vec![MoneyCurrency {
            code: "USD".into(),
            written: vec!["usd".into(), "us$".into(), "$".into()],
            labels: vec!["usd".into()],
        }]
    }

    fn multipliers() -> HashMap<String, f64> {
        [("k", 1e3), ("m", 1e6), ("juta", 1e6), ("million", 1e6)]
            .into_iter()
            .map(|(word, value)| (word.to_owned(), value))
            .collect()
    }

    #[test]
    fn amounts_are_read_in_either_notation() {
        assert_eq!(parse_amount("720,695,525.30"), Some(720_695_525.30));
        assert_eq!(parse_amount("720.695.525,30"), Some(720_695_525.30));
        assert_eq!(parse_amount("720.695.525"), Some(720_695_525.0));
        assert_eq!(parse_amount("45,043.47"), Some(45_043.47));
        assert_eq!(parse_amount("4.4"), Some(4.4));
        assert_eq!(parse_amount("1.250"), Some(1_250.0));
        assert_eq!(parse_amount("8,67"), Some(8.67));
        assert_eq!(parse_amount("461"), Some(461.0));
    }

    #[test]
    fn an_amount_far_above_the_files_figures_of_its_currency_is_found() {
        let ceilings: HashMap<String, f64> = [("USD".to_owned(), 515_924.0)].into_iter().collect();
        let check = |text: &str| too_large(text, &usd(), &multipliers(), &ceilings, 10.0).map(|found| found.written);
        assert_eq!(check("Indonesia sold USD 720,695,525.30 through CRM.").as_deref(), Some("USD 720,695,525.30"));
        assert_eq!(check("Penjualan 326.836.535 USD bulan ini").as_deref(), Some("326.836.535 USD"));
        assert_eq!(check("about USD 7,200M in sales").as_deref(), Some("USD 7,200M"));
        for fine in [
            "Indonesia sold USD 45,043.47 through CRM.",
            "Total sales were USD 1.2M across markets",
            "$ 239,848.87 in the exposed group",
            "IDR 720,695,525 in GMV",
            "461 customers, 132,325 recipients",
            "ROAS 28.37x",
        ] {
            assert_eq!(check(fine), None, "{fine}");
        }
        // A currency the files do not label is not checked.
        let none = too_large("USD 720,695,525", &usd(), &multipliers(), &HashMap::new(), 10.0);
        assert_eq!(none, None);
    }

    #[test]
    fn the_files_figures_of_a_currency_are_added_up_below_and_beside_its_labels() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("summary.csv");
        std::fs::write(
            &path,
            "DF,CRM Sales (USD),GMV,Sales (local)\nAuroraRun.id,45043.47,720695525.3,1200\nAuroraRun.sg,8675.49,11278.14,10\n",
        )
        .unwrap();
        let other = folder.path().join("notes.txt");
        std::fs::write(&other, "Total sales (USD),999999999\n").unwrap();
        let sums = ceilings(&[path.display().to_string(), other.display().to_string()], &usd());
        let usd_sum = sums.get("USD").copied().unwrap_or_default();
        assert!((usd_sum - 53_718.96).abs() < 0.01, "{sums:?}");

        // A metrics column: the label is on the row, its figures to the right.
        let rows = vec![
            vec![Cell::Text("Metrics".into()), Cell::Text("Control".into()), Cell::Text("Exposed".into())],
            vec![Cell::Text("Total Sales (USD)".into()), Cell::Number(218_452.68), Cell::Number(239_848.87)],
            vec![Cell::Text("Converted".into()), Cell::Number(363.0), Cell::Number(1_000.0)],
        ];
        let mut sums = HashMap::new();
        add_grid(&rows, &usd(), &mut sums);
        assert!((sums["USD"] - 458_301.55).abs() < 0.01, "{sums:?}");
    }
}
