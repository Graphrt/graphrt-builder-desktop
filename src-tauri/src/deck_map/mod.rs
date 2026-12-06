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

/// `flow_yaml` with each map object of a deck step written to a file below `folder` and replaced
/// by its path. The document is returned as it is when no step has one.
///
/// # Errors
/// `Internal` when a map cannot be written, `InvalidInput` when the document cannot be read.
pub fn materialize(flow_yaml: &str, folder: &Path) -> AppResult<String> {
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
        if !KINDS.contains(&kind.as_str()) || !node.get("map").is_some_and(Json::is_object) {
            continue;
        }
        let id = node.get("id").and_then(Json::as_str).unwrap_or("deck").to_owned();
        let file_name = format!("{}.yaml", safe_name(&id));
        let text = serde_saphyr::to_string(&node["map"])
            .map_err(|error| AppError::Internal(format!("could not write the template map of step {id}: {error}")))?;
        std::fs::create_dir_all(folder.join(MAPS_DIR))
            .and_then(|()| std::fs::write(folder.join(MAPS_DIR).join(&file_name), text))
            .map_err(|error| AppError::Internal(format!("could not save the template map of step {id}: {error}")))?;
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
}
