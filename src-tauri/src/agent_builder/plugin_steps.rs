//! Checks of plugin steps a draft can get wrong before they run.
//!
//! A live eval of report jobs showed drafts that compiled and failed at their first plugin
//! step:
//! - a field the plugin does not have, or a value outside its choices
//!   (`row_format: dict` for `excel-csv.read`). Steps of plugins that are not installed are
//!   checked against the catalog when they compile; an installed plugin checks its own
//!   fields only when it runs, so [`config_problems`] checks those against the catalog too;
//! - a local-file plugin step given a picked file as `{{#start.sales#}}`. The app copies a
//!   picked file into the agent's folder as `uploads/<name>` and a file in a template is
//!   only its name, so the step must read `uploads/{{#start.sales#}}`
//!   ([`file_paths_without_uploads`]).

use graphrt_core::Workflow;

/// Plugins whose steps read and write files below the agent's folder.
const LOCAL_FILE_PLUGINS: &[&str] = &["duckdb", "excel-csv", "pptx-template", "local-files"];

/// The problems of plugin step fields by the catalog's schemas, one per step; empty when
/// there are none (or the document cannot be read: compiling reports that).
pub(super) fn config_problems(flow_yaml: &str) -> Vec<String> {
    let Ok(workflow) = Workflow::parse(flow_yaml) else { return Vec::new() };
    workflow
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind.contains('.'))
        .filter_map(|node| {
            let problem = crate::plugins::catalog_config_problem(&node.kind, &node.config).or_else(|| {
                // The schema lists `sql`, `file` and `queries` as optional; the plugin needs one.
                let has_sql = ["sql", "file", "queries"].iter().any(|field| node.config.contains_key(*field));
                (node.kind == "duckdb.query" && !has_sql)
                    .then(|| "give the SQL as `sql`, a `.sql` file as `file`, or named `queries`".to_owned())
            });
            problem.map(|problem| format!("step `{}` (`{}`): {problem}", node.id, node.kind))
        })
        .collect()
}

/// The problem to send back when a local-file plugin step reads a `file` / `file-list`
/// start input without the `uploads/` folder in front; `None` otherwise.
pub(super) fn file_paths_without_uploads(flow_yaml: &str) -> Option<String> {
    let workflow = Workflow::parse(flow_yaml).ok()?;
    let file_inputs: Vec<String> = workflow
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind == "start")
        .filter_map(|node| node.config.get("variables").and_then(serde_json::Value::as_array))
        .flatten()
        .filter(|variable| {
            matches!(variable.get("type").and_then(serde_json::Value::as_str), Some("file" | "file-list"))
        })
        .filter_map(|variable| variable.get("variable").and_then(serde_json::Value::as_str).map(str::to_owned))
        .collect();
    if file_inputs.is_empty() {
        return None;
    }
    let mut steps = Vec::new();
    for node in &workflow.graph.nodes {
        let plugin = node.kind.split_once('.').map(|(plugin, _)| plugin).unwrap_or_default();
        if !LOCAL_FILE_PLUGINS.contains(&plugin) {
            continue;
        }
        let config = serde_json::Value::Object(node.config.clone());
        let mut texts = Vec::new();
        strings_in(&config, &mut texts);
        let misses_folder = file_inputs.iter().any(|input| {
            let reference = format!("{{{{#start.{input}#}}}}");
            texts.iter().any(|text| text.contains(&reference) && !text.contains(&format!("uploads/{reference}")))
        });
        if misses_folder {
            steps.push(format!("`{}`", node.id));
        }
    }
    if steps.is_empty() {
        return None;
    }
    Some(format!(
        "step(s) {} read a picked file without its folder: the app keeps a picked file in the agent's folder as \
         `uploads/<name>` and `{{{{#start.<input>#}}}}` is only its name, so write the path as \
         `uploads/{{{{#start.<input>#}}}}`",
        steps.join(", ")
    ))
}

