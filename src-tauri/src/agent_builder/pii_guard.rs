//! Personal data in the person's files stays away from the model.
//!
//! When an attached example file holds personal data (a column of emails or phone numbers, or a
//! column named like one), the model steps of the draft get graphrt's `pii_guard: block`: the step
//! fails before the call, naming the type and place but never a value, when personal data is still
//! in what it is about to send. graphrt checks the `llm`, `agent` (before every round, tool results
//! included), `question-classifier` and `parameter-extractor` nodes; `agent` steps get theirs from
//! `super::agent_step` (the safe profile), and the SQL and `text-check` rules the builder
//! already adds keep the cells themselves out. A step that sets its own `pii_guard` keeps it.
//!
//! When the `pii-mask` plugin is in the catalog and an `llm` step reads text a person types (a
//! text input of the agent), that step is wrapped: `pii-mask.mask` replaces emails, phone numbers,
//! NIK, names and addresses with tokens such as `[EMAIL_1]` before the model, and `pii-mask.unmask`
//! puts the real values back in the answer. `pii_guard` stays on the step as the safety net behind it
//! (tokens are not personal data). Only the plain shape is wrapped: a step whose answer is read as
//! `text` and whose prompt names text inputs of the agent; any other step is left to `pii_guard`.

use serde_json::{json, Value as Json};

use super::file_structure::ExampleFileInfo;

const MASK_KIND: &str = "pii-mask.mask";
const UNMASK_KIND: &str = "pii-mask.unmask";
const GUARD_KEY: &str = "pii_guard";
const GUARD_VALUE: &str = "block";
/// Input types that hold text a person types.
const TEXT_INPUT_TYPES: [&str; 3] = ["paragraph", "text-input", "short-text"];

/// Whether an attached file holds personal data: a column of emails or phone numbers, or one named
/// like it.
pub(super) fn source_has_personal_data(files: &[ExampleFileInfo]) -> bool {
    files.iter().any(|file| !file.personal_columns.is_empty())
}

/// Words that say a thing must not happen.
const NEGATIONS: &[&str] = &["jangan", "tidak", "never", "not", "don", "dont", "without", "tanpa", "dilarang"];
/// Words for the model a request keeps personal data from.
const MODEL_WORDS: &[&str] = &["ai", "model", "llm", "gpt", "claude", "chatgpt", "gemini"];
/// Words that name personal data.
const PERSONAL_WORDS: &[&str] =
    &["pribadi", "personal", "telepon", "phone", "nik", "pii", "privacy", "privasi", "ktp", "kartu", "card", "hp"];

/// Whether the request says personal data must not go to the AI ("jangan dikirim ke AI", "must not go to the model").
/// Item 375's uc08 said it in one sentence of the prompt and the transcript with its phone numbers still reached the
/// model step: such a request is as good as a file that holds personal data.
///
/// @example "Nomor telepon pribadi jangan dikirim ke AI" is true
/// @example "Summarize the AI news" is false
pub(super) fn request_keeps_personal_data_from_model(request: &str) -> bool {
    let words: Vec<String> = request
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let personal = words.iter().any(|word| PERSONAL_WORDS.contains(&word.as_str()));
    personal
        && words.iter().enumerate().any(|(index, word)| {
            NEGATIONS.contains(&word.as_str())
                && words[index + 1..(index + 9).min(words.len())]
                    .iter()
                    .any(|next| MODEL_WORDS.contains(&next.as_str()))
        })
}

/// Whether the catalog offers the `pii-mask` plugin for this graphrt, with both the steps used here.
pub(super) fn pii_mask_available() -> bool {
    crate::plugins::active::current_catalog().is_some_and(|catalog| {
        catalog.plugins.iter().any(|entry| {
            entry.name == "pii-mask"
                && crate::plugins::runs_on_this_graphrt(entry)
                && [MASK_KIND, UNMASK_KIND].iter().all(|kind| entry.nodes.iter().any(|node| node.kind == *kind))
        })
    })
}

fn text_of(node: &Json, key: &str) -> Option<String> {
    node.get(key).and_then(Json::as_str).map(str::to_owned)
}

