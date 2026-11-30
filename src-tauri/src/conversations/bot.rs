//! One bot turn: runs the chatbot's workflow for one customer message.
//!
//! Inputs: the start input `message`, `sys.query` (same text),
//! `sys.conversation_id`, `sys.user_id` (the customer handle), the stored
//! `conversation.*` variables and the chatbot setup's `sys` values
//! (`crate::chatbot_setup::reply`). Files the customer attached arrive as `sys.files`
//! (trusted file values of the conversation's workspace, `crate::agent_files`), and
//! the files the steps made are collected from their `files` outputs and the run's
//! outputs. graphrt does not keep conversation variables
//! between runs; the host does, so the values the run writes (`variable_updated`
//! events) are merged back and returned for storage.
//!
//! The reply is the answer text assembled in template order by graphrt's
//! [`ResponseAssembler`], falling back to the `answer` output. End outputs
//! `handoff`, `handoff_reason`, `summary` and `suggested_reply` follow the
//! hand-off convention described in `guides/chatbot.md`.
//!
//! UI blocks (cards, charts, tables, KPI tiles, diagrams) follow the Run result rule: the
//! blocks in the run's outputs when there are any, otherwise the blocks the steps produced
//! (a `ui-render` node, an agent's `ui` output), in the order they finished.

use std::time::{Duration, Instant};

use futures::StreamExt;
use graphrt_core::response::ResponseAssembler;
use graphrt_core::value::File;
use graphrt_core::{Engine, Event, IndexMap, RunInput, Selector, Value};
use serde_json::{Map, Value as Json};

use super::models::Conversation;
use crate::agent_files::cards::workspace_references_in;
use crate::error::{AppError, AppResult};
use crate::knowledge::retrieval::{passage_pages, KNOWLEDGE_RETRIEVAL_KIND};

/// The error of a bot turn whose steps stopped to wait for an approval (or a person's
/// input): the conversation is handed to the owner, who answers in the Inbox.
pub const PAUSED_RUN_MESSAGE: &str = "the chatbot's steps wait for an approval, which a chat cannot give";

/// Output of `agent`, `tool` and `answer` steps holding the files they made.
const STEP_FILES_OUTPUT: &str = "files";
/// Start input carrying the customer's message.
pub const MESSAGE_INPUT: &str = "message";
/// End output that hands the chat to the owner when truthy.
pub const HANDOFF_OUTPUT: &str = "handoff";
/// End output explaining the hand-off (`order_to_confirm`, `asked_for_person`, `not_sure` or plain words).
pub const HANDOFF_REASON_OUTPUT: &str = "handoff_reason";
/// Hand-off reason: the customer asked for a person.
pub const ASKED_FOR_PERSON_REASON: &str = "asked_for_person";
/// Hand-off reason: the answer is not in the knowledge.
pub const NOT_SURE_REASON: &str = "not_sure";
/// Hand-off reason: an order is ready for the owner to confirm.
pub const ORDER_TO_CONFIRM_REASON: &str = "order_to_confirm";
/// Hand-off reason: the customer sounds upset.
pub const SOUNDS_UPSET_REASON: &str = "sounds_upset";
/// Optional end output: a short summary of the customer and their order.
pub const SUMMARY_OUTPUT: &str = "summary";
/// Optional end output: a reply the owner can send with one click.
pub const SUGGESTED_REPLY_OUTPUT: &str = "suggested_reply";

/// What one bot turn produced.
#[derive(Debug, Clone, PartialEq)]
pub struct BotTurn {
    /// Text for the customer; empty when the workflow answered nothing.
    pub reply_text: String,
    /// `Some` when the workflow asked to hand the chat to the owner.
    pub handoff: Option<Handoff>,
    /// Every `conversation.*` variable after the run (JSON object).
    pub variables: Json,
    pub summary: Option<String>,
    pub suggested_reply: Option<String>,
    /// Passages the flow's own knowledge-retrieval steps found, in order.
    pub retrieved_sources: Vec<RetrievedSource>,
    /// Source names shown under the reply (filled by the host from the setup).
    pub citations: Vec<String>,
    /// `workspace:` references of the files the turn's steps made, in order (the host
    /// looks each up in the conversation's workspace before showing it).
    pub produced_file_references: Vec<String>,
    /// UI blocks the turn produced, not yet validated (see `super::visuals`).
    pub visuals: Vec<Json>,
    /// What the reply check did, when a step's reply was checked against the facts and it
    /// left something out, asked the model, or the reply says it does not know
    /// (`crate::chatbot_setup::grounding`).
    pub reply_check: Option<ReplyCheck>,
}

