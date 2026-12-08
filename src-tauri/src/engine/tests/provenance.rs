//! The provenance of a run's figures, read from the events a real graphrt run stored: a
//! `fact-set` node, an `llm` node that cites its facts (`grounding.cite`) and a mock model.

use super::*;
use crate::run_provenance::get_run_provenance;

/// The CRM report of graphrt's `examples/provenance/crm-report.yaml`, with the model mocked.
const CRM_REPORT: &str = r#"
version: "1"
name: crm-report
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: deals, type: "array[object]", required: true }
    - id: totals
      type: code
      code_language: javascript
      code: |
        function main({ deals }) {
          const won = deals.filter((deal) => deal.stage === "won");
          return { won_count: won.length, won_value: won.reduce((sum, deal) => sum + deal.value, 0) };
        }
      variables: [{ variable: deals, value_selector: [start, deals] }]
      outputs:
        won_count: { type: number }
        won_value: { type: number }
    - id: facts
      type: fact-set
      facts:
        - id: won_count
          label: Deals won
          value: [totals, won_count]
          source: { file: deals.json, column: stage, query: "deals where stage = won" }
        - id: won_value
          label: Value of the deals won
          value: [totals, won_value]
          unit: IDR
          source: { file: deals.json, column: value, query: "sum(value) where stage = won" }
    - id: write
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "Write the summary. {{#facts.listing#}}" }
      grounding:
        check: numbers
        cite: { facts: [facts, facts] }
        on_fail: output
    - id: end
      type: end
      outputs:
        - { variable: report, value_selector: [write, text] }
  edges:
    - { source: start, target: totals }
    - { source: totals, target: facts }
    - { source: facts, target: write }
    - { source: write, target: end }
"#;

fn deals() -> serde_json::Value {
    json!({"deals": [
        {"stage": "won", "value": 100_500_000},
        {"stage": "won", "value": 145_000_000},
        {"stage": "won", "value": 0},
        {"stage": "lost", "value": 50_000_000},
    ]})
}

#[tokio::test]
async fn the_figures_of_a_run_that_cites_its_facts_have_their_sources() {
    let harness =
        harness_with_answers(&["We won 3 deals [[won_count]] worth 245.5 million [[won_value]]. Leads grew by 17."]);
    let agent = create_agent(&harness.db, CRM_REPORT);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, deals()).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let stored = harness.db.get_run(&run.id).unwrap();
    let answer = stored.outputs.as_ref().and_then(|outputs| outputs["report"].as_str()).unwrap_or_default().to_owned();
    assert!(answer.contains("245.5 million") && !answer.contains("[["), "{answer}");

    let provenance = get_run_provenance(&harness.db, &run.id, &answer).unwrap().expect("the run kept its facts");
    let sourced: Vec<&str> = provenance.sourced.iter().map(|figure| figure.number.as_str()).collect();
    assert_eq!(sourced, ["3", "245.5 million"]);
    assert_eq!(provenance.unsourced.iter().map(|figure| figure.number.as_str()).collect::<Vec<_>>(), ["17"]);
    let value = provenance.facts.iter().find(|fact| fact.id == "won_value").expect("the fact behind 245.5 million");
    assert_eq!(value.source.file.as_deref(), Some("deals.json"));
    assert_eq!(value.source.column.as_deref(), Some("value"));
    assert_eq!(value.source.query.as_deref(), Some("sum(value) where stage = won"));
    // Where the value was read: the data node, not the `fact-set` node that collected it.
    assert_eq!(value.source.node.as_deref(), Some("totals"));
    assert_eq!(value.source.kind.as_deref(), Some("code"));
    assert!(value.source.at.is_some(), "the time the value was collected");
}

#[tokio::test]
async fn a_run_without_facts_has_no_provenance() {
    let harness = harness_with_answers(&["We won 3 deals."]);
    let agent = create_agent(&harness.db, SIMPLE_ANSWER);
    let run =
        harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "How many deals?"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    assert_eq!(get_run_provenance(&harness.db, &run.id, "We won 3 deals.").unwrap(), None);
}

#[tokio::test]
async fn the_example_the_builder_shows_runs_and_keeps_a_source_for_every_cited_figure() {
    const EXAMPLE_FIGURES_WITH_SOURCES: &str = include_str!("../../../fixtures/flows/figures_with_sources.yaml");
    let harness = harness_with_answers(&["We won 3 deals [[won_count]] worth 245.5 million [[won_value]] in 2026."]);
    let agent = create_agent(&harness.db, EXAMPLE_FIGURES_WITH_SOURCES);
    let mut inputs = deals();
    inputs["week"] = json!("2026-W49");
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, inputs).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let stored = harness.db.get_run(&run.id).unwrap();
    let summary =
        stored.outputs.as_ref().and_then(|outputs| outputs["summary"].as_str()).unwrap_or_default().to_owned();
    // The text without markers, then one source line per cited fact.
    assert!(summary.starts_with("We won 3 deals worth 245.5 million in 2026."), "{summary}");
    assert!(summary.contains("Sources:") && summary.contains("won_count"), "{summary}");
    assert_eq!(stored.outputs.as_ref().map(|outputs| outputs["sourced"].clone()), Some(json!(true)));

    let provenance = get_run_provenance(&harness.db, &run.id, &summary).unwrap().expect("the run kept its facts");
    let sourced: Vec<&str> = provenance.sourced.iter().map(|figure| figure.number.as_str()).collect();
    // The source lines under the text repeat the value of each cited fact: they are sourced too.
    assert_eq!(sourced, ["3", "245.5 million", "245500000"]);
    assert!(provenance.unsourced.is_empty(), "{:?}", provenance.unsourced);
    let value = provenance.facts.iter().find(|fact| fact.id == "won_value").expect("the fact behind 245.5 million");
    assert_eq!(value.source.node.as_deref(), Some("totals"));
    assert_eq!(value.source.query.as_deref(), Some("sum of value where stage is won"));
}
