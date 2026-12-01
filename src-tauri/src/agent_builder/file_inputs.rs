//! Files the person gives an agent each run: `file` / `file-list` start inputs.
//!
//! A drafting model asked for "a report from an Excel file and a CSV every month" wrote
//! `text-input` inputs for the files' paths, and the `agent` step's `files/*` tools could
//! not open them (they only see the agent's workspace, where the app copies a file picked
//! for a `file` input, see `engine::chosen_files`). Asked to fix it, the model tried
//! `type: file-input`, which graphrt does not know, and went back to text. So:
//! - [`name_file_input_types`] renames the input types models invent for a file to
//!   graphrt's `file` / `file-list` (any other unknown type is still an error);
//! - [`file_paths_as_text`] is the problem sent back when a draft whose steps read files
//!   with tools asks for a file path as text or keeps one in an `env` value.

use serde_json::Value as Json;

use crate::agent_files::abilities::FlowFileUse;
use crate::flow;

/// Input types models write for one file, read as `file`.
const SINGLE_FILE_ALIASES: &[&str] = &["file-input", "file-upload", "fileinput", "upload", "attachment", "file-picker"];
/// Input types models write for several files, read as `file-list`.
const FILE_LIST_ALIASES: &[&str] = &[
    "files",
    "file-list-input",
    "file-inputs",
    "file-uploads",
    "uploads",
    "attachments",
    "multi-file",
    "multiple-files",
];

/// Start input types that hold text.
const TEXT_INPUT_TYPES: &[&str] = &["text-input", "paragraph", "string", "text"];

/// `flow_yaml` with the start inputs typed with an invented file type
/// ([`SINGLE_FILE_ALIASES`], [`FILE_LIST_ALIASES`]) typed `file` / `file-list`.
/// The document is returned as it is when there are none or it cannot be read.
///
/// @example `type: file-input` becomes `type: file`, `type: files` becomes `type: file-list`.
pub(super) fn name_file_input_types(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut renamed = 0;
    for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("start")) {
        let Some(variables) = node.get_mut("variables").and_then(Json::as_array_mut) else { continue };
        for variable in variables.iter_mut().filter_map(Json::as_object_mut) {
            let Some(written) = variable.get("type").and_then(Json::as_str) else { continue };
            if let Some(graphrt_type) = graphrt_file_type(written) {
                variable.insert("type".to_owned(), Json::from(graphrt_type));
                renamed += 1;
            }
        }
    }
    if renamed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{renamed} start input(s) with an invented file type were typed `file` / `file-list`");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after renaming file input types: {error}");
            flow_yaml
        }
    }
}

/// graphrt's type for an invented file input type; `None` for any other type.
fn graphrt_file_type(written: &str) -> Option<&'static str> {
    let normalized = written.trim().to_ascii_lowercase().replace(['_', ' '], "-");
    if SINGLE_FILE_ALIASES.contains(&normalized.as_str()) {
        Some("file")
    } else if FILE_LIST_ALIASES.contains(&normalized.as_str()) {
        Some("file-list")
    } else {
        None
    }
}

/// The problem to send back when a draft whose steps read files with tools asks for a file
/// path as a text input, or declares an `env` value for one; `None` otherwise (and for a
/// document that cannot be read: compiling reports that).
pub(super) fn file_paths_as_text(flow_yaml: &str) -> Option<String> {
    let file_use = FlowFileUse::of(flow_yaml);
    if !(file_use.file_tools || file_use.image_tools) {
        return None;
    }
    let summary = flow::summarize_flow(flow_yaml).ok()?;
    let inputs: Vec<String> = summary
        .inputs
        .iter()
        .filter(|input| TEXT_INPUT_TYPES.contains(&input.input_type.as_str()))
        .filter(|input| names_a_path(&input.name) || names_a_path(&input.label))
        .map(|input| format!("`{}`", input.name))
        .collect();
    let env: Vec<String> =
        summary.env.iter().filter(|env| names_a_path(&env.name)).map(|env| format!("`{}`", env.name)).collect();
    if inputs.is_empty() && env.is_empty() {
        return None;
    }
    let mut problem = String::from("the steps cannot open a file path on this computer, ");
    if !inputs.is_empty() {
        problem.push_str(&format!("but start input(s) {} ask for one as text", inputs.join(", ")));
    }
    if !env.is_empty() {
        let joiner = if inputs.is_empty() { "but" } else { " and" };
        problem.push_str(&format!("{joiner} env value(s) {} hold one", env.join(", ")));
    }
    problem.push_str(
        ". For a file the person gives each run declare a start input with `type: file` (or `type: file-list` \
         for several files) and a `label`, remove the path inputs and env values, and have the `agent` step with \
         `files/*` tools read each file at `uploads/{{#start.<input>#}}`",
    );
    Some(problem)
}

