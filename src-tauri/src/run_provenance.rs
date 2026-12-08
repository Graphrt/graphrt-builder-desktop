//! Where the figures of a run's answer come from, for the Run result screen.
//!
//! A workflow that uses the `fact-set` node and `grounding.cite` of the `llm` node (graphrt
//! `docs/provenance.md`) leaves its provenance in the events of the run: the facts with their
//! source, the facts each narrative cited, and the figures nobody could source. This module reads
//! the stored events with graphrt's own [`Recorder`], the same one `graphrt run --provenance-out`
//! uses, so the screen and the trace file of the CLI cannot disagree. No new file is written.
//!
//! The answer's figures are matched with graphrt's own number rules ([`Figures`]), as
//! `graphrt trace --number` does, so "245.5 million" finds the fact `245500000`:
//!
//! - a figure the runtime reported in `unsupported` is `unsourced` (no fact, or not the cited one);
//! - a figure that is the value of a fact a narrative cited is `sourced`;
//! - every other figure (a year, a count the model wrote) is left alone.
//!
//! A run without facts gives `None`: the screen looks as it did before.

use serde::Serialize;
use serde_json::Value as Json;

use graphrt_core::grounding::figures::{Figures, NumberRules};
use graphrt_core::provenance::{facts_of_figure, Recorder};
use graphrt_core::Event;

use crate::error::AppResult;
use crate::storage::Database;

/// The most figures of one answer that are looked up (a long answer is a text, not a report).
const MAX_FIGURES: usize = 400;

/// Where a fact's value was read from, as the workflow author wrote it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FactSource {
    /// The node the value was read from.
    pub node: Option<String>,
    /// That node's kind (`http-request`, `code`, a plugin's kind...).
    pub kind: Option<String>,
    pub query: Option<String>,
    pub file: Option<String>,
    pub row: Option<String>,
    pub column: Option<String>,
    /// When the `fact-set` node collected the value (RFC 3339).
    pub at: Option<String>,
}

/// One figure of a report with its source.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvenanceFact {
    pub id: String,
    pub label: Option<String>,
    pub value: Json,
    pub unit: Option<String>,
    pub source: FactSource,
}

/// A figure of the answer, as written, that is the value of the facts `fact_ids`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcedFigure {
    pub number: String,
    pub fact_ids: Vec<String>,
}

/// A figure of the answer the runtime could not source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsourcedFigure {
    pub number: String,
    /// `unsourced` (no fact cited), `mismatch` (not the cited fact's value).
    pub reason: String,
    /// The runtime's own sentence for a reader.
    pub message: String,
}

/// The provenance of one run's answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunProvenance {
    /// Facts the answer's sourced figures come from.
    pub facts: Vec<ProvenanceFact>,
    pub sourced: Vec<SourcedFigure>,
    pub unsourced: Vec<UnsourcedFigure>,
}

/// The provenance of `text`, an answer of the stored run.
///
/// # Errors
/// `AppError::NotFound` when the run does not exist; `AppError::Database` when storage fails.
///
/// # Example
/// ```no_run
/// # fn example(db: &graphrt_lib::storage::Database) -> graphrt_lib::error::AppResult<()> {
/// let provenance = graphrt_lib::run_provenance::get_run_provenance(db, "run-id", "Won 2 deals")?;
/// println!("{:?}", provenance.map(|found| found.sourced.len()));
/// # Ok(()) }
/// ```
pub fn get_run_provenance(db: &Database, run_id: &str, text: &str) -> AppResult<Option<RunProvenance>> {
    db.get_run(run_id)?;
    let events: Vec<Json> = db.list_run_events(run_id)?.into_iter().map(|record| record.event).collect();
    Ok(read_provenance(&events, text))
}

