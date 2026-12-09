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
        if let Some(list) = node.get("variables").and_then(variables_written_as_map) {
            node["variables"] = Json::Array(list);
            renamed += 1;
        }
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

/// The start inputs written as a map (`month: text-input`, `sales: { type: file }`, or that map
/// as a JSON string) as the list graphrt reads; `None` for anything else. gpt-5.4-mini wrote
/// the map again after every repair request that said "invalid type: map".
fn variables_written_as_map(variables: &Json) -> Option<Vec<Json>> {
    let map: serde_json::Map<String, Json> = match variables {
        Json::Object(map) => map.clone(),
        Json::String(text) => serde_json::from_str(text).ok()?,
        _ => return None,
    };
    let list: Vec<Json> = map
        .into_iter()
        .map(|(name, spec)| {
            let mut variable = match spec {
                Json::Object(fields) => fields,
                Json::String(kind) => serde_json::Map::from_iter([("type".to_owned(), Json::String(kind))]),
                _ => serde_json::Map::new(),
            };
            variable.insert("variable".to_owned(), Json::String(name.clone()));
            variable.entry("type").or_insert_with(|| Json::String("text-input".to_owned()));
            variable.entry("required").or_insert(Json::Bool(true));
            variable.entry("label").or_insert_with(|| Json::String(name.replace('_', " ")));
            Json::Object(variable)
        })
        .collect();
    (!list.is_empty()).then_some(list)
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

/// The problem to send back when a `file` / `file-list` start input reaches a model step
/// that cannot open it, or no step at all; `None` otherwise (and for a document that cannot
/// be read: compiling reports that).
///
/// A file in a template is only its name, so an `agent` step without `files/*` tools (or an
/// `llm` step) given `{{#start.sales#}}` sees "sales.csv" and writes numbers of its own.
/// Plugin and other steps take a file value as it is and are left alone, as is a model step
/// that looks at pictures (`vision`).
#[cfg(test)]
pub(super) fn file_inputs_unread(flow_yaml: &str) -> Option<String> {
    file_inputs_unread_with(flow_yaml, false)
}

/// [`file_inputs_unread`]; `with_examples` says the person attached example files, so a report
/// draft is told how to read each kind of file instead of being sent to an `agent` step.
pub(super) fn file_inputs_unread_with(flow_yaml: &str, with_examples: bool) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let file_inputs: Vec<&str> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .filter(|variable| matches!(variable.get("type").and_then(Json::as_str), Some("file" | "file-list")))
        .filter_map(|variable| variable.get("variable").and_then(Json::as_str))
        .collect();
    let mut problems = Vec::new();
    for input in file_inputs {
        let readers: Vec<&Json> = nodes.iter().filter(|node| reads_start_input(node, input)).collect();
        if readers.is_empty() {
            problems.push(format!("no step reads the file input `{input}`"));
            continue;
        }
        for node in readers.into_iter().filter(|node| !can_open_files(node)) {
            let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
            problems.push(format!("step `{id}` gets the file input `{input}` but cannot open it"));
        }
    }
    if problems.is_empty() {
        return None;
    }
    if with_examples && super::report_job::report_pattern_available() {
        return Some(format!(
            "{}. Every attached file needs a step that reads it: a workbook is read with `excel-csv.read` \
             (`input: \"uploads/{{{{#start.<input>#}}}}\"`, a `sheet` of its structure, one step per sheet the \
             report needs; read at least one sheet; a summary tab of blocks with `excel-csv.extract_blocks`), a CSV, TSV or Parquet file is a table of `duckdb.query` \
             (`path: \"uploads/{{{{#start.<input>#}}}}\"`), and last month's deck is the `template` of \
             `pptx-template.fill`. Do not give a file to an `agent` or `llm` step",
            problems.join("; ")
        ));
    }
    // The data plugins are named only where this app's graphrt can run them.
    let data_steps = if super::report_job::report_pattern_available() {
        " For numbers a report is made from, read the file with a plugin step instead (`excel-csv.read`, \
         `duckdb.query` with `uploads/{{#start.<input>#}}` as its path) and give the model only the computed numbers"
    } else {
        ""
    };
    Some(format!(
        "{}. A file in a template is only its name: read each file in an `agent` step with `tools: [files/*]` \
         (it reads CSV, Excel, PDF, Word and PowerPoint) whose instruction says to read `uploads/{{{{#start.<input>#}}}}` \
         with the file tools, and pass that step's `text` on.{data_steps} That is for a file the agent must read. A \
         file or picture the job only sends on to someone is not read by any model step: give it to the sending \
         plugin's own file step after the approval (for example `whatsapp-web.send_file` with \
         `file: \"{{{{#sys.run_dir#}}}}/uploads/{{{{#start.<input>#}}}}\"`), and take the input out of the model steps",
        problems.join("; ")
    ))
}

