//! Example files for the builder: the person attaches the files a report job works on (an
//! Excel summary, a transactions CSV, last month's deck) on the New agent page, and the
//! builder sees their structure instead of guessing it ("Sheet1", invented columns).
//!
//! Each file becomes a short structure note: sheet names, header rows and column names with
//! a type guess, row counts, the deck's slides with their titles, `{{marks}}`, boxes and
//! tables. Cell values never reach the note: rows below a header are only read to guess a
//! column's type. Columns whose names suggest personal data are marked so the drafted SQL
//! hashes or drops them. The whole note stays under [`MAX_NOTE_BYTES`].
//!
//! Paths get the checks of a run input (`engine::check_chosen_path`: absolute, an existing
//! regular file, a size cap) and are read on the blocking pool.
//!
//! Layout: `tabular` (CSV / TSV, streamed), `excel` (calamine), `parquet` (schema from the
//! footer, small Thrift compact decoder), `slides` (PowerPoint, zip + XML), `tests`.

mod excel;
mod parquet;
mod slides;
pub use slides::{DeckFacts, SlideFacts, TableFacts};

/// The facts of the deck at `path`: for the tests of what is written from them, and for the check of a deck an
/// agent made against the request (`brief_check`).
pub(super) fn deck_facts_of(path: &Path) -> Option<DeckFacts> {
    slides::facts(path)
}
mod tabular;
pub(super) use tabular::ColumnValues;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use crate::engine::{check_chosen_path, MAX_CHOSEN_FILE_BYTES};
use crate::error::{AppError, AppResult};

/// Most example files one build takes.
pub(crate) const MAX_EXAMPLE_FILES: usize = 6;
/// Upper bound on the whole note, so the prompt stays small.
pub(super) const MAX_NOTE_BYTES: usize = 6 * 1024;
/// CSV and TSV files are streamed (only their first rows are parsed) and only a Parquet
/// file's footer is read, so they may be large; Excel and PowerPoint files are read whole and keep the run-input cap.
const MAX_STREAMED_FILE_BYTES: u64 = 1024 * 1024 * 1024;
/// Most columns listed per table.
pub(super) const MAX_COLUMNS: usize = 40;
/// Rows below the header read to guess each column's type (never written to the note).
pub(super) const SAMPLE_ROWS: usize = 200;
/// Longest name (sheet, column, slide title, box) written to the note, in characters.
const MAX_NAME_CHARS: usize = 60;

/// Heading of the note in the build request.
pub(super) const NOTE_HEADING: &str = "Files the person attached (structure only)";

/// What the note says next to a column that looks like personal data.
const PERSONAL_DATA_MARK: &str = "personal data: hash or drop in SQL";

/// File types the builder reads the structure of, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileFormat {
    Excel,
    Csv,
    Tsv,
    Parquet,
    PowerPoint,
}

impl FileFormat {
    fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
        match extension.as_str() {
            "xlsx" | "xlsm" | "xls" => Some(Self::Excel),
            "csv" => Some(Self::Csv),
            "tsv" => Some(Self::Tsv),
            "parquet" => Some(Self::Parquet),
            "pptx" => Some(Self::PowerPoint),
            _ => None,
        }
    }

    fn max_bytes(self) -> u64 {
        match self {
            Self::Csv | Self::Tsv | Self::Parquet => MAX_STREAMED_FILE_BYTES,
            Self::Excel | Self::PowerPoint => MAX_CHOSEN_FILE_BYTES,
        }
    }
}

/// An example file whose path passed the checks.
#[derive(Debug, Clone)]
struct ExampleFile {
    path: PathBuf,
    /// The file's own name (no folder): the only part of the path the model sees.
    name: String,
    format: FileFormat,
}

/// Checks the example file paths of a build request, in order.
///
/// # Errors
/// `InvalidInput` when there are more than [`MAX_EXAMPLE_FILES`], or a path is relative,
/// missing, not a regular file, too large or not an Excel, CSV, TSV, Parquet or PowerPoint file.
fn check_example_files(paths: &[String]) -> AppResult<Vec<ExampleFile>> {
    if paths.len() > MAX_EXAMPLE_FILES {
        return Err(AppError::InvalidInput(format!("attach at most {MAX_EXAMPLE_FILES} example files")));
    }
    paths
        .iter()
        .map(|path| {
            let label = file_name(Path::new(path.trim()));
            let format = FileFormat::of(Path::new(path.trim())).ok_or_else(|| {
                AppError::InvalidInput(format!(
                    "{label}: example files can be Excel, CSV, TSV, Parquet or PowerPoint files"
                ))
            })?;
            let (real_path, _size) = check_chosen_path(&label, path, format.max_bytes())?;
            Ok(ExampleFile { name: file_name(&real_path), path: real_path, format })
        })
        .collect()
}

