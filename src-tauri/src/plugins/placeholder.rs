//! Placeholder node kinds for catalog plugins that are not installed.
//!
//! The agent builder may draft steps from any catalog plugin; the user is asked
//! to install it afterwards. To validate such drafts, `flow::draft_node_registry`
//! adds these placeholders next to the real node kinds. A placeholder checks the
//! step's config against the catalog's `config_schema` (when published) and
//! reports the references it reads, but it can never run: runs compile with
//! `flow::node_registry`, which has no placeholders, and `start_run` refuses an
//! agent whose plugins are missing before anything is recorded.

use std::sync::Arc;

use futures::future::BoxFuture;
use graphrt_core::catalog::{NodeCategory, NodeDescriptor, OutputDescriptor};
use graphrt_core::dsl::NodeDoc;
use graphrt_core::node::{ConfigError, NodeResult};
use graphrt_core::{Node, NodeContext, NodeError, Selector, ValueType};
use serde_json::{Map, Value as Json};

use super::models::{CatalogIndex, CatalogNode};

/// Error kind a placeholder reports if it is ever run.
const NOT_INSTALLED_ERROR: &str = "plugin_not_installed";

/// The graphrt descriptor of a catalog node (`{}` schema when none is published).
pub(crate) fn catalog_descriptor(node: &CatalogNode, plugin: &str) -> NodeDescriptor {
    let mut descriptor = NodeDescriptor::new(node.kind.clone(), node.title.clone(), NodeCategory::Other);
    descriptor.description = node.description.clone();
    if let Some(schema) = node.config_schema.as_ref().filter(|schema| schema.is_object()) {
        descriptor.config_schema = schema.clone();
    }
    descriptor.outputs =
        node.output_names().into_iter().map(|name| OutputDescriptor::new(name, ValueType::Any)).collect();
    descriptor.source = format!("plugin:{plugin}");
    descriptor
}

/// Registers a placeholder for every catalog node kind `registry` does not know yet
/// (installed plugins keep their real kinds).
pub(crate) fn register_placeholders(registry: &mut graphrt_core::Registry, catalog: &CatalogIndex) {
    // A plugin this app's graphrt cannot load is not a step a draft may use.
    for plugin in catalog.plugins.iter().filter(|plugin| super::runs_on_this_graphrt(plugin)) {
        for node in &plugin.nodes {
            if registry.contains(&node.kind) {
                continue;
            }
            let descriptor = catalog_descriptor(node, &plugin.name);
            let schema = descriptor.config_schema.clone();
            let plugin_name = plugin.name.clone();
            registry.register_described(descriptor, move |doc: &NodeDoc| build_placeholder(doc, &schema, &plugin_name));
        }
    }
}

fn build_placeholder(doc: &NodeDoc, schema: &Json, plugin: &str) -> Result<Arc<dyn Node>, ConfigError> {
    check_node_config(&doc.kind, schema, &doc.config).map_err(|message| ConfigError::new(doc, message))?;
    Ok(Arc::new(PlaceholderNode {
        plugin: plugin.to_owned(),
        selectors: graphrt_plugin::collect_selectors(&doc.config),
    }))
}

/// A catalog plugin step that is validated but never runs.
#[derive(Debug)]
struct PlaceholderNode {
    plugin: String,
    selectors: Vec<Selector>,
}

impl Node for PlaceholderNode {
    fn inputs(&self) -> Vec<Selector> {
        self.selectors.clone()
    }

    fn run(&self, _ctx: NodeContext) -> BoxFuture<'_, NodeResult> {
        Box::pin(async move {
            Err(NodeError::fatal(NOT_INSTALLED_ERROR, format!("the plugin `{}` is not installed", self.plugin)))
        })
    }
}

/// [`check_config`] for the step `kind`. A deck step's template map is an object in the agent's
/// document and a file only for the run (see `deck_map`), where the schema says text.
fn check_node_config(kind: &str, schema: &Json, config: &Map<String, Json>) -> Result<(), String> {
    if kind.starts_with("pptx-template.") && config.get("map").is_some_and(Json::is_object) {
        let mut config = config.clone();
        config.insert("map".to_owned(), Json::String("deck-maps/map.yaml".to_owned()));
        return check_config(schema, &config);
    }
    check_config(schema, config)
}

