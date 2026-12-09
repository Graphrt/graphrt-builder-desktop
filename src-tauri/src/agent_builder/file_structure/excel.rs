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
pub(super) fn structure(
    path: &Path,
    columns: &mut Vec<Column>,
    sheets: &mut Vec<(String, Vec<String>)>,
    block_sheets: &mut Vec<(String, String)>,
    extract_sheets: &mut Vec<(String, String)>,
    header_rows: &mut Vec<(String, usize)>,
) -> Result<String, String> {
    let mut workbook = open_workbook_auto(path).map_err(|error| error.to_string())?;
    let sheet_names = workbook.sheet_names();
    sheets.extend(sheet_names.iter().map(|name| (name.clone(), Vec::new())));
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
    for (position, name) in sheet_names.iter().enumerate().take(MAX_SHEETS) {
        let sheet = clean_name(name);
        let before = columns.len();
        let mut block_column = None;
        let mut name_from = None;
        let mut header_row = None;
        let line = match workbook.worksheet_range(name) {
            Ok(range) => sheet_line(&sheet, &range, columns, &mut block_column, &mut name_from, &mut header_row),
            Err(_) => format!("- Sheet \"{sheet}\": could not be read"),
        };
        if let Some(row) = header_row {
            header_rows.push((name.clone(), row));
        }
        if let Some(first_column) = block_column {
            block_sheets.push((name.clone(), first_column));
        }
        if let Some(name_from) = name_from {
            extract_sheets.push((name.clone(), name_from.to_owned()));
        }
        sheets[position].1 = columns[before..].iter().map(|column| column.name.clone()).collect();
        lines.push(line);
    }
    if sheet_names.len() > MAX_SHEETS {
        lines.push(format!("- and {} more sheets", sheet_names.len() - MAX_SHEETS));
    }
    Ok(lines.join("\n"))
}

fn sheet_line(
    sheet: &str,
    range: &Range<Data>,
    column_names: &mut Vec<Column>,
    first_block_column: &mut Option<String>,
    extract_name_from: &mut Option<&'static str>,
    header_row: &mut Option<usize>,
) -> String {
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
            if let Data::String(text) = cell {
                tally.note_contact(text);
            }
        }
    }
    let data_rows = height - first_data_row;
    match header_index {
        Some(index) => {
            let columns: Vec<Column> = rows[index]
                .iter()
                .zip(&tallies)
                .map(|(cell, tally)| Column {
                    name: header_text(cell),
                    kind: tally.guess(),
                    holds_contact: tally.holds_contact(),
                })
                .collect();
            column_names.extend(columns.iter().cloned());
            let (blocks, block_column, name_from) = block_layout_note(&rows, index, &columns);
            *first_block_column = block_column;
            *extract_name_from = name_from;
            *header_row = Some(index + 1);
            format!(
                "- Sheet \"{sheet}\": {data_rows} data rows x {width} columns{area}; header on row {row} of the used \
                 area (`header_row: {row}`); columns: {columns}{blocks}",
                row = index + 1,
                columns = render_columns(&columns),
            )
        }
        None => {
            let columns: Vec<Column> = tallies
                .iter()
                .enumerate()
                .map(|(index, tally)| Column {
                    name: format!("column_{}", index + 1),
                    kind: tally.guess(),
                    holds_contact: tally.holds_contact(),
                })
                .collect();
            column_names.extend(columns.iter().cloned());
            format!(
                "- Sheet \"{sheet}\": {data_rows} rows x {width} columns{area}; no header row found \
                 (`header_row: 0`); columns: {columns}",
                columns = render_columns(&columns),
            )
        }
    }
}