/// Largest file whose column values are read for a check (the size the trial run takes).
const MAX_VALUE_CHECK_BYTES: u64 = 25 * 1024 * 1024;

/// The distinct values of `column` in the CSV or TSV file at `path`, for checking what a draft's
/// SQL compares the column with. `None` for any other kind of file, a file over 25 MB, one that
/// cannot be read or one without the column: such a check is then skipped.
pub(super) fn column_values(path: &Path, column: &str) -> Option<ColumnValues> {
    if !matches!(FileFormat::of(path), Some(FileFormat::Csv | FileFormat::Tsv)) {
        return None;
    }
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_VALUE_CHECK_BYTES {
        return None;
    }
    tabular::column_values(path, column)
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "file".to_owned())
}

/// The structure note of the example files at `paths`, or `None` when there are none.
///
/// A file that cannot be parsed gets a line saying so; only a path that fails the checks
/// stops the build.
///
/// # Errors
/// `InvalidInput` from [`check_example_files`]; `Internal` when the reading task fails.
pub(super) async fn attached_files_note(paths: &[String]) -> AppResult<Option<AttachedFiles>> {
    if paths.is_empty() {
        return Ok(None);
    }
    let files = check_example_files(paths)?;
    let (note, columns, files) = tokio::task::spawn_blocking(move || structure_note_and_columns(&files))
        .await
        .map_err(|error| AppError::Internal(format!("could not read the example files: {error}")))?;
    Ok(Some(AttachedFiles { note, columns, files }))
}

/// What the builder learns from the example files.
#[derive(Debug, Clone, Default)]
pub(super) struct AttachedFiles {
    /// The structure note written into the build prompt.
    pub note: String,
    /// The column names of the files' tables, for checking the columns a draft names.
    pub columns: Vec<String>,
    /// Each file's name and, for a workbook, its sheet names, for checking that a draft has one
    /// input per file and reads each sheet from the file that has it.
    pub files: Vec<ExampleFileInfo>,
}

/// The row (1-based, in the sheet's used area) that holds the column names of a sheet.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct HeaderRow {
    pub sheet: String,
    pub row: usize,
}

/// A sheet that is a stack of blocks (its header comes back for each brand or store) and the
/// column whose first row of each block names the block.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct BlockSheet {
    pub sheet: String,
    pub first_column: String,
}

/// A sheet made of blocks and the `name_from` that names them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ExtractSheet {
    pub sheet: String,
    pub name_from: String,
}

/// The columns of one sheet of an example workbook.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SheetColumns {
    pub sheet: String,
    pub columns: Vec<String>,
}

/// A column of a table that names a brand, a store or a market and holds a few different values
/// (`DF`: seven storefronts; `Country`: five codes). The values stay on this computer: a check
/// compares the draft's filters with them and the app's own question lists them, but no model reads
/// them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ValueColumn {
    pub column: String,
    /// What the column names: a brand or store the report may cover only some of, or a market.
    pub kind: ValueColumnKind,
    /// Every distinct value (at most 60), in the order of the file.
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ValueColumnKind {
    /// A brand, storefront or store: a report covers the ones the person names.
    #[default]
    Scope,
    /// A country or market: its numbers may be in the money of that market.
    Market,
}

/// Words of a column that names a brand, a storefront or a store.
const SCOPE_WORDS: &[&str] = &["brand", "df", "storefront", "store", "merchant", "outlet", "toko", "company", "shop"];
/// Words of a column that names a country or a market.
const MARKET_WORDS: &[&str] = &["country", "market", "negara", "pasar", "region"];

/// The kind of value column a name stands for, if any.
fn value_column_kind(name: &str) -> Option<ValueColumnKind> {
    let words = name_words(name);
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    // "brand_id" or "store code" name a key, not a label to list; "store_count" counts.
    if has(ID_WORDS) || has(STATISTIC_WORDS) {
        return None;
    }
    if has(SCOPE_WORDS) {
        Some(ValueColumnKind::Scope)
    } else if has(MARKET_WORDS) {
        Some(ValueColumnKind::Market)
    } else {
        None
    }
}

