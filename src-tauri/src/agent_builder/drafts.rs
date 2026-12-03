//! Drafts the person is asked to approve can be edited, and the edit is what goes on.
//!
//! A model that writes "show the drafts and ask me to edit or approve" puts the drafts into the
//! question's `prompt` (`{{#draft.text#}}`) and leaves the form with a note field. The person
//! reads the draft but cannot change it, and the steps after the question (and the `end`
//! outputs) still read the model's original text, so whatever they wrote in the note never
//! reaches the result.
//!
//! This turns each model draft shown in a question into an editable form field whose default
//! is that draft, and makes everything after the question read the field instead:
//!
//! ```yaml
//! - id: review
//!   type: human-input
//!   prompt: "Check the drafts.\n{{#draft.text#}}"
//!   # becomes
//!   prompt: "Check the drafts."
//!   form:
//!     fields:
//!       - { name: draft, label: <the step's title>, type: paragraph, default: "{{#draft.text#}}" }
//! # and a later `{{#draft.text#}}` or `[draft, text]` reads `{{#review.draft#}}` / `[review, draft]`
//! ```
//!
//! It only applies when the meaning is plain: the draft is the `text` of an `llm` step in the
//! same scope as the question, no field of the question already carries it, and the question
//! shows no card. Anything else is left as written.

use std::collections::{BTreeSet, HashMap, VecDeque};

use regex::Regex;
use serde_json::{json, Value as Json};

/// `flow_yaml` with the drafts of each question made editable; returned as it is when nothing
/// applies or it does not parse.
pub(crate) fn make_drafts_editable(flow_yaml: String) -> String {
    let Ok(mut document) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    if !edit_questions(&mut document) {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&document) {
        Ok(yaml) => yaml,
        Err(error) => {
            log::warn!("could not write the document back after making its drafts editable: {error}");
            flow_yaml
        }
    }
}

/// The drafts a question shows: `(llm step id, its title)` per `{{#<id>.text#}}` in the prompt,
/// in the order shown.
struct Draft {
    step: String,
    title: Option<String>,
}

fn edit_questions(document: &mut Json) -> bool {
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return false };
    let models: HashMap<String, (Option<String>, Option<String>)> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("llm"))
        .filter_map(|node| {
            let id = node.get("id")?.as_str()?.to_owned();
            let title = node.get("title").and_then(Json::as_str).map(str::to_owned);
            let scope = node.get("parent").and_then(Json::as_str).map(str::to_owned);
            Some((id, (title, scope)))
        })
        .collect();
    let questions: Vec<String> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("human-input"))
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    let mut changed = false;
    for question in questions {
        changed |= edit_question(document, &question, &models);
    }
    changed
}

fn edit_question(
    document: &mut Json,
    question: &str,
    models: &HashMap<String, (Option<String>, Option<String>)>,
) -> bool {
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else { return false };
    let Some(node) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(question)) else {
        return false;
    };
    if node.get("card").is_some_and(|card| !card.is_null()) {
        return false;
    }
    let Some(prompt) = node.get("prompt").and_then(Json::as_str).map(str::to_owned) else { return false };
    let scope = node.get("parent").and_then(Json::as_str).map(str::to_owned);
    let drafts = shown_drafts(&prompt, node, models, &scope);
    if drafts.is_empty() {
        return false;
    }
    let taken: BTreeSet<String> = field_names(node);
    let mut fields = Vec::new();
    let mut renamed: Vec<(String, String)> = Vec::new();
    let mut new_prompt = prompt;
    let mut used = taken;
    for draft in &drafts {
        let name = free_name(&draft.step, &used);
        used.insert(name.clone());
        fields.push(json!({
            "name": name,
            "label": draft.title.clone().unwrap_or_else(|| readable(&draft.step)),
            "type": "paragraph",
            "required": false,
            "default": format!("{{{{#{}.text#}}}}", draft.step),
        }));
        new_prompt = without_reference(&new_prompt, &draft.step);
        renamed.push((draft.step.clone(), name));
    }
    let Some(object) = node.as_object_mut() else { return false };
    object.insert("prompt".into(), Json::String(new_prompt));
    push_fields(object, fields);
    let downstream = reachable_from(document, question);
    rewrite_downstream(document, &downstream, question, &renamed);
    true
}

