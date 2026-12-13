//! An email step always has a subject.
//!
//! Item 378's rerun 6 (uc03 and uc08): the saved run stopped at `email.send_email` with "`subject` is required", after
//! the person had approved the draft. The step read its subject from a field of the approval (`{{#review.subject#}}`),
//! and a field nobody filled is empty: graphrt does not fill a form's defaults itself, the screen sends them. Two things
//! are mended here, with no model call:
//!
//! - a step that sends an email with no `subject` (or a blank one) gets the agent's name as its subject;
//! - a subject that reads only a field of an approval, when that field has no default, makes the field's default the
//!   agent's name, so an approval that is answered without typing anything still sends a subject.
//!
//! A subject the model wrote (a text, or a value of an earlier step) is never replaced.

use serde_json::{json, Value as Json};

/// Step kinds (the part after the plugin name) that send an email.
const EMAIL_OPERATIONS: &[&str] = &["send_email", "send_mail", "send_message_email"];

fn sends_email(node: &Json) -> bool {
    let Some(kind) = node.get("type").and_then(Json::as_str) else { return false };
    kind.split_once('.').is_some_and(|(_, operation)| EMAIL_OPERATIONS.contains(&operation))
}

/// The field of an approval that `subject` reads and nothing else (`{{#review.subject#}}`): `(step, field)`.
fn only_a_field(subject: &str) -> Option<(String, String)> {
    let inner = subject.trim().strip_prefix("{{#")?.strip_suffix("#}}")?;
    if inner.contains("{{") || inner.contains("#}}") {
        return None;
    }
    let (step, field) = inner.split_once('.')?;
    (!field.contains('.')).then(|| (step.to_owned(), field.to_owned()))
}

fn is_blank(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null) => true,
        Some(Json::String(text)) => text.trim().is_empty(),
        Some(_) => false,
    }
}

/// `flow_yaml` with every email step given a subject; returned as it is when each has one or the document cannot be read.
///
/// @example `send_email` with no `subject` in an agent named "Rekap harian" gets `subject: Rekap harian`.
pub(super) fn add_missing_subjects(flow_yaml: String) -> String {
    add_missing_subjects_where(flow_yaml, &|kind| {
        // Only a step the catalog says has a `subject` is given one: a field the step does not have is refused.
        crate::plugins::catalog_config_schema(kind)
            .is_some_and(|schema| schema.pointer("/properties/subject").is_some())
    })
}

pub(super) fn add_missing_subjects_where(flow_yaml: String, has_subject: &dyn Fn(&str) -> bool) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let name = document.get("name").and_then(Json::as_str).map(str::trim).filter(|name| !name.is_empty());
    let Some(name) = name.map(str::to_owned) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut changed = 0;
    let mut fields_to_fill: Vec<(String, String)> = Vec::new();
    for node in nodes.iter_mut().filter(|node| sends_email(node)) {
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default().to_owned();
        if is_blank(node.get("subject")) {
            if !has_subject(&kind) {
                continue;
            }
            node["subject"] = json!(name);
            changed += 1;
        } else if let Some(field) = node.get("subject").and_then(Json::as_str).and_then(only_a_field) {
            fields_to_fill.push(field);
        }
    }
    for (step, field) in fields_to_fill {
        let Some(node) = nodes.iter_mut().find(|node| {
            node.get("id").and_then(Json::as_str) == Some(step.as_str())
                && node.get("type").and_then(Json::as_str) == Some("human-input")
        }) else {
            continue;
        };
        let Some(fields) = node.pointer_mut("/form/fields").and_then(Json::as_array_mut) else { continue };
        for entry in fields.iter_mut().filter(|entry| entry.get("name").and_then(Json::as_str) == Some(field.as_str()))
        {
            if is_blank(entry.get("default")) {
                entry["default"] = json!(name);
                changed += 1;
            }
        }
    }
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{changed} email subject(s) filled in");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after filling email subjects: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_SUBJECT: &str = r#"
version: "1"
name: Rekap harian
graph:
  nodes:
    - { id: start, type: start }
    - { id: send_email, type: email.send_email, to: a@b.test, text: hello }
  edges: []
"#;

    #[test]
    fn a_step_with_no_subject_gets_the_name_of_the_agent() {
        let mended = add_missing_subjects_where(NO_SUBJECT.to_owned(), &|_| true);
        assert!(mended.contains("subject: Rekap harian"), "{mended}");
        assert_eq!(add_missing_subjects_where(mended.clone(), &|_| true), mended, "idempotent");
    }

    #[test]
    fn a_subject_the_model_wrote_is_kept() {
        let written = NO_SUBJECT.replace("text: hello", "subject: Laporan, text: hello");
        assert_eq!(add_missing_subjects_where(written.clone(), &|_| true), written);
    }

    #[test]
    fn a_subject_read_from_an_approval_field_without_a_default_gets_one() {
        let flow = r#"
version: "1"
name: Notulen
graph:
  nodes:
    - { id: review, type: human-input, form: { fields: [ { name: subject, label: Subject, type: text, required: false } ] }, actions: [ { id: approve, title: OK, outcome: approve } ] }
    - { id: send_email, type: email.send_email, to: a@b.test, subject: "{{#review.subject#}}", text: hello }
  edges: []
"#;
        let mended = add_missing_subjects_where(flow.to_owned(), &|_| true);
        assert!(mended.contains("default: Notulen"), "{mended}");
        let with_default = flow.replace("required: false", "required: false, default: Rapat");
        assert_eq!(add_missing_subjects_where(with_default.clone(), &|_| true), with_default);
    }
}