/// An example file as a draft is checked against it: its name and the sheets it has.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ExampleFileInfo {
    /// The file's own name (no folder).
    pub name: String,
    /// Sheet names of a workbook (empty for any other file).
    #[serde(default)]
    pub sheets: Vec<String>,
    /// The column names of each sheet of a workbook, for checking the columns a SQL step reads
    /// from the rows of one sheet.
    #[serde(default)]
    pub sheet_columns: Vec<SheetColumns>,
    /// The header row of each sheet that has one (`excel-csv.read` takes it as `header_row`).
    #[serde(default)]
    pub header_rows: Vec<HeaderRow>,
    /// Sheets of block layout: the app adds a `<table>_blocks` query for their rows.
    #[serde(default)]
    pub block_sheets: Vec<BlockSheet>,
    /// Sheets made of blocks (stacked, or side by side) that `excel-csv.extract_blocks` reads, with
    /// the `name_from` that names their blocks (`title` or `first_value`).
    #[serde(default)]
    pub extract_sheets: Vec<ExtractSheet>,
    /// Column names of the file's tables (all sheets).
    #[serde(default)]
    pub columns: Vec<String>,
    /// Columns that are personal data by their name or by what a sampled cell held: the SQL
    /// must hash or drop each of them.
    #[serde(default)]
    pub personal_columns: Vec<String>,
    /// Columns of a CSV or TSV file that name a brand, a store or a market and hold two or more
    /// different values (see [`ValueColumn`]).
    #[serde(default)]
    pub value_columns: Vec<ValueColumn>,
    /// For a PowerPoint deck: every `{{mark}}` its slides hold (empty: a deck without marks, which
    /// needs a template map). `None` for any other file, and for a deck kept before this was read.
    #[serde(default)]
    pub deck_marks: Option<Vec<String>>,
    /// For a PowerPoint deck: the texts of its slides, which a template map is written from.
    #[serde(default)]
    pub deck_facts: Option<slides::DeckFacts>,
}

/// File names of the example files at `paths`, for the job words that pick the guides
/// (`transactions.csv` makes it a report job). Paths are not checked here.
pub(super) fn example_file_names(paths: &[String]) -> Vec<String> {
    paths.iter().map(|path| file_name(Path::new(path.trim()))).collect()
}

/// One section per file, each cut to its share of [`MAX_NOTE_BYTES`].
#[cfg(test)]
fn structure_note(files: &[ExampleFile]) -> String {
    structure_note_and_columns(files).0
}

/// [`structure_note`] and the column names of the files' tables (sheets, CSV headers,
/// Parquet schemas).
fn structure_note_and_columns(files: &[ExampleFile]) -> (String, Vec<String>, Vec<ExampleFileInfo>) {
    let mut infos = Vec::new();
    let sections: Vec<String> = files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let mut info = ExampleFileInfo { name: file.name.clone(), ..ExampleFileInfo::default() };
            let section = file_section(index + 1, file, &mut info);
            infos.push(info);
            section
        })
        .collect();
    let shares = shares_of(&sections.iter().map(String::len).collect::<Vec<_>>(), MAX_NOTE_BYTES);
    let note =
        sections.iter().zip(shares).map(|(section, share)| cut_to_bytes(section, share)).collect::<Vec<_>>().join("\n");
    let columns = infos.iter().flat_map(|info| info.columns.iter().cloned()).collect();
    (note, columns, infos)
}

/// What each section may take of `total` bytes: a short one takes what it needs, and what it leaves is shared by the
/// longer ones (round 29: a deck of 19 slides got a fifth of the note, as many bytes as a CSV of five columns, and the
/// model saw slides 1 to 3 of it).
fn shares_of(sizes: &[usize], total: usize) -> Vec<usize> {
    let mut shares = vec![0; sizes.len()];
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|index| sizes[*index]);
    let mut left = total;
    for (position, index) in order.iter().enumerate() {
        let fair = left / (sizes.len() - position);
        shares[*index] = sizes[*index].min(fair);
        left -= shares[*index];
    }
    shares
}

