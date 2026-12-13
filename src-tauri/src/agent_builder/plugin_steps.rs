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

/// `flow_yaml` with the slips the app can mend itself in plugin steps, so no repair round is
/// spent on them:
/// - a choice written in another number or case than the catalog's (`row_format: object`
///   for `objects`);
/// - a `duckdb.query` table column listed in both `hash_columns` and `drop_columns` (DuckDB
///   refuses that): hashing keeps it countable and unreadable, so it stays only there.
///
/// The document is returned as it is when nothing changes or it cannot be read.
pub(super) fn tidy(flow_yaml: String) -> String {
    let Ok(serde_json::Value::Object(mut document)) = serde_saphyr::from_str::<serde_json::Value>(&flow_yaml) else {
        return flow_yaml;
    };
    let Some(nodes) =
        document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(serde_json::Value::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut mended = 0;
    for node in nodes.iter_mut() {
        let Some(kind) = node.get("type").and_then(serde_json::Value::as_str).map(str::to_owned) else { continue };
        if !kind.contains('.') {
            continue;
        }
        let Some(fields) = node.as_object_mut() else { continue };
        if let Some(schema) = crate::plugins::catalog_config_schema(&kind) {
            mended += mend_choices(&schema, fields);
            mended += mend_field_names(&schema, fields);
        }
        if kind == "duckdb.query" {
            mended += keep_hashed_columns_once(fields);
        }
        if kind == "pptx-template.fill" {
            mended += report_unchanged_texts(&kind, fields);
        }
    }
    if mended == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&serde_json::Value::Object(document)) {
        Ok(yaml) => {
            log::info!("{mended} plugin field slip(s) were mended");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after mending plugin fields: {error}");
            flow_yaml
        }
    }
}

/// A deck fill that does not say whether to flag the texts it leaves as the template has them gets
/// `report_unchanged: true` when the catalog's plugin has the option (pptx-template 0.4.0): a deck
/// filled from last month's keeps every text nothing reaches, and the run said nothing about it.
fn report_unchanged_texts(kind: &str, fields: &mut serde_json::Map<String, serde_json::Value>) -> usize {
    if fields.contains_key("report_unchanged") {
        return 0;
    }
    let offered = crate::plugins::catalog_config_schema(kind)
        .is_some_and(|schema| schema.pointer("/properties/report_unchanged").is_some());
    if !offered {
        return 0;
    }
    fields.insert("report_unchanged".to_owned(), serde_json::Value::Bool(true));
    1
}

