use chrono::NaiveDate;

use super::*;

fn day(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a date")
}

/// Every step kind that calls a model, each place a model is named, and the providers that keep their own dates.
pub(crate) const EVERY_KIND: &str = r#"version: "1"
name: support
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: write
      type: llm
      title: Write the answer
      model: { provider: openai, name: gpt-4o-mini, completion_params: { temperature: 0.2, max_tokens: 300 } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - id: sort
      type: question-classifier
      model: { provider: openai, name: gpt-4.1-mini }
      query_variable_selector: [start, q]
      classes: [ { id: "1", name: order }, { id: "2", name: other } ]
    - id: pick
      type: parameter-extractor
      model: { provider: openai, name: gpt-4o-mini-2024-07-18 }
      query: ["start", "q"]
      parameters: [ { name: city, type: string, description: The city, required: true } ]
      instruction: Find the city
    - id: helper
      type: agent
      model:
        provider: anthropic
        name: claude-haiku-5-5
        fallbacks:
          - { provider: openai, name: gpt-4o }
          - { provider: azure-openai, name: gpt-4o-mini }
      query: "{{#start.q#}}"
      long_term_memory: { graph: { model: { provider: openai, name: gpt-4o-mini } } }
      context_window: { max_tokens: 6000, summarize: { model: { provider: gemini, name: gemini-2.5-flash } } }
    - id: credit
      type: llm
      model: { provider: graphrt, name: graphrt-auto }
      prompt_template:
        - { role: user, text: "{{#write.text#}}" }
    - id: company
      type: llm
      model: { provider: azure-openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "{{#write.text#}}" }
    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [write, text] } ] }
  edges:
    - { source: start, target: write }
    - { source: write, target: sort }
    - { source: sort, target: pick, handle: "1" }
    - { source: sort, target: pick, handle: "2" }
    - { source: pick, target: helper }
    - { source: helper, target: credit }
    - { source: credit, target: company }
    - { source: company, target: end }
"#;

#[test]
fn every_place_a_listed_model_is_named_is_found_with_its_date_replacement_and_prices() {
    crate::flow::compile_flow(EVERY_KIND).expect("the fixture is a valid agent");
    let found = closing_models(EVERY_KIND, day("2027-01-13")).unwrap();
    let names: Vec<&str> = found.iter().map(|model| model.closing.model.as_str()).collect();
    assert_eq!(names, ["gpt-4o-mini", "gpt-4.1-mini", "gpt-4o-mini-2024-07-18", "gpt-4o", "gemini-2.5-flash"]);
    let mini = &found[0];
    assert!(!mini.closing.closed, "the day before");
    assert_eq!(mini.closing.replacement, "gpt-5.4-mini");
    assert_eq!(mini.price, Some(Price { input: 0.15, output: 0.60 }));
    assert_eq!(mini.replacement_price, Some(Price { input: 0.75, output: 4.50 }));
    let places: Vec<(&str, ModelPlace)> = mini.steps.iter().map(|step| (step.id.as_str(), step.place)).collect();
    assert_eq!(places, [("write", ModelPlace::Step), ("helper", ModelPlace::Memory)]);
    assert_eq!(mini.steps[0].title.as_deref(), Some("Write the answer"));
    assert_eq!(found[3].steps[0].place, ModelPlace::Backup);
    assert_eq!(found[3].closing.replacement, "gpt-5.4");
    let summary = &found[4];
    assert_eq!(summary.steps[0].place, ModelPlace::Summary);
    assert!(summary.closing.closed, "Google answers it with another model since 2026-12-01");
    assert_eq!(summary.price, Some(Price { input: 0.30, output: 2.50 }), "the price of the model that answers");
    assert!(closing_models(EVERY_KIND, day("2027-01-14")).unwrap()[0].closing.closed);
}

