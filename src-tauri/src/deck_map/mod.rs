//! Template maps of `pptx-template` steps, from the agent's document to a file for a run.
//!
//! The plugin reads a template map (the file that says which slide, box and table row each value
//! goes to in a deck with no `{{marks}}`) from a file below its input folder, which for an agent
//! made in the app is the agent's folder. The builder keeps the map in the agent's document as an
//! object under the step's `map`, so it is versioned, shown and undone with the rest. When a run
//! starts, [`materialize`] writes each such map to `deck-maps/<step>.yaml` in the agent's folder and
//! gives the step that path. A `map` that is a text (a path the person made) is left as it is.

use std::path::Path;

use serde_json::Value as Json;

use crate::error::{AppError, AppResult};

/// Folder of the agent's folder that holds the maps written for runs.
pub const MAPS_DIR: &str = "deck-maps";

/// The step kinds that take a `map`.
const KINDS: &[&str] = &["pptx-template.fill", "pptx-template.read"];

/// The template map a deck step's `map` holds, when it holds one and not a path: the object itself, a list (a wrong
/// map, which the builder sends back with the shape of a right one), or a text that is such a structure: several
/// lines of YAML (a model writes `map: |` with the map in it), or one line of JSON (`map: '{"version":1,...}'`, round
/// 27). The plugin would read such a text as the path of a file and fail with "No file at ...", which is what the runs
/// of rounds 20 and 27 did. A path never has a line break and never starts with `{` or `[`.
pub fn inline_map(value: &Json) -> Option<Json> {
    match value {
        Json::Object(_) | Json::Array(_) => Some(value.clone()),
        Json::String(text) if text.contains('\n') || text.trim_start().starts_with(['{', '[']) => {
            // Such a text is never a path: it is the map, right or wrong (a wrong one is sent back by the builder,
            // which checks its shape).
            let parsed = serde_saphyr::from_str::<Json>(text).ok()?;
            (parsed.is_object() || parsed.is_array()).then_some(parsed)
        }
        _ => None,
    }
}

/// `flow_yaml` with each inline map of a deck step as an object (a text that holds one is read), so the map is
/// checked against the deck and kept in the document as the guide says. Returned as it is when no step has a text map.
pub fn maps_as_objects(flow_yaml: &str) -> String {
    if !flow_yaml.contains("pptx-template") {
        return flow_yaml.to_owned();
    }
    let Ok(mut document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return flow_yaml.to_owned() };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else {
        return flow_yaml.to_owned();
    };
    let mut changed = 0;
    for node in nodes.iter_mut() {
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
        if !KINDS.contains(&kind) || !node.get("map").is_some_and(Json::is_string) {
            continue;
        }
        if let Some(map) = node.get("map").and_then(inline_map) {
            node["map"] = map;
            changed += 1;
        }
    }
    if changed == 0 {
        return flow_yaml.to_owned();
    }
    serde_saphyr::to_string(&document).unwrap_or_else(|_| flow_yaml.to_owned())
}

/// `flow_yaml` with each inline map of a deck step replaced by the path it will have in a run, for compiling: the
/// plugin's schema says `map` is text, and a document is checked before there is a run to write the file for.
pub fn with_placeholder_paths(flow_yaml: &str) -> std::borrow::Cow<'_, str> {
    if !flow_yaml.contains("pptx-template") {
        return std::borrow::Cow::Borrowed(flow_yaml);
    }
    let Ok(mut document) = serde_saphyr::from_str::<Json>(flow_yaml) else {
        return std::borrow::Cow::Borrowed(flow_yaml);
    };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else {
        return std::borrow::Cow::Borrowed(flow_yaml);
    };
    let mut changed = false;
    for node in nodes.iter_mut() {
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
        if KINDS.contains(&kind) && node.get("map").and_then(inline_map).is_some() {
            node["map"] = Json::String(format!("{MAPS_DIR}/map.yaml"));
            changed = true;
        }
    }
    match changed.then(|| serde_saphyr::to_string(&document).ok()).flatten() {
        Some(text) => std::borrow::Cow::Owned(text),
        None => std::borrow::Cow::Borrowed(flow_yaml),
    }
}