/// Whether `node` reads start input `input` (`{{#start.input#}}` or a `[start, input]` selector).
fn reads_start_input(node: &Json, input: &str) -> bool {
    if node.get("type").and_then(Json::as_str) == Some("start") {
        return false;
    }
    let text = node.to_string();
    text.contains(&format!("{{{{#start.{input}#}}}}"))
        || text.contains(&format!("{{{{#start.{input}."))
        || text.contains(&format!("[\"start\",\"{input}\"]"))
}

/// Whether a step that reads a file input can open it.
fn can_open_files(node: &Json) -> bool {
    let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
    let looks_at_pictures = node.pointer("/vision/enabled").and_then(Json::as_bool).unwrap_or(false);
    match kind {
        "agent" => {
            looks_at_pictures
                || node.get("tools").and_then(Json::as_array).is_some_and(|tools| {
                    tools.iter().any(|tool| {
                        let name = tool.as_str().map(str::to_owned).unwrap_or_else(|| {
                            tool.get("provider").and_then(Json::as_str).unwrap_or_default().to_owned()
                        });
                        name.starts_with("files")
                    })
                })
        }
        "llm" => looks_at_pictures,
        // Plugin steps, `tool` steps, branches and the end node take the file value as it is.
        _ => true,
    }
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
    fn start_inputs_written_as_a_map_become_the_list_graphrt_reads() {
        let draft = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        month: text-input\n        sales: { type: file-input, label: Sales }\n";
        let mended = name_file_input_types(draft.to_owned());
        assert_eq!(start_types(&mended), ["text-input", "file"]);
        assert!(mended.contains("variable: sales") && mended.contains("label: Sales"), "{mended}");
        let as_text = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables: '{\"month\":\"text-input\",\"deck\":\"file\"}'\n";
        assert_eq!(start_types(&name_file_input_types(as_text.to_owned())), ["text-input", "file"]);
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
    fn a_file_input_given_to_a_step_without_file_tools_is_a_problem() {
        let variables = "        - { variable: sales, type: file, required: true, label: Sales CSV }";
        let draft = report_draft(variables, "")
            .replace("      tools: [files/*, documents/*]\n", "")
            .replace("query: \"Make the report.\"", "query: \"{{#start.sales#}}\"");

        let problem = file_inputs_unread(&draft).unwrap();

        assert!(problem.contains("step `writer` gets the file input `sales`"), "{problem}");
        assert!(problem.contains("uploads/{{#start.<input>#}}"), "{problem}");
    }

    #[test]
    fn a_file_input_no_step_reads_is_a_problem() {
        let draft = report_draft("        - { variable: sales, type: file-list, label: Sales CSVs }", "");

        let problem = file_inputs_unread(&draft).unwrap();

        assert!(problem.contains("no step reads the file input `sales`"), "{problem}");
    }

    #[test]
    fn file_inputs_read_with_file_tools_or_vision_pass() {
        let variables = "        - { variable: sales, type: file, required: true, label: Sales CSV }";
        let with_tools = report_draft(variables, "")
            .replace("query: \"Make the report.\"", "query: \"Read uploads/{{#start.sales#}}\"");
        assert_eq!(file_inputs_unread(&with_tools), None);
        let with_vision =
            with_tools.replace("      tools: [files/*, documents/*]\n", "      vision: { enabled: true }\n");
        assert_eq!(file_inputs_unread(&with_vision), None);
        let without_file_inputs = report_draft("        - { variable: month, type: text-input, label: Month }", "");
        assert_eq!(file_inputs_unread(&without_file_inputs), None);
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