#[test]
fn one_change_moves_every_listed_model_and_leaves_azure_and_graphrt_credit_alone() {
    let changed =
        replace_closing_models(EVERY_KIND, day("2027-01-13")).unwrap().expect("something to change").flow_yaml;
    crate::flow::compile_flow(&changed).expect("still a valid agent");
    assert!(closing_models(&changed, day("2027-02-26")).unwrap().is_empty(), "{changed}");
    let document: Json = serde_saphyr::from_str(&changed).unwrap();
    let node =
        |id: &str| document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone();
    assert_eq!(node("write")["model"]["name"], "gpt-5.4-mini");
    assert_eq!(node("write")["model"]["completion_params"]["max_tokens"], 300, "the other settings stay");
    assert_eq!(node("sort")["model"]["name"], "gpt-5.4-mini");
    assert_eq!(node("pick")["model"]["name"], "gpt-5.4-mini");
    assert_eq!(node("helper")["model"]["name"], "claude-haiku-5-5", "not listed");
    assert_eq!(node("helper")["model"]["fallbacks"][0]["name"], "gpt-5.4");
    assert_eq!(
        node("helper")["model"]["fallbacks"][1],
        serde_json::json!({"provider": "azure-openai", "name": "gpt-4o-mini"})
    );
    assert_eq!(node("helper")["long_term_memory"]["graph"]["model"]["name"], "gpt-5.4-mini");
    assert_eq!(node("helper")["context_window"]["summarize"]["model"]["name"], "gemini-3.5-flash-lite");
    assert_eq!(node("credit")["model"]["name"], "graphrt-auto");
    assert_eq!(node("company")["model"], serde_json::json!({"provider": "azure-openai", "name": "gpt-4o-mini"}));
    // Nothing listed: nothing to change.
    assert_eq!(replace_closing_models(&changed, day("2027-02-26")).unwrap(), None);
}

/// An agent on claude-opus-4-5, which works until 22 January 2027, with the settings the app's own builder writes.
const OPUS_4_5: &str = r#"version: "1"
name: opus
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: write
      type: llm
      title: Write the answer
      model: { provider: anthropic, name: claude-opus-4-5-20251101, completion_params: { temperature: 0.2, max_tokens: 300, thinking: { type: disabled } } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - id: lead
      type: llm
      title: Start the answer
      model: { provider: anthropic, name: claude-opus-4-5, completion_params: { temperature: 0.2 } }
      memory: { window: { enabled: false } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
        - { role: assistant, text: "Answer:" }
    - id: pick
      type: parameter-extractor
      title: Pull out the city
      model: { provider: anthropic, name: claude-opus-4-5 }
      query: [start, q]
      parameters: [ { name: city, type: string, description: The city, required: true } ]
      instruction: Find the city
    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [write, text] } ] }
  edges:
    - { source: start, target: write }
    - { source: write, target: lead }
    - { source: lead, target: pick }
    - { source: pick, target: end }
"#;

#[test]
fn switching_claude_drops_what_the_new_model_refuses_and_says_so() {
    let Replaced { flow_yaml: changed, changes, moves } =
        replace_closing_models(OPUS_4_5, day("2027-01-13")).unwrap().expect("listed");
    // The step left on its model is not a move; the dated name is the one that moved.
    assert_eq!(moves, ["claude-opus-4-5-20251101 to claude-opus-5-5", "claude-opus-4-5 to claude-opus-5-5"]);
    crate::flow::compile_flow(&changed).expect("still a valid agent");
    let document: Json = serde_saphyr::from_str(&changed).unwrap();
    let node =
        |id: &str| document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone();
    // No temperature, no "thinking off"; the output limit stays as it is, and the dialog says thinking counts in it.
    assert_eq!(
        node("write")["model"],
        serde_json::json!({"provider": "anthropic", "name": "claude-opus-5-5", "completion_params": {"max_tokens": 300}})
    );
    assert_eq!(node("pick")["reasoning_mode"], "prompt");
    // A prompt that ends with an assistant message stays on its model, untouched: only the person can rewrite it.
    assert_eq!(
        node("lead")["model"],
        serde_json::json!({"provider": "anthropic", "name": "claude-opus-4-5", "completion_params": {"temperature": 0.2}})
    );
    let fixes: Vec<(&str, &str, &Fix)> =
        changes.iter().map(|change| (change.step_id.as_str(), change.model.as_str(), &change.fix)).collect();
    assert_eq!(
        fixes,
        [
            ("write", "claude-opus-5-5", &Fix::RemoveSampling { setting: "temperature".into() }),
            ("write", "claude-opus-5-5", &Fix::RemoveThinkingOff),
            ("write", "claude-opus-5-5", &Fix::ThinkingCountsInMaxTokens { max_tokens: 300 }),
            ("lead", "claude-opus-5-5", &Fix::EndsWithAssistant),
            ("pick", "claude-opus-5-5", &Fix::NoForcedTool),
        ]
    );
    // The step left on its model is still on the list.
    let left = closing_models(&changed, day("2027-01-13")).unwrap();
    assert_eq!(
        left[0].steps,
        [ClosingStep { id: "lead".into(), title: Some("Start the answer".into()), place: ModelPlace::Step }]
    );
    // A document whose only listed step stays: nothing moves.
    let only_kept = OPUS_4_5.replace("claude-opus-4-5-20251101", "claude-opus-5-5").replace(
        "      model: { provider: anthropic, name: claude-opus-4-5 }\n      query",
        "      model: { provider: anthropic, name: claude-opus-5-5 }\n      query",
    );
    assert!(replace_closing_models(&only_kept, day("2027-01-13")).unwrap().expect("listed").moves.is_empty());
    // The dated name's price is the price of its model.
    let found = closing_models(OPUS_4_5, day("2027-01-13")).unwrap();
    assert_eq!(found[0].closing.model, "claude-opus-4-5-20251101");
    assert_eq!(found[0].price, Some(Price { input: 5.0, output: 25.0 }));
}

