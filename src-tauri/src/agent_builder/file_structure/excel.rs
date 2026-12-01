//! Excel workbooks (.xlsx, .xlsm, .xls): sheet names, and per sheet its used area, the first
//! row that looks like a header and a type per column.

use std::path::Path;

use calamine::{open_workbook_auto, Data, Range, Reader};

use super::{clean_name, kind_of_text, render_columns, Column, KindTally, ValueKind, SAMPLE_ROWS};

/// Rows searched for a header at the top of a sheet (titles and blank rows come first).
const HEADER_SCAN_ROWS: usize = 30;
/// Most sheets described; a workbook rarely has more that matter.
const MAX_SHEETS: usize = 12;

/// The structure lines of a workbook.
///
/// # Errors
/// A short reason when the workbook cannot be opened.
pub(super) fn structure(path: &Path, columns: &mut Vec<String>) -> Result<String, String> {
    let mut workbook = open_workbook_auto(path).map_err(|error| error.to_string())?;
    let sheet_names = workbook.sheet_names();
    let mut lines = vec![format!(
        "- Excel workbook, {} sheet{}: {}",
        sheet_names.len(),
        if sheet_names.len() == 1 { "" } else { "s" },
        sheet_names.iter().map(|name| format!("\"{}\"", clean_name(name))).collect::<Vec<_>>().join(", ")
    )];
    let is_old_format = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("xls"));
    if is_old_format {
        lines.push("- old .xls format: `excel-csv.read` reads .xlsx only, ask the person to save it as .xlsx".into());
    }
    for name in sheet_names.iter().take(MAX_SHEETS) {
        let sheet = clean_name(name);
        let line = match workbook.worksheet_range(name) {
            Ok(range) => sheet_line(&sheet, &range, columns),
            Err(_) => format!("- Sheet \"{sheet}\": could not be read"),
        };
        lines.push(line);
    }
    if sheet_names.len() > MAX_SHEETS {
        lines.push(format!("- and {} more sheets", sheet_names.len() - MAX_SHEETS));
    }
    Ok(lines.join("\n"))
}

fn sheet_line(sheet: &str, range: &Range<Data>, column_names: &mut Vec<String>) -> String {
    let (height, width) = range.get_size();
    if height == 0 || width == 0 {
        return format!("- Sheet \"{sheet}\": empty");
    }
    let start = range.start().map(|(row, column)| cell_name(row, column)).unwrap_or_else(|| "A1".to_owned());
    let area = if start == "A1" { String::new() } else { format!(", used area starts at {start}") };
    let rows: Vec<&[Data]> = range.rows().collect();
    let header_index = rows.iter().take(HEADER_SCAN_ROWS).position(|row| looks_like_header(row, width));
    let first_data_row = header_index.map_or(0, |index| index + 1);
    let mut tallies = vec![KindTally::default(); width];
    for row in rows.iter().skip(first_data_row).take(SAMPLE_ROWS) {
        for (tally, cell) in tallies.iter_mut().zip(row.iter()) {
            tally.add(kind_of_cell(cell));
        }
    }
    let data_rows = height - first_data_row;
    match header_index {
        Some(index) => {
            let columns: Vec<Column> = rows[index]
                .iter()
                .zip(&tallies)
                .map(|(cell, tally)| Column { name: header_text(cell), kind: tally.guess() })
                .collect();
            column_names.extend(columns.iter().map(|column| column.name.clone()));
            format!(
                "- Sheet \"{sheet}\": {data_rows} data rows x {width} columns{area}; header on row {row} of the used \
                 area (`header_row: {row}`); columns: {columns}",
                row = index + 1,
                columns = render_columns(&columns),
            )
        }
        None => {
            let columns: Vec<Column> = tallies
                .iter()
                .enumerate()
                .map(|(index, tally)| Column { name: format!("column_{}", index + 1), kind: tally.guess() })
                .collect();
            column_names.extend(columns.iter().map(|column| column.name.clone()));
            format!(
                "- Sheet \"{sheet}\": {data_rows} rows x {width} columns{area}; no header row found \
                 (`header_row: 0`); columns: {columns}",
                columns = render_columns(&columns),
            )
        }
    }
}

/// A header row has text in at least half of the used columns (two or more when the sheet
/// is wider than one column), and nearly all of it is words, not numbers or dates.
fn looks_like_header(row: &[Data], width: usize) -> bool {
    let filled: Vec<&Data> = row.iter().filter(|cell| !matches!(cell, Data::Empty)).collect();
    let words = filled.iter().filter(|cell| kind_of_cell(cell) == Some(ValueKind::Text)).count();
    filled.len() >= width.min(2) && filled.len() * 2 >= width && words > 0 && words * 10 >= filled.len() * 9
}

fn kind_of_cell(cell: &Data) -> Option<ValueKind> {
    match cell {
        Data::Int(_) | Data::Float(_) => Some(ValueKind::Number),
        Data::Bool(_) => Some(ValueKind::Boolean),
        Data::DateTime(_) | Data::DateTimeIso(_) => Some(ValueKind::Date),
        Data::DurationIso(_) => Some(ValueKind::Text),
        Data::String(text) => kind_of_text(text),
        Data::Error(_) | Data::Empty => None,
    }
}

/// The name in a header cell (a header cell holding a number keeps it as its name).
fn header_text(cell: &Data) -> String {
    match cell {
        Data::Empty | Data::Error(_) => String::new(),
        Data::String(text) => text.trim().to_owned(),
        other => other.to_string(),
    }
}

/// "B3" for row 2, column 1 (both from 0).
fn cell_name(row: u32, column: u32) -> String {
    let mut letters = String::new();
    let mut remaining = column + 1;
    while remaining > 0 {
        let letter = u8::try_from((remaining - 1) % 26).map_or('?', |offset| char::from(b'A' + offset));
        letters.insert(0, letter);
        remaining = (remaining - 1) / 26;
    }
    format!("{letters}{}", row + 1)
}

#[cfg(test)]
mod tests {
    use super::cell_name;

    #[test]
    fn names_cells_like_excel() {
        assert_eq!(cell_name(0, 0), "A1");
        assert_eq!(cell_name(2, 1), "B3");
        assert_eq!(cell_name(9, 26), "AA10");
    }
}