/// The problem to send back when a `duckdb.query` table hashes or drops a column twice
/// (DuckDB refuses a column in both lists) or, when the person attached example files, a
/// column none of those files has; `None` otherwise.
///
/// Models wrote the personal-data columns of a typical export (`customer_id`, `phone`)
/// instead of the attached file's own (`customer_email`, `telephone`), and the run stopped
/// at the first query.
pub(super) fn personal_columns_problem(flow_yaml: &str, columns: &[String]) -> Option<String> {
    let workflow = Workflow::parse(flow_yaml).ok()?;
    let known = |name: &str| columns.iter().any(|column| column.trim().eq_ignore_ascii_case(name.trim()));
    let mut problems = Vec::new();
    for node in workflow.graph.nodes.iter().filter(|node| node.kind == "duckdb.query") {
        let Some(tables) = node.config.get("tables").and_then(serde_json::Value::as_object) else { continue };
        for (table, spec) in tables {
            let listed = |field: &str| -> Vec<String> {
                spec.get(field)
                    .and_then(serde_json::Value::as_array)
                    .map(|names| names.iter().filter_map(serde_json::Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default()
            };
            let (hashed, dropped) = (listed("hash_columns"), listed("drop_columns"));
            for name in hashed.iter().filter(|name| dropped.iter().any(|other| other.eq_ignore_ascii_case(name))) {
                problems
                    .push(format!("step `{}` table `{table}` both hashes and drops `{name}`: list it once", node.id));
            }
            if columns.is_empty() {
                continue;
            }
            for name in hashed.iter().chain(&dropped).filter(|name| !known(name)) {
                problems.push(format!(
                    "step `{}` table `{table}` hashes or drops `{name}`, which no attached file has",
                    node.id
                ));
            }
        }
    }
    if problems.is_empty() {
        return None;
    }
    let personal: Vec<String> = columns
        .iter()
        .filter(|column| super::file_structure::is_personal_column(column))
        .map(|column| format!("`{column}`"))
        .collect();
    let hint = if personal.is_empty() {
        String::from("use only column names of the attached files")
    } else {
        format!("the attached files' personal-data columns are {}", personal.join(", "))
    };
    Some(format!("{}; {hint}", problems.join("; ")))
}

/// Every string inside `value`, depth first.
fn strings_in<'a>(value: &'a serde_json::Value, found: &mut Vec<&'a str>) {
    match value {
        serde_json::Value::String(text) => found.push(text),
        serde_json::Value::Array(items) => items.iter().for_each(|item| strings_in(item, found)),
        serde_json::Value::Object(fields) => fields.values().for_each(|item| strings_in(item, found)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(step: &str) -> String {
        format!(
            r#"version: "1"
name: store-report
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: sales, type: file, required: true, label: Sales CSV }}
        - {{ variable: month, type: text-input, label: Month }}
{step}
    - id: end
      type: end
      outputs: []
  edges:
    - {{ source: start, target: numbers }}
    - {{ source: numbers, target: end }}
"#
        )
    }

    #[test]
    fn a_local_file_step_reading_a_picked_file_without_uploads_is_a_problem() {
        let without = draft(
            "    - id: numbers\n      type: duckdb.query\n      tables: { sales: \"{{#start.sales#}}\" }\n      \
             sql: SELECT 1",
        );

        let problem = file_paths_without_uploads(&without).unwrap();

        assert!(problem.contains("`numbers`"), "{problem}");
        assert!(problem.contains("uploads/{{#start.<input>#}}"), "{problem}");
    }

    #[test]
    fn uploads_paths_text_inputs_and_other_plugins_pass() {
        let with_folder = draft(
            "    - id: numbers\n      type: duckdb.query\n      tables: { sales: { path: \"uploads/{{#start.sales#}}\" } }\n      \
             params: { month: \"{{#start.month#}}\" }\n      sql: SELECT 1",
        );
        assert_eq!(file_paths_without_uploads(&with_folder), None);
        let other_plugin =
            draft("    - id: numbers\n      type: email.send_email\n      attachment: \"{{#start.sales#}}\"");
        assert_eq!(file_paths_without_uploads(&other_plugin), None, "only local-file plugins read the folder");
        assert_eq!(file_paths_without_uploads("not: [yaml"), None);
    }

    #[tokio::test]
    async fn a_field_outside_the_catalog_schema_is_a_problem_for_installed_plugins_too() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        let invented = draft(
            "    - id: numbers\n      type: excel-csv.read\n      input: \"uploads/{{#start.sales#}}\"\n      \
             row_format: dict",
        );
        let fine = draft(
            "    - id: numbers\n      type: excel-csv.read\n      input: \"uploads/{{#start.sales#}}\"\n      \
             row_format: objects",
        );

        let problems = config_problems(&invented);
        let fine_problems = config_problems(&fine);
        crate::plugins::active::publish_catalog(None);

        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with("step `numbers` (`excel-csv.read`): "), "{problems:?}");
        assert!(problems[0].contains("row_format"), "{problems:?}");
        assert!(fine_problems.is_empty(), "{fine_problems:?}");
    }

    fn sql_draft(table: &str) -> String {
        draft(&format!(
            "    - id: numbers\n      type: duckdb.query\n      tables:\n        sales: {table}\n      sql: SELECT 1"
        ))
    }

    fn columns(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_hashed_column_no_attached_file_has_is_a_problem_that_names_the_real_ones() {
        let attached = columns(&["order_id", "customer_email", "telephone", "Net Sales"]);
        let invented = sql_draft(
            "{ path: \"uploads/{{#start.sales#}}\", hash_columns: [customer_email, phone], drop_columns: [address] }",
        );

        let problem = personal_columns_problem(&invented, &attached).unwrap();

        assert!(problem.contains("hashes or drops `phone`"), "{problem}");
        assert!(problem.contains("hashes or drops `address`"), "{problem}");
        assert!(!problem.contains("`customer_email`, which"), "{problem}");
        assert!(problem.contains("`order_id`, `customer_email`, `telephone`"), "{problem}");
    }

    #[test]
    fn a_column_both_hashed_and_dropped_is_a_problem_without_files_too() {
        let both = sql_draft("{ path: \"uploads/{{#start.sales#}}\", hash_columns: [email], drop_columns: [Email] }");

        let problem = personal_columns_problem(&both, &[]).unwrap();

        assert!(problem.contains("both hashes and drops `email`"), "{problem}");
    }

    #[test]
    fn known_columns_and_drafts_without_files_pass() {
        let attached = columns(&["customer_email", "telephone"]);
        let fine = sql_draft(
            "{ path: \"uploads/{{#start.sales#}}\", hash_columns: [Customer_Email], drop_columns: [telephone] }",
        );
        assert_eq!(personal_columns_problem(&fine, &attached), None);
        let guessed = sql_draft("{ path: \"uploads/{{#start.sales#}}\", hash_columns: [phone] }");
        assert_eq!(personal_columns_problem(&guessed, &[]), None, "without files the columns are unknown");
        assert_eq!(personal_columns_problem("not: [yaml", &attached), None);
    }

    #[test]
    fn a_sql_step_without_sql_is_a_problem() {
        let without = draft(
            "    - id: numbers\n      type: duckdb.query\n      tables: { sales: \"uploads/{{#start.sales#}}\" }",
        );

        let problems = config_problems(&without);

        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("give the SQL"), "{problems:?}");
    }

    #[test]
    fn steps_of_plugins_the_catalog_does_not_list_have_no_config_problems() {
        let unknown = draft("    - id: numbers\n      type: nowhere.query\n      whatever: 1");
        assert!(config_problems(&unknown).is_empty());
        assert!(config_problems("not: [yaml").is_empty());
    }
}
