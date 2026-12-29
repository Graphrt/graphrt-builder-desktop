//! Every chatbot reply is checked against the business's facts before a customer reads it.
//!
//! The check is graphrt's `grounding` of the `llm` node (`graphrt_llm::nodes::grounding`), so
//! it runs the same in this app and on `graphrt serve` (the online copy). This module only
//! switches it on, in one place for every chatbot flow: the overlay of each reply
//! ([`super::overlay`]), whatever path built the flow (guided or full) and whether it answers
//! from knowledge or not.
//!
//! - **Which steps**: every `llm` step whose text an `answer` step sends.
//! - **The facts** (what a reply may state):
//!   - the owner's own words: what they asked the builder for, every change they asked for,
//!     and the setup's "What it should do" ([`owner_facts`]);
//!   - the knowledge passages the reply was written from (the step's own `context`, or the
//!     passages the host looked up, [`PASSAGES_NAME`]);
//!   - what the flow's own lookups found: outputs of steps that are not models (a web lookup, a
//!     plugin operation, a knowledge search), and texts made only from those.
//!
//!   The step's prompt is not a fact: the builder's model wrote it, and in round 5 it wrote
//!   "120,000 KES" into the notes of a bakery whose price list says "120k".
//! - **The customer's words** may give numbers ("for my 5 kg"), never facts.
//! - **When nothing the facts hold is left**, the customer reads [`unknown_reply`] and, when the
//!   "the answer is not in the knowledge" hand-off rule is on, the owner gets the chat
//!   (`conversations::bot` reads the step's `grounded` output).
//!
//! The setup's "Check replies against the facts" switches it off (on by default).

use std::collections::{HashMap, HashSet};

use graphrt_core::Workflow;
use serde_json::{json, Value as Json};

use crate::error::AppResult;
use crate::storage::models::{Agent, BuilderMessageRole};
use crate::storage::Database;

/// `sys` (or `env`) value holding [`owner_facts`].
pub const FACTS_NAME: &str = "chatbot_facts";
/// `sys` value holding the passages the host looked up for this reply.
pub const PASSAGES_NAME: &str = "chatbot_passages";
/// `sys` (or `env`) value holding [`unknown_reply`].
pub const UNKNOWN_REPLY_NAME: &str = "chatbot_unknown_reply";

/// Steps whose outputs a model wrote: they are never facts.
const MODEL_KINDS: &[&str] = &["llm", "agent", "question-classifier", "parameter-extractor"];
/// Steps that only reshape what they read: facts when everything they read is.
const RESHAPING_KINDS: &[&str] =
    &["template-transform", "variable-aggregator", "variable-assigner", "code", "list-operator"];
/// Steps whose outputs are no lookup's: the customer's message, branches, approvals, memory.
const NOT_FOUND_KINDS: &[&str] = &[
    "start",
    "answer",
    "end",
    "if-else",
    "human-input",
    "assigner",
    "iteration",
    "loop",
    "iteration-start",
    "loop-start",
    "loop-end",
];

