use super::*;
use crate::agent_builder::language::Language::{English, Indonesian};

const APPROVAL: &str = "Make it run on the 2nd working day of each month at 8 in the morning, and ask me to approve the text before anything is saved or emailed to the CRM lead.";
const STYLE: &str = "Write it in English, no semicolons, and every number has to come from the data. Show me which checks you do before the text is written.";

fn flow(extra: &str) -> String {
    format!(
        "graph:\n  nodes:\n    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: system, text: Write the report. }}\n{extra}    - id: deck\n      type: pptx-template.fill\n"
    )
}

const APPROVAL_STEP: &str = "    - id: approve\n      type: human-input\n      prompt: Approve the text\n";
const FORBID: &str =
    "      revise: { max_rounds: 2, checks: { forbid: [{ name: semicolon, text: \";\", message: m }] } }\n";

#[test]
fn the_retest_messages_ask_for_what_the_document_lacked() {
    assert_eq!(of_change(APPROVAL, &flow("")), [Unmet::Approval]);
    assert_eq!(of_change(STYLE, &flow("")), [Unmet::NoSemicolons]);
}

#[test]
fn a_document_that_does_it_is_not_asked_again() {
    assert_eq!(of_change(APPROVAL, &flow(APPROVAL_STEP)), []);
    assert_eq!(of_change(STYLE, &flow(FORBID)), []);
    let in_the_instruction = flow("").replace("Write the report.", "Write the report. Use no semicolons.");
    assert_eq!(of_change(STYLE, &in_the_instruction), []);
}

#[test]
fn removing_an_approval_or_saying_nothing_of_either_asks_for_nothing() {
    assert_eq!(of_change("remove the approval step", &flow("")), []);
    assert_eq!(of_change("jangan minta persetujuan lagi", &flow("")), []);
    assert_eq!(of_change("Add Vietnam to the countries", &flow("")), []);
    assert_eq!(of_change("semicolons are fine", &flow("")), []);
    assert_eq!(of_change(APPROVAL, "not a document"), []);
}

#[test]
fn indonesian_messages_are_read_too() {
    let approval = "Minta saya setujui teksnya dulu sebelum dikirim ke tim";
    assert_eq!(of_change(approval, &flow("")), [Unmet::Approval]);
    let style = "Narasinya tanpa titik koma ya";
    assert_eq!(of_change(style, &flow("")), [Unmet::NoSemicolons]);
}

#[test]
fn the_request_names_the_step_and_the_check_and_the_sentences_say_noted_not_made() {
    let asked = request(&[Unmet::Approval, Unmet::NoSemicolons]);
    assert!(
        asked.contains("`human-input`") && asked.contains("`forbid`".trim_matches('`')) || asked.contains("forbid"),
        "{asked}"
    );
    assert!(asked.ends_with("Answer with the whole workflow document again."), "{asked}");
    assert!(sentence(Unmet::Approval, English).contains("only noted the approval"));
    assert!(sentence(Unmet::NoSemicolons, Indonesian).contains("hanya saya catat"));
}
