//! Draft checks against the example files the person attached: one `file` input per file, and
//! each Excel sheet read through the input of the workbook that has it.
//!
//! Measured on the report eval (gpt-5.4-mini): the draft often declared inputs for five of the
//! six files and read a sheet of the forgotten workbook through another workbook's input, so
//! the run stopped with `No sheet "Uplift Summary"; sheets: summary not welcom, ...`. The
//! files' names and sheets are known when the draft is made, so the draft is sent back then.

use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;

/// The problem to send back when a draft does not give each attached example file its own
/// `file` start input, or reads a sheet through the input of a workbook that does not have it;
/// `None` otherwise (also without example files, and for a document that cannot be read:
/// compiling reports that).
pub(super) fn example_inputs_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    problems.extend(missing_inputs(nodes, files));
    problems.extend(sheet_problems(nodes, files));
    if problems.is_empty() {
        return None;
    }
    Some(problems.join("; "))
}

fn start_variables(nodes: &[Json]) -> impl Iterator<Item = &Json> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
}

fn names_list(files: &[ExampleFileInfo]) -> String {
    files.iter().map(|file| format!("`{}`", file.name)).collect::<Vec<_>>().join(", ")
}

/// A `file` input is one file: fewer of them than attached files leaves a file nobody reads.
/// A `file-list` input takes any number of files, so a draft with one is left alone.
fn missing_inputs(nodes: &[Json], files: &[ExampleFileInfo]) -> Option<String> {
    let kinds: Vec<&str> = start_variables(nodes).filter_map(|variable| variable.get("type")?.as_str()).collect();
    if kinds.contains(&"file-list") {
        return None;
    }
    let declared = kinds.iter().filter(|kind| **kind == "file").count();
    if declared >= files.len() {
        return None;
    }
    Some(format!(
        "the person attached {} example files ({}) but the start step has {declared} `type: file` input{}: \
         declare one `type: file` input per attached file, each labelled after its file, and read every file \
         from its own input (a sheet of one workbook is never read through another file's input)",
        files.len(),
        names_list(files),
        if declared == 1 { "" } else { "s" }
    ))
}

/// The start input a step's `input` reads: `uploads/{{#start.detail#}}` gives `detail`.
pub(super) fn start_input_of(text: &str) -> Option<&str> {
    let rest = text.split_once("{{#start.")?.1;
    let name = rest.split_once("#}}")?.0;
    (!name.is_empty() && !name.contains('.')).then_some(name)
}

/// `excel-csv.read` and `excel-csv.extract_blocks` steps whose sheet is no sheet of any attached workbook, or whose input
/// is read for sheets that no single attached workbook has together.
fn sheet_problems(nodes: &[Json], files: &[ExampleFileInfo]) -> Vec<String> {
    let workbooks: Vec<&ExampleFileInfo> = files.iter().filter(|file| !file.sheets.is_empty()).collect();
    if workbooks.is_empty() {
        return Vec::new();
    }
    let mut problems = Vec::new();
    let mut read_sheets: Vec<(&str, Vec<&str>)> = Vec::new();
    let reads_sheet = |node: &&Json| {
        matches!(node.get("type").and_then(Json::as_str), Some("excel-csv.read" | "excel-csv.extract_blocks"))
    };
    for node in nodes.iter().filter(reads_sheet) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let Some(sheet) = node.get("sheet").and_then(Json::as_str).map(str::trim) else { continue };
        // A template or a 1-based sheet number cannot be matched by name.
        if sheet.contains("{{") || sheet.parse::<usize>().is_ok() {
            continue;
        }
        if !workbooks.iter().any(|book| book.sheets.iter().any(|name| name == sheet)) {
            let all: Vec<String> = workbooks
                .iter()
                .map(|book| {
                    format!(
                        "`{}`: {}",
                        book.name,
                        book.sheets.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(", ")
                    )
                })
                .collect();
            problems.push(format!(
                "step `{id}` reads the sheet \"{sheet}\", which no attached workbook has (the sheets are {})",
                all.join("; ")
            ));
            continue;
        }
        let Some(input) = node.get("input").and_then(Json::as_str).and_then(start_input_of) else { continue };
        match read_sheets.iter_mut().find(|(name, _)| *name == input) {
            Some((_, sheets)) => sheets.push(sheet),
            None => read_sheets.push((input, vec![sheet])),
        }
    }
    problems.extend(inputs_of_one_workbook(&read_sheets, &workbooks));
    for (input, sheets) in read_sheets {
        let one_book_has_all =
            workbooks.iter().any(|book| sheets.iter().all(|sheet| book.sheets.iter().any(|name| name == sheet)));
        if one_book_has_all {
            continue;
        }
        let places: Vec<String> = sheets
            .iter()
            .map(|sheet| {
                let in_books: Vec<&str> = workbooks
                    .iter()
                    .filter(|book| book.sheets.iter().any(|name| name == sheet))
                    .map(|book| book.name.as_str())
                    .collect();
                format!("\"{sheet}\" is in `{}`", in_books.join("` and `"))
            })
            .collect();
        problems.push(format!(
            "input `{input}` is read for sheets of different files ({}): each workbook needs its own `type: file` \
             input, and a step reads a sheet through the input of the workbook that has it",
            places.join(", ")
        ));
    }
    problems
}

