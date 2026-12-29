//! What leaves this app for the Graphrt router: the only place that writes the recordings the
//! estimate and the cheaper model comparison post.
//!
//! A recording holds the prompts, the answers, what the tools gave back and the text of
//! documents. The router needs far less, so every line sent is built NEW from chosen fields of a
//! model call. Nothing is ever copied from a recorded line and then trimmed: a field the recording
//! format gains later can therefore never leave by accident.
//!
//! Two forms:
//! - [`sizes_only`], for `POST /estimate` and `/savings/plan`: per model call the model name, its
//!   `max_tokens` and the usage figures. A call without usage gets a filler of `x` of the same
//!   number of characters as its prompt, so the router's guess from the prompt size stays the same.
//! - [`for_comparison`], for `/savings/recommend`: in addition the step name, the joined answer
//!   text and the tool calls the AI asked for (name and arguments), which the router compares.
//!
//! The reading copies the router's own (Graphrt/graphrt-router `src/savings/recording.rs`,
//! `read_call` and `string_chars`): the largest value of each usage field over the deltas, one line
//! per call, the characters of every string in `input.messages` and `input.tools` except the
//! values of the keys `role`, `type` and `id`, counted as characters and not bytes. Keep the two in
//! step.

use std::borrow::Cow;

use graphrt_record::{Kind, Recording, Rules};
use serde_json::{json, Map, Value};

/// The header of a recording of format version 1, the only one the router reads.
const HEADER: &str = r#"{"graphrt_recording":1}"#;

/// One tool call the AI asked for, with its streamed pieces joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolAsk {
    pub name: String,
    /// The arguments as text, as the model wrote them.
    pub arguments: String,
}

/// One recorded model call, read for the router.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelCall {
    /// The step that made the call, when the recording says.
    pub node: Option<String>,
    /// The position of the call in the recording, from 1: the router's label when there is no step.
    pub seq: u64,
    pub model: String,
    pub max_tokens: Option<u64>,
    /// `(prompt_tokens, completion_tokens)`, the largest of each over the call.
    pub usage: Option<(u64, u64)>,
    /// Characters of the prompt, as the router counts them.
    pub prompt_chars: u64,
    /// The answer text, joined.
    pub text: String,
    pub tools: Vec<ToolAsk>,
}

impl ModelCall {
    /// The name of the step for a person: the recorded step, or `call-<seq>` as the router says.
    pub fn step(&self) -> String {
        self.node.clone().unwrap_or_else(|| format!("call-{}", self.seq))
    }
}

/// `provider/name` and `name` are the same model, as the router compares them.
fn bare(model: &str) -> &str {
    model.rsplit_once('/').map_or(model, |(_, name)| name)
}

/// Whether two model names name the same model, by the router's rule.
pub fn same_model(a: &str, b: &str) -> bool {
    bare(a) == bare(b)
}

/// Characters of every string in a JSON value, except the values of the keys `role`, `type` and
/// `id` (labels, not prompt text). The router's `string_chars`.
fn string_chars(value: Option<&Value>) -> u64 {
    fn walk(value: &Value, total: &mut u64) {
        match value {
            Value::String(text) => {
                *total = total.saturating_add(u64::try_from(text.chars().count()).unwrap_or(u64::MAX));
            }
            Value::Array(items) => items.iter().for_each(|item| walk(item, total)),
            Value::Object(map) => map
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "role" | "type" | "id"))
                .for_each(|(_, item)| walk(item, total)),
            _ => {}
        }
    }
    let mut total = 0;
    if let Some(value) = value {
        walk(value, &mut total);
    }
    total
}

