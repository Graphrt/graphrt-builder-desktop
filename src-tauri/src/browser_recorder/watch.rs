//! A test run the person watches: the browser window is visible and each click, typed value, key press
//! and choice is framed for a moment (`open` with `headed` and `highlight`, plugin `0.1.0-experimental.4`).
//!
//! The change is made in a copy of the workflow that only the one run uses: the saved agent stays
//! as it is, so its normal runs are hidden (headless). Nothing here starts a browser.

use serde_json::{Map, Value as Json};

use crate::error::{AppError, AppResult};

pub(crate) const OPEN_KIND: &str = "browser-automation.open";

fn nodes_mut(document: &mut Json) -> Option<&mut Vec<Json>> {
    document.get_mut("graph")?.get_mut("nodes")?.as_array_mut()
}

fn is_open(node: &Json) -> bool {
    node.get("type").and_then(Json::as_str) == Some(OPEN_KIND)
}

/// Whether the workflow opens a browser page with the `browser-automation` plugin (so a run can be watched).
pub fn opens_a_browser_page(yaml: &str) -> bool {
    let Ok(Json::Object(document)) = serde_saphyr::from_str::<Json>(yaml) else { return false };
    document
        .get("graph")
        .and_then(|graph| graph.get("nodes"))
        .and_then(Json::as_array)
        .is_some_and(|nodes| nodes.iter().any(is_open))
}

/// `yaml` with `headed: true` and `highlight: true` on every `browser-automation.open` step, for one run
/// the person watches. A workflow without such a step comes back unchanged.
///
/// # Errors
/// `Workflow` when the text cannot be read or written.
pub fn watch_copy(yaml: &str) -> AppResult<String> {
    let mut document: Json = serde_saphyr::from_str(yaml)
        .map_err(|error| AppError::Workflow(format!("could not read the workflow to watch: {error}")))?;
    let mut changed = false;
    if let Some(nodes) = nodes_mut(&mut document) {
        for node in nodes.iter_mut().filter(|node| is_open(node)) {
            if let Some(object) = node.as_object_mut() {
                set_true(object, "headed");
                set_true(object, "highlight");
                changed = true;
            }
        }
    }
    if !changed {
        return Ok(yaml.to_owned());
    }
    serde_saphyr::to_string(&document)
        .map_err(|error| AppError::Workflow(format!("could not write the workflow to watch: {error}")))
}

fn set_true(node: &mut Map<String, Json>, key: &str) {
    node.insert(key.to_owned(), Json::Bool(true));
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOW: &str = r##"version: "1"
name: rekaman
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: cari, type: text-input, label: Cari, required: false, default: "Laporan" }] }
    - { id: open, type: browser-automation.open, url: "https://tugas.example.com/board", profile: dashboard }
    - { id: s2, type: browser-automation.type, session: "{{#open.data.session#}}", target: { label: Cari }, text: "{{#start.cari#}}" }
    - { id: open_2, type: browser-automation.open, url: "https://tugas.example.com/lain", headed: false }
    - { id: close, type: browser-automation.close, session: "{{#open.data.session#}}" }
  edges:
    - { source: start, target: open }
    - { source: open, target: s2 }
    - { source: s2, target: open_2 }
    - { source: open_2, target: close }
"##;

    #[test]
    fn every_open_step_gets_a_visible_framed_window_and_nothing_else_changes() {
        let copy = watch_copy(FLOW).unwrap();
        let before: Json = serde_saphyr::from_str(FLOW).unwrap();
        let after: Json = serde_saphyr::from_str(&copy).unwrap();
        let nodes = |document: &Json| document["graph"]["nodes"].as_array().cloned().unwrap();

        for (old, new) in nodes(&before).iter().zip(nodes(&after)) {
            if is_open(old) {
                assert_eq!(new["headed"], Json::Bool(true), "{new}");
                assert_eq!(new["highlight"], Json::Bool(true), "{new}");
                assert_eq!(new["url"], old["url"]);
                assert_eq!(new.get("profile"), old.get("profile"));
            } else {
                assert_eq!(&new, old);
            }
        }
        assert_eq!(before["graph"]["edges"], after["graph"]["edges"]);
        assert_eq!(before["name"], after["name"]);
    }

    #[test]
    fn a_workflow_without_a_browser_step_is_left_alone() {
        let flow = "version: \"1\"\nname: x\ngraph:\n  nodes:\n    - { id: start, type: start }\n  edges: []\n";
        assert_eq!(watch_copy(flow).unwrap(), flow);
        assert!(!opens_a_browser_page(flow));
        assert!(opens_a_browser_page(FLOW));
    }

    #[test]
    fn text_that_is_not_a_workflow_is_refused() {
        assert!(watch_copy("a: [").is_err());
        assert!(!opens_a_browser_page("a: ["));
    }
}