/// `flow_yaml` with each map object of a deck step written to a file below `folder` and replaced
/// by its path. The document is returned as it is when no step has one.
///
/// # Errors
/// `Internal` when a map cannot be written, `InvalidInput` when the document cannot be read.
pub fn materialize(flow_yaml: &str, folder: &Path) -> AppResult<String> {
    with_map_files(flow_yaml, Some(folder))
}

/// `flow_yaml` with each map object of a deck step replaced by the path [`materialize`] gives it,
/// without writing anything: the test of a cheaper model plays the deck step from the recording of
/// a run that had that path.
pub fn with_run_paths(flow_yaml: &str) -> String {
    with_map_files(flow_yaml, None).unwrap_or_else(|_| flow_yaml.to_owned())
}

/// [`materialize`], writing the maps below `folder` when one is given.
fn with_map_files(flow_yaml: &str, folder: Option<&Path>) -> AppResult<String> {
    if !flow_yaml.contains("pptx-template") {
        return Ok(flow_yaml.to_owned());
    }
    let Ok(mut document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Ok(flow_yaml.to_owned()) };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else {
        return Ok(flow_yaml.to_owned());
    };
    let mut written = 0;
    for node in nodes.iter_mut() {
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default().to_owned();
        let Some(map) = node.get("map").and_then(inline_map).filter(|_| KINDS.contains(&kind.as_str())) else {
            continue;
        };
        let id = node.get("id").and_then(Json::as_str).unwrap_or("deck").to_owned();
        let file_name = format!("{}.yaml", safe_name(&id));
        if let Some(folder) = folder {
            let text = serde_saphyr::to_string(&map).map_err(|error| {
                AppError::Internal(format!("could not write the template map of step {id}: {error}"))
            })?;
            std::fs::create_dir_all(folder.join(MAPS_DIR))
                .and_then(|()| std::fs::write(folder.join(MAPS_DIR).join(&file_name), text))
                .map_err(|error| {
                    AppError::Internal(format!("could not save the template map of step {id}: {error}"))
                })?;
        }
        // Forward slashes: the plugin reads the path against the input folder on every system.
        node["map"] = Json::String(format!("{MAPS_DIR}/{file_name}"));
        written += 1;
    }
    if written == 0 {
        return Ok(flow_yaml.to_owned());
    }
    serde_saphyr::to_string(&document)
        .map_err(|error| AppError::Internal(format!("could not write the document with its template maps: {error}")))
}