/// A step on an open model with a closed backup, memory and summary model.
const HELPERS_CLOSED: &str = r#"version: "1"
name: helpers
graph:
  nodes:
    - { id: start, type: start }
    - id: reply
      type: agent
      model: { provider: anthropic, name: claude-haiku-5-5, fallbacks: [ { provider: openai, name: gpt-4o-mini } ] }
      query: "{{#sys.query#}}"
      long_term_memory: { graph: { model: { provider: openai, name: gpt-4o } } }
      context_window: { summarize: { model: { provider: openai, name: gpt-4.1-mini } } }
    - { id: end, type: end, outputs: [] }
  edges:
    - { source: start, target: reply }
    - { source: reply, target: end }
"#;

#[test]
fn only_the_model_that_failed_is_named() {
    let after = day("2027-01-14");
    let refused = "model error: invalid_request_error: something the model does not take";
    // The step's own model is open: a 400 is not explained by its closed memory or summary model.
    assert_eq!(closed_model_of_failure(HELPERS_CLOSED, "reply", "model_bad_request", refused, after), None);
    // Anthropic was down, graphrt asked the backup, and OpenAI answered 404: graphrt names the backup it tried last.
    let backup = "after anthropic/claude-haiku-5-5 (server error 529); openai/gpt-4o-mini: The model `gpt-4o-mini` does not exist";
    let failure =
        closed_model_of_failure(HELPERS_CLOSED, "reply", "model_bad_request", backup, after).expect("the backup");
    assert_eq!((failure.model.as_str(), failure.replacement.as_str()), ("gpt-4o-mini", "gpt-5.4-mini"));
    assert_eq!(failure.provider_message, "The model `gpt-4o-mini` does not exist");
    assert_eq!(closed_model_of_failure(HELPERS_CLOSED, "reply", "model_bad_request", backup, day("2027-01-13")), None);
    // Its own closed model, with a money limit: graphrt stops before the call because the model has no price.
    let own = HELPERS_CLOSED.replace("name: claude-haiku-5-5", "name: claude-sonnet-4-5");
    let failure = closed_model_of_failure(&own, "reply", "price_missing", "the run has a cost budget and ...", after)
        .expect("the closed model");
    assert_eq!(failure.model, "claude-sonnet-4-5");
    // graphrt's words, not Anthropic's: Anthropic was never asked.
    assert_eq!(failure.provider_message, "");
    assert!(!closed_model_message(&failure).contains("said"), "{}", closed_model_message(&failure));
    assert_eq!(
        closed_model_of_failure(&own, "reply", "model_bad_request", refused, after).map(|f| f.model),
        Some("claude-sonnet-4-5".to_owned())
    );
    assert_eq!(closed_model_of_failure(&own, "reply", "timeout", refused, after), None);
}

