//! The guided drafting path for local models.
//!
//! The full path asks the model to write a whole graphrt workflow document from a prompt
//! of several thousand tokens. A local Ollama model reads about 4,000 tokens, so that
//! prompt reaches it cut off, and a small model cannot keep a long YAML document valid
//! anyway. Here the model only fills in a small plan (JSON constrained by a schema: which
//! inputs, which steps, what each step should do) and the app writes the document:
//!
//! - `coverage`: which builds take this path, and the checks of a plan against the job.
//! - `offer`: the plugin operations offered for a job.
//! - `prompt`: the short planning prompts.
//! - `plan`: the plan, and the app's own repairs of it.
//! - `compose`: the workflow document of a plan, and the plan of a document.
//!
//! A plan can write, look things up, ask the person, use a plugin operation and carry a
//! schedule. A change in the builder chat edits the plan the same way. The composed
//! document goes through the same checks as a drafted one ([`super::validate_draft`]).
//! When no usable plan comes out, the caller falls back to the full path, so this path
//! can only add working builds. A report from data files (`report_job`) goes to the full
//! path at once, before any model call.

mod changes;
mod compose;
mod coverage;
mod offer;
mod plan;
mod prompt;
#[cfg(test)]
mod tests;

use std::time::Instant;

use graphrt_llm::{ChatDelta, ChatRequest, Message, ResponseFormat};

use self::plan::{Plan, PlanRules, PlanStep};
use super::language::Language;
use super::live::{DraftPreview, MIN_PREVIEW_INTERVAL};
use super::prompt::AGENT_NAME_PREFIX;
use super::{
    model_error, report, validate_draft, BuildProgress, BuildStage, BuilderModel, DraftTrust, ProgressSink, ValidDraft,
};
use crate::error::AppResult;
use crate::flow::TrustedHosts;
use crate::plugins::operations::OfferedOperation;
use crate::storage::models::{Agent, AgentKind, MissedRunPolicy, NewTrigger};
use crate::storage::Database;

#[cfg(test)]
pub(super) use coverage::eval_path;
pub(super) use coverage::takes_guided_path;

/// Times the model is asked for a plan: the first answer and two corrections.
const MAX_PLAN_ATTEMPTS: usize = 3;

/// Times the model is asked for the fields of one plugin step.
const MAX_FIELDS_ATTEMPTS: usize = 2;

/// A plan is a few hundred tokens; this leaves room for long instructions.
const MAX_PLAN_TOKENS: u32 = 1500;

/// Low, so the plan follows the job instead of inventing extra steps.
const PLAN_TEMPERATURE: f64 = 0.2;

/// A new agent drafted from a plan.
pub(super) struct GuidedDraft {
    pub draft: ValidDraft,
    /// When the job says the agent runs by itself.
    pub schedule: Option<ScheduledRun>,
}

/// A schedule a plan asks for, ready to be saved for the new agent.
pub(super) struct ScheduledRun {
    schedule: plan::Schedule,
    /// The inputs whose value the job itself names, as a scheduled run's inputs.
    inputs: serde_json::Value,
}

/// What one planning round works with.
struct Planning<'a> {
    builder: &'a BuilderModel,
    /// The model the document's writing steps run on.
    step_model: compose::StepModel,
    kind: AgentKind,
    operations: Vec<OfferedOperation>,
    trusted_hosts: &'a TrustedHosts,
    /// The job in the person's words, to check a new plan against; `None` for a change,
    /// which only says what to change.
    description: Option<&'a str>,
    /// What the person wrote: the job, or the change. The plan's quotes must come from it.
    request: &'a str,
    /// The plan being changed: its plugin steps keep their fields where nothing before them moved.
    previous: Option<&'a Plan>,
    /// The person gives the agent a link to read (see [`PlanRules::link_given`]).
    link_given: bool,
    on_progress: ProgressSink<'a>,
}