fn read_call(seq: u64, node: Option<&str>, input: &Value, output: Option<&Value>) -> ModelCall {
    let mut call = ModelCall {
        node: node.map(str::to_owned),
        seq,
        model: input.get("model").and_then(Value::as_str).unwrap_or_default().to_owned(),
        max_tokens: input.get("max_tokens").and_then(Value::as_u64),
        usage: None,
        prompt_chars: string_chars(input.get("messages")).saturating_add(string_chars(input.get("tools"))),
        text: String::new(),
        tools: Vec::new(),
    };
    let deltas =
        output.and_then(|output| output.get("deltas")).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut asked: Vec<(u64, ToolAsk)> = Vec::new();
    for delta in deltas {
        // The same order of checks as the router: a delta with text is text, else usage, else a tool call.
        if let Some(text) = delta.get("text").and_then(Value::as_str) {
            call.text.push_str(text);
        } else if let Some(usage) = delta.get("usage") {
            let field = |name: &str| usage.get(name).and_then(Value::as_u64).unwrap_or(0);
            let (prompt, completion) = call.usage.unwrap_or((0, 0));
            call.usage = Some((prompt.max(field("prompt_tokens")), completion.max(field("completion_tokens"))));
        } else if let Some(piece) = delta.get("tool_call") {
            let index = piece.get("index").and_then(Value::as_u64).unwrap_or(0);
            let slot = match asked.iter().position(|(at, _)| *at == index) {
                Some(slot) => slot,
                None => {
                    asked.push((index, ToolAsk { name: String::new(), arguments: String::new() }));
                    asked.len() - 1
                }
            };
            if let Some((_, tool)) = asked.get_mut(slot) {
                if let Some(name) = piece.get("name").and_then(Value::as_str) {
                    tool.name.push_str(name);
                }
                if let Some(arguments) = piece.get("arguments").and_then(Value::as_str) {
                    tool.arguments.push_str(arguments);
                }
            }
        }
    }
    call.tools = asked.into_iter().map(|(_, tool)| tool).collect();
    call
}

/// The model calls of a recording, in the order they were made.
pub fn model_calls(recording: &Recording) -> Vec<ModelCall> {
    recording
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.kind == Kind::Model)
        .map(|(index, entry)| {
            // A recording written by Graphrt numbers its lines from 1; one written by hand may
            // leave `seq` out, and then the router counts the lines, as here.
            let seq =
                if entry.seq == 0 { u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1) } else { entry.seq };
            read_call(seq, entry.node.as_deref(), &entry.input, entry.output.as_ref())
        })
        .collect()
}

fn usage_delta((prompt, completion): (u64, u64)) -> Value {
    json!({"usage": {"prompt_tokens": prompt, "completion_tokens": completion}})
}

/// The `input` of a line: the model, and when the call has no usage, its output limit and a
/// filler as long as its prompt.
fn sized_input(call: &ModelCall, with_limit: bool) -> Map<String, Value> {
    let mut input = Map::new();
    input.insert("model".into(), json!(call.model));
    if with_limit {
        if let Some(max) = call.max_tokens {
            input.insert("max_tokens".into(), json!(max));
        }
    }
    if call.usage.is_none() {
        let filler = usize::try_from(call.prompt_chars).unwrap_or(usize::MAX);
        input.insert("messages".into(), json!("x".repeat(filler)));
    }
    input
}

fn lines(lines: impl Iterator<Item = Value>) -> String {
    std::iter::once(HEADER.to_owned()).chain(lines.map(|line| line.to_string())).collect::<Vec<_>>().join("\n")
}

/// The recording for `/estimate` and `/savings/plan`: model names, output limits and usage
/// figures (or a filler of `x`), one line per call, nothing else.
pub fn sizes_only(calls: &[ModelCall]) -> String {
    lines(calls.iter().map(|call| {
        let deltas: Vec<Value> = call.usage.map(usage_delta).into_iter().collect();
        json!({"kind": "model", "input": sized_input(call, true), "output": {"deltas": deltas}})
    }))
}