/// Whether a name or label is about the place of a file: `report_path`, "Sales file path",
/// `CSV_FILE`, "lokasi file", "Data folder".
fn names_a_path(text: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let has = |candidates: &[&str]| words.iter().any(|word| candidates.contains(&word.as_str()));
    has(&["path", "paths", "filepath", "filepaths", "folder", "directory", "dir"])
        || (has(&["file", "files", "berkas"]) && has(&["location", "lokasi", "letak"]))
        || (text.trim().chars().all(|character| character.is_ascii_uppercase() || character == '_')
            && has(&["file", "files"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report_draft(variables: &str, env: &str) -> String {
        format!(
            r#"version: "1"
name: monthly-report
{env}graph:
  nodes:
    - id: start
      type: start
      variables:
{variables}
    - id: writer
      type: agent
      model: {{ provider: openai, name: gpt-4o-mini }}
      instruction: Write the monthly report from the files.
      query: "Make the report."
      tools: [files/*, documents/*]
    - id: end
      type: end
      outputs:
        - {{ variable: files, value_selector: [writer, files] }}
  edges:
    - {{ source: start, target: writer }}
    - {{ source: writer, target: end }}
"#
        )
    }

    fn start_types(flow_yaml: &str) -> Vec<String> {
        flow::summarize_flow(flow_yaml).unwrap().inputs.into_iter().map(|input| input.input_type).collect()
    }

    #[test]
    fn invented_file_types_become_graphrt_file_types() {
        let draft = report_draft(
            "        - { variable: summary, type: file-input, required: true, label: Excel summary }\n        \
             - { variable: extras, type: File_Upload, label: Extra file }\n        \
             - { variable: data, type: files, label: Transaction CSVs }\n        \
             - { variable: month, type: text-input, label: Month }",
            "",
        );
        assert!(flow::summarize_flow(&draft).is_err(), "graphrt refuses `file-input`");

        let renamed = name_file_input_types(draft);

        assert_eq!(start_types(&renamed), ["file", "file", "file-list", "text-input"]);
    }

    #[test]
    fn other_types_and_unreadable_documents_are_left_alone() {
        let draft = report_draft("        - { variable: month, type: text-input, label: Month }", "");
        assert_eq!(name_file_input_types(draft.clone()), draft);
        let invented = report_draft("        - { variable: month, type: calendar, label: Month }", "");
        assert_eq!(name_file_input_types(invented.clone()), invented, "only file types are renamed");
        assert_eq!(name_file_input_types("not: [yaml".to_owned()), "not: [yaml");
    }

    #[test]
    fn a_file_path_asked_as_text_is_a_problem_when_steps_read_files() {
        let draft = report_draft(
            "        - { variable: summary_path, type: text-input, required: true, label: Excel summary }\n        \
             - { variable: transactions, type: text-input, label: Transactions CSV file path }\n        \
             - { variable: month, type: text-input, label: Month }",
            "",
        );

        let problem = file_paths_as_text(&draft).unwrap();

        assert!(problem.contains("`summary_path`, `transactions`"), "{problem}");
        assert!(!problem.contains("`month`"), "{problem}");
        assert!(problem.contains("type: file"), "{problem}");
        assert!(problem.contains("uploads/{{#start.<input>#}}"), "{problem}");
    }

    #[test]
    fn a_file_path_in_an_env_value_is_a_problem_too() {
        let env = "env:\n  - { name: REPORT_FOLDER, type: string, value: /home/me/reports }\n  \
                   - { name: CRM_API_KEY, type: secret }\n";
        let draft = report_draft("        - { variable: month, type: text-input, label: Month }", env);

        let problem = file_paths_as_text(&draft).unwrap();

        assert!(problem.contains("env value(s) `REPORT_FOLDER`"), "{problem}");
        assert!(!problem.contains("CRM_API_KEY"), "{problem}");
    }

    #[test]
    fn file_inputs_and_drafts_without_file_tools_pass() {
        let with_file_inputs = report_draft(
            "        - { variable: summary, type: file, required: true, label: Excel summary }\n        \
             - { variable: data, type: file-list, label: Transaction CSVs }",
            "",
        );
        assert_eq!(file_paths_as_text(&with_file_inputs), None);
        let without_tools = report_draft("        - { variable: page_path, type: text-input, label: Page path }", "")
            .replace("      tools: [files/*, documents/*]\n", "");
        assert_eq!(file_paths_as_text(&without_tools), None, "a path for an API is not a file here");
    }

    #[test]
    fn names_about_the_place_of_a_file() {
        for text in ["report_path", "Sales file path", "CSV_FILE", "Lokasi file", "Data folder"] {
            assert!(names_a_path(text), "{text}");
        }
        for text in ["month", "Report file name", "Profile", "brand"] {
            assert!(!names_a_path(text), "{text}");
        }
    }
}