/// Reads the provenance of `text` from the events of a run (graphrt `Event`s as JSON, in order).
/// `None` when the run collected no fact, or its facts and narratives say nothing about `text`.
pub fn read_provenance(events: &[Json], text: &str) -> Option<RunProvenance> {
    let mut recorder = Recorder::new();
    for event in events {
        // An event this build does not know is not provenance either.
        if let Ok(event) = serde_json::from_value::<Event>(event.clone()) {
            recorder.observe(&event);
        }
    }
    if recorder.is_empty() {
        return None;
    }
    let trace = recorder.finish();
    let figures = figures_of(text);
    let unsourced = unsourced_figures(&trace, &figures);
    let sourced = sourced_figures(&trace, &figures, &unsourced);
    if sourced.is_empty() && unsourced.is_empty() {
        return None;
    }
    let facts = trace["facts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|fact| sourced.iter().any(|figure| figure.fact_ids.iter().any(|id| fact["id"] == id.as_str())))
        .map(read_fact)
        .collect();
    Some(RunProvenance { facts, sourced, unsourced })
}

/// The figures of `text` as written, once each. A number graphrt reads as a word (a plain 1 or 2)
/// is no figure.
fn figures_of(text: &str) -> Vec<String> {
    let rules = NumberRules { ratios_as_percent: true, ..NumberRules::default() };
    let mut figures: Vec<String> = Vec::new();
    // Nothing is known, so every number of the text is unsupported: the list of its figures as written.
    // (The time a source line was read is not one: its 03 minutes would count as the source of 3 deals.)
    let text = without_dates_and_times(text);
    for figure in Figures::new().unsupported(&text, rules).into_iter().take(MAX_FIGURES) {
        if !figures.contains(&figure.number) {
            figures.push(figure.number);
        }
    }
    figures
}

/// `text` with its dates (`2026-12-08`) and times (`2026-12-08T16:03:22Z`, `16:03`) taken out: their parts are
/// numbers to a reader of figures, and one that equals a cited fact (a `03` minute and 3 deals) would be shown as
/// sourced by it. A figure is only what the text says about the job, never when a line was written.
fn without_dates_and_times(text: &str) -> String {
    static TIMESTAMPS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?)?|\b\d{1,2}:\d{2}(?::\d{2})?\b")
            .expect("the date and time pattern is valid")
    });
    TIMESTAMPS.replace_all(text, " ").into_owned()
}

/// The runtime's findings about figures this answer holds, in the order of the narratives.
fn unsourced_figures(trace: &Json, figures: &[String]) -> Vec<UnsourcedFigure> {
    let mut found: Vec<UnsourcedFigure> = Vec::new();
    for narrative in trace["narratives"].as_array().map(Vec::as_slice).unwrap_or_default() {
        for item in narrative["unsupported"].as_array().map(Vec::as_slice).unwrap_or_default() {
            // A marker that names no fact has no figure to underline.
            let Some(number) = text_of(item, "number") else { continue };
            if !figures.contains(&number) || found.iter().any(|known| known.number == number) {
                continue;
            }
            found.push(UnsourcedFigure {
                reason: text_of(item, "reason").unwrap_or_else(|| "unsourced".to_owned()),
                message: text_of(item, "message").unwrap_or_else(|| format!("{number} has no source")),
                number,
            });
        }
    }
    found
}