fn file_section(number: usize, file: &ExampleFile, info: &mut ExampleFileInfo) -> String {
    let name = clean_name(&file.name);
    let mut found: Vec<Column> = Vec::new();
    let body = match file.format {
        FileFormat::Excel => {
            let mut sheets = Vec::new();
            let mut blocks = Vec::new();
            let mut extract = Vec::new();
            let mut header_rows = Vec::new();
            let body =
                excel::structure(&file.path, &mut found, &mut sheets, &mut blocks, &mut extract, &mut header_rows);
            info.extract_sheets =
                extract.into_iter().map(|(sheet, name_from)| ExtractSheet { sheet, name_from }).collect();
            info.header_rows = header_rows.into_iter().map(|(sheet, row)| HeaderRow { sheet, row }).collect();
            info.block_sheets =
                blocks.into_iter().map(|(sheet, first_column)| BlockSheet { sheet, first_column }).collect();
            info.sheets = sheets.iter().map(|(name, _)| name.clone()).collect();
            info.sheet_columns = sheets.into_iter().map(|(sheet, columns)| SheetColumns { sheet, columns }).collect();
            body
        }
        FileFormat::Csv => tabular::structure(&file.path, None, &mut found),
        FileFormat::Tsv => tabular::structure(&file.path, Some(b'\t'), &mut found),
        FileFormat::Parquet => parquet::structure(&file.path, &mut found),
        FileFormat::PowerPoint => {
            info.deck_marks = slides::marks(&file.path);
            info.deck_facts = slides::facts(&file.path);
            slides::structure(&file.path)
        }
    };
    info.columns = found.iter().map(|column| column.name.clone()).collect();
    info.value_columns = value_columns_of(file, &found);
    info.personal_columns = found
        .iter()
        .filter(|column| {
            column.kind != Some(ValueKind::Boolean) && (column.holds_contact || is_personal_column(&column.name))
        })
        .map(|column| column.name.clone())
        .collect();
    match body {
        Ok(body) => format!("File {number}: {name}\n{body}"),
        Err(reason) => format!("File {number}: {name}\n- could not be read ({})", cut_chars(&reason, 120)),
    }
}

/// The brand, store and market columns of a CSV or TSV file with their distinct values (two or more,
/// at most 60): a column with one value says nothing to choose, one with more is free text or a key.
fn value_columns_of(file: &ExampleFile, columns: &[Column]) -> Vec<ValueColumn> {
    columns
        .iter()
        .filter(|column| !matches!(column.kind, Some(ValueKind::Number | ValueKind::Boolean)))
        .filter_map(|column| {
            let kind = value_column_kind(&column.name)?;
            match column_values(&file.path, &column.name)? {
                ColumnValues::Few(values) if values.len() >= 2 => {
                    Some(ValueColumn { column: column.name.clone(), kind, values })
                }
                _ => None,
            }
        })
        .collect()
}

/// `text` cut at a line end so it fits in `max_bytes`, with a line saying more was left out.
fn cut_to_bytes(text: &str, max_bytes: usize) -> String {
    const LEFT_OUT: &str = "\n- (more left out to keep this short)";
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let budget = max_bytes.saturating_sub(LEFT_OUT.len());
    let mut end = budget.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let kept = match text[..end].rfind('\n') {
        Some(line_end) => &text[..line_end],
        None => &text[..end],
    };
    format!("{kept}{LEFT_OUT}")
}

/// A name from a file, safe to quote in the prompt: one line, no backticks, at most
/// [`MAX_NAME_CHARS`] characters.
pub(super) fn clean_name(raw: &str) -> String {
    let one_line: String = raw
        .chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .filter(|character| *character != '`')
        .collect();
    let collapsed = one_line.split_whitespace().collect::<Vec<_>>().join(" ");
    cut_chars(&collapsed, MAX_NAME_CHARS)
}

fn cut_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// What a column holds, guessed from a sample of its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueKind {
    Number,
    Date,
    Boolean,
    Text,
}

impl ValueKind {
    fn word(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Date => "date",
            Self::Boolean => "boolean",
            Self::Text => "text",
        }
    }
}

/// Counts of the kinds seen in one column's sample.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct KindTally {
    /// Cells holding an email address or an international phone number somewhere in their text.
    contact: usize,
    number: usize,
    date: usize,
    boolean: usize,
    text: usize,
}

impl KindTally {
    /// Counts a text cell that holds an email address or a phone number, whatever its column
    /// is called ("Birthday 15% for ana@example.test" in a `coupon_rule_name`). The cell itself
    /// is never kept.
    pub(super) fn note_contact(&mut self, raw: &str) {
        if holds_contact(raw) {
            self.contact += 1;
        }
    }

