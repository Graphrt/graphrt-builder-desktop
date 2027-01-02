//! "Build agent" from a plain-language request (screens 02 → 03 → 04).
//!
//! Asks the default model for a graphrt workflow document, validates it with
//! `flow::compile_draft` (catalog plugins that are not installed are accepted;
//! the user installs them afterwards), and on failure sends graphrt's error back to the model
//! to repair it (up to [`MAX_REPAIR_ATTEMPTS`]). Progress goes to the caller so
//! screen 03 can tick its checklist.
//!
//! Layout:
//! - `prompt`: system and user prompts (rules, format guide, fixture examples).
//! - `extract`: pulls the YAML document, the agent name and the questions out of a model reply.
//! - `report_job`: jobs that make a report from data files (report guide and example, full path).
//! - `file_structure`: example files attached to a build, turned into a note of their sheets,
//!   columns and deck marks (never their values) for the prompt.
//! - `saved_files`: that note and the files' columns, kept per agent for chat revisions.
//! - `guided`: the short path for local models: the model fills in a small plan and the app
//!   writes the document (new agents made of writing and lookup steps).
//! - `kind`: infers the agent kind when the user did not pick one.
//! - `diff`: compares two flow summaries for the revision summary.
//! - `history`: saves the builder chat (requests and replies) per agent.
//! - `edit_lock`: which agents a revision is changing (the Nodes view waits meanwhile).
//! - `stop`: "Stop the builder" cancels a running chat revision.
//! - `whole_response`: model steps read a looked-up response whole, not by a guessed path.
//! - `unused_env`: secrets a draft declares but no step reads are dropped.
//! - `brief`: what the person asked for (schedule, amount, style, language...), kept per agent and
//!   sent with every chat change, so a revision cannot forget it.
//! - `intent`: a question or a complaint in the chat is answered, not turned into a change.
//!
//! The public functions resolve the model from the user's credentials; the
//! `*_with_model` functions hold the logic and take any [`ChatModel`], so tests
//! drive them with `graphrt_llm::mock::MockModel`.

mod agent_step;
mod answered_questions;
mod app_texts;
mod approval_mend;
mod approval_order;
mod approval_send;
pub mod ask_first;
#[cfg(test)]
mod ask_first_tests;
#[cfg(test)]
mod attached_roles_tests;
mod block_checks;
mod block_queries;
mod blocks_unnest;
mod brief;
pub mod brief_check;
mod broken_check;
pub mod build_modes;
pub mod build_spend;
mod cell_format;
mod channels;
pub mod chat_files;
#[cfg(test)]
mod check_fix_tests;
mod claims;
mod code_checks;
mod config_files;
pub(crate) mod config_split;
mod context_files;
#[cfg(test)]
mod conversation_tests;
mod counted_after_filter;
mod credit_wait;
mod cross_source;
mod currency;
mod customer_count;
mod data_qc;
mod data_source;
mod deck_campaigns;
mod deck_map;
mod deck_narrative_map;
mod deck_places;
mod deck_stale;
mod deck_summary;
mod deck_tables;
mod deck_values;
mod delivery;
mod derivable_questions;
pub(crate) mod diff;
mod draft_audit;
mod draft_history;
mod drafts;
mod dry_run;
pub mod edit_lock;
mod email_subject;
mod empty_reply;
mod end_outputs;
mod entity_grain;
#[cfg(test)]
mod eval5_checks_tests;
#[cfg(test)]
mod eval5_tests;
#[cfg(test)]
mod eval6_deck_tests;
#[cfg(test)]
mod eval6_tests;
#[cfg(test)]
mod eval7_tests;
#[cfg(test)]
mod eval8_sql_tests;
#[cfg(test)]
mod eval8_stuck_tests;
#[cfg(test)]
mod eval9_tests;
mod eval_steps;
mod exact_work;
mod example_inputs;
pub(crate) mod example_pairs;
mod experimental_plugins;
mod extract;
mod file_input_without_example;
mod file_inputs;
mod file_reads;
pub mod file_roles;
mod file_structure;
mod filter_change;
mod grounded_gate;
mod grounding_numbers;
mod guided;
mod handmade_steps;
pub mod history;
mod input_files;
mod input_kinds;
mod intent;
mod item_fields;
mod keep;
mod keep_columns;
mod kept_draft;
mod kind;
pub mod knowledge_files;
mod language;
mod leaked_text;
pub(crate) mod literal_contacts;
mod live;
#[cfg(test)]
mod live_eval;
#[cfg(test)]
mod loop1_tests;
mod loop_scope;
pub(crate) mod markets;
pub(crate) mod model_choice;
mod narrative_check;
mod narrative_lines;
mod narrative_rules;
#[cfg(test)]
mod narrative_tests;
mod needs;
mod output_file;
pub(crate) mod owner_data;
#[cfg(test)]
mod p1_round_tests;
mod partial_run;
mod period_scope;
mod pii_guard;
mod plugin_steps;
mod project_note;
#[cfg(test)]
mod project_revision_tests;
mod project_split;
#[cfg(test)]
mod project_tests;
mod prompt;
mod provenance_job;
mod provider_choice;
#[cfg(test)]
mod provider_choice_tests;
mod qc_pack;
mod question_topics;
#[cfg(test)]
mod rca1_tests;
pub mod readiness;
mod reasoning_effort;
mod repair;
mod repeated_approval;
mod reply_claims;
mod reply_limits;
mod reply_text;
mod report_job;
mod report_output;
mod report_parts;
#[cfg(test)]
mod rerun4_tests;
#[cfg(test)]
mod rerun5_tests;
#[cfg(test)]
mod rerun6_tests;
#[cfg(test)]
mod revision_trial_tests;
#[cfg(test)]
mod round14_questions_tests;
#[cfg(test)]
mod round14_tests;
#[cfg(test)]
mod round15_tests;
mod router_params;
mod rule_expressions;
mod rule_facts;
mod rule_none;
mod rule_stop;
mod run_memory;
mod saved_files;
mod schedule_change;
#[cfg(test)]
mod scope_answer_tests;
#[cfg(test)]
mod scope_tests;
mod selector_parts;
mod served_log;
pub(crate) mod settings_table;
mod sql_addresses;
mod transient_errors;
/// The log line of a call, for the tests of the credit module.
#[cfg(test)]
pub(crate) use served_log::line as served_log_line;
mod input_defaults;
mod number_format;
mod report_text_rules;
#[cfg(test)]
mod request_origin_tests;
mod revise_shape;
#[cfg(test)]
mod session_tests;
mod shape;
mod sheet_columns;
mod sheet_write;
mod sql_always_true;
mod sql_bind;
mod sql_checks;
mod sql_cross_join;
mod sql_help;
mod sql_mends;
mod sql_params;
mod step_outputs;
mod step_patch;
pub mod stop;
mod stuck_fixes;
mod style_checks;
mod style_examples;
pub mod test_run;
#[cfg(test)]
mod tests;
mod text_fit;
mod text_language_fix;
mod unbuilt;
mod unused_env;
mod unused_tables;
mod vague_request;
#[cfg(test)]
mod vague_request_tests;
mod value_reads;
mod waivers;
mod whole_response;
mod workbook_digests;

use std::sync::Arc;
use std::time::Instant;

use crate::plugins::plugin_prompt::PluginQuery;
use graphrt_llm::{ChatModel, ChatRequest, LlmError, Message};
use serde::{Deserialize, Serialize};

use crate::credentials::{self, CredentialStore, ModelChoice, ModelProvider};
use crate::error::{AppError, AppResult};
use crate::flow::{self, FlowSummary, KnownAgent, TrustedHosts};
use crate::storage::models::{Agent, AgentKind, NewAgent};
use crate::storage::Database;

#[cfg(test)]
pub(crate) use drafts::make_drafts_editable;
pub use live::DraftPreview;

pub const MAX_REPAIR_ATTEMPTS: usize = 2;
/// Repair attempts of a build from example files: its drafts are checked against the files'
/// sheets and columns, so more things can need a fix.
const MAX_REPAIR_ATTEMPTS_WITH_FILES: usize = 7;
/// Times in a row the same problem may come back after a repair round before the rounds stop: once is answered with a
/// targeted round naming the steps ([`prompt::repeated_repair_request`]), twice ends them.
const MAX_SAME_PROBLEM_RETURNS: usize = 2;
/// Times a reply without a workflow document is asked for again (these do not count as repairs).
const MAX_DOCUMENT_RETRIES: usize = 2;
/// The problem shown when the model never sends the document.
const NO_DOCUMENT_PROBLEM: &str = "the reply has no workflow document: reply with one or two sentences and then the \
     complete workflow document inside one ```yaml fence";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildRequest {
    pub description: String,
    /// `None` lets the builder pick (it infers the kind from the description).
    pub kind: Option<AgentKind>,
    /// Absolute paths of example files the person picked or dropped on the New agent page
    /// (an Excel summary, a CSV, last month's deck). Only their structure reaches the model
    /// (`file_structure`); they are checked like run inputs and never copied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub example_files: Vec<String>,
    /// Files only the builder reads, for background (a CV, a proposal template): a shortened text
    /// with personal details masked goes to the model (`context_files`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context_files: Vec<String>,
    /// Files the running agent looks things up in (a price list, a policy PDF). The build command
    /// indexes them into a knowledge base of their own (`knowledge_files`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub knowledge_files: Vec<String>,
    /// The results the person wants for the example input (a report made last month): what the
    /// agent makes from `example_files` is compared with them and the agent is improved until
    /// it matches (`example_pairs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expected_files: Vec<String>,
    /// The knowledge base the command made for `knowledge_files`; never sent by the screen.
    #[serde(skip)]
    pub knowledge_base: Option<knowledge_files::KnowledgeBaseRef>,
    /// The person's answer to the questions asked before the build ([`ask_first`]): the build then fills the
    /// agent that waited. Never sent by the screen.
    #[serde(skip)]
    pub answered: Option<ask_first::Answered>,
    /// The build mode the person picked on the New agent page (`build_modes.yaml`: `good`, `economy`); `None` is
    /// the default mode. Only a builder on Graphrt Credit has modes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildStage {
    Understanding,
    Drafting,
    Checking,
    Repairing,
    Done,
}

/// One progress update for screen 03.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildProgress {
    pub stage: BuildStage,
    pub message: String,
    /// What the model has written so far, while it drafts or repairs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<DraftPreview>,
    /// The step Graphrt Credit wants confirmed, while the build waits for the answer (the stage stays the one that
    /// asked for the model, so no screen needs a new line for it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<CreditNotice>,
    /// Set on the last progress of a build that saved an agent with no steps and a question in its chat
    /// ([`ask_first`]): the screen opens that chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks_first: Option<bool>,
}

/// What the confirmation dialog of Graphrt Credit needs (the same words as its `credit_required` error).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditNotice {
    pub reason: String,
    pub detail: String,
    #[serde(default)]
    pub confirm_token: Option<String>,
}

/// Result of a chat edit on screen 04.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionResult {
    pub agent: Agent,
    /// What changed, in plain words: "Changed 2 steps: ...".
    pub summary: String,
    /// Ids of steps that were added or changed, to highlight them.
    pub changed_step_ids: Vec<String>,
    /// The model's own opening words about the change; may be empty.
    pub explanation: String,
    /// The files of the agent's project the change touched (empty for an agent that is one document).
    #[serde(default)]
    pub changed_files: Vec<crate::projects::built::ChangedFile>,
}

/// Progress callback shared by the builder functions.
type ProgressSink<'a> = &'a (dyn Fn(BuildProgress) + Send + Sync);

/// The model that drafts documents, and which providers a document may use.
#[derive(Debug, Clone)]
pub(crate) struct BuilderModel {
    pub model: Arc<dyn ChatModel>,
    /// Model written into new model nodes, and the one that drafts.
    pub choice: ModelChoice,
    /// Providers with a configured client; model nodes must use one of these.
    pub available_providers: Vec<String>,
}

impl BuilderModel {
    /// The same model for one more conversation: every call made with the result names a conversation of its own
    /// to the router (`x-graphrt-session`), as the app does for each build and each chat change. The measuring
    /// harness uses one model for all its builds, so each build asks for this first.
    #[cfg(test)]
    pub(crate) fn in_new_conversation(&self) -> Self {
        Self { model: crate::graphrt_credit::SessionModel::new_conversation(self.model.clone()), ..self.clone() }
    }

    /// The same model in the conversation of one agent: the changes made to it one after the other are one
    /// conversation for the router (`x-graphrt-session`), not one each.
    pub(crate) fn in_conversation_of(&self, agent_id: &str) -> Self {
        Self {
            model: crate::graphrt_credit::SessionModel::conversation_of(self.model.clone(), agent_id),
            ..self.clone()
        }
    }
}

/// Generates, validates and saves a new draft agent.
///
/// With `data_dir` (the app's data folder), an agent with long SQL or long instructions gets a
/// project folder for them there ([`crate::projects::built`]); without it every agent is one
/// document.
pub async fn build_agent(
    db: &Database,
    credentials: &CredentialStore,
    request: BuildRequest,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
    data_dir: Option<&std::path::Path>,
) -> AppResult<Agent> {
    let builder = resolve_builder_model(db, credentials)?;
    build_agent_in(db, &builder, request, on_progress, data_dir)
        .await
        .map_err(|error| offer_other_models(error, db, credentials, &builder.choice))
}

/// Who wrote a request to the builder. It decides whether the words may reach the plugin search on the server: only
/// what the person typed may ([`crate::plugins::plugin_prompt::PluginQuery`]). Text the app writes itself (a repair
/// after a test run, the comparison with an example result, the fix after the check against the request, a step or
/// a member added by a button, a message the app put in the chat box) is matched on this computer. `Generated` is
/// the default, also for a client that does not say: a caller that forgets finds fewer plugins but sends nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestOrigin {
    /// The person typed it.
    Typed,
    /// The app wrote it.
    #[default]
    Generated,
}

/// Applies a plain-language change to an agent's flow and saves it as a new version.
pub async fn revise_agent(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    instruction: &str,
    origin: RequestOrigin,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
) -> AppResult<RevisionResult> {
    revise_agent_in(db, credentials, agent_id, instruction, origin, on_progress, None).await
}

/// [`revise_agent`] for a request of the chat. With `data_dir` (the app's data folder) the
/// two requests about files ("split it into files", "put it back in one document") are answered
/// without a model ([`project_split`]).
pub async fn revise_agent_in(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    instruction: &str,
    origin: RequestOrigin,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
    data_dir: Option<&std::path::Path>,
) -> AppResult<RevisionResult> {
    if let Some(done) = project_split::handle(db, data_dir, agent_id, instruction.trim())? {
        return Ok(done);
    }
    let builder = resolve_builder_model(db, credentials)?;
    let extras = chat_files::ChatExtras::with_origin(origin);
    revise_agent_with_extras(db, &builder, agent_id, instruction, &extras, on_progress)
        .await
        .map_err(|error| offer_other_models(error, db, credentials, &builder.choice))
}

/// `error` with the model used and the other connected models named, when a stronger model
/// could help (see [`model_choice`]). Other errors are returned as they are.
fn offer_other_models(error: AppError, db: &Database, credentials: &CredentialStore, used: &ModelChoice) -> AppError {
    if !matches!(error, AppError::Model(_) | AppError::DraftNotValid { .. }) {
        return error;
    }
    let others = model_choice::other_connected_models(db, credentials, used);
    model_choice::with_offer(error, used, &others)
}

/// [`revise_agent`] for a request typed in the builder chat: the request and the
/// builder's reply (or the failure) are saved to the agent's chat history. The user
/// can stop it meanwhile ([`stop::stop_revisions`]): it then ends with `AppError::Stopped`,
/// saves nothing and notes "Stopped by you" in the chat.
pub async fn revise_agent_from_chat(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    instruction: &str,
    origin: RequestOrigin,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
    data_dir: Option<&std::path::Path>,
) -> AppResult<RevisionResult> {
    let revision = revise_agent_in(db, credentials, agent_id, instruction, origin, on_progress, data_dir);
    stoppable_revision_with_history(db, agent_id, instruction, revision).await
}

/// Runs a chat revision that the user can stop, and saves it to the chat history.
pub(crate) async fn stoppable_revision_with_history(
    db: &Database,
    agent_id: &str,
    instruction: &str,
    revision: impl std::future::Future<Output = AppResult<RevisionResult>>,
) -> AppResult<RevisionResult> {
    let stoppable = stop::run_stoppable(agent_id, revision);
    history::revise_with_chat_history(db, agent_id, instruction, stoppable).await
}

/// Picks the default model and its client from the user's stored keys.
///
/// # Errors
/// `MissingCredentials` when no provider is configured; `Model` when the
/// default provider has no client in the registry.
fn resolve_builder_model(db: &Database, credentials: &CredentialStore) -> AppResult<BuilderModel> {
    let choice = credentials::working_default_model(credentials, db, crate::model_lifecycle::today())?;
    let registry = credentials::build_model_registry(credentials, db)?;
    let provider_name = provider_name(choice.provider);
    let model = registry
        .get(provider_name)
        .map_err(|error| AppError::Model(format!("the {provider_name} model is not available: {error}")))?;
    let available_providers = registry.names().map(str::to_owned).collect();
    // The builder's requests were written for a model that does not think (`model_rules::AppRequestModel`).
    let model = crate::model_rules::AppRequestModel::around(provider_name, model);
    // One conversation for the router: the draft and every repair of this build or revision.
    let model = crate::graphrt_credit::SessionModel::new_conversation(model);
    // What the calls cost is counted on the meter of the build they are made in (none outside a build).
    let model = build_spend::MeteredModel::wrap(model);
    Ok(BuilderModel { model, choice, available_providers })
}

/// graphrt `model.provider` name of a provider (same as its serde name).
fn provider_name(provider: ModelProvider) -> &'static str {
    provider.registry_name()
}

