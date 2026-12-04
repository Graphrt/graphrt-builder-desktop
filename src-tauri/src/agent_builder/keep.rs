//! Approvals and inputs a change must not drop.
//!
//! A person asked for an approval step in one message; two messages later they only asked to
//! write the texts in English, and the new document came back without the approval (the
//! model said it "removed the approval step"). The same for the inputs a person fills in at
//! each run. A change that drops either without being asked to is sent back once
//! ([`restore_request`]); a model that drops it again changes nothing and says why.

use std::collections::HashSet;

use super::language::Language;
use crate::flow::FlowSummary;

/// Words that ask for something to go: a dropped approval or input is then the request.
const REMOVAL_WORDS: &[&str] = &[
    "hapus",
    "hapuskan",
    "hilangkan",
    "buang",
    "tanpa",
    "copot",
    "remove",
    "delete",
    "drop",
    "without",
    "skip",
    "disable",
    "nonaktifkan",
    "matikan",
    "unnecessary",
];

/// Phrases that do the same ("no need to ask me", "tidak perlu konfirmasi").
const REMOVAL_PHRASES: &[&str] =
    &["tidak perlu", "gak perlu", "nggak perlu", "ga perlu", "no need", "don't ask", "stop asking"];

/// What a change must keep: approvals by id with their title, inputs by name with their label.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct KeptParts {
    approvals: Vec<(String, String)>,
    inputs: Vec<(String, String)>,
    /// Every step id, to tell an edit from a rewrite.
    step_ids: Vec<String>,
}

impl KeptParts {
    /// The approvals and inputs of a workflow.
    pub(super) fn of(summary: &FlowSummary) -> Self {
        KeptParts {
            approvals: summary
                .steps
                .iter()
                .filter(|step| step.needs_approval)
                .map(|step| (step.id.clone(), step.title.clone()))
                .collect(),
            inputs: summary.inputs.iter().map(|input| (input.name.clone(), input.label.clone())).collect(),
            step_ids: summary.steps.iter().map(|step| step.id.clone()).collect(),
        }
    }

    /// What `self` has that `after` lacks, named for a person. A rewrite (fewer than half of
    /// the steps keep their id) is a new agent in all but name: nothing is held against it.
    pub(super) fn dropped_in(&self, after: &FlowSummary) -> Vec<String> {
        let now = KeptParts::of(after);
        let kept_steps = self.step_ids.iter().filter(|id| now.step_ids.contains(id)).count();
        if kept_steps * 2 < self.step_ids.len() {
            return Vec::new();
        }
        let approvals: HashSet<&str> = now.approvals.iter().map(|(id, _)| id.as_str()).collect();
        let inputs: HashSet<&str> = now.inputs.iter().map(|(name, _)| name.as_str()).collect();
        let lost_approvals = self
            .approvals
            .iter()
            .filter(|(id, _)| !approvals.contains(id.as_str()))
            .map(|(_, title)| format!("the approval \"{title}\""));
        let lost_inputs = self
            .inputs
            .iter()
            .filter(|(name, _)| !inputs.contains(name.as_str()))
            .map(|(name, label)| format!("the input \"{label}\" (`{name}`)"));
        lost_approvals.chain(lost_inputs).collect()
    }

    /// A line for the change request that names what is there and stays; `None` when nothing is.
    pub(super) fn prompt_note(&self) -> Option<String> {
        if self.approvals.is_empty() && self.inputs.is_empty() {
            return None;
        }
        let approvals = self.approvals.iter().map(|(id, title)| format!("`{id}` ({title})")).collect::<Vec<_>>();
        let inputs = self.inputs.iter().map(|(name, _)| format!("`{name}`")).collect::<Vec<_>>();
        let mut parts = Vec::new();
        if !approvals.is_empty() {
            parts.push(format!("approval steps {}", approvals.join(", ")));
        }
        if !inputs.is_empty() {
            parts.push(format!("start inputs {}", inputs.join(", ")));
        }
        Some(format!(
            "These parts exist today and stay, with the same ids, unless the person's message asks to remove them: {}.",
            parts.join("; ")
        ))
    }
}

/// Whether the message asks for something to be removed.
///
/// @example `asks_to_remove("hapus langkah persetujuan")` is true
/// @example `asks_to_remove("tulis dalam bahasa Inggris, tanpa titik koma")` is true: it cannot say what goes
/// @example `asks_to_remove("write it in English")` is false
pub(super) fn asks_to_remove(instruction: &str) -> bool {
    let lowered = instruction.to_lowercase();
    if REMOVAL_PHRASES.iter().any(|phrase| lowered.contains(phrase)) {
        return true;
    }
    lowered
        .split(|character: char| !(character.is_alphanumeric() || character == '\''))
        .any(|word| REMOVAL_WORDS.contains(&word))
}