/// The `figures` that are the value of a fact some narrative cited.
fn sourced_figures(trace: &Json, figures: &[String], unsourced: &[UnsourcedFigure]) -> Vec<SourcedFigure> {
    let cited: Vec<&Json> = trace["facts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|fact| fact["cited_by"].as_array().is_some_and(|narratives| !narratives.is_empty()))
        .collect();
    if cited.is_empty() {
        return Vec::new();
    }
    // Only the facts a narrative cited count: a count that equals some other fact by chance is no source.
    let cited_trace = serde_json::json!({ "facts": cited });
    let mut sourced: Vec<SourcedFigure> = Vec::new();
    for number in figures {
        if unsourced.iter().any(|flagged| &flagged.number == number) {
            continue;
        }
        let fact_ids: Vec<String> = facts_of_figure(&cited_trace, number)
            .into_iter()
            .filter_map(|fact| fact["id"].as_str().map(str::to_owned))
            .collect();
        if !fact_ids.is_empty() {
            sourced.push(SourcedFigure { number: number.clone(), fact_ids });
        }
    }
    sourced
}

fn read_fact(fact: &Json) -> ProvenanceFact {
    let source = &fact["source"];
    ProvenanceFact {
        id: text_of(fact, "id").unwrap_or_default(),
        label: text_of(fact, "label"),
        value: fact["value"].clone(),
        unit: text_of(fact, "unit"),
        source: FactSource {
            node: text_of(source, "node"),
            kind: text_of(source, "kind"),
            query: text_of(source, "query"),
            file: text_of(source, "file"),
            row: text_of(source, "row"),
            column: text_of(source, "column"),
            at: text_of(source, "at"),
        },
    }
}

/// A string, or a number written out (a `row` is either), when it is not empty.
fn text_of(object: &Json, key: &str) -> Option<String> {
    let text = match &object[key] {
        Json::String(text) => text.trim().to_owned(),
        Json::Number(number) => number.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_time_a_source_line_was_read_is_no_figure_whatever_its_minutes_are() {
        // A fact of 3 deals, and a source line read at 16:03:22: the 03 is not "3 deals" again.
        for time in ["16:03:22", "03:55:22", "16:55:03"] {
            let text = format!(
                "We won 3 deals.\n\nwon_count: Deals won = 3 (node totals, file 2026-W49 deals, 2026-12-03T{time}Z)"
            );
            let figures = figures_of(&text);
            assert!(figures.contains(&"3".to_owned()), "{figures:?}");
            assert!(!figures.contains(&"03".to_owned()), "{time}: {figures:?}");
            assert!(!figures.contains(&"22".to_owned()) && !figures.contains(&"12".to_owned()), "{figures:?}");
        }
        assert!(figures_of("Meeting at 9:30 and 12 stores").contains(&"12".to_owned()));
        assert!(!figures_of("Meeting at 9:30").contains(&"30".to_owned()));
    }

    fn started(node_id: &str, kind: &str) -> Json {
        json!({"type": "node_started", "frame": "", "node_id": node_id, "exec_id": node_id, "kind": kind,
               "title": node_id, "attempt": 1})
    }

    fn succeeded(node_id: &str, outputs: Json) -> Json {
        json!({"type": "node_succeeded", "frame": "", "node_id": node_id, "exec_id": node_id,
               "outputs": outputs, "elapsed_ms": 3})
    }

    /// The events of `examples/provenance/crm-report.yaml` of graphrt, with a made-up figure.
    fn crm_events() -> Vec<Json> {
        vec![
            json!({"type": "run_started", "run_id": "r1", "resumed": false}),
            started("totals", "code"),
            succeeded("totals", json!({"won_count": 3})),
            started("facts", "fact-set"),
            succeeded(
                "facts",
                json!({"facts": [
                    {"id": "won_value", "label": "Value of the deals won", "value": 245_500_000, "unit": "IDR",
                     "source": {"node": "totals", "query": "sum(value) where stage = won", "file": "deals.json",
                                "column": "value", "row": 3, "at": "2026-12-08T05:53:34Z"}},
                    {"id": "won_count", "label": "Deals won", "value": 3,
                     "source": {"node": "totals", "file": "deals.json"}},
                    {"id": "never_cited", "value": 9, "source": {"node": "totals"}},
                ]}),
            ),
            started("write", "llm"),
            succeeded(
                "write",
                json!({"grounded": false, "cited": ["won_value", "won_count"], "sources": "",
                       "unsupported": [{"field": "text", "number": "17", "sentence": "17 leads came in.",
                                        "reason": "unsourced", "message": "17 has no source: cite the fact it comes from, as [[id]]"}]}),
            ),
            json!({"type": "run_succeeded", "outputs": {}, "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0},
                   "handled_errors": 0, "elapsed_ms": 9}),
        ]
    }

    const ANSWER: &str = "We won 3 deals worth 245.5 million. 17 leads came in. Year 2026. A count of 9.";

    #[test]
    fn a_figure_of_the_answer_finds_the_fact_a_narrative_cited() {
        let found = read_provenance(&crm_events(), ANSWER).expect("the run has provenance");
        let numbers: Vec<&str> = found.sourced.iter().map(|figure| figure.number.as_str()).collect();
        assert!(numbers.contains(&"245.5 million"), "{numbers:?}");
        assert!(numbers.contains(&"3"), "{numbers:?}");
        let value =
            found.sourced.iter().find(|figure| figure.number == "245.5 million").map(|figure| figure.fact_ids.clone());
        assert_eq!(value, Some(vec!["won_value".to_owned()]));
        let fact = found.facts.iter().find(|fact| fact.id == "won_value").expect("the cited fact is sent");
        assert_eq!(fact.label.as_deref(), Some("Value of the deals won"));
        assert_eq!(fact.unit.as_deref(), Some("IDR"));
        assert_eq!(fact.source.node.as_deref(), Some("totals"));
        assert_eq!(fact.source.kind.as_deref(), Some("code"));
        assert_eq!(fact.source.file.as_deref(), Some("deals.json"));
        assert_eq!(fact.source.column.as_deref(), Some("value"));
        assert_eq!(fact.source.row.as_deref(), Some("3"));
        assert_eq!(fact.source.at.as_deref(), Some("2026-12-08T05:53:34Z"));
    }

    #[test]
    fn a_figure_without_a_source_is_flagged_with_the_runtimes_message() {
        let found = read_provenance(&crm_events(), ANSWER).expect("the run has provenance");
        assert_eq!(found.unsourced.len(), 1);
        assert_eq!(found.unsourced[0].number, "17");
        assert_eq!(found.unsourced[0].reason, "unsourced");
        assert!(found.unsourced[0].message.contains("no source"));
        assert!(found.sourced.iter().all(|figure| figure.number != "17"));
    }

    #[test]
    fn a_fact_no_narrative_cited_is_no_source() {
        let found = read_provenance(&crm_events(), ANSWER).expect("the run has provenance");
        assert!(found.sourced.iter().all(|figure| figure.number != "9"), "{found:?}");
        assert!(found.facts.iter().all(|fact| fact.id != "never_cited"));
    }

    #[test]
    fn a_run_without_facts_or_with_an_answer_of_no_figures_has_none() {
        let plain = vec![
            json!({"type": "run_started", "run_id": "r2", "resumed": false}),
            started("write", "llm"),
            succeeded("write", json!({"text": "hello"})),
        ];
        assert_eq!(read_provenance(&plain, "Won 2 deals"), None);
        assert_eq!(read_provenance(&crm_events(), "Nothing to report."), None);
    }

    #[test]
    fn an_event_this_build_does_not_know_is_skipped() {
        let mut events = crm_events();
        events.insert(1, json!({"type": "something_new", "data": 1}));
        assert!(read_provenance(&events, ANSWER).is_some());
    }

    #[test]
    fn the_provenance_of_a_stored_run_is_read_from_its_events() {
        use crate::storage::models::{AgentKind, NewAgent, RunTrigger};
        let database = crate::storage::Database::open_in_memory().expect("database");
        let agent = database
            .create_agent(NewAgent {
                name: "CRM report".into(),
                kind: AgentKind::Task,
                description: "Monthly report".into(),
                flow_yaml: "nodes: []".into(),
            })
            .expect("agent");
        let run = database.insert_run(&agent.id, 1, RunTrigger::Manual).expect("run");
        for event in crm_events() {
            database.append_run_event(&run.id, &event).expect("event");
        }
        let found = get_run_provenance(&database, &run.id, ANSWER).expect("read");
        assert_eq!(found.map(|found| found.sourced.len()), Some(2));
        assert!(get_run_provenance(&database, "ghost", ANSWER).is_err());
    }
}