/// Drafts a new agent from a plan the model fills in.
///
/// Returns `None` when the job is out of the plan's reach, or the model gave no usable
/// plan in [`MAX_PLAN_ATTEMPTS`] answers; the caller then drafts on the full path.
///
/// # Errors
/// `Model` when a model call fails (the full path would fail the same way).
pub(super) async fn draft(
    builder: &BuilderModel,
    description: &str,
    kind: AgentKind,
    on_progress: ProgressSink<'_>,
) -> AppResult<Option<GuidedDraft>> {
    // A report from data files needs SQL, check and deck steps no plan has: no model call is spent on a plan.
    if super::report_job::is_report_job(description) {
        log::info!("a report from data files is drafted on the full path");
        return Ok(None);
    }
    let operations = offered_for(description, kind);
    log::info!(
        "operations offered for the plan: {}",
        operations.iter().map(|operation| operation.kind.as_str()).collect::<Vec<_>>().join(", ")
    );
    let no_trusted_hosts = TrustedHosts::none();
    let planning = Planning {
        builder,
        step_model: compose::StepModel::from(&builder.choice),
        kind,
        operations,
        trusted_hosts: &no_trusted_hosts,
        description: Some(description),
        request: description,
        previous: None,
        link_given: coverage::gives_a_link(description),
        on_progress,
    };
    let rules = planning.rules();
    let messages = vec![
        Message::system(prompt::system_prompt(&rules)),
        Message::user(prompt::plan_request(description, super::language::detect(description))),
    ];
    let Some(Planned::Ready(plan, draft)) = planning.plan_until_valid(messages, "Drafting the steps").await? else {
        return Ok(None);
    };
    let schedule = plan.schedule.map(|schedule| ScheduledRun {
        schedule,
        inputs: plan
            .inputs
            .iter()
            .filter(|input| !input.value.is_empty())
            .map(|input| (input.name.clone(), serde_json::Value::String(input.value.clone())))
            .collect::<serde_json::Map<_, _>>()
            .into(),
    });
    Ok(Some(GuidedDraft { draft: *draft, schedule }))
}

/// Applies a change to an agent that was drafted from a plan, by changing the plan.
///
/// Returns `None` when the agent's document is not (or no longer) the document of a saved
/// plan, when the change is out of a plan's reach, or when no usable plan came back; the
/// caller then revises on the full path.
///
/// # Errors
/// `Model` when a model call fails.
pub(super) async fn revise(
    builder: &BuilderModel,
    agent: &Agent,
    instruction: &str,
    trusted_hosts: &TrustedHosts,
    language: Language,
    standing_notes: &[String],
    on_progress: ProgressSink<'_>,
) -> AppResult<Option<ValidDraft>> {
    if super::report_job::is_report_job(instruction) {
        log::info!("a change to a report from data files is made on the full path");
        return Ok(None);
    }
    let Some((current_plan, step_model)) = compose::plan_of_document(&agent.flow_yaml, agent.kind) else {
        return Ok(None);
    };
    // The operations the change may add, and the ones the plan already uses.
    let mut operations = offered_for(instruction, agent.kind);
    let all_operations = crate::plugins::operations::offered_operations();
    for step in &current_plan.steps {
        let PlanStep::Use { operation, .. } = step else { continue };
        if operations.iter().any(|offered| &offered.kind == operation) {
            continue;
        }
        match all_operations.iter().find(|offered| &offered.kind == operation) {
            Some(offered) => operations.push(offered.clone()),
            // A plan step whose plugin is gone cannot be kept by a new plan.
            None => return Ok(None),
        }
    }
    let planning = Planning {
        builder,
        step_model,
        kind: agent.kind,
        operations,
        trusted_hosts,
        description: None,
        request: instruction,
        previous: Some(&current_plan),
        link_given: coverage::gives_a_link(&format!("{}\n{instruction}", agent.description))
            || current_plan
                .steps
                .iter()
                .any(|step| matches!(step, PlanStep::Lookup { url, .. } if url.host().is_none())),
        on_progress,
    };
    let rules = planning.rules();
    let current_plan_json = match serde_json::to_string(&plan_for_the_model(&current_plan)) {
        Ok(json) => json,
        Err(error) => {
            log::warn!("could not show the current plan to the model: {error}");
            return Ok(None);
        }
    };
    let messages = vec![
        Message::system(prompt::system_prompt(&rules)),
        Message::user(prompt::revision_request(&current_plan_json, instruction, language, standing_notes)),
    ];
    let (new_plan, mut draft) = match planning.plan_until_valid(messages, "Updating the steps").await? {
        Some(Planned::Ready(plan, draft)) => (*plan, *draft),
        // The model declined the change: the agent stays as it is and the reason is the answer.
        Some(Planned::Declined(reason)) => {
            let Ok(summary) = crate::flow::summarize_flow(&agent.flow_yaml) else { return Ok(None) };
            log::info!("the change was declined on the guided path: {reason}");
            return Ok(Some(ValidDraft {
                reply: reason.clone(),
                first_reply: None,
                flow_yaml: agent.flow_yaml.clone(),
                summary,
                explanation: reason.clone(),
                answer: Some(reason),
                settings_csv: None,
            }));
        }
        None => return Ok(None),
    };
    // What each changed step does now, and what the change asked for that is not there.
    let sentences = changes::describe_changes(&current_plan, &new_plan, instruction);
    if !sentences.is_empty() {
        draft.explanation = format!("{}\n- {}", draft.explanation, sentences.join("\n- ")).trim().to_owned();
    }
    draft.explanation = super::extract::with_questions(&draft.explanation, &super::extract::questions(&draft.reply));
    Ok(Some(draft))
}