/// The `llm` drafts the prompt shows that no field of the question carries yet.
fn shown_drafts(
    prompt: &str,
    node: &Json,
    models: &HashMap<String, (Option<String>, Option<String>)>,
    scope: &Option<String>,
) -> Vec<Draft> {
    let reference = Regex::new(r"\{\{#([A-Za-z0-9_-]+)\.text#\}\}").expect("valid");
    let carried = carried_defaults(node);
    let mut seen = BTreeSet::new();
    let mut drafts = Vec::new();
    for found in reference.captures_iter(prompt) {
        let step = found[1].to_owned();
        let Some((title, model_scope)) = models.get(&step) else { continue };
        if model_scope != scope || !seen.insert(step.clone()) {
            continue;
        }
        if carried.iter().any(|default| default.contains(&format!("{{{{#{step}.text#}}}}"))) {
            continue;
        }
        drafts.push(Draft { step, title: title.clone() });
    }
    drafts
}

/// The default text of every field the question already has.
fn carried_defaults(node: &Json) -> Vec<String> {
    form_fields(node).filter_map(|field| field.get("default").and_then(Json::as_str).map(str::to_owned)).collect()
}

fn field_names(node: &Json) -> BTreeSet<String> {
    form_fields(node)
        .filter_map(|field| {
            field.get("name").or_else(|| field.get("variable")).and_then(Json::as_str).map(str::to_owned)
        })
        .collect()
}

fn form_fields(node: &Json) -> impl Iterator<Item = &Json> {
    let in_form = node.pointer("/form/fields").and_then(Json::as_array).into_iter().flatten();
    let inputs = node.get("inputs").and_then(Json::as_array).into_iter().flatten();
    in_form.chain(inputs)
}

/// `draft_message` as "Draft message": the label of a draft whose step has no title.
fn readable(step: &str) -> String {
    let spaced = step.replace(['_', '-'], " ");
    let mut letters = spaced.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or(spaced)
}

/// A field name no field has yet: the step's id, else the id and a number. `action` is the
/// question's own output, so it is never used.
fn free_name(step: &str, taken: &BTreeSet<String>) -> String {
    let mut name = step.to_owned();
    let mut number = 2;
    while taken.contains(&name) || name == "action" {
        name = format!("{step}_{number}");
        number += 1;
    }
    name
}

fn push_fields(object: &mut serde_json::Map<String, Json>, fields: Vec<Json>) {
    if let Some(Json::Array(existing)) = object.get_mut("form").and_then(|form| form.get_mut("fields")) {
        existing.extend(fields);
    } else if !object.contains_key("form") && matches!(object.get("inputs"), Some(Json::Array(_))) {
        if let Some(Json::Array(existing)) = object.get_mut("inputs") {
            existing.extend(fields);
        }
    } else {
        let mut form = object.get("form").and_then(Json::as_object).cloned().unwrap_or_default();
        form.insert("fields".into(), Json::Array(fields));
        object.insert("form".into(), Json::Object(form));
    }
}

/// `prompt` without the draft's reference; a line that is only the reference goes too, with a
/// heading line right above it ("**Change log:**"), which the field's label replaces.
fn without_reference(prompt: &str, step: &str) -> String {
    let reference = format!("{{{{#{step}.text#}}}}");
    let lines: Vec<&str> = prompt.lines().collect();
    let mut kept: Vec<String> = Vec::new();
    for line in lines {
        if line.trim() == reference {
            if kept.last().is_some_and(|previous| is_heading(previous)) {
                kept.pop();
            }
            continue;
        }
        kept.push(line.replace(&reference, ""));
    }
    let mut text = kept.join("\n");
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    text.trim().to_owned()
}

fn is_heading(line: &str) -> bool {
    let line = line.trim();
    !line.is_empty()
        && (line.ends_with(':')
            || line.starts_with('#')
            || (line.starts_with("**") && line.ends_with("**"))
            || (line.starts_with("**") && line.ends_with(":**")))
}