/// Sets `grounding` on every `llm` step an `answer` step sends the text of, reading the
/// facts and the reply for "I don't know" from `namespace` (`sys` here, `env` online). A step
/// that already has its own `grounding` keeps it. Returns the ids of the steps checked.
pub fn ground_replies(workflow: &mut Workflow, namespace: &str) -> Vec<String> {
    let kinds: HashMap<String, String> =
        workflow.graph.nodes.iter().map(|node| (node.id.clone(), node.kind.clone())).collect();
    let configs: HashMap<String, Json> =
        workflow.graph.nodes.iter().map(|node| (node.id.clone(), Json::Object(node.config.clone()))).collect();
    let start_inputs: Vec<Json> = workflow
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind == "start")
        .flat_map(|node| {
            let id = node.id.clone();
            node.config
                .get("variables")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(|variable| variable.get("variable").and_then(Json::as_str))
                .map(move |name| json!([id, name]))
                .collect::<Vec<_>>()
        })
        .collect();
    let replying: HashSet<String> = workflow
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind == "answer")
        .flat_map(|node| references(&Json::Object(node.config.clone())))
        .filter(|(step, output)| output == "text" && kinds.get(step).is_some_and(|kind| kind == "llm"))
        .map(|(step, _)| step)
        .collect();
    let mut grounded = Vec::new();
    for node in workflow.graph.nodes.iter_mut().filter(|node| replying.contains(&node.id)) {
        if node.config.contains_key("grounding") {
            continue;
        }
        let mut facts = vec![json!([namespace, FACTS_NAME])];
        // Passages the host looked up (online the copy's own retrieval step gives them as `context`).
        if namespace == "sys" {
            facts.push(json!(["sys", PASSAGES_NAME]));
        }
        let prompt = Json::Object(node.config.clone());
        for (step, output) in references(&prompt) {
            let selector = json!([step, output]);
            if is_found(&step, &kinds, &configs, &mut HashSet::new()) && !facts.contains(&selector) {
                facts.push(selector);
            }
        }
        let mut customer = start_inputs.clone();
        customer.push(json!(["sys", "query"]));
        let online = namespace == super::overlay::ENV_NAMESPACE;
        let mut confirm = confirm_mode(node.config.get("model"), online);
        if confirm == "model" {
            if let Some((key, value)) = check_without_thinking(&node.config) {
                if online && has_backup_without_thinking_field(&node.config) {
                    // Online nothing leaves `thinking` out of an OpenAI or Azure OpenAI backup's request: no check
                    // rather than a refused backup.
                    confirm = "off";
                } else if let Some(Json::Object(params)) = node
                    .config
                    .get_mut("model")
                    .and_then(Json::as_object_mut)
                    .map(|model| model.entry("completion_params").or_insert_with(|| json!({})))
                {
                    params.insert(key.to_owned(), value);
                }
            }
        }
        node.config.insert(
            "grounding".into(),
            json!({
                "facts": facts,
                "customer": customer,
                "fallback": format!("{{{{#{namespace}.{UNKNOWN_REPLY_NAME}#}}}}"),
                "confirm": confirm,
            }),
        );
        grounded.push(node.id.clone());
    }
    grounded
}

/// graphrt asks the step's own model, with its settings, to confirm doubted sentences in 30 to 128 tokens
/// (`14 * sentences + 16`). A model that thinks by default (deepseek-flash) spends them on thinking and confirms nothing,
/// so the overlay's copy of the step asks without thinking where the model's rule says how (`model_rules::app_thinking_off`),
/// unless the step sets thinking or a reasoning level itself. The saved agent is not changed. Online, with an OpenAI or
/// Azure OpenAI backup, the check is off instead (see [`ground_replies`]).
fn check_without_thinking(config: &serde_json::Map<String, Json>) -> Option<(&'static str, Json)> {
    let model = config.get("model")?.as_object()?;
    let text = |field: &str| model.get(field).and_then(Json::as_str).map(str::to_owned);
    let (provider, name) = (text("provider")?, text("name")?);
    let off = crate::model_rules::app_thinking_off(&provider, &name)?;
    let sets_its_own = match model.get("completion_params") {
        None => false,
        Some(Json::Object(params)) => {
            ["thinking", "reasoning_effort", "effort"].iter().any(|own| params.contains_key(*own))
        }
        Some(_) => true,
    };
    (!sets_its_own).then_some(off)
}

/// The step has an OpenAI or Azure OpenAI backup, which graphrt sends the step's `thinking` to and which does not
/// know it.
fn has_backup_without_thinking_field(config: &serde_json::Map<String, Json>) -> bool {
    config.get("model").and_then(|model| model.get("fallbacks")).and_then(Json::as_array).is_some_and(|backups| {
        backups
            .iter()
            .any(|backup| matches!(backup.get("provider").and_then(Json::as_str), Some("openai" | "azure-openai")))
    })
}

/// Whether the step's model is asked about sentences the words check left out (graphrt's
/// `confirm: model`), so that a true sentence in other words or another language than the facts
/// (a policy PDF in Indonesian, a question in English) is not left out. One short call (the
/// facts numbered, the model names the one that says each doubted sentence), only for replies
/// the words check doubts; numbers, days, addresses and the customer's own premises never go to
/// it.
///
/// Only for cloud models, not for a model on this computer: measured with llama3.2 on a CPU, the call took 3 to 20
/// seconds and named facts for made-up sentences ("eco-friendly detergent"), while gpt-4o-mini
/// took under a second and named the right fact or none.
///
/// Online (`online`) also not for a model that refuses the temperature 0 graphrt sends with that call: on this
/// computer each request is fitted to its model (`model_rules::RuleFittedModel`), online nothing fits it, and the
/// refused call would leave out every doubted sentence. This goes once graphrt's reply check sends only what the
/// model takes.
fn confirm_mode(model: Option<&Json>, online: bool) -> &'static str {
    #[cfg(test)]
    if let Ok(mode) = std::env::var("GRAPHRT_EVAL_CONFIRM") {
        return if mode == "off" { "off" } else { "model" };
    }
    use crate::credentials::ModelProvider;
    let provider = model.and_then(|model| model.get("provider")).and_then(Json::as_str).unwrap_or_default();
    // Cloud APIs only: a coding CLI on this computer starts a whole session for each call.
    let cloud = [
        ModelProvider::Openai,
        ModelProvider::Anthropic,
        ModelProvider::Gemini,
        ModelProvider::Deepseek,
        ModelProvider::AzureOpenai,
        ModelProvider::Bedrock,
    ];
    if !cloud.iter().any(|cloud| cloud.registry_name() == provider) || (online && refuses_temperature(model)) {
        "off"
    } else {
        "model"
    }
}