/// What to say about a sheet made of blocks, and which `name_from` of `excel-csv.extract_blocks`
/// names them. Two shapes: a header row that comes back further down (a stack of blocks, one per
/// brand or store: each block's first row names it and the rows after it are labels that repeat in
/// every block, so no row is found by its label alone), and a header whose first label comes back
/// to the right (blocks side by side). Models filtered such a sheet on a label that is in every
/// block and picked the wrong columns. No cell value is written: only row numbers and the header's
/// own column names. The second item is the column that names a stacked block (for the app's
/// `<table>_blocks` query), the third is `first_value` when a block has no title row above its
/// header, else `title`.
fn block_layout_note(
    rows: &[&[Data]],
    header_index: usize,
    columns: &[Column],
) -> (String, Option<String>, Option<&'static str>) {
    let header: Vec<String> = rows[header_index].iter().map(header_text).collect();
    let repeats: Vec<usize> = rows
        .iter()
        .enumerate()
        .skip(header_index + 1)
        .filter(|(_, row)| {
            row.len() == header.len() && row.iter().map(header_text).zip(&header).all(|(cell, head)| cell == *head)
        })
        .map(|(index, _)| index)
        .collect();
    let first_label = header.iter().find(|label| !label.is_empty());
    let side_by_side = first_label.is_some_and(|label| header.iter().filter(|other| *other == label).count() > 1);
    let how_to_read = if crate::agent_builder::report_job::block_extract_available() {
        "Read this sheet with one `excel-csv.extract_blocks` step (`digest: true`), never with `excel-csv.read` \
         and SQL"
    } else {
        "The app adds a query named `<table>_blocks` for the rows of this sheet in a `duckdb.query` (`<table>` \
         is the name you give them), with the columns block, storefront (the name the block's first row \
         holds), channel (`Total` for that first row, else the row's label), pos and the sheet's columns: read \
         it, not the raw table"
    };
    let has_title_above = |index: usize| index > 0 && rows[index - 1].iter().any(|cell| !matches!(cell, Data::Empty));
    let first_column =
        columns.iter().find(|column| !column.name.is_empty()).map_or("the first column", |column| &column.name);
    if let Some(&second) = repeats.first() {
        let starts: Vec<String> =
            std::iter::once(header_index).chain(repeats.iter().copied()).map(|index| (index + 1).to_string()).collect();
        let name_from = if std::iter::once(header_index).chain(repeats.iter().copied()).all(has_title_above) {
            "title"
        } else {
            "first_value"
        };
        let note = format!(
            "; BLOCK LAYOUT: the header row repeats on rows {starts} of the used area, so this is a stack of {count} blocks of \
             {size} rows, not one table. Below each header, the first row names the block (a brand or store) in \
             \"{name}\" and the rows after it are labels that repeat in every block, so no row is found by its label alone. \
             {how_to_read} (`name_from: {name_from}`)",
            starts = starts.join(", "),
            count = repeats.len() + 1,
            size = second - header_index,
            name = clean_name(first_column),
        );
        return (note, Some(first_column.to_owned()), Some(name_from));
    }
    if side_by_side {
        let name_from = if has_title_above(header_index) { "title" } else { "first_value" };
        let note = format!(
            "; BLOCK LAYOUT: the header's first label \"{name}\" comes back to the right of row {row}, so this sheet \
             holds several small tables side by side, not one table. {how_to_read} (`name_from: {name_from}`)",
            name = clean_name(first_label.map_or("", String::as_str)),
            row = header_index + 1,
        );
        return (note, None, Some(name_from));
    }
    (String::new(), None, None)
}

/// A header row has text in at least half of the used columns (two or more when the sheet
/// is wider than one column), and nearly all of it is words, not numbers or dates.
fn looks_like_header(row: &[Data], width: usize) -> bool {
    let filled: Vec<&Data> = row.iter().filter(|cell| !matches!(cell, Data::Empty)).collect();
    // A header word may read as a yes or no (`No`, the numbering column of a table): round 22 found no header in
    // the Uplift sheet because of it. A cell that is text and not a number or a date is a word.
    let words = filled
        .iter()
        .filter(|cell| {
            matches!(cell, Data::String(_)) && matches!(kind_of_cell(cell), Some(ValueKind::Text | ValueKind::Boolean))
        })
        .count();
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