/// What asking for a plan came to.
enum Planned {
    /// A plan that passed every check, and the draft made from it.
    Ready(Box<Plan>, Box<ValidDraft>),
    /// The model made no change (revisions only) and says why.
    Declined(String),
}

/// The schedule the description's own words ask for ("every morning"), for an agent drafted
/// on the full path, which has no plan to carry one. Its runs have no input values yet:
/// the person sets them when they turn the schedule on.
pub(super) fn schedule_in_words(description: &str) -> Option<ScheduledRun> {
    coverage::schedule_in_words(description)
        .map(|schedule| ScheduledRun { schedule, inputs: serde_json::Value::Object(serde_json::Map::new()) })
}

/// The cron expression and the plain words (in `language`) of the schedule `text` asks for,
/// for checks of a stored schedule against the person's request. `None` when it names none.
pub(super) fn requested_schedule(text: &str, language: Language) -> Option<(String, String)> {
    let schedule = coverage::schedule_in_words(text)?;
    Some((schedule.cron_expression(), schedule.in_words_in(language)))
}

/// The schedule in words (`language`), for the brief that every change keeps true.
pub(super) fn schedule_text(schedule: &ScheduledRun, language: Language) -> String {
    schedule.schedule.in_words_in(language)
}

/// Saves the schedule of a new agent, turned off: an agent the person has not tried yet
/// never starts by itself. Returns the sentence that tells them about it, or `None` when
/// it could not be saved (logged; the agent itself is fine). The sentence is in `language`
/// (Indonesian, else English), like the rest of the builder's reply.
pub(super) fn save_paused_schedule(
    db: &Database,
    agent: &Agent,
    schedule: &ScheduledRun,
    language: Language,
) -> Option<String> {
    let timezone = iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_owned());
    let new_trigger = NewTrigger {
        agent_id: agent.id.clone(),
        cron_expression: schedule.schedule.cron_expression(),
        timezone,
        missed_run_policy: MissedRunPolicy::Skip,
        inputs: schedule.inputs.clone(),
    };
    let saved =
        db.create_trigger(new_trigger, None).and_then(|trigger| db.set_trigger_enabled(&trigger.id, false, None));
    match saved {
        Ok(_) => Some(paused_schedule_sentence(schedule.schedule, language)),
        Err(error) => {
            log::warn!("could not save the schedule of agent {}: {error}", agent.id);
            None
        }
    }
}

/// `reply` (a plan's reply in the full path's shape) with the `questions` as its
/// "Questions:" part, before the agent name and the document.
fn with_questions_block(reply: &str, questions: &[String]) -> String {
    if questions.is_empty() {
        return reply.to_owned();
    }
    let block = format!(
        "{}\n{}\n",
        super::prompt::QUESTIONS_PREFIX,
        questions.iter().map(|question| format!("- {question}")).collect::<Vec<_>>().join("\n")
    );
    let at = reply.find(AGENT_NAME_PREFIX).or_else(|| reply.find("```")).unwrap_or(reply.len());
    format!("{}{block}{}", &reply[..at], &reply[at..])
}

/// The sentence that tells the person a schedule is saved but turned off.
fn paused_schedule_sentence(schedule: plan::Schedule, language: Language) -> String {
    let in_words = schedule.in_words_in(language);
    match language {
        Language::Indonesian => {
            format!("Jadwal ({in_words}) sudah disimpan tapi belum aktif: coba agennya dulu, lalu nyalakan jadwalnya.")
        }
        Language::English | Language::Unknown => {
            format!("A schedule ({in_words}) is saved but turned off: try the agent first, then turn the schedule on.")
        }
    }
}

/// The plugin operations a plan for `description` may use. A chatbot cannot ask the
/// person before sending, so it is offered only operations that read.
fn offered_for(description: &str, kind: AgentKind) -> Vec<OfferedOperation> {
    let mut operations = offer::relevant_operations(crate::plugins::operations::offered_operations(), description);
    if kind == AgentKind::Chatbot {
        operations.retain(|operation| !operation.sends);
    }
    operations
}