/// graphrt names the model that failed as `provider/model: `: a name only counts where it starts, so Azure
/// OpenAI's `azure-openai/gpt-4o-mini` is never read as OpenAI's `openai/gpt-4o-mini`, in either order.
#[test]
fn an_azure_refusal_is_never_blamed_on_openai() {
    let flow = |main: &str, backup: &str| {
        format!(
            "version: \"1\"\nname: pair\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - {{ id: write, type: llm, model: {{ provider: {main}, name: gpt-4o-mini, fallbacks: [ {{ provider: {backup}, name: gpt-4o-mini }} ] }}, prompt_template: [ {{ role: user, text: hi }} ] }}\n    - {{ id: end, type: end, outputs: [] }}\n  edges:\n    - {{ source: start, target: write }}\n    - {{ source: write, target: end }}\n"
        )
    };
    let after = day("2027-01-20");
    let azure_main = flow("azure-openai", "openai");
    let refused = "bad request: azure-openai/gpt-4o-mini: Unsupported parameter";
    assert_eq!(closed_model_of_failure(&azure_main, "write", "model_bad_request", refused, after), None);
    let openai_main = flow("openai", "azure-openai");
    let backup_refused = "after openai/gpt-4o-mini (server error); azure-openai/gpt-4o-mini: refused";
    assert_eq!(closed_model_of_failure(&openai_main, "write", "model_bad_request", backup_refused, after), None);
    let openai_refused = "after azure-openai/gpt-4o-mini (server error); openai/gpt-4o-mini: The model does not exist";
    let blamed = closed_model_of_failure(&azure_main, "write", "model_bad_request", openai_refused, after).unwrap();
    assert_eq!((blamed.provider.as_str(), blamed.model.as_str()), ("openai", "gpt-4o-mini"));
}

/// DeepSeek retired `deepseek-chat` (the Flash model without thinking) and `deepseek-reasoner` (the Flash model
/// thinking) on 24 July 2026: both move to `deepseek-flash`, which thinks by default.
const DEEPSEEK_OLD: &str = r#"version: "1"
name: deepseek
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: write
      type: llm
      title: Write the answer
      model: { provider: deepseek, name: deepseek-chat, completion_params: { temperature: 0.2, max_tokens: 300 } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - id: think
      type: llm
      title: Think it through
      model: { provider: deepseek, name: deepseek-reasoner, completion_params: { max_tokens: 4000 } }
      prompt_template:
        - { role: user, text: "{{#write.text#}}" }
    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [think, text] } ] }
  edges:
    - { source: start, target: write }
    - { source: write, target: think }
    - { source: think, target: end }
"#;

#[test]
fn deepseek_chat_moves_with_thinking_off_and_deepseek_reasoner_keeps_thinking() {
    let found = closing_models(DEEPSEEK_OLD, day("2026-12-29")).unwrap();
    assert!(found.iter().all(|model| model.closing.closed && model.closing.replacement == "deepseek-flash"));
    // The app knows no DeepSeek price: the note says so.
    assert!(found.iter().all(|model| model.price.is_none() && model.replacement_price.is_none()));
    let Replaced { flow_yaml: changed, changes, moves } =
        replace_closing_models(DEEPSEEK_OLD, day("2026-12-29")).unwrap().expect("listed");
    assert_eq!(moves, ["deepseek-chat to deepseek-flash", "deepseek-reasoner to deepseek-flash"]);
    crate::flow::compile_flow(&changed).expect("still a valid agent");
    let document: Json = serde_saphyr::from_str(&changed).unwrap();
    let node =
        |id: &str| document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone();
    assert_eq!(
        node("write")["model"]["completion_params"],
        serde_json::json!({"temperature": 0.2, "max_tokens": 300, "thinking": {"type": "disabled"}})
    );
    assert_eq!(
        node("think")["model"],
        serde_json::json!({"provider": "deepseek", "name": "deepseek-flash", "completion_params": {"max_tokens": 4000}})
    );
    let fixes: Vec<(&str, &Fix)> = changes.iter().map(|change| (change.step_id.as_str(), &change.fix)).collect();
    // The reasoner keeps thinking; its limit is named, as for any move to a model that thinks by default.
    assert_eq!(
        fixes,
        [
            ("write", &Fix::TurnThinkingOff { tools: false }),
            ("think", &Fix::ThinkingCountsInMaxTokens { max_tokens: 4000 })
        ]
    );
    assert!(closing_models(&changed, day("2026-12-29")).unwrap().is_empty());
}