/// Replaces values that match one of a field's `enum` choices but for case or a plural `s`, and
/// removes an optional field whose value is none of its choices.
fn mend_choices(schema: &serde_json::Value, fields: &mut serde_json::Map<String, serde_json::Value>) -> usize {
    let Some(properties) = schema.get("properties").and_then(serde_json::Value::as_object) else { return 0 };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(serde_json::Value::as_array)
        .map(|names| names.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let mut unknown: Vec<String> = Vec::new();
    let mut mended = 0;
    for (field, value) in fields.iter_mut() {
        let Some(written) = value.as_str() else { continue };
        let Some(choices) = properties.get(field).and_then(|property| property.get("enum")).and_then(|e| e.as_array())
        else {
            continue;
        };
        if choices.iter().any(|choice| choice.as_str() == Some(written)) {
            continue;
        }
        let written_lower = written.trim().to_lowercase();
        let near: Vec<&str> = choices
            .iter()
            .filter_map(serde_json::Value::as_str)
            .filter(|choice| {
                let choice = choice.to_lowercase();
                choice == written_lower
                    || choice == format!("{written_lower}s")
                    || format!("{choice}s") == written_lower
            })
            .collect();
        if let [choice] = near.as_slice() {
            *value = serde_json::Value::String((*choice).to_owned());
            mended += 1;
        } else if !required.contains(&field.as_str()) {
            // A choice the plugin does not have (`if_exists: rename`) on an optional field: the
            // plugin's own default is what a step that asked for something else gets.
            unknown.push(field.clone());
        }
    }
    for field in unknown {
        fields.remove(&field);
        mended += 1;
    }
    mended
}

/// Removes from each table's `drop_columns` the columns its `hash_columns` already lists.
fn keep_hashed_columns_once(fields: &mut serde_json::Map<String, serde_json::Value>) -> usize {
    let Some(tables) = fields.get_mut("tables").and_then(serde_json::Value::as_object_mut) else { return 0 };
    let mut mended = 0;
    for spec in tables.values_mut() {
        let hashed: Vec<String> = spec
            .get("hash_columns")
            .and_then(serde_json::Value::as_array)
            .map(|names| names.iter().filter_map(serde_json::Value::as_str).map(str::to_lowercase).collect())
            .unwrap_or_default();
        let Some(dropped) = spec.get_mut("drop_columns").and_then(serde_json::Value::as_array_mut) else { continue };
        let before = dropped.len();
        dropped.retain(|name| !name.as_str().is_some_and(|name| hashed.contains(&name.to_lowercase())));
        mended += before - dropped.len();
    }
    mended
}

/// The problems of plugin step fields by the catalog's schemas, one message per step with all its problems and the step's
/// contract (its fields and outputs), so the model sees what the step has instead of guessing another name; empty when
/// there are none (or the document cannot be read: compiling reports that).
pub(super) fn config_problems(flow_yaml: &str) -> Vec<String> {
    // A deck map written in the document (an object, a list, a text that holds one) is a file at the run, and the deck
    // check judges it with the shape of a right one (`deck_map::map_problem`). The schema says `map` is a text: it said
    // "config field `map` must be of type string" to a model that wrote the map as a list, seven times in a row (round 30).
    let flow = crate::deck_map::with_placeholder_paths(flow_yaml);
    let Ok(workflow) = Workflow::parse(&flow) else { return Vec::new() };
    workflow
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind.contains('.'))
        .filter_map(|node| {
            let mut problems = crate::plugins::catalog_config_problems(&node.kind, &node.config);
            // The schema lists `sql`, `file` and `queries` as optional; the plugin needs one.
            let has_sql = ["sql", "file", "queries"].iter().any(|field| node.config.contains_key(*field));
            if node.kind == "duckdb.query" && !has_sql {
                problems.push("give the SQL as `sql`, a `.sql` file as `file`, or named `queries`".to_owned());
            }
            if problems.is_empty() {
                return None;
            }
            let contract = crate::plugins::catalog_contract(&node.kind)
                .map(|contract| format!(". `{}` has {contract}", node.kind))
                .unwrap_or_default();
            Some(format!("step `{}` (`{}`): {}{contract}", node.id, node.kind, problems.join("; ")))
        })
        .collect()
}

/// `flow_yaml` with the fields of plugin steps that the catalog's schemas refuse filled in with a value of the right type
/// (a required field the step lacks, a value of another type, a choice the field does not have): a document that cannot
/// compile for that reason only is compiled in this form, so the checks that read the compiled document still run and the
/// model gets their findings in the same message. Never the document the agent keeps. `None` when nothing is changed.
pub(super) fn with_required_fields_filled(flow_yaml: &str) -> Option<String> {
    let Ok(serde_json::Value::Object(mut document)) = serde_saphyr::from_str::<serde_json::Value>(flow_yaml) else {
        return None;
    };
    let nodes = document.get_mut("graph")?.get_mut("nodes")?.as_array_mut()?;
    let mut changed = 0;
    for node in nodes.iter_mut() {
        let Some(kind) = node.get("type").and_then(serde_json::Value::as_str).map(str::to_owned) else { continue };
        if !kind.contains('.') {
            continue;
        }
        let (Some(schema), Some(fields)) = (crate::plugins::catalog_config_schema(&kind), node.as_object_mut()) else {
            continue;
        };
        let required: Vec<&str> = schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .map(|names| names.iter().filter_map(serde_json::Value::as_str).collect())
            .unwrap_or_default();
        let properties = schema.get("properties").and_then(serde_json::Value::as_object);
        for name in required {
            if fields.get(name).is_none_or(serde_json::Value::is_null) {
                let property = properties.and_then(|properties| properties.get(name));
                fields.insert(name.to_owned(), value_for(property));
                changed += 1;
            }
        }
        for (name, property) in properties.into_iter().flatten() {
            let Some(value) = fields.get(name) else { continue };
            if value.is_null() || value.as_str().is_some_and(|text| text.contains("{{")) {
                continue;
            }
            let type_names: Vec<&str> = match property.get("type") {
                Some(serde_json::Value::String(name)) => vec![name.as_str()],
                Some(serde_json::Value::Array(names)) => names.iter().filter_map(serde_json::Value::as_str).collect(),
                _ => Vec::new(),
            };
            let wrong_type = !type_names.is_empty() && !type_names.iter().any(|name| is_of_type(name, value));
            let wrong_choice = property
                .get("enum")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|choices| !choices.contains(value));
            if wrong_type || wrong_choice {
                fields.insert(name.clone(), value_for(Some(property)));
                changed += 1;
            }
        }
    }
    if changed == 0 {
        return None;
    }
    serde_saphyr::to_string(&serde_json::Value::Object(document)).ok()
}