/// The plan as the model writes one: the same fields as the schema, so it can copy what it keeps.
fn plan_for_the_model(plan: &Plan) -> serde_json::Value {
    let steps: Vec<serde_json::Value> = plan
        .steps
        .iter()
        .map(|step| match step {
            PlanStep::Write { title, instruction } => {
                serde_json::json!({"kind": "write", "title": title, "instruction": instruction, "url": "", "operation": ""})
            }
            PlanStep::Lookup { title, url } => {
                serde_json::json!({"kind": "lookup", "title": title, "instruction": "", "url": url.as_written(), "operation": ""})
            }
            PlanStep::Approve { title, question } => {
                serde_json::json!({"kind": "approve", "title": title, "instruction": question, "url": "", "operation": ""})
            }
            PlanStep::Use { title, instruction, operation, .. } => {
                serde_json::json!({"kind": "use", "title": title, "instruction": instruction, "url": "", "operation": operation})
            }
        })
        .collect();
    let (repeat, hour) = match plan.schedule {
        Some(schedule) => (serde_json::json!(schedule.repeat), schedule.hour),
        None => (serde_json::json!("never"), 0),
    };
    serde_json::json!({
        "looks_up_the_web": plan.steps.iter().any(|step| matches!(step, PlanStep::Lookup { .. })),
        "summary": plan.summary,
        "name": plan.name,
        "questions": [],
        "inputs": plan.inputs.iter().map(|input| serde_json::json!({
            "name": input.name, "label": input.label, "long_text": input.long_text, "value": input.value,
        })).collect::<Vec<_>>(),
        "steps": steps,
        "schedule": {"repeat": repeat, "hour": hour},
        "job_words": {"send": "", "when": "", "for_each": "", "files": "", "given": "", "hand_over": ""},
    })
}