/// The catalog's config schema of plugin step `kind`, when the catalog lists it.
pub(crate) fn catalog_config_schema(kind: &str) -> Option<Json> {
    let catalog = super::active::current_catalog()?;
    catalog
        .plugins
        .iter()
        .flat_map(|plugin| plugin.nodes.iter())
        .find(|node| node.kind == kind)?
        .config_schema
        .as_ref()
        .filter(|schema| schema.is_object())
        .cloned()
}

/// The names of the outputs the catalog lists for plugin step `kind`; `None` when the catalog
/// does not list the step or says nothing about its outputs.
pub(crate) fn catalog_output_names(kind: &str) -> Option<Vec<String>> {
    let catalog = super::active::current_catalog()?;
    let node = catalog.plugins.iter().flat_map(|plugin| plugin.nodes.iter()).find(|node| node.kind == kind)?;
    let names: Vec<String> = node
        .outputs
        .as_ref()?
        .as_array()?
        .iter()
        .filter_map(|output| output.get("name").and_then(Json::as_str).map(str::to_owned))
        .collect();
    (!names.is_empty()).then_some(names)
}

/// Checks a step's config against the parts of a JSON Schema the builder's
/// drafts get wrong: required fields, unknown fields (`additionalProperties:
/// false`), literal value types and `enum` choices. Values written as
/// `{{#...#}}` references are only known at run time and are not type-checked.
///
/// # Errors
/// A message naming the first problem, meant for the model to fix.
pub(crate) fn check_config(schema: &Json, config: &Map<String, Json>) -> Result<(), String> {
    match all_config_problems(schema, config).into_iter().next() {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// Every problem [`check_config`] finds, in the order it would find them: a step with two wrong fields is told both at
/// once.
pub(crate) fn all_config_problems(schema: &Json, config: &Map<String, Json>) -> Vec<String> {
    let properties = schema.get("properties").and_then(Json::as_object);
    let mut problems = Vec::new();
    for field in schema.get("required").and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str) {
        if config.get(field).is_none_or(Json::is_null) {
            problems.push(format!("missing required config field `{field}`"));
        }
    }
    let closed = schema.get("additionalProperties") == Some(&Json::Bool(false));
    for (field, value) in config {
        let Some(property) = properties.and_then(|properties| properties.get(field)) else {
            if closed {
                problems.push(format!("unknown config field `{field}`"));
            }
            continue;
        };
        if is_reference(value) || value.is_null() {
            continue;
        }
        if let Err(problem) = check_value(field, property, value) {
            problems.push(problem);
        }
    }
    problems
}

/// The problems with a plugin step's config by the catalog's schema of `kind` (all of them, see [`all_config_problems`]);
/// empty when the config fits or the catalog does not list `kind`.
pub(crate) fn catalog_config_problems(kind: &str, config: &Map<String, Json>) -> Vec<String> {
    let Some(schema) = catalog_config_schema(kind) else { return Vec::new() };
    if kind.starts_with("pptx-template.") && config.get("map").is_some_and(Json::is_object) {
        let mut config = config.clone();
        config.insert("map".to_owned(), Json::String("deck-maps/map.yaml".to_owned()));
        return all_config_problems(&schema, &config);
    }
    all_config_problems(&schema, config)
}

/// The step's contract in one line, from the catalog: its fields (required ones first and marked `*`, with their type and
/// choices) and the outputs it gives: `fields: path* (string), rows* (array), sheet (string); outputs: data`. A message
/// about a wrong field carries it, so the model sees which fields the step has instead of guessing another name.
pub(crate) fn catalog_contract(kind: &str) -> Option<String> {
    let schema = catalog_config_schema(kind)?;
    let line = contract_of(&schema, catalog_output_names(kind).unwrap_or_default().as_slice());
    (!line.is_empty()).then_some(line)
}

/// How many fields a contract line lists: the steps of the catalog have 4 on average, and a few have more than 20.
const MAX_CONTRACT_FIELDS: usize = 12;

fn contract_of(schema: &Json, outputs: &[String]) -> String {
    let required: Vec<&str> =
        schema.get("required").and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str).collect();
    let mut fields: Vec<(&String, &Json)> = schema
        .get("properties")
        .and_then(Json::as_object)
        .map(|properties| properties.iter().collect())
        .unwrap_or_default();
    fields.sort_by_key(|(name, _)| !required.contains(&name.as_str()));
    let total = fields.len();
    let listed: Vec<String> = fields
        .into_iter()
        .take(MAX_CONTRACT_FIELDS)
        .map(|(name, property)| {
            let kind = match property.get("type") {
                Some(Json::String(kind)) => kind.clone(),
                Some(Json::Array(kinds)) => kinds.iter().filter_map(Json::as_str).collect::<Vec<_>>().join(" or "),
                _ => "any".to_owned(),
            };
            let choices = property
                .get("enum")
                .and_then(Json::as_array)
                .map(|choices| format!(": {}", choices.iter().filter_map(Json::as_str).collect::<Vec<_>>().join(" | ")))
                .unwrap_or_default();
            format!("{name}{} ({kind}{choices})", if required.contains(&name.as_str()) { "*" } else { "" })
        })
        .collect();
    if listed.is_empty() && outputs.is_empty() {
        return String::new();
    }
    let more = if total > listed.len() { format!(", and {} more", total - listed.len()) } else { String::new() };
    let mut line = format!("fields (* required): {}{more}", listed.join(", "));
    if !outputs.is_empty() {
        line.push_str(&format!("; outputs: {}", outputs.join(", ")));
    }
    line
}