    /// Whether a sampled cell of the column held a contact detail.
    pub(super) fn holds_contact(&self) -> bool {
        self.contact > 0
    }

    pub(super) fn add(&mut self, kind: Option<ValueKind>) {
        match kind {
            Some(ValueKind::Number) => self.number += 1,
            Some(ValueKind::Date) => self.date += 1,
            Some(ValueKind::Boolean) => self.boolean += 1,
            Some(ValueKind::Text) => self.text += 1,
            None => {}
        }
    }

    /// One kind when every non-empty cell has it, text when they are mixed, `None` when
    /// the sample has no value.
    pub(super) fn guess(&self) -> Option<ValueKind> {
        let total = self.number + self.date + self.boolean + self.text;
        if total == 0 {
            None
        } else if self.number == total {
            Some(ValueKind::Number)
        } else if self.date == total {
            Some(ValueKind::Date)
        } else if self.boolean == total {
            Some(ValueKind::Boolean)
        } else {
            Some(ValueKind::Text)
        }
    }
}

/// The kind of one text cell; `None` when it is empty.
pub(super) fn kind_of_text(raw: &str) -> Option<ValueKind> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if matches!(lower.as_str(), "true" | "false" | "yes" | "no") {
        return Some(ValueKind::Boolean);
    }
    if looks_like_number(text) {
        return Some(ValueKind::Number);
    }
    if looks_like_date(text) {
        return Some(ValueKind::Date);
    }
    Some(ValueKind::Text)
}

/// Whether `text` has an email address (`a@b.c`) or an international phone number (`+` and at
/// least eight digits, spaces and dashes allowed) anywhere in it.
pub(super) fn holds_contact(text: &str) -> bool {
    has_email(text) || has_phone(text)
}

fn has_email(text: &str) -> bool {
    text.match_indices('@').any(|(at, _)| {
        let before =
            text[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'));
        let domain: String =
            text[at + 1..].chars().take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '-')).collect();
        before && domain.trim_end_matches('.').contains('.') && !domain.starts_with('.')
    })
}

fn has_phone(text: &str) -> bool {
    text.match_indices('+').any(|(plus, _)| {
        let digits = text[plus + 1..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || matches!(c, ' ' | '-'))
            .filter(char::is_ascii_digit)
            .count();
        digits >= 8
    })
}

fn looks_like_number(text: &str) -> bool {
    let digits = text.strip_suffix('%').unwrap_or(text).trim();
    // `f64` also parses "inf" and "NaN": a number here has digits only.
    digits.chars().any(|character| character.is_ascii_digit())
        && digits
            .chars()
            .all(|character| character.is_ascii_digit() || matches!(character, '.' | '-' | '+' | 'e' | 'E'))
        && digits.parse::<f64>().is_ok()
}

fn looks_like_date(text: &str) -> bool {
    const DATE_FORMATS: &[&str] = &["%Y-%m-%d", "%Y/%m/%d", "%d/%m/%Y", "%m/%d/%Y", "%d-%m-%Y", "%d.%m.%Y"];
    let date_part = text.split(['T', ' ']).next().unwrap_or(text);
    DATE_FORMATS.iter().any(|format| chrono::NaiveDate::parse_from_str(date_part, format).is_ok())
}

/// One column of a table, as written to the note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Column {
    pub name: String,
    pub kind: Option<ValueKind>,
    /// A sampled cell held an email address or a phone number (the column is personal data
    /// whatever its name says).
    pub holds_contact: bool,
}

/// "order_id (text, personal data: hash or drop in SQL), amount (number), …" for the first
/// [`MAX_COLUMNS`] of `columns`.
pub(super) fn render_columns(columns: &[Column]) -> String {
    let mut parts: Vec<String> = columns
        .iter()
        .take(MAX_COLUMNS)
        .map(|column| {
            let name = if column.name.is_empty() { "(no name)".to_owned() } else { clean_name(&column.name) };
            let kind = column.kind.map(ValueKind::word).unwrap_or("empty");
            // A yes/no flag ("Email_delivered") says nothing about a person.
            if column.kind != Some(ValueKind::Boolean) && (column.holds_contact || is_personal_column(&column.name)) {
                format!("{name} ({kind}, {PERSONAL_DATA_MARK})")
            } else {
                format!("{name} ({kind})")
            }
        })
        .collect();
    if columns.len() > MAX_COLUMNS {
        parts.push(format!("and {} more columns", columns.len() - MAX_COLUMNS));
    }
    parts.join(", ")
}