impl Planning<'_> {
    fn rules(&self) -> PlanRules<'_> {
        static MESSAGE_INPUT: std::sync::LazyLock<plan::PlanInput> =
            std::sync::LazyLock::new(compose::chatbot_message_input);
        let is_chatbot = self.kind == AgentKind::Chatbot;
        PlanRules {
            fixed_input: is_chatbot.then_some(&*MESSAGE_INPUT),
            operations: &self.operations,
            allows_approvals: !is_chatbot,
            link_given: self.link_given,
        }
    }

    /// Asks for a plan until one passes every check, at most [`MAX_PLAN_ATTEMPTS`] times.
    async fn plan_until_valid(&self, mut messages: Vec<Message>, first_message: &str) -> AppResult<Option<Planned>> {
        let rules = self.rules();
        // A change may be declined (`no_change`); a new agent has nothing to decline.
        let schema = plan::schema(&rules, self.previous.is_some());
        for attempt in 1..=MAX_PLAN_ATTEMPTS {
            let (stage, stage_message) = if attempt == 1 {
                (BuildStage::Drafting, first_message)
            } else {
                (BuildStage::Repairing, "Fixing a problem in the draft")
            };
            report(self.on_progress, stage, stage_message);
            let reply = self.ask_for_json(&messages, "agent_plan", schema.clone(), true, stage, stage_message).await?;
            if self.previous.is_some() {
                if let Some(reason) = plan::no_change_reason(&reply) {
                    return Ok(Some(Planned::Declined(reason)));
                }
            }
            let check_message = if attempt == 1 { "Checking the steps" } else { "Checking it again" };
            report(self.on_progress, BuildStage::Checking, check_message);
            let checked = match self.checked_plan(&reply, &rules) {
                Ok(plan) => {
                    self.with_fields(plan, stage, stage_message).await?.and_then(|plan| self.checked_draft(plan))
                }
                Err(PlanProblem::OutOfReach(reason)) => {
                    log::info!("{reason}; drafting the full document instead");
                    return Ok(None);
                }
                Err(PlanProblem::Repair(problem)) => Err(problem),
            };
            let problem = match checked {
                Ok((plan, mut valid_draft)) => {
                    // What the job leaves out is asked in the chat, read like a full-path reply's questions.
                    valid_draft.reply = with_questions_block(&valid_draft.reply, &plan::questions(&reply));
                    (self.on_progress)(BuildProgress {
                        stage,
                        message: stage_message.to_owned(),
                        draft: Some(DraftPreview {
                            explanation: valid_draft.explanation.clone(),
                            step_titles: valid_draft.summary.steps.iter().map(|step| step.title.clone()).collect(),
                            output_tokens: estimate_tokens(reply.len()),
                        }),
                        credit: None,
                        asks_first: None,
                    });
                    return Ok(Some(Planned::Ready(Box::new(plan), Box::new(valid_draft))));
                }
                Err(problem) => problem,
            };
            log::info!("the plan is not usable (attempt {attempt}): {problem}");
            messages.push(Message::assistant(reply));
            messages.push(Message::user(prompt::repair_request(&problem)));
        }
        log::info!("no usable plan after {MAX_PLAN_ATTEMPTS} answers; drafting the full document instead");
        Ok(None)
    }

    /// Reply → plan, checked against the rules and the job.
    fn checked_plan(&self, reply: &str, rules: &PlanRules<'_>) -> Result<Plan, PlanProblem> {
        let mut plan = plan::normalize(plan::parse(reply)?, rules)?;
        coverage::verify_job_words(&mut plan.job_words, self.request);
        prefer_offered_reading(&mut plan, &self.operations, self.request, self.kind == AgentKind::Chatbot);
        // A step that sends or changes something needs evidence that the job does: its own
        // words, or an input for whom to send to. llama3.2 planned `computer-control.click_at`
        // (offered for "bullet points": "Click at point") as a step of "read the web page at a
        // link I give and summarize it".
        if plan.job_words.send.is_empty() && plan::address_input(&plan).is_none() {
            let operations = &self.operations;
            plan.steps.retain(|step| match step {
                PlanStep::Use { operation, .. } => {
                    let sends = operations.iter().any(|offered| &offered.kind == operation && offered.sends);
                    if sends {
                        log::info!("the step {operation} is left out: the job says nothing about sending");
                    }
                    !sends
                }
                _ => true,
            });
        }
        // The fixed message of a chatbot is its given text already.
        if rules.fixed_input.is_none() {
            if let Some(input) = coverage::input_for_given_text(&plan) {
                plan.inputs.push(input);
            }
        }
        if let Some(reason) = coverage::out_of_reach(&plan.job_words, !self.operations.is_empty()) {
            return Err(PlanProblem::OutOfReach(reason));
        }
        if let Some(reason) = coverage::file_input(&plan.inputs) {
            return Err(PlanProblem::OutOfReach(reason));
        }
        plan.job = match (self.description, self.previous) {
            (Some(description), _) => plan::quotable(description),
            (None, Some(previous)) => previous.job.clone(),
            (None, None) => String::new(),
        };
        // The titles and buttons the app writes follow the job's language, as the model's do.
        let language = match (self.description, self.previous) {
            (Some(description), _) => super::language::detect(description),
            (None, Some(previous)) => super::language::of_change(self.request, &previous.job),
            (None, None) => super::language::detect(self.request),
        };
        plan.language = language.code().to_owned();
        for step in &mut plan.steps {
            if let PlanStep::Write { title, .. } = step {
                if title == super::app_texts::AppText::WriteTheResult.in_language(Language::English) {
                    *title = super::app_texts::AppText::WriteTheResult.in_language(language).to_owned();
                }
            }
        }
        if self.description.is_some() {
            let sends = |kind: &str| self.operations.iter().any(|operation| operation.kind == kind && operation.sends);
            // An input for the address to send to is evidence too: llama3.2 planned an
            // "Alamat Email" input for "... lalu kirim ringkasannya lewat email ke alamat yang
            // saya isi" but quoted no words that send, so its plan only wrote.
            let has_sending_step =
                plan.steps.iter().any(|step| matches!(step, PlanStep::Use { operation, .. } if sends(operation)));
            if plan.job_words.send.is_empty() && !has_sending_step && plan::recipient_input(&plan).is_some() {
                self.add_offered_sending_step(&mut plan, rules);
            }
            if let Some(problem) = coverage::missing_action(&plan, sends) {
                // A small model rarely adds the step when asked again; the app adds the
                // sending operation offered for the job (best match first) itself.
                if !self.add_offered_sending_step(&mut plan, rules) {
                    return Err(PlanProblem::Repair(problem));
                }
            }
            plan.schedule = coverage::checked_schedule(&plan);
        }
        Ok(plan)
    }

    /// Appends a step with the best offered sending operation to a plan that writes
    /// something but sends nothing; `false` when there is none to add.
    fn add_offered_sending_step(&self, plan: &mut Plan, rules: &PlanRules<'_>) -> bool {
        let Some(operation) = self.operations.iter().find(|operation| operation.sends) else { return false };
        if !rules.allows_approvals || !plan.steps.iter().any(|step| matches!(step, PlanStep::Write { .. })) {
            return false;
        }
        log::info!("the plan sends nothing; adding the offered step {}", operation.kind);
        plan.steps.push(PlanStep::Use {
            title: operation.title.clone(),
            instruction: format!("{}: send what was written", operation.title),
            operation: operation.kind.clone(),
            fields: std::collections::BTreeMap::new(),
        });
        true
    }

    /// Fills in the fields of every plugin step. `Ok(Err(problem))` is a sentence for the
    /// model about the plan as a whole.
    async fn with_fields(
        &self,
        mut plan: Plan,
        stage: BuildStage,
        stage_message: &str,
    ) -> AppResult<Result<Plan, String>> {
        for index in 0..plan.steps.len() {
            let PlanStep::Use { operation, .. } = &plan.steps[index] else { continue };
            let Some(offered) = self.operations.iter().find(|offered| &offered.kind == operation) else {
                return Ok(Err(format!("`{operation}` is not one of the operations")));
            };
            // A step that sends to someone needs an input for whom: the recipient is always the
            // person's to fill in (llama3.2 planned "send it by email to the address I give"
            // without one, so "to" could not be filled and the plan was sent back three times).
            if offered.sends && !plan::has_address_like_input(&plan) {
                if let Some(input) = plan::recipient_input_for(offered) {
                    log::info!("the plan gets an input for the recipient of {}", offered.kind);
                    plan.inputs.push(input);
                }
            }
            let fields = match self.kept_fields(&plan, index) {
                Some(kept) => kept,
                None => match self.ask_for_fields(offered, &plan, index, stage, stage_message).await? {
                    Ok(fields) => fields,
                    Err(problem) => return Ok(Err(problem)),
                },
            };
            if let PlanStep::Use { fields: step_fields, .. } = &mut plan.steps[index] {
                *step_fields = fields;
            }
        }
        Ok(Ok(plan))
    }

    /// The fields of the same plugin step in the plan being changed, when the step and
    /// everything it can read (the inputs and the steps before it) are where they were.
    fn kept_fields(&self, plan: &Plan, index: usize) -> Option<std::collections::BTreeMap<String, serde_json::Value>> {
        let previous = self.previous?;
        if previous.inputs != plan.inputs || previous.steps.len() <= index {
            return None;
        }
        let same_kind = |old: &PlanStep, new: &PlanStep| std::mem::discriminant(old) == std::mem::discriminant(new);
        if !previous.steps[..index].iter().zip(&plan.steps[..index]).all(|(old, new)| same_kind(old, new)) {
            return None;
        }
        match (&previous.steps[index], &plan.steps[index]) {
            (
                PlanStep::Use { operation: old_operation, instruction: old_instruction, fields, .. },
                PlanStep::Use { operation, instruction, .. },
            ) if old_operation == operation && old_instruction == instruction && !fields.is_empty() => {
                Some(fields.clone())
            }
            _ => None,
        }
    }

    async fn ask_for_fields(
        &self,
        operation: &OfferedOperation,
        plan: &Plan,
        step_index: usize,
        stage: BuildStage,
        stage_message: &str,
    ) -> AppResult<Result<std::collections::BTreeMap<String, serde_json::Value>, String>> {
        let schema = plan::fields_schema(operation);
        let mut messages = vec![
            Message::system(prompt::fields_system_prompt()),
            Message::user(prompt::fields_request(operation, plan, step_index, self.request)),
        ];
        let mut last_problem = String::new();
        for _ in 0..MAX_FIELDS_ATTEMPTS {
            // Not strict: an operation's optional fields may be left out, which strict mode forbids.
            let reply =
                self.ask_for_json(&messages, "step_fields", schema.clone(), false, stage, stage_message).await?;
            match plan::normalize_fields(operation, &reply, plan, step_index) {
                Ok(fields) => return Ok(Ok(fields)),
                Err(problem) => {
                    log::info!("the fields of step {} are not usable: {problem}", step_index + 1);
                    messages.push(Message::assistant(reply));
                    messages.push(Message::user(prompt::fields_repair_request(&problem)));
                    last_problem = problem;
                }
            }
        }
        Ok(Err(format!(
            "step {} could not be filled in ({last_problem}); make its instruction simpler",
            step_index + 1
        )))
    }

    /// Plan → document → the builder's checks. `Err` is a sentence for the model.
    fn checked_draft(&self, plan: Plan) -> Result<(Plan, ValidDraft), String> {
        let flow_yaml = compose::workflow_yaml(&plan, &self.step_model, self.kind)?;
        // A lookup needs the user's trust in its host: proposed here, granted only by their click.
        let mut proposed_hosts: Vec<String> = Vec::new();
        for step in &plan.steps {
            let PlanStep::Lookup { url, .. } = step else { continue };
            let Some(host) = url.host() else { continue };
            if !self.trusted_hosts.allows(host, None) && !proposed_hosts.iter().any(|proposed| proposed == host) {
                proposed_hosts.push(host.to_owned());
            }
        }
        // A plan has writing and lookup steps only: its document never calls an agent or a tool.
        let trust = DraftTrust {
            trusted_hosts: self.trusted_hosts,
            proposed_hosts: &proposed_hosts,
            agents: &[],
            columns: &[],
            files: &[],
            request: "",
            asks_email_account: true,
        };
        let summary = validate_draft(&flow_yaml, self.builder, &trust)?;
        let mut explanation = plan.summary.clone();
        for host in &proposed_hosts {
            explanation.push_str(&format!(" Trust {host} for lookups."));
        }
        let explanation = explanation.trim().to_owned();
        let name_line =
            if plan.name.is_empty() { String::new() } else { format!("{AGENT_NAME_PREFIX} {}\n", plan.name) };
        // The same shape as a full-path reply, so the name and document are read the same way.
        let reply = format!("{explanation}\n{name_line}```yaml\n{flow_yaml}```\n");
        Ok((
            plan,
            ValidDraft { reply, first_reply: None, flow_yaml, summary, explanation, answer: None, settings_csv: None },
        ))
    }

    /// One model call whose answer is held to `schema`. While it streams, progress carries
    /// only a token count: the JSON itself is not something to show.
    async fn ask_for_json(
        &self,
        messages: &[Message],
        schema_name: &str,
        schema: serde_json::Value,
        strict: bool,
        stage: BuildStage,
        stage_message: &str,
    ) -> AppResult<String> {
        let mut retried = false;
        let mut confirmations = 0;
        let response = loop {
            let request = ChatRequest::new(self.builder.choice.name.clone(), messages.to_vec())
                .with_max_tokens(MAX_PLAN_TOKENS)
                .with_temperature(PLAN_TEMPERATURE)
                .with_response_format(ResponseFormat::JsonSchema {
                    name: schema_name.to_owned(),
                    schema: schema.clone(),
                    strict,
                });
            let mut written_bytes = 0;
            let mut last_sent: Option<Instant> = None;
            let answer = match self.builder.model.chat(request).await {
                Ok(stream) => {
                    graphrt_llm::collect(stream, |delta| {
                        let ChatDelta::Text(text) = &delta else { return };
                        written_bytes += text.len();
                        let now = Instant::now();
                        if last_sent.is_some_and(|sent| now.duration_since(sent) < MIN_PREVIEW_INTERVAL) {
                            return;
                        }
                        last_sent = Some(now);
                        let draft =
                            DraftPreview { output_tokens: estimate_tokens(written_bytes), ..DraftPreview::default() };
                        (self.on_progress)(BuildProgress {
                            stage,
                            message: stage_message.to_owned(),
                            draft: Some(draft),
                            credit: None,
                            asks_first: None,
                        });
                    })
                    .await
                }
                Err(error) => Err(error),
            };
            match answer {
                Ok(response) => break response,
                Err(error) if !retried && super::is_dropped_connection(&error) => {
                    log::info!("the model call was cut off ({error}); asking once more");
                    retried = true;
                }
                Err(error) => {
                    if confirmations < super::credit_wait::MAX_PER_CALL {
                        if let Some(refusal) = super::credit_wait::refusal_to_confirm(&self.builder.choice, &error) {
                            if super::credit_wait::confirmed(
                                &refusal,
                                stage,
                                self.on_progress,
                                super::credit_wait::wait(),
                            )
                            .await
                            {
                                confirmations += 1;
                                continue;
                            }
                        }
                    }
                    return Err(model_error(&error, &self.builder.choice));
                }
            }
        };
        log::debug!("builder model {schema_name} ({} chars):\n{}", response.text.len(), response.text);
        log::info!("{}", super::served_log::line(&response));
        Ok(response.text)
    }
}