fn is_of_type(name: &str, value: &serde_json::Value) -> bool {
    match name {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    }
}

/// A value that fits `property`: its first choice, else the empty value of its type.
fn value_for(property: Option<&serde_json::Value>) -> serde_json::Value {
    let Some(property) = property else { return serde_json::Value::String("placeholder".to_owned()) };
    if let Some(choice) = property.get("enum").and_then(serde_json::Value::as_array).and_then(|choices| choices.first())
    {
        return choice.clone();
    }
    let type_name = match property.get("type") {
        Some(serde_json::Value::String(name)) => name.as_str(),
        Some(serde_json::Value::Array(names)) => names.iter().find_map(serde_json::Value::as_str).unwrap_or("string"),
        _ => "string",
    };
    match type_name {
        "array" => serde_json::json!([]),
        "object" => serde_json::json!({}),
        "number" | "integer" => serde_json::json!(0),
        "boolean" => serde_json::json!(false),
        _ => serde_json::Value::String("placeholder".to_owned()),
    }
}

#[derive(Debug, serde::Deserialize)]
struct FieldAliases {
    groups: Vec<Vec<String>>,
}

fn field_aliases() -> &'static FieldAliases {
    static PARSED: std::sync::OnceLock<FieldAliases> = std::sync::OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<FieldAliases>(include_str!("plugin_field_aliases.yaml")).unwrap_or_else(|error| {
            log::error!("plugin_field_aliases.yaml is not valid: {error}");
            FieldAliases { groups: Vec::new() }
        })
    })
}

