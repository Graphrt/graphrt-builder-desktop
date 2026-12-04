//! CSV and TSV files: delimiter, header, row count and a type per column.
//!
//! The file is streamed: the header and the first [`SAMPLE_ROWS`] records are parsed (the
//! sampled cells only feed the type guess), the rest is counted record by record without
//! being kept, so a file of hundreds of megabytes costs one pass and little memory. [`column_values`]
//! reads the distinct values of one column for the draft checks of a revision.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use super::{kind_of_text, render_columns, Column, KindTally, ValueKind, SAMPLE_ROWS};

/// Delimiters tried on the header line, in order of preference on a tie.
const DELIMITERS: &[u8] = b",;\t|";
/// Longest record parsed for the header and the sample; a longer one is cut.
const MAX_RECORD_BYTES: usize = 1024 * 1024;

/// The structure lines of a CSV (`delimiter` `None`: detected) or TSV file.
///
/// # Errors
/// A short reason when the file cannot be opened or read.
pub(super) fn structure(path: &Path, delimiter: Option<u8>, column_names: &mut Vec<Column>) -> Result<String, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let Some(first_record) = next_record(&mut reader).map_err(|error| error.to_string())? else {
        return Ok("- empty file".to_owned());
    };
    let first_record = first_record.strip_prefix('\u{feff}').unwrap_or(&first_record).to_owned();
    let delimiter = delimiter.unwrap_or_else(|| detect_delimiter(&first_record));
    let first_fields = split_record(&first_record, delimiter);
    let has_header =
        !first_fields.iter().all(|field| matches!(kind_of_text(field), Some(kind) if kind != ValueKind::Text));

    let mut tallies = vec![KindTally::default(); first_fields.len()];
    let mut add_to_tallies = |fields: &[String]| {
        for (tally, field) in tallies.iter_mut().zip(fields) {
            tally.add(kind_of_text(field));
            tally.note_contact(field);
        }
    };
    let mut data_rows: u64 = 0;
    if !has_header {
        add_to_tallies(&first_fields);
        data_rows += 1;
    }
    let mut sampled = 0;
    while sampled < SAMPLE_ROWS {
        let Some(record) = next_record(&mut reader).map_err(|error| error.to_string())? else { break };
        if record.trim().is_empty() {
            continue;
        }
        add_to_tallies(&split_record(&record, delimiter));
        sampled += 1;
        data_rows += 1;
    }
    data_rows += count_remaining_records(&mut reader).map_err(|error| error.to_string())?;

    let columns: Vec<Column> = first_fields
        .iter()
        .enumerate()
        .zip(&tallies)
        .map(|((index, field), tally)| Column {
            name: if has_header { field.trim().to_owned() } else { format!("column_{}", index + 1) },
            kind: tally.guess(),
            holds_contact: tally.holds_contact(),
        })
        .collect();
    column_names.extend(columns.iter().cloned());
    let header_line = if has_header {
        format!("- header row with {} columns: {}", columns.len(), render_columns(&columns))
    } else {
        format!(
            "- no header row (the first line is data); {} columns, typed: {}",
            columns.len(),
            render_columns(&columns)
        )
    };
    Ok(format!(
        "- {kind}, delimiter {delimiter}, {data_rows} data rows\n{header_line}",
        kind = if delimiter == b'\t' { "TSV" } else { "CSV" },
        delimiter = delimiter_name(delimiter),
    ))
}

/// The values of one column of a CSV or TSV file, for a check against what a draft's SQL
/// compares it with (never sent to a model: a check says only whether a value is there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ColumnValues {
    /// Every distinct value of the column (at most [`MAX_DISTINCT_VALUES`]).
    Few(Vec<String>),
    /// More distinct values than that: free text or identifiers, nothing to compare with.
    Many,
}

/// Most distinct values a column may have to count as a list of codes or names.
pub(crate) const MAX_DISTINCT_VALUES: usize = 60;