/// The text inputs of the agent, by variable name.
fn text_inputs(nodes: &[Json]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .filter(|variable| {
            variable.get("type").and_then(Json::as_str).is_some_and(|kind| TEXT_INPUT_TYPES.contains(&kind))
        })
        .filter_map(|variable| text_of(variable, "variable"))
        .collect()
}

/// `{{#start.<name>#}}` for each of `inputs` that the prompt of `model` names.
fn inputs_in_prompt<'a>(model: &Json, inputs: &'a [String]) -> Vec<&'a String> {
    let prompt = model.get("prompt_template").map(Json::to_string).unwrap_or_default();
    inputs.iter().filter(|name| prompt.contains(&format!("{{{{#start.{name}#}}}}"))).collect()
}

/// Rewrites `{{#<from>#}}`-style references inside every string of `value`.
fn replace_in_strings(value: &mut Json, from: &str, to: &str) {
    match value {
        Json::String(text) => {
            if text.contains(from) {
                *text = text.replace(from, to);
            }
        }
        Json::Array(items) => items.iter_mut().for_each(|item| replace_in_strings(item, from, to)),
        Json::Object(fields) => fields.values_mut().for_each(|item| replace_in_strings(item, from, to)),
        _ => {}
    }
}

/// Selectors (`[id, text]` arrays) that read `id.text` become `[unmask, data, restored]`.
fn rewrite_selectors(value: &mut Json, id: &str, unmask_id: &str) {
    match value {
        Json::Array(items) => {
            let is_selector = matches!(items.as_slice(), [Json::String(first), Json::String(second)] if first == id && second == "text");
            if is_selector {
                *items = vec![json!(unmask_id), json!("data"), json!("restored")];
            } else {
                items.iter_mut().for_each(|item| rewrite_selectors(item, id, unmask_id));
            }
        }
        Json::Object(fields) => fields.values_mut().for_each(|item| rewrite_selectors(item, id, unmask_id)),
        _ => {}
    }
}

/// Whether any node other than `model` itself reads an output of `id` that is not `text`.
fn reads_other_outputs(nodes: &[Json], id: &str) -> bool {
    nodes.iter().filter(|node| text_of(node, "id").as_deref() != Some(id)).any(|node| {
        super::sql_checks::read_paths(node, id).iter().any(|path| path.get(1).map(String::as_str) != Some("text"))
    })
}

fn set_guard(node: &mut Json) -> bool {
    match node.as_object_mut() {
        Some(fields) if !fields.contains_key(GUARD_KEY) => {
            fields.insert(GUARD_KEY.into(), json!(GUARD_VALUE));
            true
        }
        _ => false,
    }
}

/// Wraps the `llm` step `model_id` with `pii-mask`; `false` (nothing changed) when it does not fit.
fn wrap_with_mask(nodes: &mut Vec<Json>, edges: &mut Vec<Json>, model_id: &str, inputs: &[String]) -> bool {
    let Some(model) = nodes.iter().find(|node| text_of(node, "id").as_deref() == Some(model_id)) else { return false };
    let named = inputs_in_prompt(model, inputs);
    let unmask_id = format!("unmask_{model_id}");
    let taken = |id: &str, nodes: &[Json]| nodes.iter().any(|node| text_of(node, "id").as_deref() == Some(id));
    if named.is_empty() || reads_other_outputs(nodes, model_id) || taken(&unmask_id, nodes) {
        return false;
    }
    let named: Vec<String> = named.into_iter().cloned().collect();
    let mask_ids: Vec<String> = named.iter().map(|name| format!("mask_{model_id}_{name}")).collect();
    if mask_ids.iter().any(|id| taken(id, nodes)) {
        return false;
    }
    let vault = "{{#sys.run_id#}}";
    for (name, mask_id) in named.iter().zip(&mask_ids) {
        nodes.push(json!({
            "id": mask_id,
            "type": MASK_KIND,
            "title": "Hide personal data",
            "text": format!("{{{{#start.{name}#}}}}"),
            "vault": vault,
        }));
        edges.push(json!({ "source": "start", "target": mask_id }));
        edges.push(json!({ "source": mask_id, "target": model_id }));
    }
    nodes.push(json!({
        "id": unmask_id,
        "type": UNMASK_KIND,
        "title": "Put personal data back",
        "text": format!("{{{{#{model_id}.text#}}}}"),
        "vault": vault,
    }));
    // What the model step used to hand on now comes from the restored answer.
    for edge in edges.iter_mut() {
        if text_of(edge, "source").as_deref() == Some(model_id) {
            if let Some(fields) = edge.as_object_mut() {
                fields.insert("source".into(), json!(unmask_id));
            }
        }
    }
    edges.push(json!({ "source": model_id, "target": unmask_id }));
    let reference = format!("{{{{#{model_id}.text#}}}}");
    let restored = format!("{{{{#{unmask_id}.data.restored#}}}}");
    for node in nodes.iter_mut() {
        let id = text_of(node, "id").unwrap_or_default();
        if id == model_id {
            for (name, mask_id) in named.iter().zip(&mask_ids) {
                replace_in_strings(
                    node,
                    &format!("{{{{#start.{name}#}}}}"),
                    &format!("{{{{#{mask_id}.data.masked#}}}}"),
                );
            }
            continue;
        }
        if id == unmask_id || mask_ids.contains(&id) {
            continue;
        }
        replace_in_strings(node, &reference, &restored);
        rewrite_selectors(node, model_id, &unmask_id);
    }
    true
}