/// A step id as a file name: letters, digits, `-` and `_` only.
fn safe_name(id: &str) -> String {
    let name: String =
        id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if name.is_empty() {
        "deck".to_owned()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = "version: \"1\"\nname: deck\ngraph:\n  nodes:\n    - id: start\n      type: start\n    - id: fill deck\n      type: pptx-template.fill\n      template: uploads/last.pptx\n      map:\n        version: 1\n        slides:\n          - match: { index: 1 }\n            shapes:\n              - { find: { contains: September }, text: \"{{month}}\" }\n      values: { month: \"{{#start.month#}}\" }\n    - id: end\n      type: end\n      outputs: []\n  edges: []\n";

    #[test]
    fn the_test_of_a_cheaper_model_gets_the_same_map_path_and_no_file_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let run = materialize(FLOW, folder.path()).unwrap();
        std::fs::remove_dir_all(folder.path().join(MAPS_DIR)).unwrap();

        assert_eq!(with_run_paths(FLOW), run);
        assert!(!folder.path().join(MAPS_DIR).exists());
    }

    #[test]
    fn a_map_object_becomes_a_file_in_the_agent_folder_and_its_path() {
        let folder = tempfile::tempdir().unwrap();

        let run = materialize(FLOW, folder.path()).unwrap();

        assert!(run.contains("map: deck-maps/fill_deck.yaml"), "{run}");
        let written = std::fs::read_to_string(folder.path().join("deck-maps").join("fill_deck.yaml")).unwrap();
        assert!(written.contains("contains: September") && written.contains("{{month}}"), "{written}");
        // Running the result again changes nothing: the map is a path now.
        assert_eq!(materialize(&run, folder.path()).unwrap(), run);
    }

    #[test]
    fn a_map_that_is_a_path_and_a_document_without_a_deck_step_are_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let by_path =
            "graph:\n  nodes:\n    - id: fill\n      type: pptx-template.fill\n      map: templates/mine.yaml\n";
        let other = "graph:\n  nodes:\n    - id: a\n      type: start\n";

        assert_eq!(materialize(by_path, folder.path()).unwrap(), by_path);
        assert_eq!(materialize(other, folder.path()).unwrap(), other);
        assert_eq!(materialize("not: [yaml", folder.path()).unwrap(), "not: [yaml");
        assert!(!folder.path().join("deck-maps").exists());
    }

    #[test]
    fn a_map_written_as_a_text_is_a_map_and_a_path_is_not() {
        let text = "version: 1\nslides:\n  - match: { index: 1 }\n";
        assert!(inline_map(&Json::String(text.into())).is_some());
        assert!(inline_map(&Json::String("maps/deck.yaml".into())).is_none());
        assert!(
            inline_map(&Json::String("just words\nover two lines".into())).is_none(),
            "a text that is no YAML mapping or list"
        );
        assert!(
            inline_map(&Json::String("- find: x\n  text: y\n".into())).is_some(),
            "a list is a wrong map, not a path"
        );
    }

    #[test]
    fn a_map_written_as_one_line_of_json_is_a_map_too() {
        // Round 27's p1: the repair rounds ended with `map: '{"version":1,"slides":[...]}'`, which nothing took for a map
        // and the run stopped at the step with "No file at".
        let object = r#"{"version":1,"slides":[{"match":{"index":1},"shapes":[]}]}"#;
        let found = inline_map(&Json::String(object.into())).expect("a map");
        assert_eq!(found["version"], 1);
        assert!(inline_map(&Json::String(format!("  {object}"))).is_some(), "leading spaces do not matter");
        let list = r#"[{"slide":{"title":"A"}}]"#;
        assert!(inline_map(&Json::String(list.into())).is_some_and(|map| map.is_array()), "a list is a wrong map");
        assert!(inline_map(&Json::Array(vec![])).is_some(), "so is a list written as YAML");
        assert!(inline_map(&Json::String("{not json".into())).is_none());
        assert!(inline_map(&Json::String("maps/deck.yaml".into())).is_none());

        let flow = format!(
            "graph:\n  nodes:\n    - id: fill\n      type: pptx-template.fill\n      template: uploads/a.pptx\n      map: '{object}'\n"
        );
        let document: Json = serde_saphyr::from_str(&maps_as_objects(&flow)).unwrap();
        assert!(document["graph"]["nodes"][0]["map"].is_object(), "the text is the map as an object now");
        let folder = tempfile::tempdir().unwrap();
        let run = materialize(&flow, folder.path()).unwrap();
        assert!(run.contains("map: deck-maps/fill.yaml"), "{run}");
        assert!(folder.path().join("deck-maps/fill.yaml").is_file());
    }

    #[test]
    fn a_text_map_becomes_an_object_then_a_file_for_the_run_and_a_placeholder_for_compiling() {
        // Round 20's fill step: the map came as a text, the plugin read it as the path of a file and the run failed.
        let flow = "graph:\n  nodes:\n    - id: fill\n      type: pptx-template.fill\n      template: uploads/a.pptx\n      map: |\n        version: 1\n        slides:\n          - match: { index: 1 }\n";
        let as_object = maps_as_objects(flow);
        let document: Json = serde_saphyr::from_str(&as_object).unwrap();
        assert!(document["graph"]["nodes"][0]["map"].is_object(), "{as_object}");

        assert!(with_placeholder_paths(&as_object).contains("map: deck-maps/map.yaml"));
        let folder = tempfile::tempdir().unwrap();
        let run = materialize(flow, folder.path()).unwrap();
        assert!(run.contains("map: deck-maps/fill.yaml"), "{run}");
        assert!(folder.path().join("deck-maps/fill.yaml").is_file());
    }
}