/// The steps an edge path leads to from `question`.
fn reachable_from(document: &Json, question: &str) -> BTreeSet<String> {
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in document.pointer("/graph/edges").and_then(Json::as_array).into_iter().flatten() {
        if let (Some(source), Some(target)) =
            (edge.get("source").and_then(Json::as_str), edge.get("target").and_then(Json::as_str))
        {
            next.entry(source).or_default().push(target);
        }
    }
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::from([question]);
    while let Some(current) = queue.pop_front() {
        for target in next.get(current).into_iter().flatten() {
            if seen.insert((*target).to_owned()) {
                queue.push_back(target);
            }
        }
    }
    seen
}

/// In the steps after the question, the draft's `text` becomes the question's field.
fn rewrite_downstream(
    document: &mut Json,
    downstream: &BTreeSet<String>,
    question: &str,
    renamed: &[(String, String)],
) {
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else { return };
    for node in nodes {
        let is_after = node.get("id").and_then(Json::as_str).is_some_and(|id| downstream.contains(id));
        if is_after {
            for (step, field) in renamed {
                replace_reads(node, step, question, field);
            }
        }
    }
}

fn replace_reads(value: &mut Json, step: &str, question: &str, field: &str) {
    match value {
        Json::String(text) => {
            let from = format!("{{{{#{step}.text#}}}}");
            if text.contains(&from) {
                *text = text.replace(&from, &format!("{{{{#{question}.{field}#}}}}"));
            }
        }
        Json::Array(items) => {
            let is_selector = items.len() == 2 && items[0].as_str() == Some(step) && items[1].as_str() == Some("text");
            if is_selector {
                *items = vec![Json::String(question.to_owned()), Json::String(field.to_owned())];
            } else {
                for item in items {
                    replace_reads(item, step, question, field);
                }
            }
        }
        Json::Object(fields) => {
            for item in fields.values_mut() {
                replace_reads(item, step, question, field);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a model writes for "draft a change log and a post, let me edit, then finish".
    const WRITTEN: &str = r#"
version: "1"
name: release
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: notes, type: text-input, required: true } ] }
    - id: change_log
      type: llm
      title: Write the change log
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template: [ { role: user, text: "Notes: {{#start.notes#}}" } ]
    - id: post
      type: llm
      title: Write the post
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template: [ { role: user, text: "Post about {{#start.notes#}}" } ]
    - id: review
      type: human-input
      title: Show the drafts
      prompt: "Here are the drafts.\n\n**Change log:**\n{{#change_log.text#}}\n\n**Post:**\n{{#post.text#}}\n\nEdit or approve?"
      form:
        fields:
          - { name: note, label: Note, type: text, required: false }
      actions:
        - { id: approve, title: Approve }
    - id: end
      type: end
      outputs:
        - { variable: change_log, value_selector: [change_log, text] }
        - { variable: post, value_selector: [post, text] }
  edges:
    - { source: start, target: change_log }
    - { source: change_log, target: post }
    - { source: post, target: review }
    - { source: review, target: end, handle: approve }
"#;

    fn mended(yaml: &str) -> Json {
        serde_saphyr::from_str(&make_drafts_editable(yaml.to_owned())).unwrap()
    }

    fn node<'a>(document: &'a Json, id: &str) -> &'a Json {
        document.pointer("/graph/nodes").and_then(Json::as_array).unwrap().iter().find(|node| node["id"] == id).unwrap()
    }

    #[test]
    fn each_draft_shown_in_the_question_becomes_an_editable_field_with_that_draft_as_default() {
        let document = mended(WRITTEN);
        let fields = node(&document, "review")["form"]["fields"].as_array().unwrap().clone();
        assert_eq!(fields.len(), 3, "{fields:?}");
        assert_eq!(fields[0]["name"], "note");
        assert_eq!(
            fields[1],
            json!({"name": "change_log", "label": "Write the change log", "type": "paragraph", "required": false, "default": "{{#change_log.text#}}"})
        );
        assert_eq!(fields[2]["name"], "post");
        assert_eq!(fields[2]["default"], "{{#post.text#}}");
    }

    #[test]
    fn the_prompt_no_longer_repeats_the_drafts_or_their_headings() {
        let document = mended(WRITTEN);
        let prompt = node(&document, "review")["prompt"].as_str().unwrap();
        assert_eq!(prompt, "Here are the drafts.\n\nEdit or approve?");
    }

    #[test]
    fn the_steps_after_the_question_read_the_edited_fields() {
        let document = mended(WRITTEN);
        let outputs = node(&document, "end")["outputs"].as_array().unwrap().clone();
        assert_eq!(outputs[0]["value_selector"], json!(["review", "change_log"]));
        assert_eq!(outputs[1]["value_selector"], json!(["review", "post"]));
        // The steps before it still read the model's text.
        assert!(node(&document, "post")["prompt_template"][0]["text"].as_str().unwrap().contains("{{#start.notes#}}"));
    }

    #[test]
    fn a_later_template_reference_reads_the_edited_field_too() {
        let written = WRITTEN.replace(
            "    - id: end\n      type: end",
            "    - id: wrap\n      type: template-transform\n      template: \"{{ body }}\"\n      variables: [ { variable: body, value_selector: [change_log, text] } ]\n    - id: answer\n      type: answer\n      answer: \"Log: {{#change_log.text#}}\"\n    - id: end\n      type: end",
        );
        let written = written.replace("{ source: review, target: end, handle: approve }", "{ source: review, target: wrap, handle: approve }\n    - { source: wrap, target: answer }\n    - { source: answer, target: end }");
        let document = mended(&written);
        assert_eq!(node(&document, "wrap")["variables"][0]["value_selector"], json!(["review", "change_log"]));
        assert_eq!(node(&document, "answer")["answer"], "Log: {{#review.change_log#}}");
    }

    #[test]
    fn a_question_that_already_carries_the_draft_in_a_field_is_left_alone() {
        let written = WRITTEN.replace(
            "{ name: note, label: Note, type: text, required: false }",
            "{ name: note, label: Note, type: text, required: false }\n          - { name: change_log, label: Log, type: paragraph, default: \"{{#change_log.text#}}\" }",
        );
        let document = mended(&written);
        let fields = node(&document, "review")["form"]["fields"].as_array().unwrap().clone();
        assert_eq!(fields.iter().filter(|field| field["default"] == "{{#change_log.text#}}").count(), 1, "{fields:?}");
        assert!(fields.iter().any(|field| field["name"] == "post"));
    }

    #[test]
    fn a_question_that_shows_no_draft_or_a_card_is_left_as_written() {
        let plain = WRITTEN.replace("{{#change_log.text#}}", "see above").replace("{{#post.text#}}", "see above");
        assert_eq!(make_drafts_editable(plain.clone()), plain);
        let carded = WRITTEN.replace(
            "      title: Show the drafts\n",
            "      title: Show the drafts\n      card: \"{{#post.data#}}\"\n",
        );
        assert_eq!(make_drafts_editable(carded.clone()), carded);
    }

    #[test]
    fn only_drafts_of_model_steps_in_the_same_scope_are_made_editable() {
        let from_a_lookup = WRITTEN.replace("id: post\n      type: llm", "id: post\n      type: template-transform");
        let document = mended(&from_a_lookup);
        let names: Vec<&str> = node(&document, "review")["form"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["note", "change_log"]);
    }

    #[test]
    fn a_draft_without_a_title_is_labelled_with_its_readable_id() {
        assert_eq!(readable("draft_message"), "Draft message");
        assert_eq!(readable("post"), "Post");
    }

    #[test]
    fn a_field_name_never_clashes_with_a_field_or_the_action_output() {
        assert_eq!(free_name("action", &BTreeSet::new()), "action_2");
        assert_eq!(free_name("post", &BTreeSet::from(["post".to_owned()])), "post_2");
    }

    #[test]
    fn a_document_that_does_not_parse_is_returned_unchanged() {
        assert_eq!(make_drafts_editable("graph: [".to_owned()), "graph: [");
    }
}