/// Takes `pii_guard` off the `llm` step `model_id` and checks the masked text of the user instead, when the step reads the
/// owner's data next to it ([`super::owner_data::guard_can_move_to_the_user_text`]); `false` (nothing changed) otherwise.
fn guard_moves_to_the_user_text(nodes: &mut Vec<Json>, edges: &mut Vec<Json>, model_id: &str) -> bool {
    let Some(model) = nodes.iter().find(|node| text_of(node, "id").as_deref() == Some(model_id)) else { return false };
    if !super::owner_data::guard_can_move_to_the_user_text(model, nodes) {
        return false;
    }
    let masks = super::owner_data::reads_of(model, nodes).masks;
    // Every text of the user is checked, or the guard stays: a half-checked step must not lose its guard.
    let mut with_check = nodes.clone();
    let mut with_edges = edges.clone();
    if !masks.iter().all(|mask| super::owner_data::check_masked_text(&mut with_check, &mut with_edges, mask, model_id))
    {
        return false;
    }
    *nodes = with_check;
    *edges = with_edges;
    if let Some(fields) =
        nodes.iter_mut().find(|node| text_of(node, "id").as_deref() == Some(model_id)).and_then(Json::as_object_mut)
    {
        if fields.get(GUARD_KEY).and_then(Json::as_str) == Some(GUARD_VALUE) {
            fields.remove(GUARD_KEY);
        }
    }
    true
}

/// `flow_yaml` with `pii_guard: block` on its `llm` steps, and `pii-mask` around the ones it fits,
/// when the attached files hold personal data. Unchanged otherwise, or when the document cannot be
/// read or written back.
pub(super) fn add_pii_protection(
    flow_yaml: String,
    files: &[ExampleFileInfo],
    masking_available: bool,
    request: &str,
) -> String {
    if !source_has_personal_data(files) && !request_keeps_personal_data_from_model(request) {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return flow_yaml };
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let models: Vec<String> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("llm"))
        .filter_map(|node| text_of(node, "id"))
        .collect();
    let inputs = text_inputs(&nodes);
    let (mut guarded, mut masked, mut moved) = (0, 0, 0);
    for id in &models {
        if masking_available && wrap_with_mask(&mut nodes, &mut edges, id, &inputs) {
            masked += 1;
        }
        // A step that reads the owner's data (the FAQ a chatbot finds) next to the masked text of the user: the engine's
        // guard cannot tell them apart and would stop on the shop's own phone number, so the user's text is checked instead.
        if guard_moves_to_the_user_text(&mut nodes, &mut edges, id) {
            moved += 1;
            continue;
        }
        let model = nodes.iter_mut().find(|node| text_of(node, "id").as_deref() == Some(id.as_str()));
        if model.is_some_and(set_guard) {
            guarded += 1;
        }
    }
    if guarded == 0 && masked == 0 && moved == 0 {
        return flow_yaml;
    }
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!(
                "personal data in the files: {guarded} model step(s) guarded, {masked} wrapped with pii-mask, {moved} checked on the user's text"
            );
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the personal-data guard: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