fn check_value(field: &str, property: &Json, value: &Json) -> Result<(), String> {
    let allowed_types: Vec<&str> = match property.get("type") {
        Some(Json::String(type_name)) => vec![type_name.as_str()],
        Some(Json::Array(type_names)) => type_names.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    };
    if !allowed_types.is_empty() && !allowed_types.iter().any(|type_name| matches_type(type_name, value)) {
        return Err(format!("config field `{field}` must be of type {}", allowed_types.join(" or ")));
    }
    if let Some(choices) = property.get("enum").and_then(Json::as_array) {
        if !choices.contains(value) {
            let listed: Vec<String> = choices.iter().map(Json::to_string).collect();
            return Err(format!("config field `{field}` must be one of {}", listed.join(", ")));
        }
    }
    Ok(())
}

fn matches_type(type_name: &str, value: &Json) -> bool {
    match type_name {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        _ => true,
    }
}

/// A string holding a `{{#...#}}` reference (its value is only known at run time).
fn is_reference(value: &Json) -> bool {
    value.as_str().is_some_and(|text| text.contains("{{"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Json {
        serde_json::json!({
            "type": "object",
            "properties": {
                "to": { "type": "string" },
                "count": { "type": "integer" },
                "mode": { "type": "string", "enum": ["fast", "slow"] }
            },
            "required": ["to"],
            "additionalProperties": false
        })
    }

    fn config(value: Json) -> Map<String, Json> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn required_fields_types_enums_and_unknown_fields_are_checked() {
        assert!(check_config(&schema(), &config(serde_json::json!({ "to": "a", "count": 2, "mode": "fast" }))).is_ok());
        let missing = check_config(&schema(), &config(serde_json::json!({ "count": 2 }))).unwrap_err();
        assert!(missing.contains("`to`"), "{missing}");
        assert!(check_config(&schema(), &config(serde_json::json!({ "to": "a", "count": "two" }))).is_err());
        assert!(check_config(&schema(), &config(serde_json::json!({ "to": "a", "mode": "medium" }))).is_err());
        assert!(check_config(&schema(), &config(serde_json::json!({ "to": "a", "extra": 1 }))).is_err());
    }

    #[test]
    fn references_and_open_schemas_are_accepted() {
        let with_reference = config(serde_json::json!({ "to": "{{#start.phone#}}", "count": "{{#start.count#}}" }));
        assert!(check_config(&schema(), &with_reference).is_ok());
        let open = serde_json::json!({ "properties": { "to": { "type": "string" } } });
        assert!(check_config(&open, &config(serde_json::json!({ "anything": true }))).is_ok());
        assert!(check_config(&serde_json::json!({}), &Map::new()).is_ok());
    }
}
