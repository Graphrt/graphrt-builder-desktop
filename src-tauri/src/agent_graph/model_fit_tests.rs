use serde_json::{json, Value as Json};

use super::*;

/// Steps as the app and its users write them, on models with rules.
const STEPS: &str = r#"# guided-plan: {"steps": 3}
# Notes of the person at the top.
version: "1"
name: fit
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true }, { variable: effort, type: text-input, required: false } ] }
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
      skills: [ reports ]
      context_window: { summarize: { model: { provider: anthropic, name: claude-opus-5-5, completion_params: { temperature: 0, thinking: { type: disabled } } } } }
    - id: think
      type: agent
      title: Think it over
      model: { provider: openai, name: gpt-6-luna, completion_params: { reasoning_effort: high } }
      query: "{{#start.q#}}"
    - id: asked
      type: llm
      model: { provider: openai, name: gpt-5.4, completion_params: { reasoning_effort: "{{#start.effort#}}", temperature: 0.2 } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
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
    - { source: helper, target: think }
    - { source: think, target: asked }
    - { source: asked, target: plain }
    - { source: plain, target: end }
"#;

fn node(document: &Json, id: &str) -> Json {
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone()
}

fn fixes_at(changes: &[FitChange], place: ModelPlace) -> Vec<(&str, &Fix)> {
    changes.iter().filter(|change| change.place == place).map(|c| (c.step_id.as_str(), &c.fix)).collect()
}

#[test]
fn each_model_keeps_only_what_it_takes_and_the_top_comments_stay() {
    crate::flow::compile_flow(STEPS).expect("a valid agent");
    let (fitted, changes) = fit_document(STEPS);
    crate::flow::compile_flow(&fitted).expect("still a valid agent");
    assert!(fitted.starts_with("# guided-plan: {\"steps\": 3}\n# Notes of the person at the top.\n"), "{fitted}");
    let document: Json = serde_saphyr::from_str(&fitted).unwrap();
    // Claude 4.7 and later: no temperature, no thinking budget; the output limit stays.
    assert_eq!(node(&document, "write")["model"]["completion_params"], json!({"max_tokens": 300}));
    // Sonnet 5.6 refuses a forced tool: the extractor reads the answer from text.
    assert_eq!(node(&document, "pick")["reasoning_mode"], "prompt");
    // gpt-5.4-mini: an agent step with skills sends tools, so no reasoning; the temperature is taken then.
    assert_eq!(
        node(&document, "helper")["model"]["completion_params"],
        json!({"reasoning_effort": "none", "temperature": 0.3})
    );
    // Its summary model is fitted too: Opus 5.5 takes neither a temperature nor thinking turned off.
    assert!(node(&document, "helper")["context_window"]["summarize"]["model"].get("completion_params").is_none());
    // An agent step without tools, skills, memory or helpers sends no tools: its reasoning level stays.
    assert_eq!(node(&document, "think")["model"]["completion_params"], json!({"reasoning_effort": "high"}));
    // A level given as a template is filled in per run: left alone, with the temperature it decides about.
    assert_eq!(
        node(&document, "asked")["model"]["completion_params"],
        json!({"reasoning_effort": "{{#start.effort#}}", "temperature": 0.2})
    );
    // A model without a rule is left as it is.
    assert_eq!(node(&document, "plain")["model"]["completion_params"], json!({"temperature": 0.2}));
    assert_eq!(
        fixes_at(&changes, ModelPlace::Step),
        [
            ("write", &Fix::RemoveSampling { setting: "temperature".into() }),
            ("write", &Fix::RemoveThinkingBudget),
            ("pick", &Fix::NoForcedTool),
            (
                "helper",
                &Fix::SetEffort {
                    key: EffortKey::ReasoningEffort,
                    from: Some("minimal".into()),
                    to: "none".into(),
                    tools: true
                }
            ),
        ]
    );
    assert_eq!(
        fixes_at(&changes, ModelPlace::Summary),
        [("helper", &Fix::RemoveSampling { setting: "temperature".into() }), ("helper", &Fix::RemoveThinkingOff)]
    );
    // The Claude backup would get the step's temperature: told, not changed (the step's own model takes it).
    assert_eq!(
        fixes_at(&changes, ModelPlace::Backup),
        [("helper", &Fix::RemoveSampling { setting: "temperature".into() })]
    );
    // A second pass changes nothing.
    assert_eq!(fit_document(&fitted).0, fitted);
}

#[test]
fn a_prompt_that_ends_with_an_assistant_message_is_named_not_changed() {
    let prefill = STEPS.replace(
        "        - { role: user, text: \"{{#start.q#}}\" }\n    - id: pick",
        "        - { role: user, text: \"{{#start.q#}}\" }\n        - { role: assistant, text: \"Answer:\" }\n    - id: pick",
    );
    let (fitted, changes) = fit_document(&prefill);
    let document: Json = serde_saphyr::from_str(&fitted).unwrap();
    assert_eq!(node(&document, "write")["prompt_template"][1]["role"], "assistant");
    assert!(changes.iter().any(|change| change.step_id == "write" && change.fix == Fix::EndsWithAssistant));
}

#[test]
fn a_document_without_rule_models_or_unreadable_is_returned_as_it_is() {
    let plain = STEPS
        .replace("claude-opus-5-5", "claude-opus-4-5")
        .replace("claude-sonnet-5-6", "claude-sonnet-4-5")
        .replace("gpt-5.4-mini", "gpt-4o-mini")
        .replace("gpt-6-luna", "gpt-4.1-mini")
        .replace("gpt-5.4,", "gpt-4.1,");
    let (same, changes) = fit_document(&plain);
    assert_eq!(same, plain);
    assert!(changes.iter().all(|change| change.place == ModelPlace::Backup), "{changes:?}");
    assert_eq!(fit_document("not: [a workflow").0, "not: [a workflow");
}

fn new_agent(db: &crate::storage::Database, flow_yaml: &str) -> crate::storage::models::Agent {
    db.create_agent(crate::storage::models::NewAgent {
        name: "Fit".into(),
        kind: crate::storage::models::AgentKind::Task,
        description: String::new(),
        flow_yaml: flow_yaml.into(),
    })
    .unwrap()
}

/// Saving keeps what the person or the builder wrote: the settings a model refuses are fitted per request on this
/// computer, and in the copy that goes online.
#[test]
fn saving_leaves_the_settings_as_they_are() {
    let db = crate::storage::Database::open_in_memory().unwrap();
    let agent = new_agent(&db, STEPS);
    assert_eq!(agent.flow_yaml, STEPS, "created as written");
    // The Nodes view.
    let edited = STEPS.replace("temperature: 0.3", "temperature: 0.4");
    let saved = db.update_agent_flow_from_version(&agent.id, agent.current_version, &edited, "edit").unwrap();
    assert_eq!(saved.flow_yaml, edited);
    // A change of the builder.
    let built = edited.replace("Find the city", "Find the town");
    let saved = db.update_agent_flow(&agent.id, &built, "builder").unwrap();
    assert_eq!(saved.flow_yaml, built);
}

/// A step moved to gpt-6-luna and back in the Nodes view keeps no setting of gpt-6-luna.
#[test]
fn a_step_moved_to_gpt_6_luna_and_back_has_no_leftover_setting() {
    let db = crate::storage::Database::open_in_memory().unwrap();
    let agent = new_agent(&db, STEPS);
    for (name, provider) in [("gpt-6-luna", "openai"), ("gpt-4.1-mini", "openai"), ("claude-haiku-4-5", "anthropic")] {
        let moved = STEPS.replace(
            "provider: openai\n        name: gpt-5.4-mini",
            &format!("provider: {provider}\n        name: {name}"),
        );
        let current = db.get_agent(&agent.id).unwrap();
        let saved = db.update_agent_flow_from_version(&agent.id, current.current_version, &moved, "edit").unwrap();
        let document: Json = serde_saphyr::from_str(&saved.flow_yaml).unwrap();
        assert_eq!(
            node(&document, "helper")["model"]["completion_params"],
            json!({"reasoning_effort": "minimal", "temperature": 0.3}),
            "{name}"
        );
    }
}

#[test]
fn a_step_moved_by_hand_to_openai_or_azure_leaves_thinking_out_of_the_online_copy() {
    for provider in ["openai", "azure-openai"] {
        let flow = format!(
            "version: \"1\"\nname: moved\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - id: write\n      type: llm\n      title: Write\n      model: {{ provider: {provider}, name: gpt-5.4-mini, completion_params: {{ temperature: 0.2, thinking: {{ type: disabled }} }} }}\n      prompt_template:\n        - {{ role: user, text: hi }}\n    - {{ id: end, type: end }}\n  edges:\n    - {{ source: start, target: write }}\n    - {{ source: write, target: end }}\n"
        );
        let (copy, changes) = fit_document(&flow);
        assert!(!copy.contains("thinking") && copy.contains("temperature: 0.2"), "{provider}: {copy}");
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!((changes[0].place, &changes[0].fix), (ModelPlace::Step, &Fix::RemoveThinkingOff));
    }
}