/// A required field the step lacks, written under another name of the same thing (`query` for `sql`): the value moves to
/// the field's own name. Only when the schema has no field by the written name, the field is the only required one the
/// step lacks, the other name is in its group (`plugin_field_aliases.yaml`), and the value has the field's type.
fn mend_field_names(schema: &serde_json::Value, fields: &mut serde_json::Map<String, serde_json::Value>) -> usize {
    let properties = schema.get("properties").and_then(serde_json::Value::as_object);
    let required: Vec<&str> = schema
        .get("required")
        .and_then(serde_json::Value::as_array)
        .map(|names| names.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let missing: Vec<&str> =
        required.iter().copied().filter(|name| fields.get(*name).is_none_or(|v| v.is_null())).collect();
    let [lacking] = missing.as_slice() else { return 0 };
    let Some(group) = field_aliases().groups.iter().find(|group| group.iter().any(|name| name == lacking)) else {
        return 0;
    };
    let own_type =
        properties.and_then(|properties| properties.get(*lacking)).and_then(|p| p.get("type")).and_then(|t| t.as_str());
    let written: Vec<String> = group
        .iter()
        .filter(|name| name.as_str() != *lacking && fields.contains_key(name.as_str()))
        .filter(|name| properties.is_none_or(|properties| !properties.contains_key(name.as_str())))
        .filter(|name| {
            let value = &fields[name.as_str()];
            match own_type {
                Some("string") => value.is_string(),
                Some("array") => value.is_array(),
                Some("object") => value.is_object(),
                Some("number" | "integer") => value.is_number(),
                Some("boolean") => value.is_boolean(),
                _ => true,
            }
        })
        .cloned()
        .collect();
    let [other] = written.as_slice() else { return 0 };
    let Some(value) = fields.remove(other) else { return 0 };
    log::info!("a plugin step wrote `{other}` for its field `{lacking}`: moved");
    fields.insert((*lacking).to_owned(), value);
    1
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

/// The problem to send back when a local-file plugin step names a file in `uploads/` by its
/// own name (`uploads/sales-2026-10.xlsx`, `uploads/`): only a picked file is kept there,
/// under the name the person's file has that month, so the path must read the input
/// (`uploads/{{#start.sales#}}`); `None` otherwise.
pub(super) fn literal_upload_paths(flow_yaml: &str) -> Option<String> {
    let workflow = Workflow::parse(flow_yaml).ok()?;
    let mut problems = Vec::new();
    for node in &workflow.graph.nodes {
        let plugin = node.kind.split_once('.').map(|(plugin, _)| plugin).unwrap_or_default();
        if !LOCAL_FILE_PLUGINS.contains(&plugin) {
            continue;
        }
        let config = serde_json::Value::Object(node.config.clone());
        let mut texts = Vec::new();
        strings_in(&config, &mut texts);
        let literal = texts.iter().find(|text| {
            text.trim().strip_prefix("uploads/").is_some_and(|rest| !rest.trim_start().starts_with("{{#"))
        });
        if let Some(path) = literal {
            problems.push(format!("step `{}` reads `{}`", node.id, path.trim()));
        }
    }
    if problems.is_empty() {
        return None;
    }
    Some(format!(
        "{}: a file in `uploads/` exists only when the person picks it for a `file` start input, and it keeps the \
         name of the file they pick each run, so read it as `uploads/{{{{#start.<input>#}}}}` with one `file` input \
         per file",
        problems.join("; ")
    ))
}

/// The problem to send back when a `ui-render` step holds a variable inside a nested object
/// (`items: [{ label: ..., value: "{{#q.data.x#}}" }]`); `None` otherwise.
///
/// A retest saw such a tile step compile, pass every check and stop the run at once: before a
/// plugin step runs, the engine adds `<key>_raw` (the template as written) next to every text
/// that holds a variable, and `ui-render` refuses a field it does not know inside a tile, a
/// card element or a series (`unknown field value_raw`). Only the top level of a step is
/// picked by name, so there the extra field is harmless, and a text that is exactly one
/// variable at the top (`items: "{{#tiles.data.rows#}}"`) arrives as the value it holds.
/// A value in a tile must also be a number or text of at most 60 characters, which a
/// true/false or a list is not.
pub(super) fn nested_templates_problem(flow_yaml: &str) -> Option<String> {
    let workflow = Workflow::parse(flow_yaml).ok()?;
    let mut problems = Vec::new();
    for node in workflow.graph.nodes.iter().filter(|node| node.kind.starts_with("ui-render.")) {
        let mut places = Vec::new();
        for (field, value) in &node.config {
            if !value.is_string() {
                templates_in_objects(value, field, &mut places);
            }
        }
        if let Some(place) = places.first() {
            problems.push(format!("step `{}` (`{}`) has a variable in `{place}`", node.id, node.kind));
        }
    }
    if problems.is_empty() {
        return None;
    }
    Some(format!(
        "{}: before a plugin step runs the engine adds a `<field>_raw` field next to every text with a variable,          and `ui-render` refuses the unknown field inside a tile, a card or a series (`unknown field value_raw`).          Give the whole list from one place instead: a `duckdb.query` that returns one row per tile with `label`          and `value` columns (or a `code` step that builds the list), and write the field as one variable,          `items: \"{{{{#tiles.data.results.tiles.rows#}}}}\"`. A tile `value` is a number or text of at most 60 \
         characters, so turn a true/false or a list into text there",
        problems.join("; ")
    ))
}

/// The paths of the texts with a variable that sit inside an object below `path`.
fn templates_in_objects(value: &serde_json::Value, path: &str, found: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(fields) => {
            for (field, inner) in fields {
                let inner_path = format!("{path}.{field}");
                match inner {
                    serde_json::Value::String(text) if text.contains("{{#") => found.push(inner_path),
                    other => templates_in_objects(other, &inner_path, found),
                }
            }
        }
        serde_json::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                templates_in_objects(item, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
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
    fn a_file_named_in_uploads_without_the_input_is_a_problem() {
        let literal =
            draft("    - id: numbers\n      type: excel-csv.read\n      input: uploads/monthly-segment-campaign.xlsx");
        let empty = draft("    - id: numbers\n      type: excel-csv.read\n      input: uploads/");
        let read_from_input =
            draft("    - id: numbers\n      type: excel-csv.read\n      input: \"uploads/{{#start.sales#}}\"");

        let problem = literal_upload_paths(&literal).unwrap();

        assert!(problem.contains("`uploads/monthly-segment-campaign.xlsx`"), "{problem}");
        assert!(problem.contains("uploads/{{#start.<input>#}}"), "{problem}");
        assert!(literal_upload_paths(&empty).is_some());
        assert_eq!(literal_upload_paths(&read_from_input), None);
        let other_plugin = draft("    - id: numbers\n      type: email.send_email\n      attachment: uploads/x.pdf");
        assert_eq!(literal_upload_paths(&other_plugin), None);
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
    fn a_column_both_hashed_and_dropped_stays_hashed_only() {
        let both = sql_draft(
            "{ path: \"uploads/{{#start.sales#}}\", hash_columns: [customer_email, order_id], drop_columns: [Customer_Email, telephone] }",
        );

        let tidied = tidy(both);

        assert_eq!(personal_columns_problem(&tidied, &[]), None, "{tidied}");
        assert!(tidied.contains("telephone"), "{tidied}");
        assert_eq!(tidied.matches("customer_email").count() + tidied.matches("Customer_Email").count(), 1, "{tidied}");
    }

    #[tokio::test]
    async fn a_deck_fill_reports_the_texts_it_leaves_when_the_catalog_has_the_option() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        let fill = "graph:\n  nodes:\n    - id: fill\n      type: pptx-template.fill\n      template: uploads/a.pptx\n";

        let tidied = tidy(fill.to_owned());
        let kept = tidy(format!("{fill}      report_unchanged: false\n"));
        crate::plugins::active::publish_catalog(None);
        let without_catalog = tidy(fill.to_owned());

        assert!(tidied.contains("report_unchanged: true"), "{tidied}");
        assert!(kept.contains("report_unchanged: false") && !kept.contains("report_unchanged: true"), "{kept}");
        assert!(!without_catalog.contains("report_unchanged"), "{without_catalog}");
    }

    #[tokio::test]
    async fn a_choice_in_another_number_is_mended_by_the_catalog() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        let singular = draft(
            "    - id: numbers\n      type: excel-csv.read\n      input: \"uploads/{{#start.sales#}}\"\n      \
             row_format: Object",
        );
        let unknown = draft(
            "    - id: numbers\n      type: excel-csv.read\n      input: \"uploads/{{#start.sales#}}\"\n      \
             row_format: dict",
        );

        let mended = tidy(singular);
        let left = tidy(unknown.clone());
        let problems = config_problems(&mended);
        crate::plugins::active::publish_catalog(None);

        assert!(mended.contains("row_format: objects"), "{mended}");
        assert!(problems.is_empty(), "{problems:?}");
        assert!(
            !left.contains("row_format"),
            "an optional choice that does not exist gives way to the default: {left}"
        );
        let required = draft("    - id: numbers\n      type: excel-csv.read\n      input: \"uploads/{{#start.sales#}}\"\n      sheet: Segments");
        assert_eq!(tidy(required.clone()), required);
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

    #[test]
    fn a_variable_inside_a_tile_is_a_problem_and_a_whole_list_is_not() {
        let nested = draft(
            "    - id: numbers\n      type: ui-render.show_stats\n      heading: \"Report {{#start.month#}}\"\n      items:\n        - { label: Orders, value: \"{{#start.month#}}\" }",
        );
        let whole = draft(
            "    - id: numbers\n      type: ui-render.show_stats\n      heading: \"Report {{#start.month#}}\"\n      items: \"{{#start.month#}}\"",
        );
        let fixed = draft(
            "    - id: numbers\n      type: ui-render.show_stats\n      items:\n        - { label: Orders, value: 12 }",
        );
        let other = draft(
            "    - id: numbers\n      type: email.send_email\n      headers:\n        - { name: a, value: \"{{#start.month#}}\" }",
        );

        let problem = nested_templates_problem(&nested).unwrap();

        assert!(problem.contains("`numbers` (`ui-render.show_stats`)"), "{problem}");
        assert!(problem.contains("items[0].value"), "{problem}");
        assert!(problem.contains("value_raw"), "{problem}");
        assert_eq!(nested_templates_problem(&whole), None, "a top-level variable and a whole list are fine");
        assert_eq!(nested_templates_problem(&fixed), None);
        assert_eq!(nested_templates_problem(&other), None, "only ui-render refuses the extra field");
    }

    #[tokio::test]
    async fn a_template_map_written_as_an_object_is_not_a_wrong_type() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        let object = draft(
            "    - id: numbers\n      type: pptx-template.fill\n      template: \"uploads/{{#start.sales#}}\"\n      map: { version: 1, slides: [] }",
        );
        let number = object.replace("{ version: 1, slides: [] }", "7");

        let problems = config_problems(&object);
        let wrong = config_problems(&number);
        crate::plugins::active::publish_catalog(None);

        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(wrong.len(), 1, "a map that is neither a path nor an object is still refused: {wrong:?}");
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;

    fn flow(step: &str) -> String {
        format!("version: \"1\"\nname: t\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n{step}  edges: []\n")
    }

    /// Item 378's uc09: three rounds on "missing required config field `rows`", the model writing `sheets` each time. The
    /// message now names the step's fields and outputs, and says every problem of the step at once.
    #[tokio::test]
    async fn a_step_with_a_field_it_does_not_have_is_told_the_fields_it_has() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        let problems =
            config_problems(&flow("    - id: out\n      type: excel-csv.write\n      format: pdf\n      sheets: {}\n"));
        crate::plugins::active::publish_catalog(None);

        let [problem] = problems.as_slice() else { panic!("one message for the step: {problems:?}") };
        assert!(
            problem.starts_with("step `out` (`excel-csv.write`): missing required config field `rows`"),
            "{problem}"
        );
        assert!(problem.contains("config field `format` must be one of"), "{problem}");
        assert!(
            problem.contains("`excel-csv.write` has fields (* required): rows* (array), columns (array)"),
            "{problem}"
        );
        assert!(
            problem.contains("format (string: csv | xlsx)") && problem.ends_with("outputs: data, next_cursor"),
            "{problem}"
        );
    }

    /// Item 378's uc09 and uc10 (`query` for `sql`, `endpoint` for `path`): the value goes under the field's own name, once,
    /// and only when it is the one field the step lacks and the other name is one of its group.
    #[tokio::test]
    async fn a_value_written_under_another_name_of_the_required_field_moves_to_it() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        let step = |field: &str, value: &str| {
            format!("    - id: read\n      type: local-files.read_file\n      {field}: {value}\n")
        };
        let moved = tidy(flow(&step("endpoint", "uploads/a.txt")));
        let two_names = tidy(flow(&format!("{}      route: uploads/b.txt\n", step("endpoint", "uploads/a.txt"))));
        let wrong_type = tidy(flow(&step("endpoint", "[uploads/a.txt]")));
        let other_meaning = tidy(flow(&step("content", "text")));
        crate::plugins::active::publish_catalog(None);

        assert!(moved.contains("path: uploads/a.txt") && !moved.contains("endpoint"), "{moved}");
        assert!(
            two_names.contains("endpoint") && two_names.contains("route") && !two_names.contains("path:"),
            "{two_names}"
        );
        assert!(wrong_type.contains("endpoint") && !wrong_type.contains("path:"), "{wrong_type}");
        assert!(other_meaning.contains("content: text") && !other_meaning.contains("path:"), "{other_meaning}");
        assert!(config_problems(&moved).is_empty());
    }
}

#[cfg(test)]
mod map_tests {
    use super::*;

    /// Round 30's p1: seven repair rounds on "config field `map` must be of type string", the model writing the map as a
    /// list each time. The config check does not judge a map written in the document (the deck check does, with the shape
    /// of a right one).
    #[tokio::test]
    async fn a_deck_map_written_in_the_document_is_not_a_config_problem() {
        // The catalog is the process's: one test at a time holds it.
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        let flow = |map: &str| {
            format!(
                "version: \"1\"\nname: t\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - id: fill\n      type: pptx-template.fill\n      template: uploads/a.pptx\n      map: {map}\n  edges: []\n"
            )
        };
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
        for written in
            ["[{ find: { title: A }, boxes: { Month: x } }]", "{ version: 1, slides: [] }", "|\n        - find: x"]
        {
            assert!(config_problems(&flow(written)).is_empty(), "{written}: {:?}", config_problems(&flow(written)));
        }
        crate::plugins::active::publish_catalog(None);
    }
}