/// [`build_agent`] with an explicit model, every agent one document.
#[cfg(test)]
pub(crate) async fn build_agent_with_model(
    db: &Database,
    builder: &BuilderModel,
    request: BuildRequest,
    on_progress: ProgressSink<'_>,
) -> AppResult<Agent> {
    build_agent_in(db, &builder.in_new_conversation(), request, on_progress, None).await
}

/// [`build_agent`] with an explicit model.
pub(crate) async fn build_agent_in(
    db: &Database,
    builder: &BuilderModel,
    request: BuildRequest,
    on_progress: ProgressSink<'_>,
    data_dir: Option<&std::path::Path>,
) -> AppResult<Agent> {
    build_core(db, builder, request, on_progress, data_dir).await.map(|built| built.agent)
}

/// What a build made: the agent and what the chat says about it.
struct Built {
    agent: Agent,
    explanation: String,
}

/// The build itself. A request that was answered ([`BuildRequest::answered`]) fills the agent that waited for the
/// answer and leaves the chat to its caller; any other makes a new agent and writes the first reply of its chat.
async fn build_core(
    db: &Database,
    builder: &BuilderModel,
    request: BuildRequest,
    on_progress: ProgressSink<'_>,
    data_dir: Option<&std::path::Path>,
) -> AppResult<Built> {
    let description = request.description.trim();
    if description.is_empty() {
        return Err(AppError::InvalidInput("describe what the agent should do".into()));
    }
    report(on_progress, BuildStage::Understanding, "Understanding the job");
    file_roles::check_chosen(&file_roles::ChosenFiles {
        example: &request.example_files,
        context: &request.context_files,
        knowledge: &request.knowledge_files,
        expected: &request.expected_files,
    })?;
    let attached = file_structure::attached_files_note(&request.example_files).await?;
    // Background files: a shortened, masked text. Knowledge files: only their names and the base that holds them.
    let background_note = context_files::background_note(&request.context_files).await?;
    let expected_note = example_pairs::request_note(&request.expected_files).await?;
    let knowledge_note = request.knowledge_base.as_ref().map(knowledge_files::request_note);
    let kind = request.kind.unwrap_or_else(|| kind::infer_kind(description));
    // The builder answers, and the agent speaks, in the language the job is written in.
    let language = language::detect(description);
    // Which app sends is the person's choice: the options when the job leaves it open.
    // A job that says "do not send" gets no sending options at all.
    let no_sending = data_source::forbids_sending(description);
    // The job as the person told it: the request, and what they answered when the app asked before building.
    let told = match &request.answered {
        Some(answered) => format!("{description}\n\n{}", answered.answer.trim()),
        None => description.to_owned(),
    };
    let told = told.as_str();
    let all_channels = if no_sending { Vec::new() } else { channels::available_channels() };
    let channel_choices = channels::channels_to_choose(told, &all_channels);
    // Which account a job that reads email (or a calendar) reads from: asked when several plugins fit.
    let provider_facts = provider_choice::available_facts();
    let provider_choices = provider_choice::choices_to_ask(told, &provider_facts, &[]);
    // Where the input data comes from: asked, confirmed or named in the chat's first line. The
    // account question stands in for it while that is open. An answer given before the build is the source.
    let from_the_job = data_source::detect(description, !request.example_files.is_empty());
    let source = match &request.answered {
        // The answer names the source only when the job left it open; an answer to another question (the account
        // that sends, the channel) says "email" for where the result goes, not where the data comes from (item 375:
        // a job that reads a file was told "Data source: email").
        Some(answered) if from_the_job == data_source::Source::Open => match data_source::answer(&answered.answer) {
            data_source::Source::Open => data_source::Source::None,
            named => named,
        },
        Some(_) => from_the_job,
        None if provider_choices.is_empty() => from_the_job,
        None => data_source::Source::None,
    };
    // The email accounts that could send what the job sends by email, when it names none (and the answer did not).
    let email_senders = if no_sending {
        Vec::new()
    } else {
        provider_choice::email_senders_to_ask(told, &provider_choice::all_facts())
    };
    // A request too thin to build from is asked about before anything is drafted ([`vague_request`]), whatever the
    // kind: the model would make up the rest (item 367: "Buatkan saya chatbot" became "Chatbot Toko Sederhana").
    if ask_first::may_hold(&request) && vague_request::holds(&request, kind) {
        let questions = vague_request::questions(kind, language);
        if !questions.is_empty() {
            log::info!("the request says too little to build a {kind:?} agent from: asked before building");
            let agent = ask_first::ask_about_thin_request(db, &request, kind, language, &questions)?;
            report_asked_first(on_progress, language);
            return Ok(Built { agent, explanation: vague_request::message(&questions, language) });
        }
    }
    // What decides a plugin is asked before anything is drafted ([`ask_first`]): the agent waits for the answer.
    if ask_first::may_hold(&request) {
        // An app two plugins cover ("WhatsApp") is asked in the reply of the draft, as before; a job that names
        // no app at all, and an email with no account, are asked first.
        let unnamed_channels: &[channels::Channel] =
            if channels::names_none(description, &all_channels) { &channel_choices } else { &[] };
        let open = ask_first::Open {
            source,
            scheduled: guided::schedule_in_words(description).is_some()
                || schedule_change::requested(description, language).is_some(),
            channels: unnamed_channels,
            providers: &provider_choices,
            email_senders: &email_senders,
        };
        let suggested = if ask_first::asks_the_source(&open) {
            ask_first::suggested_sources(description).await
        } else {
            Vec::new()
        };
        let questions = ask_first::questions(&open, &suggested, language);
        if !questions.is_empty() {
            log::info!(
                "the job leaves {} question(s) open that decide a plugin: asked before building",
                questions.len()
            );
            let agent = ask_first::ask(db, &request, kind, language, &questions)?;
            report_asked_first(on_progress, language);
            return Ok(Built { agent, explanation: ask_first::message(&questions, language) });
        }
    }
    log::info!("building a {kind:?} agent with {}/{}", provider_name(builder.choice.provider), builder.choice.name);
    // A local model fills in a small plan and the app writes the document; anything
    // that path does not cover, or does not get a usable plan for, is drafted in full.
    // A plan has no place for example files, so a build with files is drafted in full.
    // A plan cannot leave the channel open and ask which: a model that can write the whole
    // document does so (gpt-4o-mini planned "scrape 10 businesses and promote us" as one
    // writing step). A local model keeps the plan, and the app asks the question itself.
    let channel_left_open = (!channel_choices.is_empty() || !provider_choices.is_empty())
        && builder.choice.provider != ModelProvider::Ollama;
    let guided_draft = if attached.is_none()
        && background_note.is_none()
        && knowledge_note.is_none()
        && expected_note.is_none()
        && !channel_left_open
        && guided::takes_guided_path(&builder.choice, kind)
    {
        guided::draft(builder, description, kind, on_progress).await?
    } else {
        None
    };
    let (draft, schedule) = match guided_draft {
        Some(guided) => (guided.draft, guided.schedule),
        None => {
            // The example files' names count as job words: `transactions.csv` picks the report guide.
            let job = [told.to_owned(), file_structure::example_file_names(&request.example_files).join(" ")].join(" ");
            // Only what the person typed goes to the plugin search, never the file names. An answer given before the
            // build comes first: the search reads the first 300 characters, and the answer names the service. An
            // answer the app wrote (a step added to an agent that waits) never leaves: the description is asked alone.
            let search_text = match &request.answered {
                Some(answered) if answered.origin == RequestOrigin::Typed => {
                    format!("{}\n{description}", answered.answer.trim())
                }
                _ => description.to_owned(),
            };
            let query = PluginQuery::Typed(&search_text);
            let plugins = crate::plugins::plugin_prompt::for_builder(query, &job, &[]).await;
            let messages = vec![
                Message::system(prompt::build_system_prompt(&builder.choice, &job)),
                Message::user(prompt::with_build_reply_format(with_request_context(
                    prompt::request_context(&saved_secret_names(db), &TrustedHosts::none(), &plugins.guide),
                    with_notes(
                        prompt::build_request(
                            description,
                            kind,
                            attached.as_ref().map(|files| files.note.as_str()),
                            language,
                        ),
                        [
                            channels::request_note(&channel_choices),
                            provider_choice::request_note(&provider_choices),
                            provider_choice::named_note(told, &provider_facts),
                            // A build with example files is not held for this question: it is asked in the reply.
                            provider_choice::sender_note(&email_senders),
                            no_sending.then(data_source::no_sending_note),
                            request.answered.as_ref().map(ask_first::answer_note),
                            match &request.answered {
                                Some(_) => data_source::answer_note(source),
                                None => data_source::request_note(source),
                            },
                            schedule_change::drafting_note(description, language),
                            plugins.note.clone(),
                            background_note.clone(),
                            knowledge_note.clone(),
                            expected_note.clone(),
                        ],
                    ),
                ))),
            ];
            report(on_progress, BuildStage::Drafting, "Drafting the steps");
            let trusted_hosts = TrustedHosts::none();
            let agents = callable_agents(db, None)?;
            let columns = attached.as_ref().map(|files| files.columns.as_slice()).unwrap_or_default();
            let example_files = attached.as_ref().map(|files| files.files.as_slice()).unwrap_or_default();
            let context = DraftContext {
                plugins: Some(&plugins),
                trusted_hosts: &trusted_hosts,
                agents: &agents,
                columns,
                files: example_files,
                job: description,
                kept_approvals: &[],
                language,
                reply_language: language,
                unchanged: None,
                change: None,
                samples: attached.as_ref().map(|_| dry_run::Samples {
                    db,
                    paths: &request.example_files,
                    settings: None,
                }),
                knowledge_base: request.knowledge_base.as_ref(),
                saved_settings: None,
                from_the_app: false,
            };
            let mut last_document = None;
            let drafted =
                draft_keeping_last(builder, messages, on_progress, "Drafting the steps", context, &mut last_document)
                    .await;
            // (not for an agent that waited for an answer: it keeps waiting, and the next message builds it)
            if let Some(kept) = request.answered.is_none().then_some(()).and_then(|()| {
                kept_draft::keep_after_refusal(db, &drafted, last_document.as_deref(), description, language, kind)
            }) {
                report(on_progress, BuildStage::Done, kept_draft::done_message(language));
                return Ok(Built { agent: kept, explanation: String::new() });
            }
            let draft =
                explained_failure(drafted, builder, description, language, &attached_names(example_files)).await?;
            // A workflow document has no schedule; the job's own words can still ask for one.
            (draft, guided::schedule_in_words(description))
        }
    };
    // A website the job names is the value of the setting for it, not something left to fill in.
    let draft = ValidDraft { flow_yaml: needs::fill_given_values(draft.flow_yaml, description), ..draft };
    let name = extract::agent_name(&draft.reply)
        .or_else(|| draft.first_reply.as_deref().and_then(extract::agent_name))
        .or_else(|| extract::document_name(&draft.flow_yaml))
        .unwrap_or_else(|| extract::name_from_description(description));
    let name = extract::humanize_name(&name);
    let done_message = with_plugin_note("Your agent is ready", &draft.flow_yaml);
    let brief_lines = [Some(&draft.reply), draft.first_reply.as_ref()]
        .into_iter()
        .flatten()
        .map(|reply| brief::parse_build_lines(reply))
        .find(|lines| !lines.is_empty())
        .unwrap_or_default();
    // A chatbot's `job` and `tone` lines are its setup's starting persona, not standing requirements.
    let (persona_lines, brief_lines): (Vec<_>, Vec<_>) = brief_lines
        .into_iter()
        .partition(|line| kind == AgentKind::Chatbot && matches!(line.key.as_str(), "job" | "tone"));
    let persona_line = |key: &str| {
        persona_lines.iter().find(|line| line.key == key).and_then(|line| line.text.clone()).unwrap_or_default()
    };
    let schedule_text = schedule.as_ref().map(|schedule| guided::schedule_text(schedule, language));
    let agent = match &request.answered {
        // The agent that waited for the answer gets its steps and its name.
        Some(answered) => {
            db.update_agent_flow(&answered.agent_id, &draft.flow_yaml, ask_first::built_summary(language))?;
            db.rename_agent(&answered.agent_id, &name)?
        }
        None => {
            db.create_agent(NewAgent { name, kind, description: description.to_owned(), flow_yaml: draft.flow_yaml })?
        }
    };
    // What the person asked for stays with the agent: every later change is told it.
    let mut new_brief = brief::Brief::for_new_agent(description, language, schedule_text.as_deref(), &brief_lines);
    // The account the person chose when asked before the build stays in the brief, as an answer in the chat does.
    if let Some(answered) = &request.answered {
        let asked = provider_choice::choices_to_ask(description, &provider_facts, &[]);
        let selections = provider_choice::selected_by(&answered.answer, &asked.iter().collect::<Vec<_>>());
        if !selections.is_empty() {
            new_brief.set("provider", Some(&provider_choice::merged_brief_text(None, &selections)));
        }
    }
    if let Err(error) = brief::save(db, &agent.id, &new_brief) {
        log::warn!("could not keep the brief of agent {}: {error}", agent.id);
    }
    // What a chatbot's setup shows as what it should do is a task the builder wrote, never the raw request; after an
    // answer to a thin request with no `job` line, the request and the answer together.
    if kind == AgentKind::Chatbot {
        let job = persona_line("job");
        let job = match (&request.answered, job.is_empty()) {
            (Some(_), true) => told.to_owned(),
            _ => job,
        };
        if let Err(error) = crate::chatbot_setup::save_starting_persona(db, &agent.id, &job, &persona_line("tone")) {
            log::warn!("could not keep the starting persona of chatbot {}: {error}", agent.id);
        }
    }
    // Revisions (chat changes, "fix this step") need the files' structure as much as the build did.
    if let Some(files) = &attached {
        let file_names = file_structure::example_file_names(&request.example_files);
        if let Err(error) = saved_files::save(db, &agent.id, files, file_names, &request.example_files) {
            log::warn!("could not keep the example file structure of agent {}: {error}", agent.id);
        }
    }
    // The rates of a report that converts money: the file of the project folder, from the reply or a row for each market.
    if markets::reads_file(&agent.flow_yaml) {
        let csv = markets::from_reply(&draft.reply).unwrap_or_else(|| {
            markets::skeleton(&attached.as_ref().map(|files| currency::market_values(&files.files)).unwrap_or_default())
        });
        if let Err(error) = crate::projects::built::save_markets(db, &agent.id, &csv) {
            log::warn!("could not keep the rates of agent {}: {error}", agent.id);
        }
    }
    // The table of numbers, addresses and rules the person may change (`config/settings.csv`).
    if let (true, Some(csv)) = (settings_table::reads_file(&agent.flow_yaml), draft.settings_csv.as_deref()) {
        if let Err(error) = crate::projects::built::save_settings(db, &agent.id, csv) {
            log::warn!("could not keep the settings of agent {}: {error}", agent.id);
        }
    }
    // Long SQL and long instructions go to a project folder; a small agent stays one document.
    let project_files = data_dir.and_then(|dir| match crate::projects::built::attach(db, dir, &agent) {
        Ok(files) => files,
        Err(error) => {
            log::warn!("could not make the project folder of agent {}: {error}", agent.id);
            None
        }
    });
    // A schedule the job asks for is saved turned off, and the person is told so.
    let schedule_note = schedule.and_then(|schedule| guided::save_paused_schedule(db, &agent, &schedule, language));
    // A date of the month ("tanggal 3") or a working day is read by `schedule_change`, not defaulted to the 1st.
    let schedule_note = schedule_change::for_new_agent(db, &agent.id, description, language).or(schedule_note);
    // What the reply says about approvals is what the document holds.
    let draft_explanation = match flow::summarize_flow(&agent.flow_yaml) {
        Ok(summary) => reply_claims::explanation_matching(
            &draft.explanation,
            &reply_claims::ChangeFacts::of_build(&summary).with_document(&agent.flow_yaml),
            language,
        ),
        Err(_) => draft.explanation,
    };
    let explanation = match schedule_note {
        Some(note) => format!("{} {note}", as_sentence(&draft_explanation)).trim().to_owned(),
        None => draft_explanation,
    };
    let explanation = match &project_files {
        Some(files) => format!("{} {}", as_sentence(&explanation), project_note::files_note(files, language)),
        None => explanation,
    };
    // The person sees which checks the agent runs before it writes, without opening the document.
    let explanation = match qc_pack::checks_line(&agent.flow_yaml, language) {
        Some(line) => format!("{} {line}", as_sentence(&explanation)),
        None => explanation,
    };
    let explanation = match eval_steps::files_line(&agent.flow_yaml, language) {
        Some(line) => format!("{} {line}", as_sentence(&explanation)),
        None => explanation,
    };
    // An experimental plugin is the person's choice; the reply says what they are choosing.
    let explanation = match experimental_plugins::warning(
        &agent.flow_yaml,
        None,
        &explanation,
        crate::plugins::active::current_catalog().as_deref(),
        language,
    ) {
        Some(line) => format!("{} {line}", as_sentence(&explanation)),
        None => explanation,
    };
    // What the job left out is asked in the chat; the agent is built with defaults meanwhile.
    // The app adds what the builder did not ask: which channel, and each key a step needs.
    let mut questions = extract::questions(&draft.reply);
    if questions.is_empty() {
        questions = draft.first_reply.as_deref().map(extract::questions).unwrap_or_default();
    }
    // The builder marks the subject of a question (`[currency] ...`): the marks come off here.
    let (stripped, subjects) = question_topics::unmarked(questions);
    questions = stripped;
    // What the example files, their names and the run inputs already answer is not asked.
    let known =
        answered_questions::Known::of(&agent.flow_yaml, file_structure::example_file_names(&request.example_files))
            .with_request(description);
    questions = answered_questions::without_answered(questions, &known);
    // What a default answers is not asked (the channel of a job that sends nothing, the file of the findings).
    questions = derivable_questions::without_derivable(questions, description);
    let app_questions: Vec<String> = channels::fallback_question(&channel_choices, &questions, language)
        .into_iter()
        .chain(needs::key_questions(&agent.flow_yaml, &questions, language))
        .collect();
    // What the app asks itself is told apart from the builder's own questions: it is not shortened or dropped for them.
    let mut from_the_app: Vec<String> = app_questions.clone();
    questions.extend(app_questions);
    // The account to read from comes first: it decides which plugin the agent needs.
    // The account that sends the email of a build that was not held back for it comes right after.
    let sender_question = provider_choice::sender_fallback_question(&email_senders, &questions, language);
    from_the_app.extend(sender_question.iter().cloned());
    questions.splice(0..0, sender_question);
    let account_questions = provider_choice::fallback_question(&provider_choices, &questions, language);
    from_the_app.extend(account_questions.iter().cloned());
    questions.splice(0..0, account_questions);
    // A deck the agent cannot fill is asked about first: the run would end with the template unchanged.
    let deck_questions = attached
        .as_ref()
        .map(|files| {
            let mut asked = deck_places::questions(&agent.flow_yaml, &files.files, language);
            asked.extend(deck_campaigns::question(&agent.flow_yaml, &files.files, language));
            asked
        })
        .unwrap_or_default();
    let mut asked_by_the_app: Vec<&str> = Vec::new();
    if !deck_questions.is_empty() {
        asked_by_the_app.push("deck");
    }
    from_the_app.extend(deck_questions.iter().cloned());
    questions.splice(0..0, deck_questions);
    // The brands a file holds and the money of its markets: what the numbers cover and which currency
    // they are in is the person's to say, with the values listed from their own file.
    let data_questions = attached
        .as_ref()
        .map(|files| {
            let mut asked = period_scope::questions(&agent.flow_yaml, &files.files, description, language);
            let scope_asked = !asked.is_empty();
            let money = currency::question(&agent.flow_yaml, &files.files, language);
            let money_asked = money.is_some();
            asked.extend(money);
            let stale = deck_stale::question(&agent.flow_yaml, &files.files, language);
            let stale_asked = stale.is_some();
            asked.extend(stale);
            // The parts of a report the data can give and the request did not name.
            let parts = report_parts::question(&agent.flow_yaml, &files.files, description, language);
            let parts_asked = parts.is_some();
            asked.extend(parts);
            (asked, [("scope", scope_asked), ("currency", money_asked), ("deck", stale_asked), ("parts", parts_asked)])
        })
        .unwrap_or_default();
    let (data_questions, data_topics) = data_questions;
    asked_by_the_app.extend(data_topics.iter().filter(|(_, asked)| *asked).map(|(topic, _)| *topic));
    from_the_app.extend(data_questions.iter().cloned());
    questions.splice(0..0, data_questions);
    // A question of the builder about a subject the app asked about is not asked twice.
    questions = question_topics::without_asked(questions, &subjects, &asked_by_the_app);
    // A file the person asked for that the agent does not make is asked about, not left unsaid.
    // (once: not again when the builder asked about that file in its own words)
    if !questions.iter().any(|question| output_file::asks_about_the_file(question)) {
        let file_question = output_file::question(description, &agent.flow_yaml, language);
        from_the_app.extend(file_question.iter().cloned());
        questions.extend(file_question);
    }
    // The app's own questions stay whole and keep their place in the chat; the builder's are shortened and the ones
    // beyond the limit go first (round 27: the question about the campaign slides was cut after its first sentence, the
    // one that asked nothing).
    let questions = derivable_questions::fit_for_chat(questions, &from_the_app, MAX_CHAT_QUESTIONS);
    let explanation = extract::with_questions(&explanation, &questions);
    let explanation = data_source::with_opening_line(&explanation, data_source::opening_line(source, language));
    // A new agent with no word about it (the model wrote the document alone): the app says what it made.
    let explanation = if empty_reply::is_wordless(&explanation) {
        log::warn!("the builder's reply to a new agent had no words: the app names its steps");
        let titles: Vec<String> = flow::summarize_flow(&agent.flow_yaml)
            .map(|summary| summary.steps.into_iter().map(|step| step.title).collect())
            .unwrap_or_default();
        empty_reply::fallback(empty_reply::Made::Agent, &format!("Steps: {}", titles.join(", ")), language)
    } else {
        explanation
    };
    // The chat of an agent that waited already holds the question: its caller writes the answer and this reply.
    if request.answered.is_none() {
        history::record_build(db, &agent, &explanation);
    }
    // The chat changes of this agent are made in the mode it was built in, also after the app is opened again.
    build_modes::save_mode(db, &agent.id, request.mode.as_deref());
    report(on_progress, BuildStage::Done, &done_message);
    Ok(Built { agent, explanation })
}