/// The step's model refuses a temperature with the settings the step sends (`model_rules`).
fn refuses_temperature(model: Option<&Json>) -> bool {
    let text = |value: Option<&Json>| value.and_then(Json::as_str).map(str::to_owned);
    let (Some(provider), Some(name)) =
        (text(model.and_then(|model| model.get("provider"))), text(model.and_then(|model| model.get("name"))))
    else {
        return false;
    };
    let Some(rule) = crate::model_lifecycle::rule_for(&provider, &name) else { return false };
    use crate::model_rules::{EffortKey, Fix, Settings};
    let params = model.and_then(|model| model.get("completion_params"));
    let own = |key: &str| params.and_then(|params| params.get(key));
    // The check asks with the step's settings as the online copy fits them (a temperature there asks for none).
    let mut reasoning_effort = text(own("reasoning_effort"));
    let fitted = Settings {
        temperature: own("temperature").is_some(),
        reasoning_effort: reasoning_effort.clone(),
        effort: text(own("effort")),
        ..Settings::default()
    };
    for fix in crate::model_rules::decide(rule, &fitted) {
        if let Fix::SetEffort { key: EffortKey::ReasoningEffort, to, .. } = fix {
            reasoning_effort = Some(to);
        }
    }
    let settings = Settings { temperature: true, reasoning_effort, effort: text(own("effort")), ..Settings::default() };
    // Any change means the call as graphrt sends it is refused: the temperature itself, or the reasoning the
    // model does by default.
    !crate::model_rules::decide(rule, &settings).is_empty()
}

/// Whether the outputs of `step` are something a lookup found (see the module docs).
fn is_found(
    step: &str,
    kinds: &HashMap<String, String>,
    configs: &HashMap<String, Json>,
    visiting: &mut HashSet<String>,
) -> bool {
    let Some(kind) = kinds.get(step) else { return false };
    if MODEL_KINDS.contains(&kind.as_str()) || NOT_FOUND_KINDS.contains(&kind.as_str()) {
        return false;
    }
    if !RESHAPING_KINDS.contains(&kind.as_str()) {
        return true;
    }
    if !visiting.insert(step.to_owned()) {
        return false;
    }
    let read = configs.get(step).map(references).unwrap_or_default();
    !read.is_empty() && read.iter().all(|(source, _)| is_found(source, kinds, configs, visiting))
}

/// The `(step, output)` pairs `config` reads: `{{#step.output#}}` in its texts and
/// `[step, output]` selectors. `sys`, `env` and `conversation` values are not steps.
fn references(config: &Json) -> Vec<(String, String)> {
    let mut found = Vec::new();
    collect_references(config, &mut found);
    found.retain(|(step, _)| !matches!(step.as_str(), "sys" | "env" | "conversation"));
    found
}

fn collect_references(value: &Json, found: &mut Vec<(String, String)>) {
    match value {
        Json::String(text) => {
            let mut rest = text.as_str();
            while let Some(start) = rest.find("{{#") {
                rest = &rest[start + 3..];
                let Some(end) = rest.find("#}}") else { break };
                let mut parts = rest[..end].split('.');
                if let (Some(step), Some(output)) = (parts.next(), parts.next()) {
                    found.push((step.to_owned(), output.to_owned()));
                }
                rest = &rest[end + 3..];
            }
        }
        Json::Array(items) => {
            if let [Json::String(step), Json::String(output), ..] = items.as_slice() {
                found.push((step.clone(), output.clone()));
            }
            items.iter().for_each(|item| collect_references(item, found));
        }
        Json::Object(fields) => fields.values().for_each(|item| collect_references(item, found)),
        _ => {}
    }
}