#[test]
fn a_backup_that_refuses_the_prompt_does_not_hide_the_step_own_move() {
    // The step's replacement takes a prompt that ends with an Assistant message, its backup's replacement does not.
    let flow = OPUS_4_5.replace(
        "      model: { provider: anthropic, name: claude-opus-4-5, completion_params: { temperature: 0.2 } }\n      memory",
        "      model: { provider: openai, name: gpt-4o-mini, fallbacks: [ { provider: anthropic, name: claude-sonnet-4-5 } ] }\n      memory",
    );
    assert!(flow.contains("claude-sonnet-4-5"), "the step with the prefill got its backup");
    let replaced = replace_closing_models(&flow, day("2027-01-13")).unwrap().expect("listed");
    assert!(replaced.moves.contains(&"gpt-4o-mini to gpt-5.4-mini".to_owned()), "{:?}", replaced.moves);
    assert!(replaced.moves.contains(&"claude-sonnet-4-5 to claude-sonnet-5-6".to_owned()), "{:?}", replaced.moves);
    let lead: Vec<(&ModelPlace, &Fix)> = replaced
        .changes
        .iter()
        .filter(|change| change.step_id == "lead")
        .map(|change| (&change.place, &change.fix))
        .collect();
    assert_eq!(lead, [(&ModelPlace::Backup, &Fix::EndsWithAssistant)]);
    assert!(replaced.flow_yaml.contains("name: gpt-5.4-mini"), "{}", replaced.flow_yaml);
}

#[test]
fn a_deepseek_chat_backup_is_said_to_think_and_an_openai_backup_of_a_step_with_thinking_is_named() {
    // An OpenAI step with deepseek-chat as backup: the backup now thinks, and only that can be said.
    let backup = DEEPSEEK_OLD.replace(
        "model: { provider: deepseek, name: deepseek-chat, completion_params: { temperature: 0.2, max_tokens: 300 } }",
        "model: { provider: openai, name: gpt-5.4-mini, completion_params: { max_tokens: 300 }, fallbacks: [ { provider: deepseek, name: deepseek-chat } ] }",
    );
    let replaced = replace_closing_models(&backup, day("2026-12-29")).unwrap().expect("listed");
    let write: Vec<(&ModelPlace, &str, &Fix)> = replaced
        .changes
        .iter()
        .filter(|change| change.step_id == "write")
        .map(|change| (&change.place, change.model.as_str(), &change.fix))
        .collect();
    assert_eq!(write, [(&ModelPlace::Backup, "deepseek-flash", &Fix::BackupThinks)]);
    // A deepseek-chat step with an Azure OpenAI backup: the step gets thinking off, which the backup does not know.
    let azure = DEEPSEEK_OLD.replace(
        "completion_params: { temperature: 0.2, max_tokens: 300 } }",
        "completion_params: { temperature: 0.2, max_tokens: 300 }, fallbacks: [ { provider: azure-openai, name: my-gpt } ] }",
    );
    let replaced = replace_closing_models(&azure, day("2026-12-29")).unwrap().expect("listed");
    let write: Vec<(&ModelPlace, &str, &Fix)> = replaced
        .changes
        .iter()
        .filter(|change| change.step_id == "write")
        .map(|change| (&change.place, change.model.as_str(), &change.fix))
        .collect();
    assert_eq!(
        write,
        [
            (&ModelPlace::Step, "deepseek-flash", &Fix::TurnThinkingOff { tools: false }),
            (&ModelPlace::Backup, "my-gpt", &Fix::RemoveThinkingOff),
        ]
    );
    // The online check names it too.
    let (_, online) = super::super::model_fit::fit_document(&replaced.flow_yaml);
    assert!(online.iter().any(|change| change.place == ModelPlace::Backup && change.model == "my-gpt"), "{online:?}");
}