/// A reply the check against the facts changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyCheck {
    /// The reply as the model wrote it.
    pub draft: String,
    /// The sentences left out, each with why.
    pub left_out: Vec<String>,
    /// Nothing the facts hold was left: the customer got "I don't have that information yet".
    pub fell_back: bool,
    /// The reply says it does not know something the customer asked.
    pub admits_unknown: bool,
    /// Sentences the model confirmed after the words check doubted them.
    pub confirmed: Vec<String>,
    /// Tokens of the confirming call (prompt, completion), when there was one.
    pub check_tokens: Option<(u64, u64)>,
}

impl ReplyCheck {
    /// Reads the outputs of an `llm` step with `grounding`; `None` when it left nothing out.
    fn from_outputs(outputs: &graphrt_core::Variables) -> Option<Self> {
        let fell_back = match outputs.get("grounded")? {
            Value::Bool(grounded) => !grounded,
            _ => return None,
        };
        let left_out: Vec<String> = match outputs.get("unsupported").map(Value::to_json) {
            Some(Json::Array(items)) => items
                .iter()
                .filter_map(|item| {
                    let sentence = item.get("sentence")?.as_str()?;
                    let reason = item.get("reason").and_then(Json::as_str).unwrap_or_default();
                    Some(format!("{sentence} ({reason})"))
                })
                .collect(),
            _ => Vec::new(),
        };
        let confirmed: Vec<String> = match outputs.get("confirmed").map(Value::to_json) {
            Some(Json::Array(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
            _ => Vec::new(),
        };
        let check_tokens = outputs.get("check_usage").map(Value::to_json).map(|usage| {
            let tokens = |name: &str| usage.get(name).and_then(Json::as_u64).unwrap_or(0);
            (tokens("prompt_tokens"), tokens("completion_tokens"))
        });
        let admits_unknown = matches!(outputs.get("unknown"), Some(Value::Bool(true)));
        if !fell_back && !admits_unknown && left_out.is_empty() && check_tokens.is_none() {
            return None;
        }
        let draft = outputs.get("draft").map(Value::to_text).unwrap_or_default();
        Some(Self { draft, left_out, fell_back, admits_unknown, confirmed, check_tokens })
    }
}

/// Where one passage the bot was given comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrievedSource {
    pub knowledge_base_id: String,
    /// File or page name, e.g. `menu.pdf`.
    pub source_name: String,
    /// PDF pages of the passage (ascending), empty when unknown.
    pub pages: Vec<u32>,
}

impl RetrievedSource {
    /// Reads one hit of a `knowledge-retrieval` step's `result` output.
    fn from_result_item(item: &Json) -> Option<Self> {
        let knowledge_base_id = item.get("dataset_id")?.as_str()?.to_owned();
        let metadata = item.get("metadata").and_then(Json::as_object);
        let source_name = metadata
            .and_then(|metadata| metadata.get("source_name"))
            .and_then(Json::as_str)
            .or_else(|| item.get("title").and_then(Json::as_str))
            .filter(|name| !name.trim().is_empty())?
            .to_owned();
        let pages = metadata.map(passage_pages).unwrap_or_default();
        Some(Self { knowledge_base_id, source_name, pages })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub reason: Option<String>,
}

/// Shortest gap between two reply drafts, so a fast model does not flood the UI.
pub const DRAFT_INTERVAL: Duration = Duration::from_millis(50);

/// Runs `engine` for `message_text` and collects the reply.
///
/// `on_draft` receives the reply assembled so far while model tokens stream in
/// (the first text at once, then at most once per [`DRAFT_INTERVAL`]), so the
/// UI can show the answer as it is written instead of after the whole run.
///
/// # Errors
/// `Workflow` when the run fails, is aborted, or pauses (a chatbot cannot wait
/// for an approval in the middle of a chat).
pub async fn run_bot_turn(
    engine: &Engine,
    env: IndexMap<String, Value>,
    conversation: &Conversation,
    message_text: &str,
    extra_sys_values: &[(String, String)],
    attached_files: &[File],
    on_draft: &(dyn Fn(&str) + Send + Sync),
) -> AppResult<BotTurn> {
    let mut variables = conversation.variables.as_object().cloned().unwrap_or_default();
    let mut assembler = ResponseAssembler::new(engine.graph());
    for (name, value) in &variables {
        assembler = assembler.with_value(&Selector::of("conversation", name), Value::from_json(value.clone()));
    }
    let mut run_input = build_run_input(env, conversation, message_text, &variables);
    for (name, value) in extra_sys_values {
        run_input = run_input.sys(name.as_str(), value.as_str());
        // The assembler renders answer templates itself, so it needs the values too.
        assembler = assembler.with_value(&Selector::of("sys", name), Value::from(value.as_str()));
    }
    if !attached_files.is_empty() {
        run_input = run_input.sys("files", Value::array(attached_files.iter().cloned().map(Value::from)));
    }
    let mut produced_file_references: Vec<String> = Vec::new();
    let retrieval_steps: Vec<&str> = engine
        .graph()
        .nodes()
        .iter()
        .filter(|node| node.parent.is_none() && &*node.kind == KNOWLEDGE_RETRIEVAL_KIND)
        .map(|node| &*node.id)
        .collect();
    let mut retrieved_sources = Vec::new();
    let mut step_visuals: Vec<Json> = Vec::new();
    let mut reply_check: Option<ReplyCheck> = None;
    let mut stream = engine.run(run_input);

    let mut assembled_reply = String::new();
    let mut outputs = None;
    let mut last_draft: Option<Instant> = None;
    while let Some(event) = stream.next().await {
        let mut grew = false;
        for chunk in assembler.push(&event) {
            grew |= !chunk.text.is_empty();
            assembled_reply.push_str(&chunk.text);
        }
        if grew && last_draft.is_none_or(|sent| sent.elapsed() >= DRAFT_INTERVAL) {
            let draft = assembled_reply.trim_start();
            if !draft.is_empty() {
                on_draft(draft);
                last_draft = Some(Instant::now());
            }
        }
        match event {
            Event::VariableUpdated { selector, value, .. } if selector.namespace() == "conversation" => {
                apply_variable_update(&mut variables, &selector, value.to_json());
            }
            Event::NodeSucceeded { node_id, outputs: step_outputs, .. } => {
                if retrieval_steps.contains(&&*node_id) {
                    if let Some(Json::Array(items)) = step_outputs.get("result").map(Value::to_json) {
                        retrieved_sources.extend(items.iter().filter_map(RetrievedSource::from_result_item));
                    }
                }
                if let Some(check) = ReplyCheck::from_outputs(&step_outputs) {
                    reply_check = Some(check);
                }
                if let Some(step_files) = step_outputs.get(STEP_FILES_OUTPUT) {
                    add_file_references(&mut produced_file_references, &step_files.to_json());
                }
                step_visuals.extend(step_outputs.values().flat_map(ui_blocks_in));
            }
            Event::RunSucceeded { outputs: run_outputs, .. } => {
                for output in run_outputs.values() {
                    add_file_references(&mut produced_file_references, &output.to_json());
                }
                outputs = Some(run_outputs);
            }
            Event::RunFailed { error, .. } => return Err(AppError::Workflow(error)),
            Event::RunAborted { reason, .. } => {
                return Err(AppError::Workflow(format!("the bot was stopped: {reason}")))
            }
            Event::RunPaused { .. } => return Err(AppError::Workflow(PAUSED_RUN_MESSAGE.into())),
            _ => {}
        }
    }
    for chunk in assembler.finish() {
        assembled_reply.push_str(&chunk.text);
    }
    let outputs = outputs.ok_or_else(|| AppError::Workflow("the bot stopped without an answer".into()))?;
    let mut turn = collect_turn(assembled_reply, &outputs, Json::Object(variables));
    turn.retrieved_sources = retrieved_sources;
    turn.produced_file_references = produced_file_references;
    turn.reply_check = reply_check;
    let output_visuals: Vec<Json> = outputs.values().flat_map(ui_blocks_in).collect();
    turn.visuals = if output_visuals.is_empty() { step_visuals } else { output_visuals };
    Ok(turn)
}

/// UI blocks in `value` (see `graphrt_core::ui::collect_ui_blocks`), as JSON.
fn ui_blocks_in(value: &Value) -> Vec<Json> {
    graphrt_core::ui::collect_ui_blocks(value).iter().map(Value::to_json).collect()
}

/// Adds the `workspace:` references of the file values in `value`, each once.
fn add_file_references(references: &mut Vec<String>, value: &Json) {
    for reference in workspace_references_in(value) {
        if !references.contains(&reference) {
            references.push(reference);
        }
    }
}

fn build_run_input(
    env: IndexMap<String, Value>,
    conversation: &Conversation,
    message_text: &str,
    variables: &Map<String, Json>,
) -> RunInput {
    let mut run_input = RunInput::new()
        .input(MESSAGE_INPUT, message_text)
        .sys("query", message_text)
        .sys("conversation_id", conversation.id.as_str())
        .sys("user_id", conversation.customer_handle.as_str())
        .sys(graphrt_core::memory::USER_SOURCE_VAR, crate::memory::USER_SOURCE);
    run_input.env = env;
    // Untrusted JSON conversion: stored values can never forge file references.
    run_input.conversation =
        variables.iter().map(|(name, value)| (name.clone(), Value::from_json(value.clone()))).collect();
    run_input
}

/// Who the customer is to long term memory (the `sys.user_id` of a reply whose agent, or one
/// of its helpers, remembers people; other flows keep the plain handle): their handle, when it
/// is theirs alone.
/// - A WhatsApp Web chat that is not a phone number is known only by its display name, which
///   anyone can set: such a customer is nobody in particular (memory only proposes notes).
/// - A handle equal to the app's own ids (the owner, the checks) is refused the same way, so a
///   customer can never read the owner's notes.
/// - The owner trying the chatbot in the app is the owner.
pub(crate) fn person_of(conversation: &Conversation) -> &str {
    let handle = conversation.customer_handle.as_str();
    if conversation.channel == crate::conversations::channel::TEST_CHANNEL {
        return crate::memory::APP_USER;
    }
    match is_memory_person(&conversation.channel, handle) {
        true => handle,
        false => "",
    }
}

/// Whether a customer of `channel` with `handle` is a person memory may keep notes about: one
/// person whose id the channel gives and nobody can choose.
/// - Personal WhatsApp (WhatsApp Web): a chat that is not a phone number is known by its name,
///   and a name can look like a number (`+62…`), so no WhatsApp Web handle is trusted.
/// - Slack: only direct messages (`D…` channels); a channel thread is many people.
/// - Microsoft Teams: only 1:1 chats (`a:…`); group chats and channel threads are many people.
/// - The app's own ids (the owner, the checks) are never a customer.
pub(crate) fn is_memory_person(channel: &str, handle: &str) -> bool {
    use crate::conversations::channels::{
        slack::SLACK_CHANNEL, teams_online::TEAMS_CHANNEL, whatsapp_web::WHATSAPP_WEB_CHANNEL,
    };
    let is_app_id = handle == crate::memory::APP_USER || handle.starts_with(crate::memory::CHECKS_USER);
    let is_one_person = match channel {
        WHATSAPP_WEB_CHANNEL => false,
        SLACK_CHANNEL => handle.starts_with('D'),
        TEAMS_CHANNEL => handle.starts_with("a:"),
        crate::conversations::channel::TEST_CHANNEL => false,
        _ => true,
    };
    is_one_person && !is_app_id && !handle.trim().is_empty()
}

fn collect_turn(assembled_reply: String, outputs: &IndexMap<String, Value>, variables: Json) -> BotTurn {
    let reply_text = match assembled_reply.trim() {
        "" => outputs.get("answer").map(Value::to_text).unwrap_or_default().trim().to_owned(),
        reply => reply.to_owned(),
    };
    let handoff = outputs
        .get(HANDOFF_OUTPUT)
        .is_some_and(is_truthy)
        .then(|| Handoff { reason: non_empty_text(outputs.get(HANDOFF_REASON_OUTPUT)) });
    BotTurn {
        reply_text,
        handoff,
        variables,
        summary: non_empty_text(outputs.get(SUMMARY_OUTPUT)),
        suggested_reply: non_empty_text(outputs.get(SUGGESTED_REPLY_OUTPUT)),
        retrieved_sources: Vec::new(),
        citations: Vec::new(),
        produced_file_references: Vec::new(),
        visuals: Vec::new(),
        reply_check: None,
    }
}

/// `true`, a non-zero number, or the text `true` / `yes` / `1` (model and
/// template outputs are text, and graphrt never coerces text to boolean).
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Float(number) => *number != 0.0,
        Value::String(text) => matches!(text.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1"),
        _ => false,
    }
}

fn non_empty_text(value: Option<&Value>) -> Option<String> {
    let text = value.filter(|value| !value.is_null())?.to_text();
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Writes `value` at `conversation.<name>[.path...]`, creating objects on the way.
fn apply_variable_update(variables: &mut Map<String, Json>, selector: &Selector, value: Json) {
    let path = selector.path();
    if path.is_empty() {
        variables.insert(selector.name().to_owned(), value);
        return;
    }
    let mut target = variables.entry(selector.name().to_owned()).or_insert_with(|| Json::Object(Map::new()));
    for (index, key) in path.iter().enumerate() {
        if !target.is_object() {
            *target = Json::Object(Map::new());
        }
        let Json::Object(fields) = target else { return };
        if index == path.len() - 1 {
            fields.insert(key.to_string(), value);
            return;
        }
        target = fields.entry(key.to_string()).or_insert_with(|| Json::Object(Map::new()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn conversation(channel: &str, handle: &str) -> Conversation {
        serde_json::from_value(json!({
            "id": "c1", "agentId": "a1", "channel": channel, "customerName": "Dana", "customerHandle": handle,
            "status": "bot_answering", "origin": null, "handoffReason": null, "summary": null, "suggestedReply": null,
            "variables": {}, "lastMessageText": null, "lastMessageAuthor": null,
            "createdAt": "2026-11-28T00:00:00Z", "updatedAt": "2026-11-28T00:00:00Z"
        }))
        .unwrap()
    }

    #[test]
    fn the_person_memory_keeps_notes_about_is_a_handle_nobody_else_can_take() {
        assert_eq!(person_of(&conversation("telegram", "5521")), "5521");
        // Personal WhatsApp shows a name for some chats, and a name can look like a number.
        assert_eq!(person_of(&conversation("whatsapp-web", "+628129")), "");
        assert_eq!(person_of(&conversation("whatsapp-web", "Dana Wijaya")), "");
        assert_eq!(person_of(&conversation("whatsapp", "628129")), "628129");
        // Group chats and channel threads are many people.
        assert_eq!(person_of(&conversation("slack", "D0123")), "D0123");
        assert_eq!(person_of(&conversation("slack", "C0456:1700000000.1")), "");
        assert_eq!(person_of(&conversation("teams", "a:1personal")), "a:1personal");
        assert_eq!(person_of(&conversation("teams", "19:abc@thread.tacv2;messageid=1")), "");
        assert_eq!(person_of(&conversation("whatsapp-web", "desktop-owner")), "");
        assert_eq!(person_of(&conversation("telegram", crate::memory::APP_USER)), "");
        assert_eq!(person_of(&conversation("slack", crate::memory::CHECKS_USER)), "");
        // Trying the chatbot in the app is the owner.
        assert_eq!(person_of(&conversation("test", "you")), crate::memory::APP_USER);
    }

    #[test]
    fn truthy_handoff_values() {
        assert!(is_truthy(&Value::Bool(true)));
        assert!(is_truthy(&Value::from(" Yes ")));
        assert!(is_truthy(&Value::Int(1)));
        assert!(!is_truthy(&Value::Bool(false)));
        assert!(!is_truthy(&Value::from("false")));
        assert!(!is_truthy(&Value::Null));
    }

    #[test]
    fn variable_updates_replace_or_nest() {
        let mut variables = Map::new();
        apply_variable_update(&mut variables, &Selector::of("conversation", "turns"), json!(2));
        apply_variable_update(&mut variables, &Selector::parse("conversation.order.boxes").unwrap(), json!(50));
        assert_eq!(Json::Object(variables), json!({"turns": 2, "order": {"boxes": 50}}));
    }

    #[test]
    fn turn_falls_back_to_the_answer_output_and_reads_handoff() {
        let outputs: IndexMap<String, Value> = [
            ("answer".to_owned(), Value::from(" Siap kak ")),
            (HANDOFF_OUTPUT.to_owned(), Value::from("true")),
            (HANDOFF_REASON_OUTPUT.to_owned(), Value::from("order_to_confirm")),
            (SUMMARY_OUTPUT.to_owned(), Value::from("")),
        ]
        .into_iter()
        .collect();
        let turn = collect_turn(String::new(), &outputs, json!({}));
        assert_eq!(turn.reply_text, "Siap kak");
        assert_eq!(turn.handoff, Some(Handoff { reason: Some("order_to_confirm".into()) }));
        assert_eq!(turn.summary, None);
    }
}
