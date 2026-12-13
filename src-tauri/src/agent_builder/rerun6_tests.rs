//! Item 378's rerun 6 (P1 defects N20 to N22 and the model errors N24 and N25), replayed with no model on the agents the
//! round built (`brief_check/fixtures/item378-rerun6-*-flow.yaml`).

use serde_json::{json, Value as Json};

use super::language::Language;
use super::{approval_mend, email_subject};
use crate::flow::{self, TrustedHosts};

const UC02: &str = include_str!("brief_check/fixtures/item378-rerun6-uc02-flow.yaml");
const UC03: &str = include_str!("brief_check/fixtures/item378-rerun6-uc03-flow.yaml");
const UC08: &str = include_str!("brief_check/fixtures/item378-rerun6-uc08-flow.yaml");

/// N21: the chatbot of uc02 uses `pii-mask`; the app names it as a plugin to install and may install it itself.
#[test]
fn the_chatbot_that_masks_data_names_the_plugin_it_needs() {
    assert!(flow::find_missing_plugins(UC02).contains(&"pii-mask".to_owned()));
    assert!(super::dry_run::trial_config().installable.contains(&"pii-mask".to_owned()));
}

/// N22: both agents read their subject from a field of the approval, and the field has a default, so an approval
/// answered with what the screen shows sends a subject. The app leaves both documents as they are.
#[test]
fn the_email_agents_of_the_round_keep_their_subject_field_and_the_defaults_are_what_is_answered() {
    for (flow_yaml, field) in [(UC03, "final_subject"), (UC08, "subjek")] {
        assert_eq!(email_subject::add_missing_subjects_where(flow_yaml.to_owned(), &|_| true), flow_yaml);
        let document: Json = serde_saphyr::from_str(flow_yaml).expect("yaml");
        let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).expect("nodes");
        let field_default = nodes
            .iter()
            .filter_map(|node| node.pointer("/form/fields").and_then(Json::as_array))
            .flatten()
            .find(|entry| entry["name"] == field)
            .map(|entry| entry["default"].clone());
        assert!(field_default.is_some_and(|default| !default.is_null()), "{field} has a default");
    }
}

/// N22: the same agents with the subject field's default taken away get the agent's name, and an email step with no
/// subject at all gets one.
#[test]
fn an_email_step_with_nothing_to_send_as_subject_gets_the_name_of_the_agent() {
    let no_default = UC08.replace("default: Notulen dan Daftar Tugas Rapat", "default: ''");
    let mended = email_subject::add_missing_subjects_where(no_default, &|_| true);
    let name = serde_saphyr::from_str::<Json>(UC08).expect("yaml")["name"].as_str().expect("name").to_owned();
    assert!(mended.contains(&name), "{mended}");
    let no_subject = UC08.replace("    subject: \"{{#tinjau_email.subjek#}}\"\n", "");
    assert!(!no_subject.contains("subject:"));
    assert!(email_subject::add_missing_subjects_where(no_subject, &|_| true).contains("subject:"));
}

/// N20: the last draft of uc09 failed on a step that writes a file with no approval before it. The app writes the
/// approval; uc08's agent with its own approval taken out stands for it.
#[test]
fn a_draft_whose_only_problem_is_a_missing_approval_is_mended_by_the_app() {
    let mut document: Json = serde_saphyr::from_str(UC08).expect("yaml");
    let graph = document["graph"].as_object_mut().expect("graph");
    graph["nodes"].as_array_mut().expect("nodes").retain(|node| node["id"] != "tinjau_email");
    let edges = graph["edges"].as_array_mut().expect("edges");
    edges.retain(|edge| edge["source"] != "tinjau_email" && edge["target"] != "tinjau_email");
    edges.push(json!({ "source": "susun_notulen", "target": "kirim_email" }));
    // The catalog's plugins are not in a unit test: the step that sends is a POST, which graphrt counts the same way.
    let send = graph["nodes"]
        .as_array_mut()
        .expect("nodes")
        .iter_mut()
        .find(|node| node["id"] == "kirim_email")
        .expect("the sending step");
    *send = json!({ "id": "kirim_email", "type": "http-request", "title": "Kirim", "method": "post", "url": "https://example.com/send" });
    let bare = serde_saphyr::to_string(&document).expect("yaml");
    let trusted = TrustedHosts::none();
    let before = flow::find_unapproved_steps(&bare, &trusted).expect("compiles");
    assert!(before.iter().any(|step| step.node_id == "kirim_email"), "the email step sends: {before:?}");
    let mended = approval_mend::add_missing_approvals(bare, &trusted, Language::Indonesian);
    assert!(flow::find_unapproved_steps(&mended, &trusted).expect("compiles").is_empty(), "{mended}");
    assert!(mended.contains("approve_kirim_email"));
}