/// Words that make a column personal data whatever else its name says.
const CONTACT_WORDS: &[&str] = &[
    "email",
    "mail",
    "phone",
    "telephone",
    "tel",
    "telp",
    "mobile",
    "hp",
    "whatsapp",
    "address",
    "alamat",
    "nik",
    "ktp",
    "passport",
];
/// Words naming a person: personal data unless the name says it is about something else.
const PERSON_WORDS: &[&str] = &["name", "nama", "customer", "pelanggan", "buyer", "recipient", "penerima"];
/// Words that make "name" or "customer" about something that is not a person
/// ("brand name", "customer segment").
const NOT_A_PERSON_WORDS: &[&str] = &[
    "brand",
    "product",
    "produk",
    "store",
    "toko",
    "item",
    "sku",
    "category",
    "kategori",
    "outlet",
    "company",
    "shop",
    "file",
    "sheet",
    "city",
    "kota",
    "region",
    "branch",
    "cabang",
    "merchant",
    "vendor",
    "channel",
    "segment",
    "type",
    "group",
    "tier",
    "count",
    "campaign",
    "promo",
    "marketplace",
    "country",
    "province",
];
/// Words of an order or transaction number: hashed when counted or joined.
/// Words that make a column a flag, count or setting about contacts rather than a contact
/// ("Email_delivered", "welcome_email", "Unique Recipient", "coupon_rule_name").
const STATISTIC_WORDS: &[&str] = &[
    "delivered",
    "open",
    "opened",
    "opens",
    "click",
    "clicks",
    "sent",
    "read",
    "bounced",
    "unsubscribed",
    "automation",
    "welcome",
    "campaign",
    "rule",
    "coupon",
    "template",
    "count",
    "total",
    "unique",
    "rate",
    "flag",
];
pub(super) const ORDER_WORDS: &[&str] =
    &["order", "orderid", "increment", "invoice", "transaction", "transaksi", "pesanan"];
pub(super) const ID_WORDS: &[&str] = &["id", "no", "number", "nomor", "code", "kode", "ref", "reference"];

/// Whether a column name suggests personal data: contact details, a person's name or
/// customer, an order id (`increment_id`, `Order No.`).
///
/// @example "customer_email", "Phone", "Customer Name", "order_id" are; "Brand name",
/// "amount", "customer_segment" are not.
pub(super) fn is_personal_column(name: &str) -> bool {
    let words = name_words(name);
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    if has(STATISTIC_WORDS) {
        return false;
    }
    if has(CONTACT_WORDS) {
        return true;
    }
    if has(PERSON_WORDS) && !has(NOT_A_PERSON_WORDS) {
        return true;
    }
    // "order_id", "Order No.", "increment_id", or a column named just "order".
    has(ORDER_WORDS) && (has(ID_WORDS) || words.len() == 1)
}

/// Whether a column holds an order number (`increment_id`, `Order No.`, `invoice`): one value per
/// order, so counting its distinct values counts orders, not the people who placed them.
pub(super) fn is_order_number_column(name: &str) -> bool {
    let words = name_words(name);
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    has(ORDER_WORDS) && (has(ID_WORDS) || words.len() == 1)
}

/// Whether a column names the person who ordered (an email, a customer or member id), not the order.
pub(super) fn is_customer_identity_column(name: &str) -> bool {
    let words = name_words(name);
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    if is_order_number_column(name) || has(STATISTIC_WORDS) || has(NOT_A_PERSON_WORDS) {
        return false;
    }
    let is_contact = words.iter().any(|word| matches!(word.as_str(), "email" | "mail" | "surel"));
    let is_person_id = has(&["customer", "pelanggan", "member", "user", "buyer", "shopper", "client"]) && has(ID_WORDS);
    is_contact || is_person_id
}

/// Lower-case words of a name, split at separators and camelCase ("customerEmail" →
/// customer, email).
pub(super) fn name_words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for character in name.chars() {
        if !character.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous_lower = false;
            continue;
        }
        if character.is_uppercase() && previous_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        previous_lower = character.is_lowercase() || character.is_ascii_digit();
        current.extend(character.to_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}