/// The distinct values of the column called `column` (any case) in a CSV or TSV file, read in
/// one streamed pass; `None` when the file cannot be read or has no such column.
pub(crate) fn column_values(path: &Path, column: &str) -> Option<ColumnValues> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let first = next_record(&mut reader).ok()??;
    let first = first.strip_prefix('\u{feff}').unwrap_or(&first).to_owned();
    let delimiter = detect_delimiter(&first);
    let index =
        split_record(&first, delimiter).iter().position(|name| name.trim().eq_ignore_ascii_case(column.trim()))?;
    let mut values: Vec<String> = Vec::new();
    while let Some(record) = next_record(&mut reader).ok()? {
        let fields = split_record(&record, delimiter);
        let Some(value) = fields.get(index).map(|value| value.trim()).filter(|value| !value.is_empty()) else {
            continue;
        };
        if !values.iter().any(|known| known == value) {
            if values.len() >= MAX_DISTINCT_VALUES {
                return Some(ColumnValues::Many);
            }
            values.push(value.to_owned());
        }
    }
    Some(ColumnValues::Few(values))
}

fn delimiter_name(delimiter: u8) -> &'static str {
    match delimiter {
        b',' => "comma (,)",
        b';' => "semicolon (;)",
        b'\t' => "tab",
        b'|' => "pipe (|)",
        _ => "other",
    }
}

/// The delimiter that appears most often outside quotes in the header; comma when none does.
fn detect_delimiter(header: &str) -> u8 {
    let mut counts = [0usize; DELIMITERS.len()];
    let mut in_quotes = false;
    for byte in header.bytes() {
        if byte == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if let Some(position) = DELIMITERS.iter().position(|delimiter| *delimiter == byte) {
                counts[position] += 1;
            }
        }
    }
    let mut best = 0;
    for (position, count) in counts.iter().enumerate() {
        if *count > counts[best] {
            best = position;
        }
    }
    if counts[best] == 0 {
        b','
    } else {
        DELIMITERS[best]
    }
}

/// The next record (lines joined while a quoted field is open), without its line end;
/// `None` at the end of the file.
fn next_record(reader: &mut impl BufRead) -> std::io::Result<Option<String>> {
    let mut record: Vec<u8> = Vec::new();
    let mut quotes = 0usize;
    loop {
        let mut line = Vec::new();
        let read = reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            break;
        }
        quotes += line.iter().filter(|byte| **byte == b'"').count();
        if record.len() < MAX_RECORD_BYTES {
            record.extend_from_slice(&line);
            record.truncate(MAX_RECORD_BYTES);
        }
        if quotes.is_multiple_of(2) {
            break;
        }
    }
    if record.is_empty() {
        return Ok(None);
    }
    while matches!(record.last(), Some(b'\n' | b'\r')) {
        record.pop();
    }
    Ok(Some(String::from_utf8_lossy(&record).into_owned()))
}

/// Fields of one record: quoted fields may hold the delimiter, line ends and `""` quotes.
fn split_record(record: &str, delimiter: u8) -> Vec<String> {
    let delimiter = char::from(delimiter);
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut characters = record.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '"' if in_quotes && characters.peek() == Some(&'"') => {
                field.push('"');
                characters.next();
            }
            '"' => in_quotes = !in_quotes,
            _ if character == delimiter && !in_quotes => fields.push(std::mem::take(&mut field)),
            _ => field.push(character),
        }
    }
    fields.push(field);
    fields
}

/// How many non-blank records are left, counting line ends outside quotes.
fn count_remaining_records(reader: &mut impl Read) -> std::io::Result<u64> {
    let mut buffer = vec![0u8; 256 * 1024];
    let mut records = 0u64;
    let mut in_quotes = false;
    let mut line_has_content = false;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        for byte in &buffer[..read] {
            match byte {
                b'"' => {
                    in_quotes = !in_quotes;
                    line_has_content = true;
                }
                b'\n' if !in_quotes => {
                    if line_has_content {
                        records += 1;
                    }
                    line_has_content = false;
                }
                b'\r' | b' ' | b'\t' => {}
                _ => line_has_content = true,
            }
        }
    }
    if line_has_content {
        records += 1;
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_fields() {
        assert_eq!(split_record(r#"a,"b, c","say ""hi""",d"#, b','), ["a", "b, c", r#"say "hi""#, "d"]);
    }

    #[test]
    fn detects_the_delimiter_of_the_header() {
        assert_eq!(detect_delimiter("a;b;c"), b';');
        assert_eq!(detect_delimiter("a\tb\tc"), b'\t');
        assert_eq!(detect_delimiter(r#""x;y",b,c"#), b',');
        assert_eq!(detect_delimiter("single"), b',');
    }

    #[test]
    fn counts_records_with_quoted_line_ends_and_blank_lines() {
        let mut data: &[u8] = b"1,\"two\nlines\"\n\n2,x\r\n3,y";
        assert_eq!(count_remaining_records(&mut data).unwrap(), 3);
    }
}
