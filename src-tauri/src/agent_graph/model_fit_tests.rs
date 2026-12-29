use serde_json::{json, Value as Json};

use super::*;

/// Steps as the app and its users write them, on models with rules.
const STEPS: &str = r#"# guided-plan: {"steps": 3}
# Notes of the person at the top.
version: "1"
name: fit
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: write
      type: llm
      title: Write the answer
      model: { provider: anthropic, name: claude-opus-5-5, completion_params: { temperature: 0.2, max_tokens: 300, thinking: { type: enabled, budget_tokens: 2000 } } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - id: pick
      type: parameter-extractor
      title: Pull out the city
      model: { provider: anthropic, name: claude-sonnet-5-6 }
      query: [start, q]
      parameters: [ { name: city, type: string, description: The city, required: true } ]
      instruction: Find the city
    - id: helper
      type: agent
      model:
        provider: openai
        name: gpt-5.4-mini
        completion_params: { reasoning_effort: minimal, temperature: 0.3 }
        fallbacks: [ { provider: anthropic, name: claude-haiku-5-5 } ]
      query: "{{#start.q#}}"
    - id: plain
      type: llm
      model: { provider: openai, name: gpt-4o-mini, completion_params: { temperature: 0.2 } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [write, text] } ] }
  edges:
    - { source: start, target: write }
    - { source: write, target: pick }
    - { source: pick, target: helper }
    - { source: helper, target: plain }
    - { source: plain, target: end }
"#;

fn node(document: &Json, id: &str) -> Json {
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone()
}

#[test]
fn each_step_keeps_only_what_its_model_takes_and_the_top_comments_stay() {
    crate::flow::compile_flow(STEPS).expect("a valid agent");
    let (fitted, changes) = fit_document(STEPS);
    crate::flow::compile_flow(&fitted).expect("still a valid agent");
    assert!(fitted.starts_with("# guided-plan: {\"steps\": 3}\n# Notes of the person at the top.\n"), "{fitted}");
    let document: Json = serde_saphyr::from_str(&fitted).unwrap();
    // Claude 4.7 and later: no temperature, no thinking budget; the output limit stays.
    assert_eq!(node(&document, "write")["model"]["completion_params"], json!({"max_tokens": 300}));
    // Sonnet 5.6 refuses a forced tool: the extractor reads the answer from text.
    assert_eq!(node(&document, "pick")["reasoning_mode"], "prompt");
    // gpt-5.4-mini: an agent step sends tools, so no reasoning; the temperature is taken then.
    assert_eq!(
        node(&document, "helper")["model"]["completion_params"],
        json!({"reasoning_effort": "none", "temperature": 0.3})
    );
    // A model without a rule is left as it is.
    assert_eq!(node(&document, "plain")["model"]["completion_params"], json!({"temperature": 0.2}));
    let fixed: Vec<(&str, &Fix)> =
        changes.iter().filter(|change| !change.backup).map(|c| (c.step_id.as_str(), &c.fix)).collect();
    assert_eq!(
        fixed,
        [
            ("write", &Fix::RemoveSampling { setting: "temperature".into() }),
            ("write", &Fix::RemoveThinkingBudget),
            ("pick", &Fix::NoForcedTool),
            (
                "helper",
                &Fix::SetEffort { key: EffortKey::ReasoningEffort, from: Some("minimal".into()), to: "none".into() }
            ),
        ]
    );
    // The Claude backup would get the step's temperature: told, not changed (the step's own model takes it).
    let backup: Vec<&FitChange> = changes.iter().filter(|change| change.backup).collect();
    assert_eq!(backup.len(), 1, "{changes:?}");
    assert_eq!(
        (backup[0].model.as_str(), &backup[0].fix),
        ("claude-haiku-5-5", &Fix::RemoveSampling { setting: "temperature".into() })
    );
    // A second pass changes nothing.
    assert_eq!(fit_document(&fitted).0, fitted);
}

#[test]
fn a_document_without_rule_models_or_unreadable_is_returned_as_it_is() {
    let plain = STEPS.replace("claude-opus-5-5", "claude-opus-4-5").replace("claude-sonnet-5-6", "claude-sonnet-4-5");
    let plain = plain.replace("gpt-5.4-mini", "gpt-4o-mini");
    let (same, changes) = fit_document(&plain);
    assert_eq!(same, plain);
    assert!(changes.iter().all(|change| change.backup), "{changes:?}");
    assert_eq!(fit_document("not: [a workflow").0, "not: [a workflow");
}

#[test]
fn saving_fits_the_document_whoever_wrote_it() {
    let db = crate::storage::Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "Fit".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: String::new(),
            flow_yaml: STEPS.into(),
        })
        .unwrap();
    let document: Json = serde_saphyr::from_str(&agent.flow_yaml).unwrap();
    assert_eq!(node(&document, "pick")["reasoning_mode"], "prompt");
    // The Nodes view saves through the same place.
    let edited = STEPS.replace("claude-opus-5-5", "claude-opus-4-5");
    let saved = db.update_agent_flow_from_version(&agent.id, agent.current_version, &edited, "edit").unwrap();
    let document: Json = serde_saphyr::from_str(&saved.flow_yaml).unwrap();
    assert_eq!(node(&document, "write")["model"]["completion_params"]["temperature"], 0.2, "Opus 4.5 takes it");
}