/// The owner's own words about the business: what they asked the builder for, each change
/// they asked for since, and the setup's "What it should do".
///
/// # Errors
/// Storage errors.
pub fn owner_facts(db: &Database, agent: &Agent, instructions: &str) -> AppResult<String> {
    let mut texts = vec![agent.description.trim().to_owned()];
    for message in db.list_builder_messages(&agent.id)? {
        if message.role == BuilderMessageRole::User && !texts.contains(&message.text.trim().to_owned()) {
            texts.push(message.text.trim().to_owned());
        }
    }
    // The setup starts from the description: the same words once.
    if !texts.iter().any(|text| text == instructions.trim()) {
        texts.push(instructions.trim().to_owned());
    }
    texts.retain(|text| !text.is_empty());
    Ok(texts.join("\n\n"))
}

/// What the customer reads when the reply held nothing the facts hold, in their language when
/// it can be told (Indonesian or English), otherwise in both.
pub fn unknown_reply(customer_message: Option<&str>, hands_over: bool) -> String {
    let indonesian = if hands_over {
        "Maaf, saya belum punya info itu. Pemilik akan segera membalas."
    } else {
        "Maaf, saya belum punya info itu."
    };
    let english = if hands_over {
        "Sorry, I don't have that information yet. The owner will reply soon."
    } else {
        "Sorry, I don't have that information yet."
    };
    match customer_message.map(language_of) {
        Some(Some(Language::Indonesian)) => indonesian.to_owned(),
        Some(Some(Language::English)) => english.to_owned(),
        _ => format!("{indonesian} / {english}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Indonesian,
    English,
}

/// Indonesian or English, by the common words of `text`; `None` when neither shows.
fn language_of(text: &str) -> Option<Language> {
    const INDONESIAN: &[&str] = &[
        "apa",
        "apakah",
        "berapa",
        "bisa",
        "ada",
        "yang",
        "dan",
        "di",
        "ke",
        "untuk",
        "saya",
        "kak",
        "kami",
        "harga",
        "buka",
        "tidak",
        "gak",
        "nggak",
        "dong",
        "ya",
        "mau",
        "boleh",
        "kapan",
        "gimana",
        "bagaimana",
        "ini",
        "itu",
        "sudah",
        "belum",
        "dengan",
        "jam",
        "hari",
        "tolong",
        "mohon",
        "kalau",
        "pakai",
    ];
    const ENGLISH: &[&str] = &[
        "what", "how", "is", "are", "do", "does", "can", "the", "a", "you", "your", "i", "my", "much", "when", "where",
        "open", "price", "have", "for", "of", "to", "and", "it", "this", "that", "please", "will", "would",
    ];
    let words: Vec<String> =
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    let count = |list: &[&str]| words.iter().filter(|word| list.contains(&word.as_str())).count();
    let (indonesian, english) = (count(INDONESIAN), count(ENGLISH));
    match indonesian.cmp(&english) {
        std::cmp::Ordering::Greater => Some(Language::Indonesian),
        std::cmp::Ordering::Less => Some(Language::English),
        std::cmp::Ordering::Equal => None,
    }
}

/// The passages the host looked up, as one text for [`PASSAGES_NAME`].
pub fn passages_text<'a>(passages: impl IntoIterator<Item = &'a str>) -> String {
    passages.into_iter().collect::<Vec<_>>().join("\n\n")
}

/// What the chatbots of the conversation tests are told: the facts their scripted replies state.
#[cfg(test)]
pub const TEST_FACTS: &str = "Answer customers of our cake shop. Facts the replies of these tests state: brownies Rp 90.000, kue cokelat, ada diskon 10%, buka sampai jam 9 (jam sembilan), ongkir sesuai jarak, pesanan formal, foto lokasi acara, menu, dua kotak, jawaban pertama dan kedua, the summary of your order, a file, paket nasi box, Sari, kue lapis legit dibuat dengan resep keluarga.";

#[cfg(test)]
mod tests {
    use super::*;

    /// A full-path chatbot: a knowledge search, a lookup shortened by a template, a model that
    /// decides the hand-off, and the reply.
    const FLOW: &str = r#"
version: "1"
name: chatbot
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: message, type: paragraph, required: true }
    - id: search
      type: knowledge-retrieval
      query_variable_selector: [start, message]
      dataset_ids: ["Menu"]
    - id: rates
      type: http-request
      method: get
      url: "https://rates.example/today"
    - id: shorten
      type: template-transform
      template: "{{ body[:200] }}"
      variables:
        - { variable: body, value_selector: [rates, body] }
    - id: decide
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "Hand over? {{#start.message#}}" }
    - id: notes
      type: template-transform
      template: "{{ answer }}"
      variables:
        - { variable: answer, value_selector: [decide, text] }
    - id: write_reply
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      context: { enabled: true, variable_selector: [search, result] }
      prompt_template:
        - { role: system, text: "We deliver for free. Rates: {{#shorten.output#}}. Notes: {{#notes.output#}}. {{#context#}}" }
        - { role: user, text: "{{#start.message#}}" }
    - id: reply
      type: answer
      answer: "{{#write_reply.text#}}"
    - id: end
      type: end
      outputs: []
  edges:
    - { source: start, target: search }
    - { source: search, target: rates }
    - { source: rates, target: shorten }
    - { source: shorten, target: decide }
    - { source: decide, target: notes }
    - { source: notes, target: write_reply }
    - { source: write_reply, target: reply }
    - { source: reply, target: end }