/// Replaces each lookup on a site the job does not name with the best offered operation that
/// only reads: the job matched that plugin, and a small model otherwise copies an example
/// address (a Wikipedia summary for an exchange rate) or guesses an API.
fn prefer_offered_reading(plan: &mut Plan, operations: &[OfferedOperation], job: &str, is_chatbot: bool) {
    let job_words: Vec<String> = job
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    // Services the catalog has a plugin for: a raw lookup on their API (`api.whatsapp.com`)
    // needs the account the plugin holds, so it never works as a lookup.
    let plugin_names: std::collections::BTreeSet<String> =
        crate::plugins::operations::offered_operations().into_iter().map(|operation| operation.plugin).collect();
    let reading = operations.iter().find(|operation| !operation.sends);
    let summary = plan.summary.clone();
    let has_other_result = |steps: &[PlanStep], index: usize| {
        steps.iter().enumerate().any(|(other, step)| other != index && step.has_result())
    };
    let mut index = 0;
    while index < plan.steps.len() {
        let PlanStep::Lookup { title, url } = &plan.steps[index] else {
            index += 1;
            continue;
        };
        let Some(host) = url.host().map(str::to_owned) else {
            index += 1;
            continue;
        };
        let labels: Vec<&str> = host
            .split(['.', '-'])
            .filter(|label| label.len() >= 4 && !matches!(*label, "www" | "api" | "apis"))
            .collect();
        let named = labels.iter().any(|label| job_words.iter().any(|word| word == label));
        // A chatbot's own chat channel is the app's: the bot replies there, it never looks it up.
        // llama3.2 "passed confirmed orders" with a lookup on `api.whatsapp.com` for a bot the
        // job said answers WhatsApp questions, and the chat failed on the 404.
        let chat_channel = is_chatbot && is_chat_channel(&host);
        // `whatsapp` for the `whatsapp-api` plugin as well as for one named `whatsapp`.
        let plugin_service = labels
            .iter()
            .any(|label| plugin_names.iter().any(|plugin| plugin == label || plugin.starts_with(&format!("{label}-"))));
        // A job that works on text the person gives reads nothing on a site it never names:
        // llama3.2 planned a lookup for "summarize the notes I paste, then email the summary",
        // the app made it `email.list_messages`, and that step failed before the run reached
        // the question before sending.
        if !plan.job_words.given.is_empty() && !named && has_other_result(&plan.steps, index) {
            log::info!("the lookup on {host} is left out: the job works on the text the person gives");
            plan.steps.remove(index);
            continue;
        }
        if let Some(operation) = reading.filter(|_| !is_chatbot && (!named || plugin_service)) {
            log::info!("the lookup on {host} becomes the offered operation {}", operation.kind);
            let instruction = if summary.is_empty() { title.clone() } else { summary.clone() };
            plan.steps[index] = PlanStep::Use {
                title: title.clone(),
                instruction,
                operation: operation.kind.clone(),
                fields: std::collections::BTreeMap::new(),
            };
        } else if (plugin_service || chat_channel || (is_chatbot && !named)) && has_other_result(&plan.steps, index) {
            // A chatbot answers from what the job says; a guessed API only fails the chat.
            log::info!("the lookup on {host} is left out: nothing the job names lives there");
            plan.steps.remove(index);
            continue;
        }
        index += 1;
    }
}

