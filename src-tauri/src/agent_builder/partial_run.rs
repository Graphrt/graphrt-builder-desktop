//! A run that ended well with items that failed is not a run that did its work.
//!
//! Item 378's uc07 (reruns 7 and 10) came back with a `succeeded` run in which every product page failed to load (5 of 5) or
//! two of five items had no price: the iteration goes on after an item fails, the engine counts nothing in `handled_errors`,
//! and the trial run, the check against the request (`run_ok`) and the person's result screen all read only the end status
//! ("Agent berjalan tanpa error" next to "semuanya ditandai gagal"). The failures are in the events the run already has
//! ([`crate::run_summary::partial_failures`]); this module is what the builder does with them.
//!
//! A failure of an item that follows a step that asks a model could be the made-up answer of the trial run and not a fault of
//! the document: that one is a note and does not send the draft back ([`split`]). The others are a fault of the document.

use std::collections::BTreeSet;

use serde_json::Value as Json;

use super::language::Language;
use crate::run_summary::PartialFailure;

/// Steps that ask a model.
const MODEL_KINDS: &[&str] = &["llm", "agent", "question-classifier", "parameter-extractor"];

/// The failures that are a fault of the document (`real`) and those that a model's answer could have caused (`suspect`).
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Split {
    pub real: Vec<PartialFailure>,
    pub suspect: Vec<PartialFailure>,
}

/// The steps of `flow_yaml` that come before `step` on its graph, with `step` itself.
fn ancestors(nodes: &[Json], edges: &[Json], step: &str) -> BTreeSet<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut pending = vec![step.to_owned()];
    while let Some(next) = pending.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        pending.extend(
            edges
                .iter()
                .filter(|edge| edge.get("target").and_then(Json::as_str) == Some(next.as_str()))
                .filter_map(|edge| edge.get("source").and_then(Json::as_str).map(str::to_owned)),
        );
    }
    seen.retain(|id| nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(id.as_str())));
    seen
}

/// Splits `partial` by whether a step that asks a model comes before (or is) a step that failed, on `flow_yaml`. A
/// document that cannot be read has no model to blame: all are real.
pub(super) fn split(flow_yaml: &str, partial: Vec<PartialFailure>) -> Split {
    let document: Json = serde_saphyr::from_str(flow_yaml).unwrap_or_default();
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let edges = document.pointer("/graph/edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let asks_a_model = |id: &str| {
        nodes.iter().any(|node| {
            node.get("id").and_then(Json::as_str) == Some(id)
                && node.get("type").and_then(Json::as_str).is_some_and(|kind| MODEL_KINDS.contains(&kind))
        })
    };
    let mut split = Split::default();
    for failure in partial {
        let blamed = failure
            .failed_steps
            .iter()
            .any(|step| ancestors(&nodes, &edges, step).iter().any(|before| asks_a_model(before)));
        if blamed {
            split.suspect.push(failure);
        } else {
            split.real.push(failure);
        }
    }
    split
}

/// One failure in words, for the model that fixes the document and for the person: `step `x` failed on 2 of 5 items: ...`.
pub(super) fn sentence(failure: &PartialFailure, language: Language) -> String {
    let (failed, total) = (failure.failed, failure.total);
    let step = if failure.title.is_empty() { failure.step_id.as_str() } else { failure.title.as_str() };
    match (language, failure.handled) {
        (Language::Indonesian, false) => {
            format!("langkah \"{step}\" gagal pada {failed} dari {total} butir contoh: {}", failure.first_error)
        }
        (Language::Indonesian, true) => {
            format!(
                "langkah \"{step}\" gagal {failed} dari {total} kali dan ditangani dokumen: {}",
                failure.first_error
            )
        }
        (_, false) => format!("step \"{step}\" failed on {failed} of {total} sample items: {}", failure.first_error),
        (_, true) => format!(
            "step \"{step}\" failed {failed} of {total} times and the document handled it: {}",
            failure.first_error
        ),
    }
}

/// All of `failures` in one text, `; ` between them.
pub(super) fn sentences(failures: &[PartialFailure], language: Language) -> String {
    failures.iter().map(|failure| sentence(failure, language)).collect::<Vec<_>>().join("; ")
}

/// The note for failures a model's answer could have caused (nothing is sent back for them).
pub(super) fn suspect_note(failures: &[PartialFailure], language: Language) -> Option<String> {
    if failures.is_empty() {
        return None;
    }
    let said = sentences(failures, language);
    Some(match language {
        Language::Indonesian => {
            format!("{said}. Itu bisa akibat jawaban model yang dipakai saat mencoba, jadi saya tidak mengubah agent; lihat hasil run pertamanya")
        }
        _ => format!(
            "{said}. That can come from the answer of the model used in the trial, so I did not change the agent; look at its first run"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(step: &str, failed_steps: &[&str]) -> PartialFailure {
        PartialFailure {
            step_id: step.into(),
            title: String::new(),
            failed: 2,
            total: 5,
            first_error: "missing output `our_price`".into(),
            handled: false,
            failed_steps: failed_steps.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    const UC07_R10: &str = include_str!("brief_check/fixtures/item378-rerun10-uc07-flow.yaml");

    #[test]
    fn a_failure_after_a_model_step_is_a_note_and_one_after_a_fetch_is_the_documents() {
        // uc07 rerun 10: `compare_prices` (code) reads what `extract_prices` (llm) wrote; `fetch_tokotekno` reads a page.
        let found = split(
            UC07_R10,
            vec![failure("each_product", &["compare_prices"]), failure("each_product", &["fetch_tokotekno"])],
        );
        assert_eq!(found.suspect.len(), 1);
        assert_eq!(found.suspect[0].failed_steps, ["compare_prices"]);
        assert_eq!(found.real.len(), 1);
        assert_eq!(found.real[0].failed_steps, ["fetch_tokotekno"]);
        assert_eq!(split("not: [a workflow", vec![failure("a", &["b"])]).real.len(), 1);
    }

    #[test]
    fn the_failure_is_said_with_its_step_its_count_and_its_first_error() {
        let found = failure("each_product", &[]);
        assert_eq!(
            sentence(&found, Language::English),
            "step \"each_product\" failed on 2 of 5 sample items: missing output `our_price`"
        );
        assert!(sentence(&found, Language::Indonesian)
            .starts_with("langkah \"each_product\" gagal pada 2 dari 5 butir contoh"));
        assert_eq!(suspect_note(&[], Language::English), None);
        assert!(
            suspect_note(&[found], Language::English).is_some_and(|note| note.contains("I did not change the agent"))
        );
    }
}
