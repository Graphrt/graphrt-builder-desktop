//! The approval the app puts before a step that sends or changes something when the draft has none.
//!
//! The app promises to ask before anything is sent, so a draft with a sending step no approval guards used to go
//! back to the model with "put a `human-input` step before each of them". Item 378's rerun 6 (uc09) shows what that
//! costs: the eighth and last draft of a build was valid in everything but the `excel-csv.write` step that had no
//! approval before it, the model answered the message with a question instead of a document, and the build ended
//! with no agent after eight paid rounds. The approval is always the same step (a question with an approve and a
//! skip button in front of the step), so the app writes it: no model call, and a step the model forgot never ends a
//! build. A step the model guarded itself, in its own words and place, is not touched.
//!
//! Only steps that no trusted lookup would make readable are guarded here: a read-only lookup on a host the person
//! has not trusted keeps its own way out (a proposal to trust the host).

use serde_json::{json, Value as Json};

use super::app_texts::AppText;
use super::language::Language;
use crate::flow::{self, TrustedHosts};

/// The steps of `flow_yaml` that send with no approval before them get one; returned as it is when every one is
/// guarded, when the document does not compile or when a step has nothing leading to it.
///
/// @example `write_excel` (`excel-csv.write`), reached from `build_rows` with no `human-input` on the way, becomes
/// `build_rows -> approve_write_excel -> write_excel` (only the approve button leads on).
pub(super) fn add_missing_approvals(flow_yaml: String, trusted: &TrustedHosts, language: Language) -> String {
    let mut current = flow_yaml;
    // One approval at a time, the earliest step first: it covers the sending steps after it, so a chain of three
    // sends gets one question, not three (the check against asking again would send that back to the model).
    for _ in 0..MOST_APPROVALS {
        let Ok(unapproved) = flow::find_unapproved_steps(&current, trusted) else { break };
        let to_guard: Vec<String> =
            unapproved.into_iter().filter(|step| step.trustable_host.is_none()).map(|step| step.node_id).collect();
        let Some(next) = guard_first(&current, &to_guard, language) else { break };
        current = next;
    }
    current
}

/// Most approvals the app adds to one draft.
const MOST_APPROVALS: usize = 6;

/// `flow_yaml` with an approval before the first of `to_guard` that no other of them leads to; `None` when there is
/// none to guard or the document cannot be written back.
fn guard_first(flow_yaml: &str, to_guard: &[String], language: Language) -> Option<String> {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(flow_yaml) else { return None };
    let graph = document.get_mut("graph").and_then(Json::as_object_mut)?;
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let ends = |edge: &Json| Some((edge.get("source")?.as_str()?.to_owned(), edge.get("target")?.as_str()?.to_owned()));
    let pairs: Vec<(String, String)> = edges.iter().filter_map(ends).collect();
    let leads_to = |from: &str, to: &str| {
        let mut seen: Vec<&str> = vec![from];
        let mut queue: Vec<&str> = vec![from];
        while let Some(at) = queue.pop() {
            for (source, target) in &pairs {
                if source == at && !seen.contains(&target.as_str()) {
                    if target == to {
                        return true;
                    }
                    seen.push(target);
                    queue.push(target);
                }
            }
        }
        false
    };
    let step_id = to_guard.iter().find(|id| !to_guard.iter().any(|other| other != *id && leads_to(other, id)))?.clone();
    let step = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step_id.as_str()))?;
    let approval_id = unused_id(&nodes, &format!("approve_{step_id}"));
    let title = step.get("title").and_then(Json::as_str).unwrap_or(step_id.as_str()).to_owned();
    let parent = step.get("parent").cloned();
    let incoming: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| edge.get("target").and_then(Json::as_str) == Some(step_id.as_str()))
        .map(|(index, _)| index)
        .collect();
    if incoming.is_empty() {
        return None;
    }
    let mut approval = json!({
        "id": approval_id,
        "type": "human-input",
        "title": format!("{}: {title}", AppText::AskBefore.in_language(language)),
        "prompt": question(&title, language),
        "actions": [
            { "id": "approve", "title": AppText::Approve.in_language(language), "outcome": "approve" },
            { "id": "skip", "title": AppText::Skip.in_language(language), "outcome": "reject" },
        ],
    });
    if let Some(parent) = parent {
        approval["parent"] = parent;
    }
    for index in incoming {
        edges[index]["target"] = Json::String(approval_id.clone());
    }
    edges.push(json!({ "source": approval_id, "target": step_id, "handle": "approve" }));
    nodes.push(approval);
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("an approval was added before step `{step_id}`, which sends or changes something");
            Some(yaml)
        }
        Err(error) => {
            log::warn!("could not write the document back after adding an approval: {error}");
            None
        }
    }
}

fn question(title: &str, language: Language) -> String {
    if language == Language::Indonesian {
        format!("Lanjutkan \"{title}\"? Langkah ini mengirim atau mengubah sesuatu di luar aplikasi.")
    } else {
        format!("Go ahead with \"{title}\"? This step sends or changes something outside the app.")
    }
}

fn unused_id(nodes: &[Json], wanted: &str) -> String {
    let taken = |id: &str| nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(id));
    if !taken(wanted) {
        return wanted.to_owned();
    }
    (2..).map(|n| format!("{wanted}_{n}")).find(|id| !taken(id)).unwrap_or_else(|| wanted.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WRITE_WITHOUT_APPROVAL: &str = r#"
version: "1"
name: post-report
description: Post a report.
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: text, type: text-input, required: true, label: Text }
    - id: write_excel
      type: http-request
      title: Write summary
      method: post
      url: "https://example.com/report"
    - id: end
      type: end
      outputs:
        - { variable: status, value_selector: [write_excel, status_code] }
  edges:
    - { source: start, target: write_excel }
    - { source: write_excel, target: end }
"#;

    #[test]
    fn a_sending_step_with_no_approval_gets_one_and_the_draft_then_has_none_left() {
        let before = flow::find_unapproved_steps(WRITE_WITHOUT_APPROVAL, &TrustedHosts::none()).unwrap();
        assert_eq!(before.len(), 1, "graphrt counts the write as sending");
        let mended = add_missing_approvals(WRITE_WITHOUT_APPROVAL.to_owned(), &TrustedHosts::none(), Language::English);
        assert_ne!(mended, WRITE_WITHOUT_APPROVAL);
        assert!(mended.contains("approve_write_excel"));
        assert!(flow::find_unapproved_steps(&mended, &TrustedHosts::none()).unwrap().is_empty());
        let again = add_missing_approvals(mended.clone(), &TrustedHosts::none(), Language::English);
        assert_eq!(again, mended, "a guarded step is left alone");
    }

    #[test]
    fn a_chain_of_sending_steps_gets_one_question_at_the_first() {
        let chain = WRITE_WITHOUT_APPROVAL
            .replace(
                "    - id: end",
                "    - id: post_again\n      type: http-request\n      title: Post again\n      method: post\n      url: \"https://example.com/again\"\n    - id: end",
            )
            .replace(
                "    - { source: write_excel, target: end }",
                "    - { source: write_excel, target: post_again }\n    - { source: post_again, target: end }",
            );
        let mended = add_missing_approvals(chain, &TrustedHosts::none(), Language::Indonesian);
        assert_eq!(mended.matches("type: human-input").count(), 1, "{mended}");
        assert!(mended.contains("approve_write_excel") && !mended.contains("approve_post_again"));
        assert!(flow::find_unapproved_steps(&mended, &TrustedHosts::none()).unwrap().is_empty());
    }
}