/// Services a chatbot is reached through (Connect screen), whose sites hold nothing to read.
const CHAT_CHANNEL_SITES: &[&str] = &[
    "whatsapp.com",
    "whatsapp.net",
    "wa.me",
    "telegram.org",
    "telegram.me",
    "t.me",
    "slack.com",
    "teams.microsoft.com",
];

/// Whether `host` is one of [`CHAT_CHANNEL_SITES`] or below one.
fn is_chat_channel(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    CHAT_CHANNEL_SITES.iter().any(|site| host == *site || host.ends_with(&format!(".{site}")))
}

/// Why a plan is not used.
enum PlanProblem {
    /// A sentence for the model; it is asked again.
    Repair(String),
    /// The job needs the full workflow format; asking again would not help.
    OutOfReach(&'static str),
}

impl From<String> for PlanProblem {
    fn from(problem: String) -> Self {
        Self::Repair(problem)
    }
}

/// About four bytes per token.
fn estimate_tokens(bytes: usize) -> u32 {
    u32::try_from(bytes.div_ceil(4)).unwrap_or(u32::MAX)
}

/// The hour of the day `text` names ("jam 10 pagi" is 10), and the hour a schedule that names none
/// runs at; for the schedule changes of a chat revision (`schedule_change`).
pub(super) fn named_hour(text: &str) -> Option<u8> {
    coverage::clock_hour(text)
}

/// The hour a schedule runs at when the words name none.
pub(super) const DEFAULT_HOUR: u8 = plan::DEFAULT_SCHEDULE_HOUR;
