//! A `file` input no example file stands for is a file the person must pick at every run and the app has never seen.
//!
//! Item 378's rerun 11 (uc10): asked to keep a rule in the settings file, the model declared a second `file` input
//! (`settings_file`, "File Pengaturan (settings.csv)") and read it with `excel-csv.read`, though the person had attached
//! one workbook. The trial run found no example file for that input and left out every step that reads it, the SQL step
//! included, then said it ran; the saved run gave the input the only file there was, the stock workbook, and failed on
//! the first query ("Referenced column "setting" not found"). A rule the person changes is a row of
//! `config/settings.csv` ([`super::settings_table`]), not a file input; a file the person really gives at each run needs
//! an example the app can try the steps on.
//!
//! Here each `file` input that holds settings (by its name or label) is given an example file as the trial and the check against the request give them
//! ([`super::input_files::paths_for_inputs`]); one that gets none sends the draft back (another file the person gives at each run may be one they attach later: not this check's), given up once the model has said
//! why ([`super::waivers::FILE_INPUT`]). Nothing here is about settings.

use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;

/// The `file` start inputs of the document, with their labels.
fn file_inputs(nodes: &[Json]) -> Vec<(String, String)> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .filter(|variable| variable.get("type").and_then(Json::as_str) == Some("file"))
        .filter_map(|variable| {
            let name = variable.get("variable")?.as_str()?.to_owned();
            let label = variable.get("label").and_then(Json::as_str).unwrap_or_default().to_owned();
            Some((name, label))
        })
        .collect()
}

/// The file inputs of `flow_yaml` that none of the example `files` is left for, with their labels. Empty when no example
/// file was attached (nothing to compare) or the document cannot be read.
pub(super) fn inputs_without_example(flow_yaml: &str, files: &[ExampleFileInfo]) -> Vec<(String, String)> {
    if files.is_empty() {
        return Vec::new();
    }
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let inputs = file_inputs(nodes);
    let names: Vec<String> = inputs.iter().map(|(name, _)| name.clone()).collect();
    let paths: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    let given = super::input_files::paths_for_inputs(flow_yaml, &names, &paths);
    // Only an input that holds settings by its name or its label: another file the person gives at each run (a reference
    // text, a template) may be one the person attaches later, and is not this check's to send back.
    inputs
        .into_iter()
        .filter(|(name, _)| !given.iter().any(|(input, _)| input == name))
        .filter(|(name, label)| {
            super::settings_table::names_a_setting(name) || super::settings_table::names_a_setting(label)
        })
        .collect()
}

/// The first step that reads the input `name` (`{{#start.name#}}`, or a path below `uploads/` built from it).
fn reader_of<'a>(nodes: &'a [Json], name: &str) -> Option<&'a str> {
    let reference = format!("start.{name}#");
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) != Some("start"))
        .find(|node| node.to_string().contains(&reference))
        .and_then(|node| node.get("id").and_then(Json::as_str))
}

/// The problem to send back to the model when a file input has no example file; `None` when every one has.
pub(super) fn problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let missing = inputs_without_example(flow_yaml, files);
    if missing.is_empty() {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array)?;
    let listed = missing
        .iter()
        .map(|(name, label)| {
            let step =
                reader_of(nodes, name).map_or_else(String::new, |id| format!("step `{id}` reads the file input "));
            let label = if label.is_empty() { String::new() } else { format!(" (\"{label}\")") };
            format!("{step}`{name}`{label}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "{listed} is a file no example file stands for: the person attached {count}, and each one is already the file of \
         another input. The trial run cannot try the steps that read it, and at every run the person would pick a file \
         the app has never seen. If it holds numbers, addresses or rules the person may want to change (a threshold, a \
         multiplier, a recipient, a send hour), it is not a run input: write the value in the step as the chat gave it \
         and the app keeps it in the project file `config/settings.csv` and adds the step that reads it. Otherwise read \
         the file the person attached, or ask under Questions for an example of this one",
        count = files.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workbook(name: &str) -> ExampleFileInfo {
        ExampleFileInfo { name: name.to_owned(), ..ExampleFileInfo::default() }
    }

    const UC10_R11: &str = include_str!("brief_check/fixtures/item378-rerun11-uc10-flow.yaml");
    const UC10_R11_T4: &str = include_str!("brief_check/fixtures/item378-rerun11-uc10-flow-t4.yaml");

    /// Item 378's rerun 11, uc10, turn 5: `settings_file` is read with `excel-csv.read` and the person attached one workbook.
    #[test]
    fn a_second_file_input_with_one_attached_file_is_found_in_uc10_of_rerun_11() {
        let files = [workbook("stok-gudang.xlsx")];
        let found = inputs_without_example(UC10_R11, &files);
        assert_eq!(found, [("settings_file".to_owned(), "File Pengaturan (settings.csv)".to_owned())]);
        let problem = problem(UC10_R11, &files).expect("no example file stands for it");
        assert!(problem.contains("step `read_settings` reads the file input `settings_file`"), "{problem}");
        assert!(problem.contains("config/settings.csv"), "{problem}");
        assert!(super::super::waivers::waivable_in(&problem, &[]).contains(&super::super::waivers::FILE_INPUT));
    }

    #[test]
    fn a_document_whose_file_inputs_each_have_a_file_is_fine() {
        // Turn 4 of the same session has the one input of the one workbook.
        assert_eq!(inputs_without_example(UC10_R11_T4, &[workbook("stok-gudang.xlsx")]), []);
        // Two inputs, two files, named in another order.
        let two = [workbook("supplier.xlsx"), workbook("stok-gudang.xlsx")];
        assert_eq!(inputs_without_example(UC10_R11, &two), []);
        // No example file attached: nothing to compare. A document that cannot be read: nothing found.
        assert_eq!(problem(UC10_R11, &[]), None);
        assert_eq!(inputs_without_example("not: [a workflow", &two), []);
    }

    /// Item 378's reruns 4 to 11 measured with no model: the last document of each recorded session against the example files
    /// of its use case (`<rounds>/use-case-data/<case>/`). A finding is a file input with no file left for it.
    ///
    /// `GRAPHRT_RCA_ROUNDS=~/.cache/graphrt-rounds cargo test --lib agent_builder::file_input_without_example -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the recorded rounds of item 378 (reruns 4 to 11); no model, no network"]
    fn file_inputs_without_example_replay() {
        let rounds = std::env::var("GRAPHRT_RCA_ROUNDS").map_or_else(
            |_| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/graphrt-rounds"),
            std::path::PathBuf::from,
        );
        let (mut sessions, mut flagged) = (0, 0);
        for round in 4..=11 {
            let Ok(cases) = std::fs::read_dir(rounds.join(format!("round-item378-rerun{round}")).join("raw")) else {
                continue;
            };
            for case in cases.filter_map(Result::ok) {
                let name = case.file_name().to_string_lossy().into_owned();
                let dir = case.path().join("graphrt-auto").join(format!("{name}-a1"));
                let Ok(flow) = std::fs::read_to_string(dir.join("flow.yaml")) else { continue };
                let files: Vec<ExampleFileInfo> = std::fs::read_dir(rounds.join("use-case-data").join(&name))
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .map(|entry| workbook(&entry.file_name().to_string_lossy()))
                    .collect();
                sessions += 1;
                let found = inputs_without_example(&flow, &files);
                if !found.is_empty() {
                    flagged += 1;
                    println!("FILE-INPUT rerun{round} {name}: {found:?} ({} example files)", files.len());
                }
            }
        }
        println!("FILE-INPUT sessions {sessions}: flagged {flagged}");
    }
}
