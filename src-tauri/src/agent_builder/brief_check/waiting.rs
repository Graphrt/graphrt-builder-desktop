//! Items that wait for the person's answer: what the app still asks the person about is not sent to the builder to fix.
//!
//! Round 33's p2: the app asked which figure puts the campaigns in order (slides 4, 7, 10, 13, 16), the check found
//! those slides still on September, and the builder was sent twice to fix them. It could not without the answer, and
//! the two rounds cost about Rp 10,000. A failed item whose slides are all ones the app asks about now waits for the
//! answer: it is not a failure the rounds fix, and the chat says it waits. When only some of its slides are asked
//! about, the failure names the others only.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;

use super::program::Verdict;
use crate::agent_builder::file_structure::ExampleFileInfo;

/// An item held until the person answers the app's question about its slides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub id: String,
    /// The slides it waits for.
    pub slides: Vec<usize>,
}

/// The slides of the deck of the draft the app still asks the person about: the campaign slides until the step that
/// answers their question is there, and the slides the map does not reach.
pub(crate) fn pending_slides(flow_yaml: &str, files: &[ExampleFileInfo]) -> BTreeSet<usize> {
    // After a change that answered the campaign question, its slides no longer wait: what they still lack is a fault.
    let mut slides: BTreeSet<usize> = if super::after_change::campaigns_answered() {
        BTreeSet::new()
    } else {
        super::super::deck_campaigns::pending_slides(flow_yaml, files).into_iter().collect()
    };
    slides.extend(super::super::deck_stale::pending_slides(flow_yaml, files));
    slides
}

/// `slides 4, 7, 10 and 16`, `Slide 18`, `slide 4 dan 7`: the list of slide numbers in a reason.
fn slide_list() -> Option<&'static Regex> {
    static LIST: OnceLock<Option<Regex>> = OnceLock::new();
    LIST.get_or_init(|| Regex::new(r"(?i)\bslides?\s+(\d+(?:(?:\s*,\s*|\s*,?\s+(?:and|dan|&)\s+)\d+)*)").ok()).as_ref()
}

fn numbers_in(list: &str) -> Vec<usize> {
    list.split(|c: char| !c.is_ascii_digit()).filter_map(|number| number.parse().ok()).collect()
}

/// `verdicts` without what waits for the person's answer about `pending` slides, and the items that wait. A failed
/// item that names slides (the app's reasons do, and so may the judge's) waits when every slide it names is asked
/// about; when some are, its reason names the others only. Every other verdict is as it was.
pub(crate) fn hold(verdicts: Vec<Verdict>, pending: &BTreeSet<usize>) -> (Vec<Verdict>, Vec<Waiting>) {
    if pending.is_empty() {
        return (verdicts, Vec::new());
    }
    let Some(list) = slide_list() else { return (verdicts, Vec::new()) };
    let mut kept = Vec::new();
    let mut waiting = Vec::new();
    for mut verdict in verdicts {
        if verdict.pass {
            kept.push(verdict);
            continue;
        }
        // A reason may hold several findings (`; `): one whose slides are all asked about is taken out whole, and
        // in the others the slides asked about are taken out of their lists.
        let mut asked: Vec<usize> = Vec::new();
        let mut clauses: Vec<String> = Vec::new();
        for clause in verdict.reason.split("; ") {
            let named: Vec<usize> = list.captures_iter(clause).flat_map(|found| numbers_in(&found[1])).collect();
            let (asked_here, others): (Vec<usize>, Vec<usize>) =
                named.iter().partition(|number| pending.contains(number));
            asked.extend(&asked_here);
            if asked_here.is_empty() {
                clauses.push(clause.to_owned());
            } else if !others.is_empty() {
                clauses.push(without_asked(list, clause, pending));
            }
        }
        if asked.is_empty() {
            kept.push(verdict);
            continue;
        }
        waiting.push(Waiting { id: verdict.id.clone(), slides: asked });
        if clauses.is_empty() {
            continue;
        }
        verdict.reason = clauses.join("; ");
        kept.push(verdict);
    }
    (kept, waiting)
}

/// `clause` with the slides asked about taken out of each list of slide numbers.
fn without_asked(list: &Regex, clause: &str, pending: &BTreeSet<usize>) -> String {
    list.replace_all(clause, |found: &regex::Captures<'_>| {
        let left: Vec<String> = numbers_in(&found[1])
            .into_iter()
            .filter(|number| !pending.contains(number))
            .map(|number| number.to_string())
            .collect();
        let word = found[0].split_whitespace().next().unwrap_or("slides");
        let word = if left.len() == 1 { word.trim_end_matches(['s', 'S']) } else { word };
        format!("{word} {}", left.join(", "))
    })
    .into_owned()
}