/// Two inputs whose sheets are all in the same one workbook: a file input is one file, so
/// another attached workbook has no input of its own (the model declared two inputs for two
/// sheets of one workbook and read nothing of the other, and the run stopped at its first
/// missing sheet).
fn inputs_of_one_workbook(read_sheets: &[(&str, Vec<&str>)], workbooks: &[&ExampleFileInfo]) -> Vec<String> {
    let mut owners: Vec<(&ExampleFileInfo, Vec<&str>)> = Vec::new();
    for (input, sheets) in read_sheets {
        let candidates: Vec<&&ExampleFileInfo> = workbooks
            .iter()
            .filter(|book| sheets.iter().all(|sheet| book.sheets.iter().any(|name| name == sheet)))
            .collect();
        let [book] = candidates.as_slice() else { continue };
        match owners.iter_mut().find(|(owner, _)| owner.name == book.name) {
            Some((_, inputs)) => inputs.push(input),
            None => owners.push((book, vec![input])),
        }
    }
    let unclaimed: Vec<String> = workbooks
        .iter()
        .filter(|book| !owners.iter().any(|(owner, _)| owner.name == book.name))
        .map(|book| format!("`{}`", book.name))
        .collect();
    owners
        .into_iter()
        .filter(|(_, inputs)| inputs.len() > 1)
        .map(|(book, inputs)| {
            let inputs: Vec<String> = inputs.iter().map(|input| format!("`{input}`")).collect();
            let missing = if unclaimed.is_empty() {
                String::new()
            } else {
                format!(" (no input reads {} yet)", unclaimed.join(" or "))
            };
            format!(
                "the inputs {} read sheets of the same workbook `{}`, but a `type: file` input is one file: read \
                 all of its sheets through one input and give each other attached workbook its own input{missing}",
                inputs.join(" and "),
                book.name
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, sheets: &[&str]) -> ExampleFileInfo {
        ExampleFileInfo {
            name: name.into(),
            sheets: sheets.iter().map(|sheet| (*sheet).to_owned()).collect(),
            ..ExampleFileInfo::default()
        }
    }

    fn examples() -> Vec<ExampleFileInfo> {
        vec![
            file("detail.xlsx", &["summary", "Uplift"]),
            file("segments.xlsx", &["Segments", "Uplift Summary"]),
            file("sales.csv", &[]),
        ]
    }

    fn draft(inputs: &[&str], reads: &[(&str, &str)]) -> String {
        let variables: String = inputs
            .iter()
            .map(|name| format!("        - {{ variable: {name}, type: file, required: true }}\n"))
            .collect();
        let steps: String = reads
            .iter()
            .enumerate()
            .map(|(index, (input, sheet))| {
                format!(
                    "    - id: read{index}\n      type: excel-csv.read\n      input: \"uploads/{{{{#start.{input}#}}}}\"\n      sheet: \"{sheet}\"\n"
                )
            })
            .collect();
        format!("graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n{variables}{steps}")
    }

    #[test]
    fn one_file_input_per_attached_file_and_sheets_from_their_own_workbook_pass() {
        let flow = draft(&["detail", "segments", "sales"], &[("detail", "summary"), ("segments", "Uplift Summary")]);
        assert_eq!(example_inputs_problem(&flow, &examples()), None);
    }

    #[test]
    fn a_forgotten_file_input_is_a_problem_that_names_the_files() {
        let flow = draft(&["detail", "sales"], &[("detail", "summary")]);
        let problem = example_inputs_problem(&flow, &examples()).unwrap();
        assert!(problem.contains("attached 3 example files"), "{problem}");
        assert!(problem.contains("`segments.xlsx`") && problem.contains("2 `type: file` inputs"), "{problem}");
    }

    #[test]
    fn a_sheet_read_through_the_input_of_another_workbook_is_a_problem() {
        let flow = draft(&["detail", "segments", "sales"], &[("detail", "summary"), ("detail", "Uplift Summary")]);
        let problem = example_inputs_problem(&flow, &examples()).unwrap();
        assert!(problem.contains("input `detail` is read for sheets of different files"), "{problem}");
        assert!(problem.contains("\"Uplift Summary\" is in `segments.xlsx`"), "{problem}");
    }

    #[test]
    fn two_inputs_for_sheets_of_one_workbook_leave_the_other_workbook_without_an_input() {
        let files = vec![
            file("detail.xlsx", &["summary"]),
            file("segments.xlsx", &["Segments", "Uplift Summary"]),
            file("sales.csv", &[]),
        ];
        let flow = draft(&["a", "b", "sales"], &[("a", "Segments"), ("b", "Uplift Summary")]);
        let problem = example_inputs_problem(&flow, &files).unwrap();
        assert!(problem.contains("inputs `a` and `b` read sheets of the same workbook `segments.xlsx`"), "{problem}");
        assert!(problem.contains("no input reads `detail.xlsx` yet"), "{problem}");
        let fixed =
            draft(&["a", "detail", "sales"], &[("a", "Segments"), ("a", "Uplift Summary"), ("detail", "summary")]);
        assert_eq!(example_inputs_problem(&fixed, &files), None);
    }

    #[test]
    fn a_sheet_no_workbook_has_is_a_problem_that_lists_the_sheets() {
        let flow = draft(&["detail", "segments", "sales"], &[("detail", "Totals")]);
        let problem = example_inputs_problem(&flow, &examples()).unwrap();
        assert!(problem.contains("\"Totals\", which no attached workbook has"), "{problem}");
        assert!(problem.contains("`segments.xlsx`: \"Segments\", \"Uplift Summary\""), "{problem}");
    }

    #[test]
    fn a_block_sheet_step_is_checked_like_a_read_of_that_sheet() {
        let blocks = |input: &str, sheet: &str| {
            draft(&["detail", "segments", "sales"], &[]) + &format!("    - {{ id: blocks, type: excel-csv.extract_blocks, input: \"uploads/{{{{#start.{input}#}}}}\", sheet: \"{sheet}\" }}\n")
        };
        assert_eq!(example_inputs_problem(&blocks("segments", "Uplift Summary"), &examples()), None);
        let wrong_sheet = example_inputs_problem(&blocks("segments", "Totals"), &examples()).unwrap();
        assert!(wrong_sheet.contains("step `blocks` reads the sheet \"Totals\""), "{wrong_sheet}");
    }

    #[test]
    fn a_file_list_input_drafts_without_files_and_templated_sheets_pass() {
        let list = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: all, type: file-list }\n";
        assert_eq!(example_inputs_problem(list, &examples()), None);
        assert_eq!(example_inputs_problem(&draft(&[], &[]), &[]), None);
        let flow = draft(&["detail", "segments", "sales"], &[("detail", "{{#start.month#}}"), ("detail", "2")]);
        assert_eq!(example_inputs_problem(&flow, &examples()), None);
    }
}