/// The mask the second removal writes, one for the original run and one for a candidate. When the
/// joined text had a secret or a credential line taken out, the router must not see two different
/// answers as the same (`Token: 111` and `Token: 222` would both read `Token: [redacted]`), so the
/// two sides get different masks and such a step is kept.
/// The router also compares the numbers in long answers, so the masks hold rare numbers, not 1 and 2, which a
/// numbered list has anyway.
const ORIGINAL_MASK: &str = "[redacted 7100001]";
const CANDIDATE_MASK: &str = "[redacted 7100002]";

/// `text` with saved secrets and credential lines taken out again, every mask written as `mask`.
fn scrubbed(rules: &Rules, text: &str, mask: &str) -> String {
    match rules.scrub_text(text) {
        Cow::Borrowed(same) => same.to_owned(),
        Cow::Owned(changed) => {
            changed.replace(graphrt_core::value::SECRET_MASK, mask).replace(graphrt_record::rules::REDACTED, mask)
        }
    }
}

/// The answer text and the tool calls of a call, with saved secrets taken out again: the recorder
/// removes them per streamed piece, and joining the pieces can make a split secret whole.
fn answer_deltas(call: &ModelCall, rules: &Rules, mask: &str) -> Vec<Value> {
    let scrub = |text: &str| scrubbed(rules, text, mask);
    let mut deltas = Vec::new();
    if !call.text.is_empty() {
        deltas.push(json!({"text": scrub(&call.text)}));
    }
    for (index, tool) in call.tools.iter().enumerate() {
        deltas.push(json!({"tool_call": {
            "index": index,
            "name": scrub(&tool.name),
            "arguments": scrub(&tool.arguments),
        }}));
    }
    deltas
}

fn comparison_line(call: &ModelCall, rules: &Rules, original: bool) -> Value {
    let mut line = Map::new();
    line.insert("kind".into(), json!("model"));
    match &call.node {
        Some(node) => line.insert("node".into(), json!(node)),
        None => line.insert("seq".into(), json!(call.seq)),
    };
    // An original call without usage is priced by the router from its output limit and prompt
    // size; a candidate's is priced from the original's, so it needs neither.
    let input = if original {
        sized_input(call, call.usage.is_none())
    } else {
        let mut input = Map::new();
        input.insert("model".into(), json!(call.model));
        input
    };
    line.insert("input".into(), Value::Object(input));
    let mut deltas = answer_deltas(call, rules, if original { ORIGINAL_MASK } else { CANDIDATE_MASK });
    deltas.extend(call.usage.map(usage_delta));
    line.insert("output".into(), json!({"deltas": deltas}));
    Value::Object(line)
}

/// The original run for `/savings/recommend`: per model call the step, the model, the usage (or
/// the output limit and a filler), the answer text and the tool calls. `secrets` are taken out of
/// the answers and the tool arguments once more.
pub fn for_comparison(calls: &[ModelCall], secrets: &[String]) -> String {
    let rules = scrub_rules(secrets);
    lines(calls.iter().map(|call| comparison_line(call, &rules, true)))
}

/// A candidate's recording for `/savings/recommend`: only the calls made on `model` (the router
/// reads no others), in the same form as [`for_comparison`] without output limit or filler.
pub fn candidate_for_comparison(calls: &[ModelCall], model: &str, secrets: &[String]) -> String {
    let rules = scrub_rules(secrets);
    lines(calls.iter().filter(|call| same_model(&call.model, model)).map(|call| comparison_line(call, &rules, false)))
}

/// The removal rules for `secrets`: each value as it is, and as it is written inside a JSON string
/// (tool arguments and JSON answers write a quote, a backslash or a line break escaped).
fn scrub_rules(secrets: &[String]) -> Rules {
    let mut values = crate::recordings::secrets_worth_scrubbing(secrets.to_vec());
    let escaped: Vec<String> = values
        .iter()
        .filter_map(|value| serde_json::to_string(value).ok())
        .map(|quoted| quoted[1..quoted.len().saturating_sub(1)].to_owned())
        .filter(|escaped| !values.contains(escaped))
        .collect();
    values.extend(escaped);
    Rules::new(&[], &[]).with_secrets(values)
}
