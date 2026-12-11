//! The columns of a sheet a change names, when the structure note the change carries left them out (item 374).
//!
//! The note of the example files is cut to a size (`file_structure`): with five files, item 374's economy agent got
//! the template report's sheet names but not their columns. Turn 2 asked to order the campaigns "by `CTR`" with "the
//! column `Subject`" as the topic; the builder wrote it read the `campaign_detail` sheet "whose columns I couldn't
//! see", guessed a column `Campaign` (the WhatsApp sheet has one, the email sheet calls it `Name`), and the draft
//! failed on it. A change that names two or more columns of a sheet whose columns the note does not show now gets
//! that sheet's columns. Names only, as in the note: no cell is read.

use std::collections::BTreeSet;

use super::file_structure::ExampleFileInfo;

/// Fewest columns of a sheet a change must name for its columns to be added: one word ("CTR") is in several sheets.
const MIN_NAMED: usize = 2;
/// Most sheets listed in one note.
const MAX_SHEETS: usize = 3;

/// Longest column name matched whatever its case: a shorter one (`OR`, `DF`) is also a common word, and counts only
/// when the change writes it as the sheet does (`CTR`).
const MAX_CASELESS_SHORT: usize = 3;

/// Whether `instruction` names `column`: as a whole word or phrase, case ignored unless the name is short.
fn names_column(instruction: &str, lowered: &str, column: &str) -> bool {
    if column.chars().count() <= MAX_CASELESS_SHORT {
        names(instruction, column)
    } else {
        names(lowered, &column.to_lowercase())
    }
}

/// Whether `text` holds `name` as a whole word or phrase.
fn names(text: &str, name: &str) -> bool {
    if name.chars().count() < 2 {
        return false;
    }
    let is_word = |character: Option<char>| character.is_some_and(|character| character.is_alphanumeric());
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        !is_word(before) && !is_word(after)
    })
}

/// Whether the structure note already shows the columns of `sheet` (its own `- Sheet "..."` line).
fn shown(note: &str, sheet: &str) -> bool {
    note.contains(&format!("- Sheet \"{sheet}\":"))
}