#[test]
fn a_deepseek_chat_backup_of_a_tool_step_is_not_said_to_think() {
    // With tools this computer turns the backup's thinking off: only that line, not that it thinks.
    let flow = "version: \"1\"\nname: tools\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - id: ask\n      type: agent\n      title: Ask\n      model: { provider: openai, name: gpt-5.4-mini, fallbacks: [ { provider: deepseek, name: deepseek-chat } ] }\n      query: Go\n      tools: [\"agents/helper\"]\n    - { id: end, type: end }\n  edges:\n    - { source: start, target: ask }\n    - { source: ask, target: end }\n";
    let replaced = replace_closing_models(flow, day("2026-12-29")).unwrap().expect("listed");
    let fixes: Vec<(&ModelPlace, &Fix)> = replaced.changes.iter().map(|change| (&change.place, &change.fix)).collect();
    assert_eq!(fixes, [(&ModelPlace::Backup, &Fix::TurnThinkingOff { tools: true })]);
}

/// What the provider said, without graphrt's labels: "bad request" (an unknown model is no bad request), the round
/// or item of a loop or iteration, and the models a step with backups tried before.
#[test]
fn the_provider_words_lose_graphrts_labels() {
    let answer = "The model `gpt-4o-mini` does not exist or you do not have access to it.";
    let words = |error: &str| provider_words(error, "openai", "gpt-4o-mini").to_owned();
    assert_eq!(words(&format!("bad request: {answer}")), answer);
    assert_eq!(words(&format!("bad request: openai/gpt-4o-mini: {answer}")), answer);
    assert_eq!(
        words(&format!(
            "bad request: after anthropic/claude-haiku-5-5 (server error 529); openai/gpt-4o-mini: {answer}"
        )),
        answer
    );
    assert_eq!(words(&format!("iteration item 3 failed: bad request: {answer}")), answer);
    assert_eq!(words(&format!("loop round 12 failed: bad request: {answer}")), answer);
    assert_eq!(words("Model Not Exist"), "Model Not Exist");
    // Only labels at the start, and only whole ones.
    assert_eq!(words("iteration item x failed: no"), "iteration item x failed: no");
    assert_eq!(words("The request was a bad request: no"), "The request was a bad request: no");
}

#[test]
fn the_sentence_quotes_the_provider_without_the_bad_request_label() {
    let failure = ClosedModelFailure {
        provider: "openai".into(),
        model: "gpt-4o-mini".into(),
        closes: day("2027-01-14"),
        replacement: "gpt-5.4-mini".into(),
        workflow: None,
        helper: None,
        provider_message: "The model `gpt-4o-mini` does not exist".into(),
    };
    assert_eq!(
        closed_model_message(&failure),
        "OpenAI shut down the model gpt-4o-mini on 14 January 2027, so this step can no longer run. Open the agent and \
         switch its steps to gpt-5.4-mini. OpenAI said: The model `gpt-4o-mini` does not exist"
    );
}

/// The run's own error and an item's error lose graphrt's kind and "bad request" label; other errors stay.
#[test]
fn people_never_read_bad_request_for_an_unknown_model() {
    let answer = "The model `gpt-4o-mni` does not exist";
    assert_eq!(without_bad_request_label(&format!("model_bad_request: bad request: {answer}")), answer);
    assert_eq!(without_bad_request_label(&format!("bad request: {answer}")), answer);
    assert_eq!(
        without_bad_request_label(&format!("iteration item 2 failed: bad request: {answer}")),
        format!("iteration item 2 failed: {answer}")
    );
    assert_eq!(
        without_bad_request_label("model_auth: authentication failed: wrong key"),
        "model_auth: authentication failed: wrong key"
    );
    assert_eq!(without_bad_request_label("http: 400 bad request: nope"), "http: 400 bad request: nope");
    assert_eq!(
        without_bad_request_label("iteration item x failed: bad request: y"),
        "iteration item x failed: bad request: y"
    );
}