/// The first message of the chat of an agent that was asked a question before its build ([`ask_first`]) is the
/// answer: the agent is built from its request and that answer, as a new agent is, into the agent that waited.
async fn build_after_answer(
    db: &Database,
    builder: &BuilderModel,
    agent: &Agent,
    pending: ask_first::Pending,
    answer: &str,
    origin: RequestOrigin,
    on_progress: ProgressSink<'_>,
) -> AppResult<RevisionResult> {
    let language = language::detect(&pending.request.description);
    let request = BuildRequest {
        answered: Some(ask_first::Answered {
            agent_id: agent.id.clone(),
            question: pending.question,
            answer: answer.to_owned(),
            origin,
            reason: pending.reason,
        }),
        ..pending.request
    };
    // A build, not a change: the draft and repair models of the mode the person picked before the question.
    let models = build_modes::StageModels::of(build_modes::config(), request.mode.as_deref());
    let built = build_modes::in_mode(models, Box::pin(build_core(db, builder, request, on_progress, None))).await?;
    ask_first::forget(db, &agent.id);
    let changed_step_ids = flow::summarize_flow(&built.agent.flow_yaml)
        .map(|summary| {
            summary.steps.into_iter().map(|step| step.id).filter(|id| id != "start" && id != "end").collect()
        })
        .unwrap_or_default();
    Ok(RevisionResult {
        agent: built.agent,
        summary: ask_first::built_summary(language).to_owned(),
        changed_step_ids,
        explanation: built.explanation,
        changed_files: Vec::new(),
    })
}

/// Most questions the builder's first reply asks: its own, then the app's.
const MAX_CHAT_QUESTIONS: usize = 4;

/// `request` after the lines that are true of this request only ([`prompt::request_context`]).
fn with_request_context(context: String, request: String) -> String {
    format!("{context}\n\n{request}")
}

/// `request` followed by each of the `notes` that there is.
fn with_notes(request: String, notes: impl IntoIterator<Item = Option<String>>) -> String {
    notes.into_iter().flatten().fold(request, |request, note| format!("{request}\n\n{note}"))
}