/// The note for a change: the columns of each sheet the change names at least [`MIN_NAMED`] columns of and the
/// structure note `shown_note` leaves out. `None` when there is none.
pub(super) fn change_note(instruction: &str, files: &[ExampleFileInfo], shown_note: &str) -> Option<String> {
    // The rows of a table the change quotes are what the agent made, not what the person names: the check's fix
    // request shows the deck's tables ("No | Concept | ... | CTR | ..."), which named three other sheets in the replay.
    let instruction: String = instruction.lines().filter(|line| !line.contains(" | ")).collect::<Vec<_>>().join("\n");
    let instruction = instruction.as_str();
    let lowered = instruction.to_lowercase();
    let mut lines = Vec::new();
    for file in files {
        for sheet in &file.sheet_columns {
            if shown(shown_note, &sheet.sheet) {
                continue;
            }
            let columns: Vec<&str> = {
                let mut seen = BTreeSet::new();
                sheet
                    .columns
                    .iter()
                    .map(|column| column.trim())
                    .filter(|column| !column.is_empty() && seen.insert(column.to_lowercase()))
                    .collect()
            };
            let named = columns.iter().filter(|column| names_column(instruction, &lowered, column)).count();
            if named >= MIN_NAMED {
                lines.push(format!(
                    "- Sheet \"{}\" of {}: {}",
                    sheet.sheet,
                    super::file_structure::clean_name(&file.name),
                    columns.iter().map(|column| format!("\"{column}\"")).collect::<Vec<_>>().join(", ")
                ));
            }
        }
    }
    if lines.is_empty() {
        return None;
    }
    lines.truncate(MAX_SHEETS);
    Some(format!(
        "The columns of the sheets this change names (the structure note above leaves them out). Read these names, \
         never a guessed one:\n{}",
        lines.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_builder::file_structure::SheetColumns;

    /// The template report's two campaign sheets, as `file_structure` reads them (item 373's fixture is that file).
    fn template_report() -> ExampleFileInfo {
        let sheet = |name: &str, columns: &[&str]| SheetColumns {
            sheet: name.into(),
            columns: columns.iter().map(|column| (*column).to_owned()).collect(),
        };
        ExampleFileInfo {
            name: "template-detail-report.xlsx".into(),
            sheet_columns: vec![
                sheet(
                    "campaign_detail",
                    &[
                        "Name",
                        "Send Date",
                        "Send Time",
                        "Total Recipients",
                        "Total Unique Open",
                        "Open Rate",
                        "Total Unique Clicks",
                        "CTR",
                        "Total Unsubscribes",
                        "Total Bounced",
                        "Subject",
                        "Preview Text",
                        "DF",
                        "SBU",
                    ],
                ),
                sheet(
                    "campaign_wa",
                    &["Send Date", "Campaign", "Total Sent", "Total Delivered", "CTR", "OR", "DF Acronym"],
                ),
            ],
            ..ExampleFileInfo::default()
        }
    }

    /// Item 374's turn 2, with the note it carried: the sheet names of the template report and none of their columns.
    #[test]
    fn the_campaign_sheet_of_item_374_turn_2_gets_its_columns() {
        let instruction = include_str!("brief_check/fixtures/item374-economy-turn2-instruction.txt");
        let note = include_str!("brief_check/fixtures/item374-economy-saved-note.txt");
        assert!(note.contains("\"campaign_detail\"") && !shown(note, "campaign_detail"), "the note left them out");
        let added = change_note(instruction, &[template_report()], note).expect("a note");
        assert!(added.contains("- Sheet \"campaign_detail\" of template-detail-report.xlsx: \"Name\""), "{added}");
        assert!(added.contains("\"CTR\"") && added.contains("\"Subject\""), "{added}");
        // The WhatsApp sheet is named too (`CTR`, and "campaign" as a word): its own line shows that `Campaign` is its
        // column, not the email sheet's, which the builder had guessed.
        let detail = added.lines().find(|line| line.contains("\"campaign_detail\"")).unwrap();
        assert!(!detail.contains("\"Campaign\""), "{detail}");
        assert!(added.lines().any(|line| line.starts_with("- Sheet \"campaign_wa\"") && line.contains("\"Campaign\"")));
    }

    #[test]
    fn a_sheet_the_note_shows_or_a_change_that_names_one_column_gets_nothing() {
        let shown_note = "- Sheet \"campaign_detail\": 35 data rows x 14 columns; columns: Name (text), CTR (number)";
        assert_eq!(change_note("order by `CTR` with `Subject` as the topic", &[template_report()], shown_note), None);
        assert_eq!(change_note("order the campaigns by CTR", &[template_report()], ""), None);
        // A column name inside another word is not named ("electric" holds "ctr", "subjective" holds "subject"), and
        // a short one only as the sheet writes it ("or" is not the column `OR`).
        assert_eq!(change_note("CTR, or the open numbers", &[template_report()], ""), None, "\"or\" is not `OR`");
        assert_eq!(change_note("an electric and subjective topic", &[template_report()], ""), None);
    }

    /// The check's fix request quotes the tables the agent made: their rows name columns of other sheets, not the
    /// person (the replay of item 374's fix requests found three sheets listed from them).
    #[test]
    fn the_rows_of_a_quoted_table_name_nothing() {
        let fix_request = "- Every money amount is written as a report shows it\n\nWhat the agent made:\n\
                           No | Name | Send Date | CTR | Subject | DF\n1 | Total | 6 | 1.73% | x | AUR";
        assert_eq!(change_note(fix_request, &[template_report()], ""), None);
    }

    /// The columns of the real template report are the ones the fixture above lists.
    #[tokio::test]
    async fn the_template_report_has_these_campaign_columns() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/agent_builder/brief_check/fixtures/item373-template-detail-report.xlsx");
        let attached =
            super::super::file_structure::attached_files_note(&[path.display().to_string()]).await.unwrap().unwrap();
        let read = &attached.files[0];
        let detail = read.sheet_columns.iter().find(|sheet| sheet.sheet == "campaign_detail").unwrap();
        assert_eq!(detail.columns, template_report().sheet_columns[0].columns);
    }
}