"#;

    fn grounded(flow: &str, namespace: &str) -> (Vec<String>, Json) {
        let mut workflow = Workflow::parse(flow).unwrap();
        let steps = ground_replies(&mut workflow, namespace);
        (steps, serde_json::from_str(&workflow.to_json().unwrap()).unwrap())
    }

    fn step<'a>(document: &'a Json, id: &str) -> &'a Json {
        document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap()
    }

    #[test]
    fn the_step_an_answer_sends_is_checked_against_the_owner_and_what_lookups_found() {
        let (steps, document) = grounded(FLOW, "sys");
        assert_eq!(steps, ["write_reply"], "the hand-off model is not a reply");
        let grounding = &step(&document, "write_reply")["grounding"];
        // The lookup's shortened text is a fact; the notes another model wrote are not, nor is the prompt.
        assert_eq!(
            grounding["facts"],
            json!([["sys", "chatbot_facts"], ["sys", "chatbot_passages"], ["shorten", "output"], ["search", "result"]])
        );
        assert_eq!(grounding["customer"], json!([["start", "message"], ["sys", "query"]]));
        assert_eq!(grounding["fallback"], "{{#sys.chatbot_unknown_reply#}}");
        assert_eq!(grounding["confirm"], "model", "a cloud model confirms what the words check doubts");
        assert!(step(&document, "decide").get("grounding").is_none());
    }

    #[test]
    fn the_online_copy_reads_its_texts_from_env_and_a_local_model_confirms_nothing() {
        let local = FLOW.replace(
            "provider: openai, name: gpt-4o-mini }\n      context",
            "provider: ollama, name: llama3.2 }\n      context",
        );
        let (_, document) = grounded(&local, "env");
        let grounding = &step(&document, "write_reply")["grounding"];
        assert_eq!(grounding["facts"][0], json!(["env", "chatbot_facts"]));
        assert!(!grounding["facts"].as_array().unwrap().contains(&json!(["sys", "chatbot_passages"])));
        assert_eq!(grounding["fallback"], "{{#env.chatbot_unknown_reply#}}");
        assert_eq!(grounding["confirm"], "off");
    }

    /// graphrt's reply check asks the step's model with temperature 0. Online nothing fits that request, so a model
    /// that refuses it is never asked there: the online copy sends no such second request.
    #[test]
    fn online_a_model_that_refuses_a_temperature_confirms_nothing() {
        for (model, online) in [
            ("provider: anthropic, name: claude-opus-5-5 }", "off"),
            ("provider: openai, name: gpt-6-luna }", "off"),
            // With a temperature the online copy asks gpt-6-luna for no reasoning: the check's call goes too.
            ("provider: openai, name: gpt-6-luna, completion_params: { temperature: 0.3 } }", "model"),
            ("provider: openai, name: gpt-5.4-mini }", "model"),
        ] {
            let flow = FLOW
                .replace("provider: openai, name: gpt-4o-mini }\n      context", &format!("{model}\n      context"));
            let (_, document) = grounded(&flow, "env");
            assert_eq!(step(&document, "write_reply")["grounding"]["confirm"], online, "{model}");
            // On this computer each request is fitted to its model: the check asks it.
            let (_, document) = grounded(&flow, "sys");
            assert_eq!(step(&document, "write_reply")["grounding"]["confirm"], "model", "{model}");
        }
    }

    /// The check asks the reply's model in 30 to 128 tokens: deepseek-flash would spend them on thinking.
    #[test]
    fn a_deepseek_flash_reply_is_checked_without_thinking_in_the_overlay_only() {
        let on = |model: &str| {
            FLOW.replace("provider: openai, name: gpt-4o-mini }\n      context", &format!("{model}\n      context"))
        };
        for namespace in ["sys", "env"] {
            let flow = on("provider: deepseek, name: deepseek-flash }");
            let (_, document) = grounded(&flow, namespace);
            let reply = step(&document, "write_reply");
            assert_eq!(reply["grounding"]["confirm"], "model", "{namespace}");
            assert_eq!(reply["model"]["completion_params"], json!({"thinking": {"type": "disabled"}}), "{namespace}");
            // A step that sets its own thinking or level keeps it; other models are not touched.
            let own = on("provider: deepseek, name: deepseek-flash, completion_params: { reasoning_effort: high } }");
            let (_, document) = grounded(&own, namespace);
            assert_eq!(
                step(&document, "write_reply")["model"]["completion_params"],
                json!({"reasoning_effort": "high"})
            );
            let (_, document) = grounded(&on("provider: openai, name: gpt-5.4-mini }"), namespace);
            assert!(step(&document, "write_reply")["model"].get("completion_params").is_none());
        }
        // Online an OpenAI or Azure OpenAI backup would get `thinking`, which it does not know: no check there.
        for backup in ["openai", "azure-openai"] {
            let flow = on(&format!(
                "provider: deepseek, name: deepseek-flash, fallbacks: [ {{ provider: {backup}, name: gpt-5.4-mini }} ] }}"
            ));
            let (_, document) = grounded(&flow, "env");
            let reply = step(&document, "write_reply");
            assert_eq!(reply["grounding"]["confirm"], "off", "{backup}");
            assert!(reply["model"].get("completion_params").is_none(), "{backup}");
            // On this computer the backup's request leaves it out (`model_rules::fit_request`): the check stays.
            let (_, document) = grounded(&flow, "sys");
            assert_eq!(step(&document, "write_reply")["grounding"]["confirm"], "model", "{backup}");
        }
        // The saved text is only read: the overlay works on its own copy.
        let flow = on("provider: deepseek, name: deepseek-flash }");
        let workflow = Workflow::parse(&flow).unwrap();
        let mut copy = workflow.clone();
        ground_replies(&mut copy, "sys");
        assert!(!workflow.to_json().unwrap().contains("disabled"));
    }

    #[test]
    fn a_step_with_its_own_grounding_keeps_it() {
        let own = FLOW.replace(
            "      context: { enabled: true, variable_selector: [search, result] }",
            "      context: { enabled: true, variable_selector: [search, result] }\n      grounding: { fallback: \"?\" }",
        );
        let (steps, document) = grounded(&own, "sys");
        assert!(steps.is_empty());
        assert_eq!(step(&document, "write_reply")["grounding"], json!({ "fallback": "?" }));
    }

    #[test]
    fn the_unknown_reply_speaks_the_customers_language() {
        assert_eq!(
            unknown_reply(Some("Berapa harga nasi box?"), true),
            "Maaf, saya belum punya info itu. Pemilik akan segera membalas."
        );
        assert_eq!(unknown_reply(Some("How much is the cake?"), false), "Sorry, I don't have that information yet.");
        assert!(unknown_reply(Some("👍"), true).contains(" / "), "both when the language cannot be told");
        assert!(unknown_reply(None, true).contains(" / "));
    }

    #[test]
    fn the_owners_words_are_the_request_its_changes_and_the_setup() {
        let db = Database::open_in_memory().unwrap();
        let agent = db
            .create_agent(crate::storage::models::NewAgent {
                name: "Laundry".into(),
                kind: crate::storage::models::AgentKind::Chatbot,
                description: "Laundry 8k per kg.".into(),
                flow_yaml: FLOW.into(),
            })
            .unwrap();
        db.add_builder_messages(
            &agent.id,
            &[
                crate::storage::models::NewBuilderMessage::user_request("Laundry 8k per kg.", Some(1)),
                crate::storage::models::NewBuilderMessage::user_request("Express is now 15k per kg.", Some(1)),
            ],
        )
        .unwrap();
        let facts = owner_facts(&db, &agent, "Laundry 8k per kg.").unwrap();
        assert_eq!(facts, "Laundry 8k per kg.\n\nExpress is now 15k per kg.");
        assert!(owner_facts(&db, &agent, "Be kind.").unwrap().ends_with("Be kind."));
    }
}