/// `text` ending in a full stop, so another sentence can follow it ("Daily note on Jakarta").
fn as_sentence(text: &str) -> String {
    let text = text.trim_end();
    if text.is_empty() || text.ends_with(['.', '!', '?', ':']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// What the app changes by itself in `current` for a message the model found nothing to change for: the writing
/// rules of the message as checks of the report step. `Some` with the document when it differs, and also with the
/// document as it is when the message names a schedule (saved after this, with its own sentence); `None` when the
/// app has nothing to do and the model's answer stands.
fn app_side_change(current: &str, instruction: &str, language: language::Language) -> Option<String> {
    let with_rules = style_checks::add_style_checks(current.to_owned(), instruction, language);
    let schedule_asked = schedule_change::requested(instruction, language).is_some();
    (with_rules != current || schedule_asked).then_some(with_rules)
}

/// A change the app asks for itself (the fix after the check against the request), with an explicit model: read as a
/// change, never answered by the questions the app asks of a person's message. Round 31's fix was answered "Where does
/// the input data come from?" without a model call, and the check took it for the builder's question.
pub(crate) async fn revise_from_the_app(
    db: &Database,
    builder: &BuilderModel,
    agent_id: &str,
    instruction: &str,
    on_progress: ProgressSink<'_>,
) -> AppResult<RevisionResult> {
    let extras = chat_files::ChatExtras::from_the_app();
    revise_agent_with_extras(db, builder, agent_id, instruction, &extras, on_progress).await
}

/// [`revise_from_the_app`] with the person's model, saved to the chat history like a typed change and stoppable.
pub(crate) async fn revise_from_the_app_in_chat(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    instruction: &str,
    on_progress: ProgressSink<'_>,
) -> AppResult<RevisionResult> {
    let builder = resolve_builder_model(db, credentials)?;
    let revision = revise_from_the_app(db, &builder, agent_id, instruction, on_progress);
    stoppable_revision_with_history(db, agent_id, instruction, revision)
        .await
        .map_err(|error| offer_other_models(error, db, credentials, &builder.choice))
}

/// [`revise_agent`] with an explicit model, for a message the person typed (the tests and the live checks, which
/// stand in for a person).
#[cfg(test)]
pub(crate) async fn revise_agent_with_model(
    db: &Database,
    builder: &BuilderModel,
    agent_id: &str,
    instruction: &str,
    on_progress: ProgressSink<'_>,
) -> AppResult<RevisionResult> {
    let extras = chat_files::ChatExtras::with_origin(RequestOrigin::Typed);
    revise_agent_with_extras(db, builder, agent_id, instruction, &extras, on_progress).await
}

/// [`revise_agent_with_model`] for a chat message that came with files (`chat_files`): their
/// background note, pictures and knowledge base go to the model with the request. The change is made in the build mode
/// the agent was built in (`build_modes.yaml`, kept with the agent).
pub(crate) async fn revise_agent_with_extras(
    db: &Database,
    builder: &BuilderModel,
    agent_id: &str,
    instruction: &str,
    extras: &chat_files::ChatExtras,
    on_progress: ProgressSink<'_>,
) -> AppResult<RevisionResult> {
    let saved = build_modes::saved_mode(db, agent_id);
    let models = build_modes::StageModels::for_changes(build_modes::config(), saved.as_deref());
    // Boxed: the change's future is large, and the mode around it must not put it on the stack a second time.
    let outcome = build_modes::in_mode(
        models,
        Box::pin(revise_in_its_mode(db, builder, agent_id, instruction, extras, on_progress)),
    )
    .await;
    // A request of the person that could not be built is kept for the check against the request (item 378's rerun 4:
    // two agents lost a whole turn and the check said all was met). The fixes the app asks for itself are not requests.
    if !extras.from_the_app {
        unbuilt::note_outcome(db, agent_id, instruction, &outcome);
    }
    outcome
}

async fn revise_in_its_mode(
    db: &Database,
    builder: &BuilderModel,
    agent_id: &str,
    instruction: &str,
    extras: &chat_files::ChatExtras,
    on_progress: ProgressSink<'_>,
) -> AppResult<RevisionResult> {
    let instruction = instruction.trim();
    if instruction.is_empty() {
        return Err(AppError::InvalidInput("describe the change".into()));
    }
    // The changes made to one agent one after the other are one conversation for the router.
    let conversation = builder.in_conversation_of(agent_id);
    let builder = &conversation;
    // Hand edits in the Nodes view wait while this revision runs (released on every return).
    let _edit_guard = edit_lock::begin_builder_edit(agent_id);
    report(on_progress, BuildStage::Understanding, "Understanding the change");
    // A file of the project folder edited by hand since the last look is read first (a new
    // version), so the change starts from what the folder says.
    let agent = crate::projects::fresh(db, db.get_agent(agent_id)?);
    // An agent that was asked a question before its build has no steps to change: this message is the answer.
    if let Some(pending) = ask_first::pending(db, &agent) {
        return build_after_answer(db, builder, &agent, pending, instruction, extras.origin, on_progress).await;
    }
    let before = current_summary(&agent);
    let messages = db.list_builder_messages(agent_id)?;
    let recent_chat = intent::recent_chat_note(&messages);
    let earlier_replies: Vec<String> = messages.iter().filter_map(|message| message.explanation.clone()).collect();
    // What the person asked for when the agent was built; the language is part of it and
    // changes only when the message names another one.
    let mut brief = agent_brief(db, &agent)?;
    let brief_before = brief.clone();
    let mut brief_changes = Vec::new();
    let agent_language = match brief::explicit_language(instruction) {
        Some(named) if named != brief.language() => {
            brief_changes.push(brief::BriefChange { key: "language".into(), text: named.name().map(str::to_owned) });
            named
        }
        _ if brief.language() != language::Language::Unknown => brief.language(),
        _ => {
            let detected = language::of_change(instruction, &agent.description);
            brief.language = detected.code().to_owned();
            detected
        }
    };
    // The reply is in the language the person wrote this message in; the agent keeps its own. A person
    // who started from an English starter and writes in Indonesian was answered in English, and the
    // model "changed the opening words to English" on its own. A short message ("ok", "10") says
    // nothing, and the reply stays in the agent's language.
    let change_language = match language::detect(instruction) {
        language::Language::Unknown => agent_language,
        written => written,
    };
    // A question or a complaint is answered; the agent stays as it is until the person says what to change.
    let message_intent = if extras.from_the_app { intent::Intent::Change } else { intent::classify(instruction) };
    if message_intent != intent::Intent::Change {
        let request = intent::answer_request(
            message_intent,
            instruction,
            &intent::steps_in_words(&before),
            brief.prompt_note(&agent.description, false).as_deref(),
            recent_chat.as_deref(),
            change_language,
        );
        let answer_messages =
            vec![Message::system(intent::ANSWER_ROLE), extras.user_message(with_notes(request, [extras.note()]))];
        let reply =
            ask_model(builder, &answer_messages, on_progress, BuildStage::Drafting, "Reading your message").await?;
        save_brief_if_changed(db, agent_id, &brief_before, &brief);
        return Ok(answered(agent, intent::answer_text(&reply), change_language));
    }
    // A project whose document is too large to send to the model in one go is changed in its files.
    if let Some(folder) = crate::projects::built::too_large_for_chat(db, &agent) {
        save_brief_if_changed(db, agent_id, &brief_before, &brief);
        let note = project_note::too_large_note(&folder, agent.flow_yaml.len() / 1024, change_language);
        return Ok(answered(agent, note, change_language));
    }
    // A change that reads email (or a calendar) without saying which account, when several plugins
    // could, asks first (once) and changes nothing; the answer is kept in the brief.
    let provider_facts = provider_choice::available_facts();
    let mut settled_plugins = prompt::plugin_names_in(&agent.flow_yaml);
    settled_plugins.extend(
        brief
            .items
            .iter()
            .filter(|item| item.key == "provider")
            .flat_map(|item| provider_choice::chosen_plugins(&item.text)),
    );
    let earlier_choices = provider_choice::choices_to_ask(&agent.description, &provider_facts, &settled_plugins);
    let selections =
        provider_choice::selected_by(instruction, &provider_choice::already_asked(&earlier_choices, &earlier_replies));
    if selections.is_empty() && !extras.from_the_app {
        if let Some(question) = provider_choice::revision_question(
            instruction,
            &provider_facts,
            &settled_plugins,
            &earlier_replies,
            change_language,
        ) {
            save_brief_if_changed(db, agent_id, &brief_before, &brief);
            return Ok(RevisionResult {
                agent,
                summary: provider_choice::waiting_summary(change_language).to_owned(),
                changed_step_ids: Vec::new(),
                explanation: question,
                changed_files: Vec::new(),
            });
        }
    } else {
        let existing = brief.items.iter().find(|item| item.key == "provider").map(|item| item.text.as_str());
        brief_changes.push(brief::BriefChange {
            key: "provider".into(),
            text: Some(provider_choice::merged_brief_text(existing, &selections)),
        });
    }
    let provider_note =
        [provider_choice::selection_note(&selections), provider_choice::named_note(instruction, &provider_facts)]
            .into_iter()
            .flatten()
            .reduce(|first, second| format!("{first}\n{second}"));
    // A change that names input data without a source asks for it first (once) and changes nothing.
    if let Some(question) = (!extras.from_the_app)
        .then(|| data_source::revision_question(instruction, &agent.description, &earlier_replies, change_language))
        .flatten()
    {
        return Ok(RevisionResult {
            agent,
            summary: data_source::waiting_summary(change_language).to_owned(),
            changed_step_ids: Vec::new(),
            explanation: question,
            changed_files: Vec::new(),
        });
    }
    // The answer to that question decides the first step.
    let answered_source = if data_source::was_asked(&earlier_replies) {
        data_source::answer(instruction)
    } else {
        data_source::detect(instruction, false)
    };
    // Read from the database, never from the draft: the model cannot trust a host.
    let trusted_hosts = db.trusted_lookup_hosts(agent_id)?;
    // The structure of the example files the agent was built from, if any.
    let files = saved_files::load(db, agent_id)?;
    // An agent drafted from a plan is changed by changing the plan; anything else, and a
    // change that gets no usable plan, is revised as a whole document. A plan has no place
    // for example files, so an agent built with files is revised in full, like its build.
    // The approvals and inputs the agent has stay unless the message asks to remove them.
    let kept = keep::KeptParts::of(&before);
    let standing_notes: Vec<String> = [
        brief.prompt_note(&agent.description, false),
        kept.prompt_note(),
        recent_chat.clone(),
        schedule_change::drafting_note(instruction, change_language).filter(|_| !extras.from_the_app),
        provider_note.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let guided_draft = if files.is_none() && extras.is_empty() && guided::takes_guided_path(&builder.choice, agent.kind)
    {
        guided::revise(builder, &agent, instruction, &trusted_hosts, agent_language, &standing_notes, on_progress)
            .await?
    } else {
        None
    };
    let draft = match guided_draft {
        Some(draft) => draft,
        None => {
            // The example files' names count as job words, as in the build.
            let file_names = files.as_ref().map(|files| files.file_names.join(" ")).unwrap_or_default();
            let job = format!("{}\n{instruction}\n{file_names}", agent.description);
            // Only a message the person typed goes to the plugin search, and only the message: the saved
            // description can come from a recording, an import or a teammate, and stays in `job`, which is matched
            // on this computer. A request the app wrote (a repair, a fix, a prefilled message) is matched here only.
            let query = match extras.origin {
                RequestOrigin::Typed => PluginQuery::Typed(instruction),
                RequestOrigin::Generated => PluginQuery::Local,
            };
            let plugins =
                crate::plugins::plugin_prompt::for_builder(query, &job, &prompt::plugin_names_in(&agent.flow_yaml))
                    .await;
            let mut messages = vec![
                // The system prompt depends on the agent, not on the message: the same text every turn is read
                // from the provider's prompt cache (the guides a message's words would pick come with the request).
                Message::system(prompt::revision_system_prompt(
                    &builder.choice,
                    format!("{}\n{file_names}", agent.description).trim_end(),
                    &agent.flow_yaml,
                )),
                extras.user_message(prompt::with_revision_reply_format(with_request_context(
                    prompt::request_context(&saved_secret_names(db), &trusted_hosts, &plugins.guide),
                    with_notes(
                        prompt::revision_request(
                            &agent.flow_yaml,
                            instruction,
                            files.as_ref().map(|files| files.note.as_str()),
                            agent_language,
                            change_language,
                        ),
                        [
                            extras.note(),
                            brief.prompt_note(&agent.description, true),
                            kept.prompt_note(),
                            recent_chat.clone(),
                            data_source::answer_note(answered_source),
                            provider_note.clone(),
                            schedule_change::drafting_note(instruction, change_language)
                                .filter(|_| !extras.from_the_app),
                            plugins.note.clone(),
                            sql_help::repair_note(
                                instruction,
                                &agent.flow_yaml,
                                files.as_ref().map(|files| files.files.as_slice()).unwrap_or_default(),
                            ),
                            // A change that answers the campaign question is told to write the step that fills
                            // those slides (item 374's round 2: the ranking went into another query, the slides kept
                            // September's campaigns).
                            deck_campaigns::answer_note(
                                &agent.flow_yaml,
                                files.as_ref().map(|files| files.files.as_slice()).unwrap_or_default(),
                                instruction,
                            ),
                            // The columns of a sheet the change names that the cut structure note leaves out
                            // (item 374: a guessed `Campaign` column cost a repair round).
                            files
                                .as_ref()
                                .and_then(|files| sheet_columns::change_note(instruction, &files.files, &files.note)),
                            // Opsi C: a change sends the steps it changes, not the whole document again (round 32's
                            // p2 wrote about 18,800 tokens on each of turns 2 to 5).
                            step_patch::offer_note(),
                        ],
                    ),
                ))),
            ];
            report(on_progress, BuildStage::Drafting, "Updating the steps");
            let agents = callable_agents(db, Some(agent_id))?;
            let columns = files.as_ref().map(|files| files.columns.as_slice()).unwrap_or_default();
            let example_files = files.as_ref().map(|files| files.files.as_slice()).unwrap_or_default();
            // An approval already in the agent may be the person's own: a change keeps it.
            let kept_approvals = needs::approval_ids(&agent.flow_yaml);
            let whole_job = format!("{}\n{instruction}", agent.description);
            // The table of settings the agent already has: the trial of the changed document reads it.
            let saved_settings = crate::projects::built::settings_text(db, agent_id).ok().flatten();
            let context = DraftContext {
                plugins: Some(&plugins),
                trusted_hosts: &trusted_hosts,
                agents: &agents,
                columns,
                files: example_files,
                job: &whole_job,
                kept_approvals: &kept_approvals,
                language: agent_language,
                reply_language: change_language,
                unchanged: Some(&agent.flow_yaml),
                change: Some(instruction),
                samples: files.as_ref().filter(|saved| !saved.paths.is_empty()).map(|saved| dry_run::Samples {
                    db,
                    paths: &saved.paths,
                    settings: saved_settings.as_deref(),
                }),
                knowledge_base: extras.knowledge_base.as_ref(),
                saved_settings: saved_settings.as_deref(),
                from_the_app: extras.from_the_app,
            };
            let drafted =
                draft_until_valid(builder, messages.clone(), on_progress, "Updating the steps", context).await;
            // A fix the app asked for that does not validate is not saved and needs no sentences of a model: the check
            // tells the person what is still wrong (round 3 paid Sonnet Rp 283 for them).
            let mut draft = if extras.from_the_app {
                drafted?
            } else {
                explained_failure(
                    drafted,
                    builder,
                    instruction,
                    change_language,
                    &attached_names(files.as_ref().map(|saved| saved.files.as_slice()).unwrap_or_default()),
                )
                .await?
            };
            // An order answered with "if you want, I can change it" is asked for once more: the
            // person already said what they want.
            if draft.answer.is_some() && intent::gives_an_order(instruction) {
                messages.push(Message::assistant(draft.reply.clone()));
                messages.push(Message::user(intent::do_it_request().to_owned()));
                report(on_progress, BuildStage::Repairing, "Making the change that was asked");
                if let Ok(made) =
                    draft_until_valid(builder, messages.clone(), on_progress, "Updating the steps", context).await
                {
                    draft = made;
                }
                messages.truncate(messages.len().saturating_sub(2));
            }
            // An approval or an input the message did not ask to remove is put back, once.
            let dropped = keep::dropped_without_being_asked(&kept, &draft.summary, instruction);
            if draft.answer.is_none() && !dropped.is_empty() {
                messages.push(Message::assistant(draft.reply.clone()));
                messages.push(Message::user(keep::restore_request(&dropped)));
                report(on_progress, BuildStage::Repairing, "Putting back what was not asked to go");
                if let Ok(restored) =
                    draft_until_valid(builder, messages.clone(), on_progress, "Updating the steps", context).await
                {
                    draft = restored;
                }
            }
            // A name the message asked to add that the document does not hold is asked for once more;
            // what still is missing is said in the reply.
            // Nothing limits the list when the SQL has no filter on it: the name is counted already,
            // and the reply says so instead of asking the model to write a filter.
            let missing = reply_claims::names_not_added(instruction, &agent.flow_yaml, &draft.flow_yaml);
            if draft.answer.is_none() && !missing.is_empty() && !filter_change::limits_nothing(&agent.flow_yaml) {
                messages.push(Message::assistant(draft.reply.clone()));
                messages.push(Message::user(reply_claims::add_request(&missing)));
                report(on_progress, BuildStage::Repairing, "Adding what was asked");
                if let Ok(added) =
                    draft_until_valid(builder, messages.clone(), on_progress, "Updating the steps", context).await
                {
                    // Only a draft that still keeps what the person had replaces the first one, and
                    // never an answer without a document: the first draft is a change that was made.
                    if added.answer.is_none()
                        && keep::dropped_without_being_asked(&kept, &added.summary, instruction).is_empty()
                    {
                        draft = added;
                    }
                }
                messages.truncate(messages.len().saturating_sub(2));
            }
            // An approval or a rule the message asked for that the document does not hold is asked
            // for once more; what still is missing is told apart from what was made.
            let unmet = reply_claims::unmet::of_change_from(instruction, Some(&agent.flow_yaml), &draft.flow_yaml);
            if draft.answer.is_none() && !unmet.is_empty() {
                messages.push(Message::assistant(draft.reply.clone()));
                messages.push(Message::user(reply_claims::unmet::request(&unmet)));
                report(on_progress, BuildStage::Repairing, "Adding what was asked");
                if let Ok(added) =
                    draft_until_valid(builder, messages, on_progress, "Updating the steps", context).await
                {
                    // gpt-5.4-mini answered this ask with one sentence and no document, and the change
                    // it had just made was thrown away with it.
                    if added.answer.is_none()
                        && keep::dropped_without_being_asked(&kept, &added.summary, instruction).is_empty()
                    {
                        draft = added;
                    }
                }
            }
            draft
        }
    };
    // Still dropped (or dropped on the guided path): nothing is saved, and the person is told.
    let dropped = keep::dropped_without_being_asked(&kept, &draft.summary, instruction);
    if draft.answer.is_none() && !dropped.is_empty() {
        save_brief_if_changed(db, agent_id, &brief_before, &brief);
        return Ok(answered(agent, keep::cannot_keep_sentence(&dropped, change_language), change_language));
    }
    // The model chose to answer: the steps stay as they are. What the app does by itself from the message
    // still applies (a writing rule becomes a check, a schedule is saved): the fifteenth measure answered "No
    // changes made" to a message that asked for both, because this return came before them.
    let draft = match draft.answer.clone() {
        Some(answer) => match app_side_change(&agent.flow_yaml, instruction, change_language) {
            Some(changed) => ValidDraft {
                summary: flow::summarize_flow(&changed).map_err(|error| AppError::InvalidInput(error.to_string()))?,
                flow_yaml: changed,
                explanation: String::new(),
                answer: None,
                ..draft
            },
            None => {
                save_brief_if_changed(db, agent_id, &brief_before, &brief);
                return Ok(answered(agent, answer, change_language));
            }
        },
        None => draft,
    };
    let draft = ValidDraft {
        flow_yaml: needs::fill_given_values(draft.flow_yaml, &format!("{}\n{instruction}", agent.description)),
        ..draft
    };
    // A deck the change leaves with no place to fill is asked about, once: not again when it was so before.
    let deck_questions = match files.as_ref() {
        Some(saved) => {
            let asked = |flow: &str| {
                let mut asked = deck_places::questions(flow, &saved.files, change_language);
                asked.extend(deck_campaigns::question(flow, &saved.files, change_language));
                asked
            };
            let before_gaps = asked(&agent.flow_yaml);
            asked(&draft.flow_yaml).into_iter().filter(|question| !before_gaps.contains(question)).collect::<Vec<_>>()
        }
        None => Vec::new(),
    };
    // Only a deliberate change touches the brief, and the reply says so.
    brief_changes.extend(brief::parse_changes(&draft.reply));
    // A schedule the change names is saved now; the brief and the reply follow what was saved,
    // not what the model says it did.
    // Never from a request the app writes itself: the check's fix request reads like one ("the monthly period"), and
    // item 374's round 3 lost the person's "2nd working day" to "the 1st of every month" that way.
    let applied_schedule = if extras.from_the_app {
        schedule_change::Applied::NotAsked
    } else {
        schedule_change::apply(db, agent_id, instruction, change_language)
    };
    match &applied_schedule {
        schedule_change::Applied::Changed { words, .. } => {
            brief_changes.retain(|change| change.key != "schedule");
            brief_changes.push(brief::BriefChange { key: "schedule".into(), text: Some(words.clone()) });
        }
        schedule_change::Applied::Unsupported { .. } | schedule_change::Applied::Unclear { .. } => {
            brief_changes.retain(|change| change.key != "schedule")
        }
        _ => {}
    }
    let brief_changes = brief::deliberate_changes(brief_changes, instruction);
    // What the model says it did to a step is only said when the document shows it.
    let brief_changes = {
        let document_ids: Vec<String> = draft.summary.steps.iter().map(|step| step.id.clone()).collect();
        let changed = diff::compare_flows(&before, &draft.summary).changed_step_ids;
        brief::without_untrue_step_claims(brief_changes, &document_ids, &changed)
    };
    let brief_note = brief.apply(&brief_changes, change_language);
    let schedule_sentence = schedule_change::sentence(&applied_schedule, change_language);
    // The sentence that the SQL steps were not tried is said once in a chat, not in every turn.
    let draft_explanation = dry_run::without_repeated_skip(&draft.explanation, &earlier_replies, change_language);
    let draft_explanation = schedule_change::explanation_with(&draft_explanation, &applied_schedule, change_language);
    // What the reply says about approvals, steps and names asked to add is what the document holds.
    // The files of the project the change touches, for the claims, the summary and the reply.
    let preview = crate::projects::preview_change(db, agent_id, &draft.flow_yaml);
    let changed_files = preview.files.clone();
    let claims =
        reply_claims::ChangeFacts::of_change(&before, &draft.summary, &agent.flow_yaml, &draft.flow_yaml, instruction)
            .with_document(&draft.flow_yaml)
            .with_files(changed_files.as_deref());
    let draft_explanation = reply_claims::explanation_matching(&draft_explanation, &claims, change_language);
    let explanation = if brief_note.is_empty() {
        draft_explanation
    } else {
        format!("{} {brief_note}", as_sentence(&draft_explanation)).trim().to_owned()
    };
    let explanation = extract::with_questions(&explanation, &deck_questions);
    // A file the change asked for that the agent still does not make is asked about.
    let explanation = extract::with_questions(
        &explanation,
        &output_file::question(instruction, &draft.flow_yaml, change_language).into_iter().collect::<Vec<_>>(),
    );
    if extract::same_document(&draft.flow_yaml, &agent.flow_yaml) {
        save_brief_if_changed(db, agent_id, &brief_before, &brief);
        if brief_note.is_empty() && schedule_sentence.is_none() {
            return Err(AppError::InvalidInput("No changes were needed".into()));
        }
        let (summary, agent) = match &schedule_sentence {
            Some(_) => (schedule_change::summary(&applied_schedule, change_language), db.get_agent(agent_id)?),
            None => (intent::answered_summary(change_language).to_owned(), agent),
        };
        return Ok(RevisionResult {
            agent,
            summary,
            changed_step_ids: Vec::new(),
            explanation,
            changed_files: Vec::new(),
        });
    }
    let changes = diff::compare_flows(&before, &draft.summary);
    // A change with no word about it: the model is asked for the sentences, else the app says them.
    let explanation = if empty_reply::is_wordless(&explanation) {
        empty_reply::words_for(builder, empty_reply::Made::Change, instruction, &changes.summary, change_language).await
    } else {
        explanation
    };
    let files = changed_files.unwrap_or_default();
    let version_summary = match files.is_empty() {
        true => changes.summary.clone(),
        false => format!("{}. {}", changes.summary, project_note::files_summary(&files)),
    };
    let updated_agent = db.update_agent_flow(agent_id, &draft.flow_yaml, &version_summary)?;
    save_brief_if_changed(db, agent_id, &brief_before, &brief);
    // The project folder says what the new version says, now and not at the next run.
    let sync = crate::projects::commit_change(db, &updated_agent, &preview);
    let explanation = match (sync, files.is_empty()) {
        (crate::projects::built::Sync::Conflict, _) => {
            format!("{}\n{}", explanation.trim_end(), project_note::conflict_note(change_language)).trim().to_owned()
        }
        (_, false) => {
            format!("{} {}", as_sentence(&explanation), project_note::changed_files_sentence(&files, change_language))
                .trim()
                .to_owned()
        }
        _ => explanation,
    };
    // A change to an imported project the builder may not write into stays in the app: said once.
    let explanation = if crate::projects::changes_stay_in_the_app(db, agent_id)
        && !earlier_replies.iter().any(|reply| project_note::said_app_only(reply))
    {
        format!("{} {}", as_sentence(&explanation), project_note::app_only_note(change_language)).trim().to_owned()
    } else {
        explanation
    };
    // A change to a check says which checks the agent runs now, as the first reply does: the person who asks to see
    // the checks gets the list of the document, not the model's description of it.
    let touched_a_check = draft.summary.steps.iter().any(|step| {
        matches!(step.node_type.as_str(), "rule-check" | "text-check") && changes.changed_step_ids.contains(&step.id)
    });
    let explanation = match touched_a_check.then(|| qc_pack::checks_line(&draft.flow_yaml, change_language)).flatten() {
        Some(line) if !explanation.contains(&line) => format!("{} {line}", as_sentence(&explanation)),
        _ => explanation,
    };
    // A change that brings in an experimental plugin says so, as the first reply does.
    let explanation = match experimental_plugins::warning(
        &draft.flow_yaml,
        Some(&agent.flow_yaml),
        &explanation,
        crate::plugins::active::current_catalog().as_deref(),
        change_language,
    ) {
        Some(line) => format!("{} {line}", as_sentence(&explanation)),
        None => explanation,
    };
    // Settings the change moved to the table: new rows join the ones the agent has (its values are kept).
    if let (true, Some(csv)) = (settings_table::reads_file(&draft.flow_yaml), draft.settings_csv.as_deref()) {
        let have = crate::projects::built::settings_text(db, agent_id).ok().flatten();
        let merged = settings_table::merged(have.as_deref(), csv);
        if let Err(error) = crate::projects::built::save_settings(db, agent_id, &merged) {
            log::warn!("could not keep the settings of agent {agent_id}: {error}");
        }
    }
    // Rates the person gave in this message: the file of the project folder is replaced.
    if let Some(csv) = markets::from_reply(&draft.reply) {
        if let Err(error) = crate::projects::built::save_markets(db, agent_id, &csv) {
            log::warn!("could not keep the rates of agent {agent_id}: {error}");
        }
    }
    report(on_progress, BuildStage::Done, &with_plugin_note("Your change is ready", &draft.flow_yaml));
    // A saved schedule that is not the one asked for is said out loud, never silently kept.
    let explanation = match draft_audit::schedule_note(db, agent_id, instruction, change_language) {
        Some(note) => format!("{}\n{note}", explanation.trim_end()).trim().to_owned(),
        None => explanation,
    };
    Ok(RevisionResult {
        agent: updated_agent,
        summary: version_summary,
        changed_step_ids: changes.changed_step_ids,
        explanation,
        changed_files: files,
    })
}

/// The brief of `agent`: the saved one, or one read from its original request when it was built
/// before briefs existed (its schedule words included).
fn agent_brief(db: &Database, agent: &Agent) -> AppResult<brief::Brief> {
    let schedule = guided::schedule_in_words(&agent.description)
        .map(|schedule| guided::schedule_text(&schedule, language::detect(&agent.description)));
    brief::load(db, &agent.id, &agent.description, schedule.as_deref())
}

/// Saves `after` when a message changed it; a failure is logged, never a failed change.
fn save_brief_if_changed(db: &Database, agent_id: &str, before: &brief::Brief, after: &brief::Brief) {
    if before == after {
        return;
    }
    if let Err(error) = brief::save(db, agent_id, after) {
        log::warn!("could not keep the brief of agent {agent_id}: {error}");
    }
}

/// A chat message answered without changing the agent.
fn answered(agent: Agent, answer: String, language: language::Language) -> RevisionResult {
    RevisionResult {
        agent,
        summary: intent::answered_summary(language).to_owned(),
        changed_step_ids: Vec::new(),
        explanation: answer,
        changed_files: Vec::new(),
    }
}

/// Names of the secrets the user saved, for the builder prompt. A read failure only
/// drops the hint (logged), it never stops a build.
fn saved_secret_names(db: &Database) -> Vec<String> {
    crate::workflow_secrets::saved::saved_secret_names(db).unwrap_or_else(|error| {
        log::warn!("could not read the saved secret names for the builder: {error}");
        Vec::new()
    })
}

/// The user's agents a draft may call through the `agents` tool provider: every stored
/// agent but `except` (the agent being revised: an agent cannot call itself).
///
/// # Errors
/// When the agents cannot be read from the database.
pub(crate) fn callable_agents(db: &Database, except: Option<&str>) -> AppResult<Vec<KnownAgent>> {
    Ok(db
        .list_agents()?
        .into_iter()
        .filter(|agent| Some(agent.id.as_str()) != except)
        .map(|agent| KnownAgent { id: agent.id, name: agent.name })
        .collect())
}

/// Summary of the stored flow; an unreadable stored flow counts as having no steps,
/// so every step of the revision shows up as added.
fn current_summary(agent: &Agent) -> FlowSummary {
    flow::summarize_flow(&agent.flow_yaml).unwrap_or_else(|error| {
        log::warn!("stored flow of agent {} does not compile: {error}", agent.id);
        FlowSummary { steps: Vec::new(), inputs: Vec::new(), model_providers: Vec::new(), env: Vec::new() }
    })
}

/// A drafted document that passed validation.
struct ValidDraft {
    /// The model's full reply (holds the agent name line).
    reply: String,
    /// The first reply, when repairs followed: its name and questions stand when the
    /// repair reply has none (a repair reply only says what it fixed).
    first_reply: Option<String>,
    flow_yaml: String,
    summary: FlowSummary,
    /// The reply's plain-language opening (the last round's, after repairs).
    explanation: String,
    /// The model's answer when it chose to change nothing (`No change:`, revisions only):
    /// `flow_yaml` is then the agent's current document.
    answer: Option<String>,
    /// The table of settings the app made from this draft ([`settings_table`]); `None` when nothing moved.
    settings_csv: Option<Box<str>>,
}

/// Asks the model, then validates; on a problem sends the reply and the error
/// back for a fix, up to [`MAX_REPAIR_ATTEMPTS`] times.
///
/// # Errors
/// `Model` when a model call fails; `DraftNotValid` with the last problem when the
/// document is still invalid after every repair attempt.
async fn draft_until_valid(
    builder: &BuilderModel,
    messages: Vec<Message>,
    on_progress: ProgressSink<'_>,
    drafting_message: &str,
    context: DraftContext<'_>,
) -> AppResult<ValidDraft> {
    draft_keeping_last(builder, messages, on_progress, drafting_message, context, &mut None).await
}

/// [`draft_until_valid`] that also hands out the last document the model wrote (in `last_document`), so a build that
/// ends because the person did not confirm a credit step can keep it ([`kept_draft`]).
async fn draft_keeping_last(
    builder: &BuilderModel,
    mut messages: Vec<Message>,
    on_progress: ProgressSink<'_>,
    drafting_message: &str,
    context: DraftContext<'_>,
    last_document: &mut Option<String>,
) -> AppResult<ValidDraft> {
    let DraftContext {
        trusted_hosts,
        agents,
        columns,
        files,
        job,
        kept_approvals,
        language,
        reply_language,
        unchanged,
        change,
        samples,
        plugins,
        knowledge_base,
        saved_settings,
        from_the_app,
    } = context;
    let is_a_change = unchanged.is_some();
    let mut reply =
        ask_model_for(builder, &messages, on_progress, BuildStage::Drafting, drafting_message, is_a_change).await?;
    // The first reply says what the agent does, names it and asks the questions; a repair
    // reply only says what it fixed ("I added an approval step"), so the person reads the first.
    let first_reply = reply.clone();
    // Where the replies of this loop begin in the conversation (the request, and for a change its history, come before).
    let first_repair_message = messages.len();
    // Which extra files of a report the builder says the person asked for (read from its replies, not from words).
    let mut extra_files = extract::ExtraFiles::default();
    let mut repair_attempts = 0;
    // Rounds spent on what the trial run of the draft found (a limit of its own, `trial_run.yaml`).
    let mut trial_repairs = 0;
    let mut document_retries = 0;
    // The problem of the last repair round and how long `messages` was after it, so the same
    // problem coming back replaces that round instead of stacking a whole document and message again
    // (retest 7: eight rounds of one problem grew the request from 75 to 191 thousand characters).
    let mut last_repair: Option<(String, usize)> = None;
    // What the app changed itself after the model returned the same problem twice, said to the person.
    let mut stuck_notes: Vec<String> = Vec::new();
    // What the app took out of the document in a round: said only when the final document still lacks it.
    let mut taken_out: Vec<broken_check::TakenOut> = Vec::new();
    // The table of settings the app made from the document (`config/settings.csv`) and the sentence about it.
    let mut settings_csv: Option<Box<str>> = None;
    let mut settings_note: Option<String> = None;
    let mut empty_rows_note: Option<String> = None;
    // The checks about what the numbers cover that were given up in this build (one sentence for all), and those
    // given up in an earlier turn that still fire (one short reminder).
    let mut given_up: Vec<(&'static str, String)> = Vec::new();
    let mut still_open: Vec<&'static str> = Vec::new();
    // The outputs taken out of `end` in this build: said in one sentence.
    let mut dropped_outputs: Vec<end_outputs::Dropped> = Vec::new();
    // The checks given up after the model returned the same problem twice ([`waivers`]).
    let mut waived: Vec<&'static str> = Vec::new();
    // The soft checks ([`waivers::is_soft`]) that were sent back once: they get one repair round.
    let mut soft_sent: Vec<&'static str> = Vec::new();
    // How many rounds in a row the model returned the problem it was just sent back with.
    let mut same_problem_returns = 0;
    loop {
        let check_message = if repair_attempts == 0 { "Checking the steps" } else { "Checking it again" };
        report(on_progress, BuildStage::Checking, check_message);
        // A change may come as the steps that change (a patch): they are put into the document it starts from, and
        // a patch that does not apply leaves that document as it was and goes back as the problem of the round.
        let patched = step_patch::document_of(&reply, last_document.as_deref().or(unchanged));
        let written = match (&patched, last_document.as_deref().or(unchanged)) {
            (Some(Ok(document)), _) => document.clone(),
            (Some(Err(_)), Some(base)) => base.to_owned(),
            _ => extract::workflow_yaml(&reply),
        };
        // `text: Ringkas ini: {{#a.b#}}` breaks the YAML; quoting it is always the fix. So does `[items[*].status]`.
        let written = shape::quote_plain_text_values(shape::quote_selector_lists(written));
        let written = flow::quote_text_fields(&written).unwrap_or(written);
        let flow_yaml = use_available_models(written, builder);
        // The router chooses the model of `graphrt-auto`: a temperature it may refuse is left out.
        let flow_yaml = build_modes::name_the_chatbot_model(flow_yaml);
        let flow_yaml = router_params::drop_temperature_for_router_choice(flow_yaml);
        // A model step that reads a guessed path into a response gets the whole response instead.
        let flow_yaml = whole_response::read_whole_responses(flow_yaml);
        // A template map written as a text (`map: |`) is a map: an object, as the guide says, checked against the deck.
        let flow_yaml = crate::deck_map::maps_as_objects(&flow_yaml);
        // `revise.message` is a field with `text`; a model writes the sentence itself.
        let flow_yaml = revise_shape::message_as_text_field(flow_yaml);
        // An index in a selector (`rows, 0, facts`) is a text to graphrt.
        let flow_yaml = selector_parts::quote_indexes(flow_yaml);
        // A step no edge touches can never run: one the model just added is connected, one it left behind is taken
        // out, and the person is told.
        // A step written inside a loop without `parent` is put into it (the edges say where it is).
        let flow_yaml = loop_scope::adopt_into_loops(loop_scope::drop_reply_parts(flow_yaml));
        let flow_yaml = match broken_check::mend_unconnected(&flow_yaml, unchanged, language) {
            Some((mended, mut notes)) => {
                log::info!("a step no edge touches was connected or taken out");
                // The sentence of a step taken out is the last one: it is told only if the step stays out.
                if let Some(gone) = notes.last().and_then(|note| broken_check::taken_out(&flow_yaml, &mended, note)) {
                    notes.pop();
                    taken_out.retain(|earlier| earlier.note != gone.note);
                    taken_out.push(gone);
                }
                for note in notes {
                    if !stuck_notes.contains(&note) {
                        stuck_notes.push(note);
                    }
                }
                mended
            }
            None => flow_yaml,
        };
        // An email sent by hand, while the account that sends it is still to be chosen: the app asks it, so no step yet.
        let email_open = !provider_choice::email_senders_to_ask(job, &provider_choice::all_facts()).is_empty();
        let flow_yaml = match delivery::drop_email_by_http(&flow_yaml, email_open) {
            Some((mended, steps)) => {
                log::info!("an email step written with an http-request was taken out: the account is still to choose");
                let names =
                    steps.iter().map(|(id, title)| format!("\"{title}\" ({id})")).collect::<Vec<_>>().join(", ");
                let note = delivery::hand_made_email_note(&names, language);
                if let Some(gone) = broken_check::taken_out(&flow_yaml, &mended, &note) {
                    taken_out.retain(|earlier| earlier.note != gone.note);
                    taken_out.push(gone);
                }
                mended
            }
            None => flow_yaml,
        };
        // Numbers, addresses and rules the person may change are rows of a table of the project folder, not part of a step.
        // (only when the catalog has the step that reads the file: a document with a step graphrt does not know is refused)
        let can_read_table = crate::plugins::catalog_config_schema("duckdb.query").is_some();
        let flow_yaml = match settings_table::move_to_table(&flow_yaml, job).filter(|_| can_read_table) {
            Some(moved) => {
                log::info!("{} setting(s) moved to {}", moved.settings.len(), settings_table::PATH);
                settings_csv = Some(settings_table::merged(settings_csv.as_deref(), &moved.csv).into_boxed_str());
                if let Some(old) = settings_note.take() {
                    stuck_notes.retain(|note| *note != old);
                }
                let note = settings_table::note(&moved.settings, language);
                stuck_notes.push(note.clone());
                settings_note = Some(note);
                moved.flow_yaml
            }
            None => flow_yaml,
        };
        // A document that reads the table with a step of its own (or reads rows the app did not move) still needs its
        // file: a row for each setting it reads, with the default it gives.
        if let Some(whole) = settings_table::completed(&flow_yaml, settings_csv.as_deref()) {
            settings_csv = Some(whole.into_boxed_str());
        }
        // A row a step cannot do without (the recipient of a send step) that the request gave no value for is said, not
        // saved silently: the agent is marked not ready until the row is filled (`readiness::empty_settings`).
        if let Some(old) = empty_rows_note.take() {
            stuck_notes.retain(|note| *note != old);
        }
        let gaps =
            settings_csv.as_deref().map(|csv| settings_table::empty_required(&flow_yaml, csv)).unwrap_or_default();
        if !gaps.is_empty() {
            let note = settings_table::empty_required_words(&gaps, language);
            stuck_notes.push(note.clone());
            empty_rows_note = Some(note);
        }
        // Plugin settings declared as the agent's own secrets would stop every run.
        let flow_yaml = unused_env::drop_unused_env(unused_env::tidy_plugin_fields(flow_yaml));
        // A sentence the chatbot guide asks for does not belong in an agent with no customer.
        let flow_yaml = leaked_text::drop_customer_language_from_other_agents(flow_yaml);
        // `type: file-input` and the like are graphrt's `file` / `file-list`.
        let flow_yaml = file_inputs::name_file_input_types(flow_yaml);
        // `row_format: object` and a column both hashed and dropped are mended without a repair round.
        let flow_yaml = plugin_steps::tidy(flow_yaml);
        // A rule that guards empty facts stops the run, whatever the model wrote for `on_fail`.
        let flow_yaml = rule_stop::stop_on_empty_facts(flow_yaml);
        let flow_yaml = rule_stop::warn_on_source_mismatch(flow_yaml);
        let flow_yaml = rule_facts::mend_results_value_path(flow_yaml);
        let flow_yaml = sql_mends::mend_sql(flow_yaml);
        let flow_yaml = sql_mends::mend_null_tests(flow_yaml);
        let flow_yaml = sql_mends::mend_table_sources(flow_yaml);
        // The query that splits a sheet of blocks is the same for every such sheet: the app writes it.
        // Two inputs for the sheets of one workbook are one input: the model kept both eight times.
        let flow_yaml = example_inputs::merge_inputs_of_one_workbook(flow_yaml, files);
        let flow_yaml = input_files::mend_sheet_inputs(flow_yaml, files);
        let flow_yaml = block_queries::set_header_rows(flow_yaml, files);
        let flow_yaml = block_queries::add_block_queries(flow_yaml, files);
        // The tabs of the workbooks the narrative does not read yet are given to it and to the check of its numbers.
        // (only when the request says so: a file with personal columns is behind the check for emails and phones)
        let keep_rows_from_model = pii_guard::request_keeps_personal_data_from_model(job);
        let (flow_yaml, digests) = workbook_digests::add(flow_yaml, files, keep_rows_from_model);
        if let Some(note) = workbook_digests::note(&digests, language) {
            if !stuck_notes.contains(&note) {
                stuck_notes.push(note);
            }
        }
        // The owner's own files (the settings the app made) are not the person's data: no check stops on them.
        let flow_yaml = owner_data::drop_owner_checks(flow_yaml);
        // The check for emails and phone numbers before a model reads the person's cells is always the same.
        let flow_yaml = block_checks::add_item_personal_data_checks(block_checks::add_personal_data_checks(flow_yaml));
        // Files that hold personal data: the model steps get graphrt's `pii_guard`, and `pii-mask` where it fits.
        let flow_yaml = pii_guard::add_pii_protection(flow_yaml, files, pii_guard::pii_mask_available(), job);
        // Agent steps (a model that picks its own tools) get the safe limits and graphrt's personal data check.
        let flow_yaml = agent_step::apply_safe_profile(flow_yaml);
        // An address or number the model wrote into the text of a guarded step (the team's own mailbox) stops every run.
        let flow_yaml = literal_contacts::leave_literals_out(flow_yaml);
        // The same for the address the settings table holds, read by a guarded step: the sending step reads it, not the model.
        let flow_yaml = literal_contacts::leave_setting_reads_out(flow_yaml, settings_csv.as_deref());
        // A narrative step that reads the blocks of a tab is told to write an entry for each block.
        // (in the language the person asked the text in, which may not be the one they write in)
        let flow_yaml = block_checks::use_the_digest(flow_yaml);
        let flow_yaml = block_checks::add_block_coverage(flow_yaml, language::text_language(job).unwrap_or(language));
        // Counters of the guide's example (messages sent, places found) mean nothing in a report.
        let flow_yaml = report_output::drop_example_counters(flow_yaml);
        // A deck step whose deck has no marks and no map is checked after the run for table cells that did not change.
        let flow_yaml = deck_places::keep_guards(flow_yaml, unchanged);
        // Values the deck has no place for (marks it never had) are the narrative's items when it writes them.
        let flow_yaml = deck_values::point_values_at_the_narrative(flow_yaml, files);
        // The narrative of each country has a place in a deck that repeats a slide per country: the app writes that rule.
        let flow_yaml =
            deck_narrative_map::add_narrative_map(flow_yaml, files, language::text_language(job).unwrap_or(language));
        // The tables of that deck are filled from the same blocks of the template workbook.
        let flow_yaml = deck_tables::add_table_fill(flow_yaml, files);
        let flow_yaml = deck_campaigns::add_campaign_rule(flow_yaml, files);
        // A paragraph the map writes twice (the app's rule and the model's) is written once, by the first.
        let flow_yaml = deck_narrative_map::drop_repeated_paragraphs(flow_yaml);
        // The summary slide (one line for each market and a closing sentence) is filled from the narrative.
        let flow_yaml =
            deck_summary::add_summary_rules(flow_yaml, files, language::text_language(job).unwrap_or(language));
        let flow_yaml = deck_places::add_deck_guard(flow_yaml, files, language);
        // The narrative of a report is told what an entry and a title are, from the words of the request.
        let flow_yaml =
            narrative_lines::add_entry_lines(flow_yaml, job, language::text_language(job).unwrap_or(language));
        // The prompts of the model steps name the language the person asked the text in.
        let flow_yaml = match language::text_language(job) {
            Some(wanted) => text_language_fix::name_the_text_language(flow_yaml, wanted),
            None => flow_yaml,
        };
        // A rule of writing the person gave ("no semicolons") is a check of the report step, not only a sentence.
        let flow_yaml =
            style_checks::add_style_checks(flow_yaml, job, language::text_language(job).unwrap_or(language));
        // The figures of the text are written as a report shows them (percent, thousand separator, currency code).
        let flow_yaml = number_format::add_number_format(flow_yaml, language::text_language(job).unwrap_or(language));
        // What the text must not say (its own input), the sentence under the table of a market, an entry for each market.
        let flow_yaml = report_text_rules::add_report_text_rules(
            flow_yaml,
            files,
            language::text_language(job).unwrap_or(language),
        );
        // The narrative is told the style of the paragraphs of the deck it fills (tone, order, closing advice).
        let flow_yaml =
            style_examples::add_style_examples(flow_yaml, files, language::text_language(job).unwrap_or(language));
        // ... and how long a paragraph may be for the box the deck has for it.
        let flow_yaml = text_fit::add_word_limit(flow_yaml, files, language::text_language(job).unwrap_or(language));
        // A table of a wide file is limited to the columns its SQL reads (the duckdb plugin's allowlist).
        let flow_yaml = keep_columns::add_keep_columns(flow_yaml, files);
        let flow_yaml = keep_columns::keep_hashed_columns(flow_yaml);
        // A QC report file and the comparison with a reference narrative, when the request asks for them.
        // The report text must not be empty before a deck or a file is made from it.
        let flow_yaml = narrative_check::add_not_empty_checks(flow_yaml);
        // A grounded text that can reach a send is stopped when a number of it is not in the facts.
        let flow_yaml = grounding_numbers::read_ratios_as_percent(flow_yaml);
        let flow_yaml = grounded_gate::add_gates(flow_yaml);
        // A wrong answer of a structured step is asked again once (graphrt's `revise`), not a failed run.
        // (a new agent only: a change keeps the steps it did not touch exactly as they were)
        let flow_yaml = if unchanged.is_none() { narrative_check::add_schema_retry(flow_yaml) } else { flow_yaml };
        extra_files = extra_files.merge(extract::extra_files(&reply));
        let flow_yaml = eval_steps::add_evaluation_steps(flow_yaml, extra_files);
        let flow_yaml = eval_steps::drop_model_copy_of_qc_report(flow_yaml);
        // Graph references in a Jinja template, a body wired from its container, dotted selectors.
        let flow_yaml = shape::tidy(flow_yaml);
        // Drafts shown in an approval become editable fields, and what follows reads the edit.
        let flow_yaml = drafts::make_drafts_editable(flow_yaml);
        // Steps the model left untitled get a title in the job's language, not the app's English one.
        let flow_yaml = app_texts::title_untitled_steps(flow_yaml, language);
        // ... and the steps the app added have the person's language too.
        let flow_yaml = app_texts::localize_app_titles(flow_yaml, language);
        // A question before a lookup the job never asked for becomes a proposal to trust its host.
        let (flow_yaml, mut lookup_hosts) = needs::drop_unrequested_lookup_approvals(flow_yaml, job, kept_approvals);
        // A lookup on a well-known public API is proposed for trust rather than sent back:
        // the repair round made models add a question nobody asked for.
        lookup_hosts.extend(needs::well_known_lookup_hosts(&flow_yaml, trusted_hosts));
        // A problem the model was told and did not mend is mended by the app when it can.
        let (flow_yaml, notes) =
            stuck_fixes::mend_stuck(flow_yaml, last_repair.as_ref().map(|(problem, _)| problem.as_str()), language);
        for note in notes {
            if !stuck_notes.contains(&note) {
                stuck_notes.push(note);
            }
        }
        // The result of a report comes from its narrative: another model step's output is taken out of `end`.
        let flow_yaml = match end_outputs::drop_outputs_of_other_steps(&flow_yaml) {
            Some((mended, dropped)) => {
                for output in &dropped {
                    log::info!(
                        "the output `{}` of step `{}` is out of `end`: no tab is read there",
                        output.variable,
                        output.step
                    );
                    if !dropped_outputs
                        .iter()
                        .any(|known| known.variable == output.variable && known.step == output.step)
                    {
                        dropped_outputs.push(output.clone());
                    }
                }
                mended
            }
            None => flow_yaml,
        };
        // An email step with no subject (or one read from an approval field with no default) gets the agent's name.
        let flow_yaml = email_subject::add_missing_subjects(flow_yaml);
        // A step that sends with no approval before it gets the app's own question (no repair round for it).
        let flow_yaml = approval_mend::add_missing_approvals(flow_yaml, trusted_hosts, language);
        let explanation = with_trust_proposals(live::opening_text(&reply), &lookup_hosts);
        let proposed_hosts = extract::proposed_trusted_hosts(&explanation);
        // A build holds the email for the account question the app asks itself ([`provider_choice::sender_fallback_question`]);
        // a change has no such question, so only a reply that asks holds it.
        let asks_email_account =
            !is_a_change || delivery::reply_asks_email_account(&reply, &channels::available_channels());
        let trust = DraftTrust {
            trusted_hosts,
            proposed_hosts: &proposed_hosts,
            agents,
            columns,
            files,
            request: job,
            asks_email_account,
        };
        // A reply with no workflow document (a question, or a sentence about what was fixed) is
        // asked for again with the last document in front of the model, and does not use up a
        // repair attempt: it fixed nothing, and the repairs that follow still get their rounds.
        if !extract::has_workflow_document(&reply) && patched.is_none() {
            // A message that asks, complains or is unclear is answered, and the agent stays as it is.
            if let (Some(current), true) = (unchanged, intent::is_no_change(&reply)) {
                let summary = flow::summarize_flow(current)
                    .map_err(|error| AppError::DraftNotValid { problem: error.to_string(), explanation: None })?;
                let answer = intent::answer_text(&reply);
                return Ok(ValidDraft {
                    reply,
                    first_reply: None,
                    flow_yaml: current.to_owned(),
                    summary,
                    explanation: answer.clone(),
                    answer: Some(answer),
                    settings_csv: None,
                });
            }
            if document_retries >= MAX_DOCUMENT_RETRIES {
                return Err(AppError::DraftNotValid { problem: NO_DOCUMENT_PROBLEM.to_owned(), explanation: None });
            }
            document_retries += 1;
            log::info!("the reply has no workflow document (ask {document_retries})");
            log::debug!(target: "graphrt_lib::agent_builder::invalid_drafts", "the reply without a document:\n{reply}");
            report(on_progress, BuildStage::Repairing, "Asking for the workflow document again");
            // A change whose patch did not read gets the patch asked again, not the whole document (round 32's p2 wrote
            // 12,838 tokens and four repair rounds after a patch with `[items[*].status]`).
            let patch_base = is_a_change || last_document.is_some();
            let unreadable = step_patch::unreadable_patch(&reply).filter(|_| patch_base);
            messages.push(Message::assistant(reply));
            let again = match unreadable {
                Some(error) => step_patch::patch_again_request(&error),
                None => {
                    step_patch::with_patch_offer(prompt::missing_document_request(last_document.as_deref()), patch_base)
                }
            };
            messages.push(Message::user(again));
            reply = ask_model(
                builder,
                &messages,
                on_progress,
                BuildStage::Repairing,
                "Asking for the workflow document again",
            )
            .await?;
            continue;
        }
        *last_document = Some(flow_yaml.clone());
        // A step that only works out a value nobody reads does nothing for the job.
        let patch_problem = patched.and_then(Result::err).map(Err);
        let validated = patch_problem
            .unwrap_or_else(|| validate_draft_waiving(&flow_yaml, builder, &trust, &waived))
            .and_then(|summary| match draft_audit::unused_result_problem(&flow_yaml, unchanged) {
                Some(problem) => Err(problem),
                None => Ok(summary),
            });
        // The files the person chose as knowledge are only used when a step reads their base.
        let validated = match (validated, knowledge_base) {
            (Ok(summary), Some(base)) => match knowledge_files::problem(&flow_yaml, base) {
                Some(problem) => Err(problem),
                None => Ok(summary),
            },
            (other, _) => other,
        };
        // A file a table reads must be one the saved agent has at its first run (item 378's rerun 8, uc07).
        let validated = match validated {
            Ok(summary) => match config_files::problem(&flow_yaml, settings_csv.as_deref().or(saved_settings)) {
                Some(problem) => Err(problem),
                None => Ok(summary),
            },
            other => other,
        };
        // The steps that need no model are tried on the example files: a SQL error DuckDB finds
        // only when it binds the query goes back like any other problem. After the repair rounds
        // it is told to the person instead of failing the build, and so is a trial that could not run.
        let max_repairs = if files.is_empty() { MAX_REPAIR_ATTEMPTS } else { MAX_REPAIR_ATTEMPTS_WITH_FILES };
        // A fix the check asks for after a chat change has the repairs of the agent's build mode (`build_modes.yaml`).
        let max_repairs = match (from_the_app, brief_check::after_change::fix_repairs()) {
            (true, Some(most)) => max_repairs.min(most),
            _ => max_repairs,
        };
        let mut trial_note: Option<String> = None;
        // A change that only adds must not narrow the report, and a value a filter compares a column
        // with must be one the example file has (read locally; no cell value goes to the model).
        let validated = match validated {
            Ok(summary) => {
                let sample_paths = samples.map_or(&[][..], |samples| samples.paths);
                match filter_change::check(&flow_yaml, unchanged, change, files, sample_paths).await {
                    Some(problem) => Err(problem),
                    None => Ok(summary),
                }
            }
            other => other,
        };
        // A step written by hand for what a plugin found for the job does (asked of the plugin search).
        let validated = match validated {
            Ok(summary) if !waived.contains(&waivers::HANDMADE) => {
                match handmade_steps::problem(&flow_yaml, job, unchanged, plugins).await {
                    Some(problem) => Err(problem),
                    None => Ok(summary),
                }
            }
            other => other,
        };
        // What the opening sentences say the agent does is done by a step of the document (`claims.yaml`).
        let validated = match validated {
            Ok(summary) if !waived.contains(&waivers::CLAIM) => {
                match claims::unbacked_claim(&live::opening_text(&first_reply), &flow_yaml, language) {
                    Some(problem) => Err(problem),
                    None => Ok(summary),
                }
            }
            other => other,
        };
        let validated = match (validated, samples) {
            (Ok(summary), Some(samples)) => match dry_run::check(
                &flow_yaml,
                files,
                dry_run::Samples { settings: settings_csv.as_deref().or(samples.settings), ..samples },
                language,
            )
            .await
            {
                dry_run::Outcome::Problem(problem)
                    if repair_attempts < max_repairs && trial_repairs < dry_run::trial_config().max_repairs =>
                {
                    trial_repairs += 1;
                    Err(problem)
                }
                dry_run::Outcome::Problem(problem) if from_the_app => Err(problem),
                dry_run::Outcome::Problem(problem) => {
                    trial_note = Some(dry_run::unresolved_sentence(&problem, reply_language));
                    Ok(summary)
                }
                dry_run::Outcome::Skipped(note) => {
                    trial_note = Some(note);
                    Ok(summary)
                }
                dry_run::Outcome::Passed => Ok(summary),
            },
            (Ok(summary), None) => {
                // No example file, so no trial run to install what the steps use: the plugins the app may install
                // by itself are installed now (a chatbot that masks personal data needs `pii-mask` to answer).
                dry_run::install_used_plugins(&flow_yaml).await;
                Ok(summary)
            }
            (other, _) => other,
        };
        let explanation = match trial_note {
            Some(note) => format!("{} {note}", as_sentence(&explanation)).trim().to_owned(),
            None => explanation,
        };
        let problem = match validated {
            Ok(summary) if repair_attempts == 0 => {
                // A reply of a change that left the document as it was does not claim a change.
                let explanation =
                    reply_text::clean(&explanation, unchanged, &flow_yaml, &reply, change, reply_language);
                // What the app took out or changed itself on the first pass is said too.
                let explanation =
                    with_app_notes(explanation, &broken_check::notes_still_true(&stuck_notes, &taken_out, &flow_yaml));
                // Checks given up in an earlier turn that still fire: one short reminder, not the old note again.
                let explanation = match waivers::combined_note(&given_up, &still_open, reply_language) {
                    Some(note) => format!("{} {note}", as_sentence(&explanation)).trim().to_owned(),
                    None => explanation,
                };
                let explanation = match end_outputs::combined_note(&dropped_outputs, reply_language) {
                    Some(note) => format!("{} {note}", as_sentence(&explanation)).trim().to_owned(),
                    None => explanation,
                };
                return Ok(ValidDraft {
                    reply,
                    first_reply: None,
                    flow_yaml,
                    summary,
                    explanation,
                    answer: None,
                    settings_csv,
                });
            }
            Ok(summary) => {
                let explanation = explanation_after_repairs(&live::opening_text(&first_reply), &explanation);
                let explanation =
                    reply_text::clean(&explanation, unchanged, &flow_yaml, &reply, change, reply_language);
                let explanation =
                    with_app_notes(explanation, &broken_check::notes_still_true(&stuck_notes, &taken_out, &flow_yaml));
                let explanation = match end_outputs::combined_note(&dropped_outputs, reply_language) {
                    Some(note) => format!("{} {note}", as_sentence(&explanation)).trim().to_owned(),
                    None => explanation,
                };
                let explanation = match waivers::combined_note(&given_up, &still_open, reply_language) {
                    Some(note) => format!("{} {note}", as_sentence(&explanation)).trim().to_owned(),
                    None => explanation,
                };
                let first_reply = Some(first_reply);
                return Ok(ValidDraft {
                    reply,
                    first_reply,
                    flow_yaml,
                    summary,
                    explanation,
                    answer: None,
                    settings_csv,
                });
            }
            Err(problem) => problem,
        };
        log::info!("drafted workflow is invalid (attempt {}): {problem}", repair_attempts + 1);
        log::debug!(target: "graphrt_lib::agent_builder::invalid_drafts", "the invalid draft:\n{flow_yaml}");
        // The same problem twice, or the last round: a check the app can give up is given up and the
        // person told, instead of a model call with a larger request that gets the same document.
        let returned_again = last_repair.as_ref().is_some_and(|(last, _)| *last == problem);
        same_problem_returns = if returned_again { same_problem_returns + 1 } else { 0 };
        // A check about what the numbers cover (month, brands, money, deck texts) gets one round: a
        // model that is sent back with a long list rewrites more than it was asked (the first real
        // measure ended with a broken deck map), so a soft check that fires again is given up at once.
        // A change to an agent that already had the same soft problem: the person was told when it was
        // built, so the change is not spent on it and the reply does not say it again (the 14th measure
        // repeated the deck note in all five turns of one chat).
        let told_before: Vec<&'static str> = match unchanged {
            Some(old_document) if !waivers::waivable_in(&problem, &waived).is_empty() => {
                let before = validate_draft_waiving(old_document, builder, &trust, &[]).err().unwrap_or_default();
                waivers::waivable_in(&problem, &waived)
                    .into_iter()
                    .filter(|key| waivers::is_soft(key) && waivers::waivable_in(&before, &[]).contains(key))
                    .collect()
            }
            _ => Vec::new(),
        };
        if !told_before.is_empty() {
            for key in told_before {
                log::info!("the check `{key}` already fired for the document before this change: given up, reminded");
                still_open.push(key);
                waived.push(key);
            }
            continue;
        }
        let soft_again: Vec<&'static str> = waivers::waivable_in(&problem, &waived)
            .into_iter()
            .filter(|key| waivers::is_soft(key) && soft_sent.contains(key))
            .collect();
        if !soft_again.is_empty() {
            for key in soft_again {
                log::info!("the model kept a problem of the check `{key}` after one round: the check is given up");
                given_up.push((key, problem.clone()));
                waived.push(key);
            }
            continue;
        }
        for key in waivers::waivable_in(&problem, &waived) {
            if waivers::is_soft(key) && !soft_sent.contains(&key) {
                soft_sent.push(key);
            }
        }
        if returned_again || repair_attempts >= max_repairs {
            let fired = waivers::waivable_in(&problem, &waived);
            if !fired.is_empty() {
                for key in fired {
                    log::info!("the model kept a problem of the check `{key}`: the check is given up");
                    given_up.push((key, problem.clone()));
                    waived.push(key);
                }
                continue;
            }
        }
        // A check step the model returned unwritable twice is left out, with a sentence to the person, instead of
        // a build that ends with no agent (round 18's p2: one `rule-check` error six times).
        if returned_again {
            if let Some((mended, note)) = broken_check::leave_out(&flow_yaml, &problem, language) {
                log::info!("the model kept a problem about a check step: the step is left out");
                if let Some(gone) = broken_check::taken_out(&flow_yaml, &mended, &note) {
                    taken_out.retain(|earlier| earlier.note != gone.note);
                    taken_out.push(gone);
                }
                reply = format!("```yaml\n{mended}```\n");
                last_repair = None;
                continue;
            }
        }
        if repair_attempts >= max_repairs {
            return Err(AppError::DraftNotValid { problem, explanation: None });
        }
        // The same problem back after the targeted round too: more rounds of it only cost (round 30's p1 spent six
        // rounds on one problem). The build ends here, as at the last round.
        if same_problem_returns >= MAX_SAME_PROBLEM_RETURNS {
            log::info!("the model returned the same problem {} times: no more repair rounds", same_problem_returns + 1);
            return Err(AppError::DraftNotValid { problem, explanation: None });
        }
        // A repair round that would pass the build's limit is not started (the person is asked above the amount that
        // asks); a new agent then keeps its last draft (`kept_draft`).
        if !build_spend::may_repair(|| {
            report(on_progress, BuildStage::Repairing, "Waiting for your answer about the cost")
        })
        .await
        {
            log::info!("a repair round would pass the build's cost limit: no more repair rounds");
            return Err(AppError::DraftNotValid { problem, explanation: None });
        }
        repair_attempts += 1;
        report(on_progress, BuildStage::Repairing, "Fixing a problem in the draft");
        let help = repair::format_help(&problem, &flow_yaml);
        let repeated = last_repair.as_ref().is_some_and(|(last, length)| *last == problem && *length == messages.len());
        let request = if repeated {
            messages.truncate(messages.len() - 2);
            prompt::repeated_repair_request(&problem, &help, repair::named_steps(&problem, &flow_yaml).as_deref())
        } else {
            prompt::repair_request(&problem, &help)
        };
        // A change, and a new agent's draft once there is one, may send only the steps it mends: round 33's three
        // repairs of the first draft wrote the whole document again (5,600 to 6,500 tokens each).
        let request = step_patch::with_patch_offer(request, is_a_change || last_document.is_some());
        // The earlier drafts are not sent again: the last document is the one to fix.
        draft_history::drop_earlier_drafts(&mut messages, first_repair_message);
        messages.push(Message::assistant(reply));
        messages.push(Message::user(request));
        last_repair = Some((problem, messages.len()));
        reply =
            ask_model(builder, &messages, on_progress, BuildStage::Repairing, "Fixing a problem in the draft").await?;
    }
}

/// What a draft is checked against besides the format.
#[derive(Clone, Copy)]
struct DraftContext<'a> {
    /// The agent's trusted lookup hosts (none for a new agent).
    trusted_hosts: &'a TrustedHosts,
    /// The user's agents a step may call.
    agents: &'a [KnownAgent],
    /// Column names of the attached example files.
    columns: &'a [String],
    /// Names and sheets of the attached example files.
    files: &'a [file_structure::ExampleFileInfo],
    /// What the person asked for, in their words (for a change: the agent's job and the change).
    job: &'a str,
    /// Approvals the agent already has (none for a new agent): a change never drops them,
    /// they may be the person's own; only questions the draft added before a lookup go.
    kept_approvals: &'a [String],
    /// The language of the agent's own texts (the job's; for a change, the agent's).
    language: language::Language,
    /// The language the person is answered in (for a change: the one they wrote the message in).
    reply_language: language::Language,
    /// The agent's current document when the draft is a change: the model may then answer
    /// `No change:` instead of writing a document. `None` for a new agent.
    unchanged: Option<&'a str>,
    /// The person's message when the draft is a change.
    change: Option<&'a str>,
    /// Where the example files are, to try the steps that need no model on them: the build's own
    /// paths, or the ones the agent kept for its revisions.
    samples: Option<dry_run::Samples<'a>>,
    /// The plugins the search found for the job and the prompt listed ([`handmade_steps`]); `None` when the
    /// prompt was not made from a search (a plan, a measure of the checks alone).
    plugins: Option<&'a crate::plugins::plugin_prompt::PluginPrompt>,
    /// The knowledge base of the person's knowledge files: a draft must read it (a new agent only).
    knowledge_base: Option<&'a knowledge_files::KnowledgeBaseRef>,
    /// The table of settings the agent already has (`config/settings.csv`), for a change: a document that reads the
    /// file finds it there ([`config_files`]).
    saved_settings: Option<&'a str>,
    /// The change is one the app asked for (the check's fix): a draft whose trial on the example files still fails
    /// after the repairs is not saved, as a person's change with a note would be (item 374's round 3 saved such a fix,
    /// and the agent no longer ran).
    from_the_app: bool,
}

/// `explanation` followed by a "Trust <host> for lookups" line for each of `hosts` it does
/// not propose yet: the app shows each as a button.
fn with_trust_proposals(explanation: String, hosts: &[String]) -> String {
    let proposed = extract::proposed_trusted_hosts(&explanation);
    let lines: Vec<String> =
        hosts.iter().filter(|host| !proposed.contains(host)).map(|host| format!("Trust {host} for lookups")).collect();
    if lines.is_empty() {
        explanation
    } else {
        format!("{}\n{}", explanation.trim_end(), lines.join("\n"))
    }
}

/// Most tokens of the builder's plain-words account of a draft that stayed invalid.
const MAX_FAILURE_EXPLANATION_TOKENS: u32 = 300;

/// The names of the files the person attached, for what the builder says when it fails.
fn attached_names(files: &[file_structure::ExampleFileInfo]) -> Vec<String> {
    files.iter().map(|file| file.name.clone()).collect()
}

/// `explanation` followed by what the app changed itself, one sentence each.
fn with_app_notes(explanation: String, notes: &[String]) -> String {
    if notes.is_empty() {
        return explanation;
    }
    format!("{} {}", as_sentence(&explanation), notes.join(" ")).trim().to_owned()
}

/// `drafted`, with the builder's own account added when the draft stayed invalid: what
/// could not be done, in plain words and in the person's `language`, and a question or a
/// suggestion that would let it work. So the chat does not end at "could not write a working
/// agent" with nothing to answer. When that call fails too, the error stays as it was.
async fn explained_failure(
    drafted: AppResult<ValidDraft>,
    builder: &BuilderModel,
    request: &str,
    language: language::Language,
    attached: &[String],
) -> AppResult<ValidDraft> {
    let Err(AppError::DraftNotValid { problem, explanation: None }) = drafted else { return drafted };
    let messages = vec![
        Message::system(prompt::FAILURE_EXPLANATION_ROLE),
        Message::user(prompt::failure_explanation_request(request, &problem, language, attached)),
    ];
    // The model of the mode the build runs in, not the router's pick: item 374's round 2 asked `graphrt-auto` for these
    // three sentences in an economy build and the router served Opus. A mode that names no model gets the tier of
    // the repairs.
    let named = build_modes::named_model(BuildStage::Drafting, &builder.choice);
    let pinned =
        if named.is_some() { None } else { reply_limits::pinned_tier(BuildStage::Repairing, false, &builder.choice) };
    let request = ChatRequest::new(named.unwrap_or_else(|| builder.choice.name.clone()), messages)
        .with_max_tokens(MAX_FAILURE_EXPLANATION_TOKENS);
    let call = builder.model.chat(request);
    let started = match pinned {
        Some(tier) => crate::graphrt_credit::with_pinned_tier(tier, call).await,
        None => call.await,
    };
    let answer = match started {
        Ok(stream) => graphrt_llm::collect(stream, |_| {}).await,
        Err(error) => Err(error),
    };
    let explanation = match answer {
        Ok(response) => Some(response.text.trim().to_owned()).filter(|text| !text.is_empty()),
        Err(error) => {
            log::warn!("could not ask the model to explain the invalid draft: {error}");
            None
        }
    };
    Err(AppError::DraftNotValid { problem, explanation })
}

/// The opening of the first reply, followed by the "Trust <host> for lookups" lines of the
/// last one (the buttons the app shows for the hosts the repaired document looks up).
/// A first reply without an opening keeps the last one.
///
/// @example `explanation_after_repairs("Finds cafes.", "I added a key. Trust a.test for lookups")`
/// is "Finds cafes.\nTrust a.test for lookups"
fn explanation_after_repairs(first_opening: &str, last_opening: &str) -> String {
    if first_opening.trim().is_empty() {
        return last_opening.to_owned();
    }
    let proposals: Vec<String> = extract::proposed_trusted_hosts(last_opening)
        .into_iter()
        .filter(|host| !extract::proposed_trusted_hosts(first_opening).contains(host))
        .map(|host| format!("Trust {host} for lookups"))
        .collect();
    if proposals.is_empty() {
        first_opening.to_owned()
    } else {
        format!("{}\n{}", first_opening.trim_end(), proposals.join("\n"))
    }
}

/// `flow_yaml` with the model steps that name a provider this computer has not set up moved
/// to the builder's own model.
///
/// The prompt tells the model which provider and model to write, but its worked examples
/// use others, and a small local model copies those and then fails to correct them in the
/// repair rounds ("still not valid after 2 fixes: model nodes use provider(s) openai").
/// Which model runs a step is the app's knowledge, not the drafting model's, so the app
/// fixes it instead of asking again. Steps on a provider that is set up are left alone.
fn use_available_models(flow_yaml: String, builder: &BuilderModel) -> String {
    let Ok(summary) = flow::summarize_flow(&flow_yaml) else { return flow_yaml };
    let mut document = flow_yaml;
    for provider in &summary.model_providers {
        if builder.available_providers.contains(provider) {
            continue;
        }
        let (to_provider, to_model) = (provider_name(builder.choice.provider), builder.choice.name.as_str());
        match crate::deploy::fixes::switch_model_provider(&document, provider, to_provider, to_model) {
            Ok((switched, steps)) => {
                log::info!("the draft used {provider}, which is not set up: moved {steps} step(s) to {to_provider}");
                document = switched;
            }
            Err(error) => log::warn!("could not move the draft's {provider} steps to {to_provider}: {error}"),
        }
    }
    document
}

/// What a draft may rely on: which hosts its lookups may use without an approval, and
/// which of the user's agents it may call.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DraftTrust<'a> {
    /// The agent's trusted lookup hosts (stored in the app, none for a new agent).
    pub trusted_hosts: &'a TrustedHosts,
    /// Hosts the reply proposes with "Trust <host> for lookups". A lookup on one of
    /// them is accepted without an approval because the user sees the proposal as a
    /// button: it stays untrusted, and runs refuse it, until the user clicks.
    pub proposed_hosts: &'a [String],
    /// The user's agents a step may call (`agents/<id>`); see [`callable_agents`].
    pub agents: &'a [KnownAgent],
    /// Column names of the example files the person attached (empty without files): the
    /// columns a SQL step hashes or drops must be among them.
    pub columns: &'a [String],
    /// Names and sheets of the example files (empty without files): the draft gets one `file`
    /// input per file and reads each sheet through the input of the workbook that has it.
    pub files: &'a [file_structure::ExampleFileInfo],
    /// What the person asked for (the job), for the checks that compare the draft with the request.
    pub request: &'a str,
    /// Whether the email whose account is still to be chosen is held for a question: the app asks it itself for a build, and
    /// for a change only a reply that asks it does ([`delivery::reply_asks_email_account`]).
    pub asks_email_account: bool,
}

/// The problem to send back when the request sends to a channel no step sends through ([`delivery`]).
///
/// An email whose account is still to be chosen is left to the question only when the reply asks it
/// (`trust.asks_email_account`): a reply that does not ask has no sending step to wait for.
fn delivery_problem(flow_yaml: &str, request: &str, asks_email_account: bool) -> Option<String> {
    let channels = channels::available_channels();
    let email_open =
        asks_email_account && !provider_choice::email_senders_to_ask(request, &provider_choice::all_facts()).is_empty();
    delivery::missing_delivery(flow_yaml, request, &channels, email_open)
}

/// Compiles the document and checks its model nodes use configured providers.
/// `Err` holds a message meant for the model to fix.
fn validate_draft(flow_yaml: &str, builder: &BuilderModel, trust: &DraftTrust<'_>) -> Result<FlowSummary, String> {
    validate_draft_waiving(flow_yaml, builder, trust, &[])
}

/// What the model is told when its draft uses providers that are not set up; `place` is where
/// they would have to be (this computer, or this team in Graphrt Studio).
fn unavailable_providers_message(
    unavailable: &[&str],
    place: &str,
    fallback_provider: &str,
    fallback_model: &str,
) -> String {
    format!(
        "model nodes use provider(s) {} that are not set up {place}; use provider `{fallback_provider}` with model `{fallback_model}`",
        unavailable.join(", ")
    )
}

/// [`validate_draft`] without the checks in `waived` ([`waivers`]): the ones the model returned the
/// same problem for twice, which the person is told were not passed.
fn validate_draft_waiving(
    flow_yaml: &str,
    builder: &BuilderModel,
    trust: &DraftTrust<'_>,
    waived: &[&'static str],
) -> Result<FlowSummary, String> {
    let gate = |key: &str, problem: Option<String>| if waived.contains(&key) { None } else { problem };
    // Everything the static checks find is sent back in one message (item 378's root cause A): a draft that was wrong
    // at three levels (a provider, a field of a plugin step, an approval) cost three model calls of 30 thousand tokens
    // each, one level per call. A level that makes the ones after it meaningless (a document that does not compile)
    // is the last of its message.
    let mut findings: Vec<String> = Vec::new();
    // The first error of compiling the document: the checks that read the compiled document cannot run, and the
    // checks of the text of the document still do, so the message carries both.
    let mut compile_error: Option<String> = None;
    // The fields of plugin steps are judged on the document as the model wrote it; the checks that read the compiled
    // document run on `flow_yaml`, which is the same document unless a field of a plugin step is all that keeps it from
    // compiling: then it is the document with those fields filled in (never kept), so the findings of the rest of the
    // checks come in the same message.
    let written = flow_yaml;
    let mut filled_document: Option<String> = None;
    let summary = match flow::summarize_flow(written) {
        Ok(summary) => Some(summary),
        Err(AppError::InvalidInput(_)) => return Err("the reply did not contain a workflow document".to_owned()),
        Err(other) => {
            let tolerant = plugin_steps::with_required_fields_filled(written)
                .and_then(|document| flow::summarize_flow(&document).ok().map(|summary| (document, summary)));
            match tolerant {
                Some((document, summary)) => {
                    filled_document = Some(document);
                    compile_error = Some(other.to_string());
                    Some(summary)
                }
                None => {
                    compile_error = Some(other.to_string());
                    None
                }
            }
        }
    };
    let flow_yaml = filled_document.as_deref().unwrap_or(written);
    let compile_error_of_fields = filled_document.is_some().then(|| compile_error.take()).flatten();
    let unavailable: Vec<&str> = summary
        .iter()
        .flat_map(|summary| summary.model_providers.iter())
        .map(String::as_str)
        .filter(|provider| !builder.available_providers.iter().any(|available| available == provider))
        .collect();
    if !unavailable.is_empty() {
        findings.push(unavailable_providers_message(
            &unavailable,
            credentials::current_provider_set_up_place(),
            provider_name(builder.choice.provider),
            &builder.choice.name,
        ));
    }
    // Local CLI providers cannot call tools, and only Claude Code takes images.
    let capability_gaps = kept(flow::find_local_cli_capability_gaps(flow_yaml), &mut compile_error).unwrap_or_default();
    if !capability_gaps.is_empty() {
        findings.push(format!(
            "{}. Local CLI providers cannot call tools, and only Claude Code reads images: use an `llm` step instead \
             of an `agent` step with tools, or give that step a provider with an API key",
            capability_gaps.join("; ")
        ));
    }
    // Placeholder hosts (copied from examples) can only fail at run time.
    let placeholders = kept(flow::find_placeholder_http_steps(flow_yaml), &mut compile_error).unwrap_or_default();
    if !placeholders.is_empty() {
        findings.push(format!(
            "these steps call placeholder addresses that do not exist: {}. Use the real API of the service, or a \
             plugin step if a listed plugin, installed or not, covers it: look at the plugin list first and prefer \
             its steps. Only when no listed plugin covers a part of the job, and it is a lookup of businesses or \
             places, use the Google Places text search of the cafe example \
             (`https://maps.googleapis.com/maps/api/place/textsearch/json` with a `GOOGLE_MAPS_API_KEY` secret in \
             the `key` param), keep it a lookup and propose trusting its host; ask about the key under Questions. \
             Never write an address the person did not give you. If no real API or plugin fits, read the address from an `env` value \
             (e.g. `{{{{#env.SEND_URL#}}}}`) and say in your opening sentence which service or plugin the user \
             should connect",
            placeholders.join(", ")
        ));
    }
    // graphrt looks a tool up only when the step runs: an invented agent or file tool
    // ("agents/csv_reader", "documents/create_pptx") compiles and fails the first run.
    findings.extend(kept(flow::find_unknown_tools(flow_yaml, trust.agents), &mut compile_error).flatten());
    // File tools only see the agent's workspace: a file the person gives is a `file` input.
    if let Some(problem) = file_inputs::file_paths_as_text(flow_yaml) {
        findings.push(problem);
    }
    // An installed plugin checks its fields only when it runs; the catalog knows them now.
    let config_problems = plugin_steps::config_problems(written);
    // The compiler refused the document for a reason the check of the fields does not name: it is said as it is.
    if config_problems.is_empty() {
        findings.extend(compile_error_of_fields);
    }
    if !config_problems.is_empty() {
        findings.push(config_problems.join("; "));
    }
    findings.extend(plugin_steps::file_paths_without_uploads(flow_yaml));
    findings.extend(plugin_steps::literal_upload_paths(flow_yaml));
    findings.extend(plugin_steps::personal_columns_problem(flow_yaml, trust.columns));
    findings.extend(plugin_steps::nested_templates_problem(flow_yaml));
    // What the draft does with the person's files, in one message so a repair round fixes all of it:
    // a file in a template is only its name (a model step without file tools invents the content),
    // one `file` input per attached example file and each sheet read through its own workbook's
    // input, a column the SQL names must exist in an attached file, personal columns are hashed or
    // dropped, and the numbers reach a model only after a check for emails and phone numbers.
    let file_problems: Vec<String> = [
        file_inputs::file_inputs_unread_with(flow_yaml, !trust.files.is_empty()),
        example_inputs::example_inputs_problem(flow_yaml, trust.files),
        sql_checks::sql_columns_problem_waiving(flow_yaml, trust.files, waived),
        sql_checks::sql_bind_problem_waiving(flow_yaml, trust.files, waived),
        gate(waivers::CROSS_JOIN, sql_cross_join::cross_joined_groups(flow_yaml)),
        gate(waivers::ALWAYS_TRUE, sql_always_true::always_true_problem(flow_yaml)),
        sql_checks::personal_columns_left_open(flow_yaml, trust.files),
        block_checks::block_sheet_read_as_a_table(flow_yaml, trust.files),
        block_checks::block_facts_not_in_the_narrative(flow_yaml),
        sql_checks::facts_without_pii_check(flow_yaml),
        sql_checks::facts_without_error_rule(flow_yaml),
        step_outputs::reads_of_missing_sql_output(flow_yaml),
        rule_stop::mixed_error_rules_problem(flow_yaml),
        rule_facts::rule_reads_missing_fact(flow_yaml),
        rule_expressions::unknown_call_problem(flow_yaml),
        rule_none::rule_fails_on_empty_facts(flow_yaml),
        cross_source::rule_compares_one_source(flow_yaml),
        gate(waivers::CUSTOMER_COUNT, customer_count::customers_counted_by_order(flow_yaml, trust.files)),
        gate(waivers::ENTITY_GRAIN, entity_grain::fact_without_the_entry_key(flow_yaml)),
        deck_places::mismatch_problem(flow_yaml, trust.files),
        deck_map::map_problem(flow_yaml, trust.files),
        gate(waivers::PARTS_SUM, cross_source::rule_compares_parts_not_their_sum(flow_yaml)),
        gate(waivers::BRAND_VALUES, period_scope::scope_values_problem(flow_yaml, trust.files)),
        gate(waivers::INPUT_KIND, input_kinds::input_kind_problem(flow_yaml, trust.files)),
        gate(waivers::FILE_INPUT, file_input_without_example::problem(flow_yaml, trust.files)),
        input_defaults::default_name_problem(flow_yaml, trust.files),
        item_fields::item_field_problem(flow_yaml, trust.files),
        gate(waivers::DECK_STALE, deck_stale::stale_problem(flow_yaml, trust.files)),
        gate(waivers::ATTRIBUTION, narrative_rules::attribution_problem(flow_yaml)),
        gate(waivers::TEXT_CELLS, cell_format::text_cells_problem(flow_yaml)),
        gate(waivers::ENTITY_QC, qc_pack::entity_qc_problem(flow_yaml)),
        value_reads::wide_value_problem(flow_yaml),
        blocks_unnest::unnest_problem(flow_yaml),
        gate(waivers::APPROVAL, approval_order::approval_problem(flow_yaml, trust.request)),
        gate(waivers::DELIVERY, delivery_problem(flow_yaml, trust.request, trust.asks_email_account)),
        gate(waivers::APPROVAL_SEND, approval_send::problem(flow_yaml, &channels::available_channels())),
        gate(waivers::HTTP_EMAIL, delivery::email_by_http_problem(flow_yaml, &channels::available_channels())),
        gate(waivers::SHEET_WRITE, sheet_write::missing_sheet_write(flow_yaml, trust.request)),
        gate(waivers::PARTS, report_parts::unread_problem(flow_yaml, trust.files, trust.request)),
        unused_tables::unused_tables_problem(flow_yaml),
        sql_addresses::address_in_query_problem(flow_yaml),
        code_checks::first_run_problem(flow_yaml),
        gate(waivers::COUNTED_AFTER_FILTER, counted_after_filter::problem(flow_yaml)),
        sql_params::unbound_params_problem(flow_yaml),
        sql_params::file_function_problem(flow_yaml),
        keep_columns::listed_columns_problem(flow_yaml, trust.files),
        gate(waivers::PERIOD, period_scope::period_problem(flow_yaml, trust.files)),
        gate(waivers::BRANDS, period_scope::scope_problem(flow_yaml, trust.files)),
        period_scope::single_value_for_markets_problem(flow_yaml, trust.files),
        gate(waivers::MONEY_SUM, currency::summed_across_markets_problem(flow_yaml, trust.files)),
        gate(waivers::MONEY_NAME, currency::unlabelled_money_problem(flow_yaml, trust.files)),
        leaked_text::context_without_source(flow_yaml),
    ]
    .into_iter()
    .flatten()
    .collect();
    findings.extend(file_problems);
    let template_problems = kept(flow::find_template_problems(flow_yaml), &mut compile_error).unwrap_or_default();
    if !template_problems.is_empty() {
        findings.push(template_problems.join("; "));
    }
    // Raw template code in what the person reads, and addresses a model made up. A document that does not compile
    // (a step graphrt does not know, a field it refuses) ends the message: the checks after it read the compiled
    // document.
    let graph = match flow::compile_draft(flow_yaml) {
        Ok(graph) if compile_error.is_none() => graph,
        failed => {
            let error =
                compile_error.unwrap_or_else(|| failed.err().map(|error| error.to_string()).unwrap_or_default());
            // The error says what the check of the step's fields said already (with the step's contract): once.
            if !explained_by(&findings, &error) {
                findings.push(error);
            }
            return Err(joined(findings));
        }
    };
    let Some(summary) = summary else { return Err(joined(findings)) };
    findings.extend(draft_audit::draft_problem(&graph));
    // The person reads an approval text as written: "<area>" is never filled in.
    findings.extend(needs::placeholder_problem(flow_yaml));
    // A key the draft does not declare never shows in Needs, and the step fails when it runs.
    findings.extend(needs::missing_key_problem(flow_yaml));
    // graphrt accepts reading a step that has not run yet; the value is then empty
    // (a chatbot built like that answers nothing).
    let unrun = flow::find_unrun_references(flow_yaml).map_err(|error| error.to_string())?;
    if !unrun.is_empty() {
        let problems: Vec<String> = unrun.iter().map(flow::UnrunReference::message).collect();
        findings.push(format!(
            "{}. Connect the edges so every step you read runs before the step that reads it (for example \
             classifier -> `llm` step -> `answer` step), or read a step that does",
            problems.join("; ")
        ));
    }
    // The app promises to ask before anything is sent, so a draft that can send
    // without stopping at an approval goes back to the model.
    let unapproved = flow::find_unapproved_steps(flow_yaml, trust.trusted_hosts).map_err(|error| error.to_string())?;
    let blocking: Vec<&flow::UnapprovedStep> = unapproved
        .iter()
        .filter(|step| step.trustable_host.as_ref().is_none_or(|host| !trust.proposed_hosts.contains(host)))
        .collect();
    if !blocking.is_empty() {
        findings.push(unapproved_steps_problem(&blocking));
    }
    // After the reads and the approvals (their sentences say more): a step no edge leads to never runs, and neither does any step after it: graphrt runs the rest and the run ends
    // "succeeded" with nothing made (item 374's round 3).
    let unreachable = flow::find_unreachable_steps(flow_yaml).map_err(|error| error.to_string())?;
    if !unreachable.is_empty() {
        let named = unreachable.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ");
        findings.push(format!(
            "no edge leads to step {named} from `start`, so it never runs, and neither does any step after it (the run \
             would end with nothing made). Add the edge from the step it needs (or from `start`) to it"
        ));
    }
    // An approval that answers by itself when its time runs out does not ask anyone.
    let timeouts = flow::find_timeouts_that_send(flow_yaml, trust.trusted_hosts).map_err(|error| error.to_string())?;
    if !timeouts.is_empty() {
        findings.push(format!("{}. An approval must never send by itself", timeouts.join("; ")));
    }
    // A button's `outcome` is what the team's activity says the person decided: only the two words count.
    let invalid_outcomes = flow::find_invalid_outcomes(flow_yaml).map_err(|error| error.to_string())?;
    if !invalid_outcomes.is_empty() {
        findings.push(invalid_outcomes.join("; "));
    }
    // Last, after everything that keeps the agent from sending or breaking: exact work handed to a
    // model, and inputs the run asks for that no step uses.
    let exact_problems: Vec<String> = [
        exact_work::reads_of_missing_plugin_outputs(flow_yaml),
        gate(waivers::NUMBER_FIELD, exact_work::number_fields_fed_text(flow_yaml)),
        gate(waivers::UNUSED_INPUT, exact_work::unused_inputs(flow_yaml)),
        gate(waivers::PICKED_FILE, exact_work::picked_files_for_other_plugins(flow_yaml)),
        gate(waivers::REPEATED_APPROVAL, repeated_approval::problem(flow_yaml)),
        gate(waivers::NEVER_MARKED, run_memory::never_marked(flow_yaml)),
        gate(waivers::LIST_FIELD_IDS, run_memory::ids_from_a_list_field(flow_yaml)),
        gate(waivers::DATA_QC, data_qc::problem(flow_yaml, trust.request)),
    ]
    .into_iter()
    .flatten()
    .collect();
    findings.extend(exact_problems);
    if findings.is_empty() {
        Ok(summary)
    } else {
        Err(joined(findings))
    }
}

/// Whether a finding is about the step the compile `error` names (`node `id` (...)`).
fn explained_by(findings: &[String], error: &str) -> bool {
    let Some(id) = error.split_once("node `").and_then(|(_, rest)| rest.split('`').next()) else { return false };
    findings.iter().any(|finding| finding.starts_with(&format!("step `{id}` ")))
}

/// `result`'s value, or `None` with its error kept in `error` (the first one) when it failed.
fn kept<T>(result: AppResult<T>, error: &mut Option<String>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(failed) => {
            error.get_or_insert_with(|| failed.to_string());
            None
        }
    }
}

/// The findings of one validation as one repair message: each is a problem of its own, so the model fixes all of them in
/// one round.
fn joined(findings: Vec<String>) -> String {
    findings.join(". Also: ")
}

/// The repair message for steps that send without an approval; lookups on a host
/// that is not trusted get the two ways out (approval, or proposing to trust it).
fn unapproved_steps_problem(steps: &[&flow::UnapprovedStep]) -> String {
    let labels: Vec<&str> = steps.iter().map(|step| step.label.as_str()).collect();
    let mut problem = format!(
        "these steps send data without asking the user first: {}. Put a `human-input` approval step before \
         each of them on every path (only its approve action may lead to the sending step). Steps that send \
         include POST/PUT/PATCH/DELETE requests, any `http-request` whose URL, params, headers, authorization \
         or body reads a `{{{{#…#}}}}` value (unless it is a read-only lookup on a trusted host), plugin and \
         `tool` steps that send or change something (not a query that is one plain `SELECT` written in the step, \
         and not a message whose every recipient is in the person's own team list), and `agent` steps with such \
         tools unless `require_approval` lists every one of them",
        labels.join(", ")
    );
    for step in steps {
        if let Some(host) = &step.trustable_host {
            // An approval the job never asked for ("Confirm business scraping") is a question
            // the person has to answer on every run: trusting the host once is the usual fix.
            problem.push_str(&format!(
                ". {label} is a read-only lookup on {host}, which the user has not trusted: keep it as it is \
                 and end your opening sentences with the line `Trust {host} for lookups` so the user can trust \
                 it; put a `human-input` before it only when the job asks to check first",
                label = step.label
            ));
        }
    }
    problem
}

/// One model call; returns the reply text. While it streams, `stage` progress
/// carries a [`DraftPreview`] of what has been written so far.
async fn ask_model(
    builder: &BuilderModel,
    messages: &[Message],
    on_progress: ProgressSink<'_>,
    stage: BuildStage,
    message: &str,
) -> AppResult<String> {
    ask_model_for(builder, messages, on_progress, stage, message, false).await
}

/// [`ask_model`] for a call of a change to an agent that exists (`change`), whose first draft may have a tier of its
/// own (`reply_limits.yaml`).
async fn ask_model_for(
    builder: &BuilderModel,
    messages: &[Message],
    on_progress: ProgressSink<'_>,
    stage: BuildStage,
    message: &str,
    change: bool,
) -> AppResult<String> {
    let send_preview = |draft: DraftPreview| {
        on_progress(BuildProgress {
            stage,
            message: message.to_owned(),
            draft: Some(draft),
            credit: None,
            asks_first: None,
        });
    };
    let mut retried = false;
    let mut confirmations = 0;
    // The tries again of an error that passes (a busy provider), and whether the stage's own model is left.
    let mut transient_retries = 0;
    let mut without_named_model = false;
    // What the model wrote so far when its reply stopped at the output limit, and the conversation that asks for the rest.
    let mut written = String::new();
    let mut conversation = messages.to_vec();
    let mut continuations = 0;
    loop {
        // The build's mode may name a model for this stage (`build_modes.yaml`); a named model gets no pinned tier.
        let named = build_modes::named_model(stage, &builder.choice).filter(|_| !without_named_model);
        let model_name = named.clone().unwrap_or_else(|| builder.choice.name.clone());
        let request = ChatRequest::new(model_name, conversation.clone()).with_max_tokens(if continuations == 0 {
            reply_limits::limit(&builder.choice)
        } else {
            reply_limits::limit_after_a_cut(&builder.choice)
        });
        // Every draft and repair asks for the same amount of reasoning, whoever the provider is.
        let request = reasoning_effort::apply(request, &builder.choice);
        let mut watcher = live::DraftWatcher::new();
        let asked = request.max_tokens.unwrap_or(0);
        let fitted = reply_limits::is_repair(stage, &builder.choice);
        let pinned = if named.is_some() { None } else { reply_limits::pinned_tier(stage, change, &builder.choice) };
        let started = match (fitted, pinned) {
            (true, Some(tier)) => {
                let call = crate::graphrt_credit::with_fit_output(builder.model.chat(request));
                crate::graphrt_credit::with_pinned_tier(tier, call).await
            }
            (true, None) => crate::graphrt_credit::with_fit_output(builder.model.chat(request)).await,
            (false, Some(tier)) => crate::graphrt_credit::with_pinned_tier(tier, builder.model.chat(request)).await,
            (false, None) => builder.model.chat(request).await,
        };
        let answer = match started {
            Ok(stream) => {
                graphrt_llm::collect(stream, |delta| {
                    if let Some(preview) = watcher.push(&delta, Instant::now()) {
                        send_preview(preview);
                    }
                })
                .await
            }
            Err(error) => Err(error),
        };
        match answer {
            Ok(response) => {
                send_preview(watcher.preview());
                log::debug!("builder model reply ({} chars):\n{}", response.text.len(), response.text);
                log::info!("{}", served_log::line(&response));
                // A repair the balance could not hold the whole limit for ends short: it is not the fix, and
                // asking for the rest would hold the same balance again. The build stops with the credit
                // refusal (the screens offer a top up, and the last draft stays as it was).
                if fitted
                    && response.finish_reason == Some(graphrt_llm::FinishReason::Length)
                    && reply_limits::cut_by_balance(asked, response.usage.completion_tokens)
                {
                    let detail = reply_limits::cut_by_balance_detail(response.usage.completion_tokens, asked);
                    log::warn!("{detail}");
                    let refusal = crate::graphrt_credit::CreditRefusal::from_message(&detail);
                    return Err(refusal.map_or_else(|| AppError::Model(detail), AppError::CreditRefused));
                }
                written = if continuations == 0 {
                    response.text.clone()
                } else {
                    reply_limits::join_continuation(&written, &response.text)
                };
                // Stopped at the output limit, not at the end of what it had to say: ask for the rest only (the
                // document is not written again; the repair rounds would pay for all of it a second time).
                if response.finish_reason == Some(graphrt_llm::FinishReason::Length)
                    && continuations < reply_limits::MAX_CONTINUATIONS
                {
                    continuations += 1;
                    log::info!(
                        "the reply stopped at the output limit ({} chars so far): asking for the rest",
                        written.len()
                    );
                    conversation = messages.to_vec();
                    conversation.push(Message::assistant(written.clone()));
                    conversation.push(Message::user(reply_limits::CONTINUE));
                    continue;
                }
                return Ok(written);
            }
            Err(error) if !retried && is_dropped_connection(&error) => {
                log::info!("the model call was cut off ({error}); asking once more");
                retried = true;
            }
            Err(error) => {
                // A busy provider or a cut-off answer passes: the call is made again after a wait, the last time
                // without the stage's own model, so the router can answer with another one.
                if let Some(retry) = transient_errors::retry_for(&error, transient_retries) {
                    log::info!(
                        "the model call failed ({error}); trying again in {:?}{}",
                        retry.wait,
                        if retry.without_named_model { " without the stage's own model" } else { "" }
                    );
                    transient_retries += 1;
                    without_named_model |= retry.without_named_model;
                    tokio::time::sleep(retry.wait).await;
                    continue;
                }
                // Graphrt Credit asks to confirm an expensive step: the build waits for the dialog and sends the
                // same request again with the person's yes, instead of failing after the calls it paid.
                if confirmations < credit_wait::MAX_PER_CALL {
                    if let Some(refusal) = credit_wait::refusal_to_confirm(&builder.choice, &error) {
                        if credit_wait::confirmed(&refusal, stage, on_progress, credit_wait::wait()).await {
                            confirmations += 1;
                            continue;
                        }
                    }
                }
                return Err(model_error(&error, &builder.choice));
            }
        }
    }
}

/// A connection that dropped while the model answered (`error decoding response body`):
/// the same call is worth one more try. Anything else is reported at once.
pub(super) fn is_dropped_connection(error: &LlmError) -> bool {
    matches!(error, LlmError::Network(_))
}

fn model_error(error: &LlmError, choice: &ModelChoice) -> AppError {
    // Graphrt Credit that refused (not enough credit, or a step to confirm) is a choice for the
    // person, so it keeps its own error: the screens offer top up or their own key.
    if choice.provider == credentials::ModelProvider::Graphrt {
        if let Some(refusal) = crate::graphrt_credit::CreditRefusal::from_llm_error(error) {
            return AppError::CreditRefused(refusal);
        }
    }
    AppError::Model(model_choice::failure_text(error, choice))
}

/// "Your agent is ready · needs 2 plugins" when the flow uses plugins that are
/// not installed yet (the build chat then asks to install them).
fn with_plugin_note(message: &str, flow_yaml: &str) -> String {
    match flow::find_missing_plugins(flow_yaml).len() {
        0 => message.to_owned(),
        1 => format!("{message} · needs 1 plugin"),
        count => format!("{message} · needs {count} plugins"),
    }
}

fn report(on_progress: ProgressSink<'_>, stage: BuildStage, message: &str) {
    on_progress(BuildProgress { stage, message: message.to_owned(), draft: None, credit: None, asks_first: None });
}

/// The last progress of a build that ends with a question ([`ask_first`]): the screen opens the agent's chat, where
/// the question is, instead of a chatbot's setup or a test run.
fn report_asked_first(on_progress: ProgressSink<'_>, language: language::Language) {
    on_progress(BuildProgress {
        stage: BuildStage::Done,
        message: ask_first::done_message(language).to_owned(),
        draft: None,
        credit: None,
        asks_first: Some(true),
    });
}