/// What `after` lacks of `kept` when the message did not ask for anything to go.
pub(super) fn dropped_without_being_asked(kept: &KeptParts, after: &FlowSummary, instruction: &str) -> Vec<String> {
    if asks_to_remove(instruction) {
        return Vec::new();
    }
    kept.dropped_in(after)
}

/// The message that sends a document back that dropped `dropped` without being asked.
pub(super) fn restore_request(dropped: &[String]) -> String {
    format!(
        "That document dropped {} and the person did not ask for that. Reply again with the complete document that \
         keeps them exactly as they were (same ids, same connections), and with only the change that was asked for. \
         Same reply format as before.",
        dropped.join(", ")
    )
}

/// What the person is told when the builder cannot make the change without dropping something.
pub(super) fn cannot_keep_sentence(dropped: &[String], language: Language) -> String {
    let parts = dropped.join(", ");
    match language {
        Language::Indonesian => format!(
            "Perubahan itu belum dibuat: hasilnya menghapus {parts}, padahal kamu tidak memintanya. Kalau memang mau \
             dihapus, bilang saja; kalau tidak, coba jelaskan perubahannya dengan kata lain."
        ),
        Language::English | Language::Unknown => format!(
            "The change was not made: the result dropped {parts}, which you did not ask for. If you do want it gone, \
             say so; if not, try describing the change in other words."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::{FlowInput, FlowStep};

    fn step(id: &str, title: &str, needs_approval: bool) -> FlowStep {
        FlowStep {
            id: id.into(),
            node_type: if needs_approval { "human-input" } else { "llm" }.into(),
            title: title.into(),
            detail: String::new(),
            needs_approval,
            depth: 0,
            config_fingerprint: 0,
        }
    }

    fn input(name: &str, label: &str) -> FlowInput {
        FlowInput { name: name.into(), label: label.into(), required: true, ..FlowInput::default() }
    }

    fn summary(steps: Vec<FlowStep>, inputs: Vec<FlowInput>) -> FlowSummary {
        FlowSummary { steps, inputs, model_providers: Vec::new(), env: Vec::new() }
    }

    #[test]
    fn a_dropped_approval_and_a_dropped_input_are_named() {
        let before = summary(
            vec![step("check", "Check the numbers", true), step("write", "Write", false)],
            vec![input("month", "Month"), input("brand", "Brand")],
        );
        let after = summary(vec![step("write", "Write", false)], vec![input("brand", "Brand")]);
        let dropped = KeptParts::of(&before).dropped_in(&after);
        assert_eq!(dropped, vec!["the approval \"Check the numbers\"", "the input \"Month\" (`month`)"]);
        assert!(KeptParts::of(&before).dropped_in(&before).is_empty());
    }

    #[test]
    fn a_rewrite_is_not_held_to_what_the_old_agent_had() {
        let before = summary(
            vec![step("check", "Check", true), step("a", "A", false), step("b", "B", false)],
            vec![input("month", "Month")],
        );
        let rewritten = summary(vec![step("lookup", "Look up", false)], Vec::new());
        assert!(KeptParts::of(&before).dropped_in(&rewritten).is_empty());
    }

    #[test]
    fn a_new_part_is_not_a_drop() {
        let before = summary(vec![step("write", "Write", false)], Vec::new());
        let after =
            summary(vec![step("write", "Write", false), step("ask", "Ask", true)], vec![input("month", "Month")]);
        assert!(KeptParts::of(&before).dropped_in(&after).is_empty());
    }

    #[test]
    fn the_note_names_what_stays() {
        let parts = KeptParts::of(&summary(vec![step("check", "Check", true)], vec![input("month", "Month")]));
        let note = parts.prompt_note().unwrap();
        assert!(note.contains("`check` (Check)") && note.contains("`month`"), "{note}");
        assert!(KeptParts::default().prompt_note().is_none());
    }

    #[test]
    fn only_a_message_that_says_so_may_remove_something() {
        assert!(asks_to_remove("hapus langkah persetujuan"));
        assert!(asks_to_remove("Remove the approval before sending"));
        assert!(asks_to_remove("tidak perlu konfirmasi lagi"));
        assert!(!asks_to_remove("write it in English and add the check"));
        assert!(!asks_to_remove("tulis dalam bahasa Inggris, ganti titik koma"));
    }
}
