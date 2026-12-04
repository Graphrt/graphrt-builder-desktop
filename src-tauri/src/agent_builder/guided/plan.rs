//! The plan a local model fills in, and the app's own repairs of it.
//!
//! The model answers a small JSON schema (the provider constrains the output to it), so
//! the reply always parses. What a small model still gets wrong is content: a name with
//! spaces, `{{topic}}` instead of `{topic}`, an address that uses an input it never
//! declared, a plan that ends on a lookup. [`normalize`] repairs everything that has one
//! obvious fix and reports the rest as a short sentence for the model.
//!
//! A plan is also what a later change in the builder chat works on: it is saved with the
//! document ([`super::compose`]) and the model edits the plan, not the YAML.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::agent_builder::language::Language;
use crate::plugins::operations::{FieldType, OfferedOperation, OperationField};

/// Most steps kept from a plan; a guided agent is a short job.
pub(super) const MAX_STEPS: usize = 6;
/// Most inputs kept from a plan.
const MAX_INPUTS: usize = 5;
/// Longest input name kept.
const MAX_INPUT_NAME_CHARS: usize = 32;
/// Hour a schedule runs at when the plan gives none that makes sense.
pub(super) const DEFAULT_SCHEDULE_HOUR: u8 = 8;

/// Node ids graphrt reserves, plus the ids the composed document uses itself.
const RESERVED_INPUT_NAMES: &[&str] = &["sys", "env", "conversation", "start", "end", "item", "index"];

/// The model's answer, as it arrives. Every field is optional so a sloppy answer still parses.
#[derive(Debug, Default, Deserialize)]
pub(super) struct RawPlan {
    #[serde(default)]
    looks_up_the_web: bool,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    inputs: Vec<RawInput>,
    #[serde(default)]
    steps: Vec<RawStep>,
    #[serde(default)]
    schedule: RawSchedule,
    #[serde(default)]
    job_words: JobWords,
}

/// Words the model copied from the job as the reason for a decision, or empty: what tells
/// the app that the job sends something, runs on a schedule, repeats for each item of a
/// list, or works on files. The app keeps a quote only when the job holds it
/// ([`super::coverage::verify_job_words`]), so any language works and nothing is invented.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct JobWords {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub send: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub when: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub for_each: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub files: String,
    /// The words that say the person gives the text to work on ("the notes I paste").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub given: String,
    /// The words that say when the owner takes a chat over ("hand over to me for custom orders").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hand_over: String,
}

impl JobWords {
    pub(super) fn is_empty(&self) -> bool {
        self.send.is_empty()
            && self.when.is_empty()
            && self.for_each.is_empty()
            && self.files.is_empty()
            && self.given.is_empty()
            && self.hand_over.is_empty()
    }
}

#[derive(Debug, Default, Deserialize)]
struct RawInput {
    #[serde(default)]
    name: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    long_text: bool,
    #[serde(default)]
    value: String,
}

#[derive(Debug, Default, Deserialize)]
struct RawStep {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    instruction: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    operation: String,
}

#[derive(Debug, Default, Deserialize)]
struct RawSchedule {
    #[serde(default)]
    repeat: String,
    #[serde(default)]
    hour: i64,
}

/// A checked plan: every name is a valid id, every address only reads declared inputs,
/// every plugin step names an offered operation, and some step produces a result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Plan {
    /// One plain sentence about the agent; may be empty.
    pub summary: String,
    /// The agent's display name; may be empty (the builder then derives one).
    pub name: String,
    pub inputs: Vec<PlanInput>,
    pub steps: Vec<PlanStep>,
    /// When the agent should run by itself, if the job says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Schedule>,
    /// The job's own words behind the plan's decisions (checked against the job).
    #[serde(default, skip_serializing_if = "JobWords::is_empty")]
    pub job_words: JobWords,
    /// The job as the person wrote it (references defused): every writing step reads it, so a
    /// small model writes about the rupiah when the job asked for it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub job: String,
    /// The language of the job ("id", "en"; empty when unknown or for plans saved before it
    /// was kept): the titles and buttons the app writes into the document follow it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
}

impl Plan {
    /// [`Self::language`] as a [`Language`].
    pub(super) fn language(&self) -> Language {
        Language::from_code(&self.language)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct PlanInput {
    /// A graphrt variable name: lowercase letters, digits and `_`.
    pub name: String,
    pub label: String,
    pub long_text: bool,
    /// The value the job itself names ("Jakarta"); empty when the person types it each run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum PlanStep {
    /// A model step: `instruction` says what to produce.
    Write { title: String, instruction: String },
    /// A read-only lookup of a web address.
    Lookup { title: String, url: LookupUrl },
    /// The run stops and asks the person; only "approve" continues.
    Approve { title: String, question: String },
    /// A plugin step. `fields` are the operation's own fields; text values may hold
    /// `{input}` and `{step_2}` placeholders. Empty until the model filled them in.
    Use {
        title: String,
        instruction: String,
        operation: String,
        #[serde(default)]
        fields: BTreeMap<String, serde_json::Value>,
    },
}

impl PlanStep {
    pub(super) fn title(&self) -> &str {
        match self {
            Self::Write { title, .. }
            | Self::Lookup { title, .. }
            | Self::Approve { title, .. }
            | Self::Use { title, .. } => title,
        }
    }

    /// Whether later steps can read something this step produced.
    pub(super) fn has_result(&self) -> bool {
        !matches!(self, Self::Approve { .. })
    }
}

/// An `https` address. `{name}` parts read inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LookupUrl {
    /// The address with `{name}` placeholders, e.g. `https://host/page/{topic}`.
    template: String,
    /// The site, written out in the address; `None` when the whole address is an input
    /// (a link the person pastes), which the app asks about before reading.
    host: Option<String>,
}

impl LookupUrl {
    pub(super) fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// The address as a plan writes it, with `{name}` placeholders.
    pub(super) fn as_written(&self) -> &str {
        &self.template
    }

    /// The address as a graphrt template: `{topic}` becomes `{{#start.topic#}}`.
    pub(super) fn to_graphrt_template(&self) -> String {
        let mut rendered = String::new();
        for part in placeholder_parts(&self.template) {
            match part {
                UrlPart::Text(text) => rendered.push_str(text),
                UrlPart::Placeholder(name) => rendered.push_str(&format!("{{{{#start.{name}#}}}}")),
            }
        }
        rendered
    }
}

/// When a scheduled agent runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Schedule {
    pub repeat: Repeat,
    /// Hour of the day, 0 to 23 (not used by `Hourly`).
    pub hour: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Repeat {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
    /// On the 1st of every month.
    Monthly,
}

impl Schedule {
    /// A daily schedule at the default hour, for a job that says "every day" in words the
    /// plan did not turn into a schedule.
    pub(super) fn daily() -> Self {
        Self { repeat: Repeat::Daily, hour: DEFAULT_SCHEDULE_HOUR }
    }

    /// The cron expression (with seconds) the scheduler stores. `Weekly` runs on Monday,
    /// `Monthly` on the 1st of the month.
    pub(super) fn cron_expression(self) -> String {
        match self.repeat {
            Repeat::Hourly => "0 0 * * * *".to_owned(),
            Repeat::Daily => format!("0 0 {} * * *", self.hour),
            Repeat::Weekdays => format!("0 0 {} * * Mon-Fri", self.hour),
            Repeat::Weekly => format!("0 0 {} * * Mon", self.hour),
            Repeat::Monthly => format!("0 0 {} 1 * *", self.hour),
        }
    }

    /// [`Self::in_words`] in `language`: "setiap hari pukul 10:00" for Indonesian, English otherwise.
    pub(super) fn in_words_in(self, language: Language) -> String {
        if language != Language::Indonesian {
            return self.in_words();
        }
        match self.repeat {
            Repeat::Hourly => "setiap jam".to_owned(),
            Repeat::Daily => format!("setiap hari pukul {:02}:00", self.hour),
            Repeat::Weekdays => format!("Senin sampai Jumat pukul {:02}:00", self.hour),
            Repeat::Weekly => format!("setiap Senin pukul {:02}:00", self.hour),
            Repeat::Monthly => format!("setiap tanggal 1 pukul {:02}:00", self.hour),
        }
    }

    /// "every day at 08:00", for the sentence that tells the person about the schedule.
    pub(super) fn in_words(self) -> String {
        match self.repeat {
            Repeat::Hourly => "every hour".to_owned(),
            Repeat::Daily => format!("every day at {:02}:00", self.hour),
            Repeat::Weekdays => format!("Monday to Friday at {:02}:00", self.hour),
            Repeat::Weekly => format!("every Monday at {:02}:00", self.hour),
            Repeat::Monthly => format!("on the 1st of every month at {:02}:00", self.hour),
        }
    }
}

/// What a plan may contain, beyond writing and lookups.
#[derive(Debug, Clone, Copy)]
pub(super) struct PlanRules<'a> {
    /// An input the agent has whatever the model wrote (a chatbot's `message`); the model's
    /// own inputs are then ignored.
    pub fixed_input: Option<&'a PlanInput>,
    /// The plugin operations offered for this job; a `use` step must name one of them.
    pub operations: &'a [OfferedOperation],
    /// Whether the agent may stop and ask the person (a chatbot cannot).
    pub allows_approvals: bool,
    /// Whether the person gives the agent a link to read; only then is the prompt told
    /// that a lookup's address may be just an input (a small model otherwise writes
    /// `{topic}` as the address of a Wikipedia lookup).
    pub link_given: bool,
}

/// The JSON schema the model's answer must follow. `operations` are the plugin operations
/// offered for this job; without any, the plan has no `use` step. Every object lists all
/// its properties as required and allows no others, as OpenAI's strict mode asks.
pub(super) fn schema(rules: &PlanRules<'_>, for_change: bool) -> serde_json::Value {
    let mut kinds = vec!["write", "lookup"];
    if rules.allows_approvals {
        kinds.push("approve");
    }
    let mut step_properties = json!({
        "kind": { "type": "string", "enum": kinds },
        "title": { "type": "string" },
        "instruction": { "type": "string" },
        "url": { "type": "string" }
    });
    let mut required_in_step = vec!["kind", "title", "instruction", "url"];
    if !rules.operations.is_empty() {
        let mut operation_names: Vec<&str> = vec![""];
        operation_names.extend(rules.operations.iter().map(|operation| operation.kind.as_str()));
        step_properties["kind"]["enum"].as_array_mut().into_iter().for_each(|kinds| kinds.push(json!("use")));
        step_properties["operation"] = json!({ "type": "string", "enum": operation_names });
        required_in_step.push("operation");
    }
    let mut schema = json!({
        "type": "object",
        "properties": {
            "looks_up_the_web": { "type": "boolean" },
            "summary": { "type": "string" },
            "name": { "type": "string" },
            "questions": { "type": "array", "items": { "type": "string" } },
            "inputs": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "label": { "type": "string" },
                        "long_text": { "type": "boolean" },
                        "value": { "type": "string" }
                    },
                    "required": ["name", "label", "long_text", "value"],
                    "additionalProperties": false
                }
            },
            "steps": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_STEPS,
                "items": {
                    "type": "object",
                    "properties": step_properties,
                    "required": required_in_step,
                    "additionalProperties": false
                }
            },
            "schedule": {
                "type": "object",
                "properties": {
                    "repeat": { "type": "string", "enum": ["never", "hourly", "daily", "weekdays", "weekly", "monthly"] },
                    "hour": { "type": "integer" }
                },
                "required": ["repeat", "hour"],
                "additionalProperties": false
            },
            "job_words": {
                "type": "object",
                "properties": {
                    "send": { "type": "string" },
                    "when": { "type": "string" },
                    "for_each": { "type": "string" },
                    "files": { "type": "string" },
                    "given": { "type": "string" },
                    "hand_over": { "type": "string" }
                },
                "required": ["send", "when", "for_each", "files", "given", "hand_over"],
                "additionalProperties": false
            }
        },
        "required": ["looks_up_the_web", "summary", "name", "questions", "inputs", "steps", "schedule", "job_words"],
        "additionalProperties": false
    });
    // A change may be declined: the reason is written here and the plan stays as it was.
    if for_change {
        schema["properties"]["no_change"] = json!({ "type": "string" });
        if let Some(required) = schema["required"].as_array_mut() {
            required.push(json!("no_change"));
        }
    }
    schema
}

/// The reason the model gives for declining a change (`"no_change"`), `None` when it made the
/// change (the field is empty) or the reply is no JSON object.
pub(super) fn no_change_reason(reply: &str) -> Option<String> {
    let answer = json_object(reply).ok().and_then(|object| serde_json::from_str::<serde_json::Value>(object).ok())?;
    let reason = plain_text(answer.get("no_change")?.as_str()?);
    (!reason.is_empty()).then_some(reason)
}

/// The JSON object in a model reply. Text around it (a code fence, a sentence) is ignored.
///
/// # Errors
/// A sentence for the model when the answer holds no JSON object.
fn json_object(reply: &str) -> Result<&str, String> {
    match (reply.find('{'), reply.rfind('}')) {
        (Some(start), Some(end)) if start < end => Ok(&reply[start..=end]),
        _ => Err("the reply was not a JSON object".to_owned()),
    }
}

/// The questions of the model's plan (`"questions"`), at most three, blank ones left out.
/// They are not part of the plan: the builder asks them in the chat.
pub(super) fn questions(reply: &str) -> Vec<String> {
    let Ok(answer) = json_object(reply)
        .and_then(|object| serde_json::from_str::<serde_json::Value>(object).map_err(|error| error.to_string()))
    else {
        return Vec::new();
    };
    answer
        .get("questions")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(plain_text)
        .filter(|question| !question.is_empty())
        .take(3)
        .collect()
}

/// Reads the model's plan.
///
/// # Errors
/// A sentence for the model when the answer is not a JSON object.
pub(super) fn parse(reply: &str) -> Result<RawPlan, String> {
    serde_json::from_str(json_object(reply)?).map_err(|error| format!("the reply was not valid JSON ({error})"))
}

/// Checks and repairs a raw plan.
///
/// Lookup steps are dropped when the plan says the job does not read the web (small
/// models add them to plain writing jobs), a `use` step must name an offered operation,
/// and a plan whose last result is not text for the person gets a closing writing step
/// where the kind of agent needs one.
///
/// # Errors
/// One sentence for the model when something has no obvious fix: no usable step, or an
/// address that is not a public `https` address.
pub(super) fn normalize(raw: RawPlan, rules: &PlanRules<'_>) -> Result<Plan, String> {
    let inputs_are_fixed = rules.fixed_input.is_some();
    let mut inputs: Vec<PlanInput> = rules.fixed_input.into_iter().cloned().collect();
    if !inputs_are_fixed {
        for raw_input in raw.inputs.into_iter().take(MAX_INPUTS) {
            let Some(name) = input_name(&raw_input.name).or_else(|| input_name(&raw_input.label)) else { continue };
            if inputs.iter().any(|input| input.name == name) {
                continue;
            }
            let label = plain_text(&raw_input.label);
            let label = if label.is_empty() { label_from_name(&name) } else { label };
            inputs.push(PlanInput { name, label, long_text: raw_input.long_text, value: plain_text(&raw_input.value) });
        }
    }

    let mut steps: Vec<PlanStep> = Vec::new();
    for raw_step in raw.steps.into_iter().take(MAX_STEPS) {
        let title = plain_text(&raw_step.title);
        let instruction = plain_text(&raw_step.instruction);
        let kind = raw_step.kind.trim().to_ascii_lowercase();
        if kind == "lookup" && !raw_step.url.trim().is_empty() {
            if !raw.looks_up_the_web {
                continue;
            }
            // "Look up" the email address the person gives: nothing to read there.
            if bare_placeholder(&raw_step.url)
                .and_then(|name| inputs.iter().find(|input| input.name == name))
                .is_some_and(holds_an_address_or_number)
            {
                continue;
            }
            // `{topic}` as the address of a Wikipedia lookup: the plugin offered for the job
            // that reads it is what was meant (a small model rarely writes the address out).
            if let Some(operation) = reading_operation_for_bare_input(&raw_step.url, &inputs, rules) {
                let title = if title.is_empty() { operation.title.clone() } else { title };
                let instruction = if instruction.is_empty() { title.clone() } else { instruction };
                let placeholder = bare_placeholder(&raw_step.url).unwrap_or_default();
                steps.push(PlanStep::Use {
                    title,
                    instruction: format!("{instruction} (for {{{placeholder}}})"),
                    operation: operation.kind.clone(),
                    fields: BTreeMap::new(),
                });
                continue;
            }
            // `https://currency-rates.get_latest_rates?base=USD`: an offered operation written
            // as an address (llama3.2) is that operation.
            if let Some(operation) = operation_in_address(&raw_step.url, rules) {
                let title = if title.is_empty() { operation.title.clone() } else { title };
                let instruction = if instruction.is_empty() || instruction.contains("://") {
                    plain_text(&raw.summary)
                } else {
                    instruction
                };
                let instruction = if instruction.is_empty() { title.clone() } else { instruction };
                steps.push(PlanStep::Use {
                    title,
                    instruction,
                    operation: operation.kind.clone(),
                    fields: BTreeMap::new(),
                });
                continue;
            }
            let url = lookup_url(&raw_step.url, &mut inputs, inputs_are_fixed)?;
            let title = match (title.is_empty(), url.host()) {
                (false, _) => title,
                (true, Some(host)) => format!("Look up on {host}"),
                (true, None) => "Read the page".to_owned(),
            };
            steps.push(PlanStep::Lookup { title, url });
            continue;
        }
        if kind == "approve" {
            let asks_twice = matches!(steps.last(), Some(PlanStep::Approve { .. }));
            if !rules.allows_approvals || asks_twice {
                continue;
            }
            let question = if instruction.is_empty() { title.clone() } else { instruction };
            let question = if question.is_empty() { "Continue?".to_owned() } else { question };
            let title = if title.is_empty() { "Ask before continuing".to_owned() } else { title };
            steps.push(PlanStep::Approve { title, question });
            continue;
        }
        let wanted_operation = raw_step.operation.trim();
        let operation = rules.operations.iter().find(|offered| offered.kind.eq_ignore_ascii_case(wanted_operation));
        // "Take my meeting notes …" offers the "Meeting Notes" recorder; when the notes are a
        // text the person pastes, that input is the material and there is nothing to read.
        if kind == "use" && operation.is_some_and(|operation| reads_what_an_input_holds(operation, &inputs)) {
            continue;
        }
        if let (true, Some(operation)) = (kind == "use", operation) {
            if operation.sends && !rules.allows_approvals {
                return Err(format!(
                    "`{}` sends something, and this agent cannot ask the person first; leave that step out",
                    operation.kind
                ));
            }
            let title = if title.is_empty() { operation.title.clone() } else { title };
            let instruction = if instruction.is_empty() { operation.title.clone() } else { instruction };
            steps.push(PlanStep::Use {
                title,
                instruction,
                operation: operation.kind.clone(),
                fields: BTreeMap::new(),
            });
            continue;
        }
        // A step that names no offered operation (or no address) is a writing step if it says what to write.
        let instruction = if instruction.is_empty() { title.clone() } else { instruction };
        if instruction.is_empty() {
            continue;
        }
        let title = if title.is_empty() { "Write the result".to_owned() } else { title };
        // A writing step that names an offered operation that sends (`"kind": "write",
        // "operation": "email.send_email"`, llama3.2) sends what it wrote, after the person
        // approves it. Only sending counts: the plan schema has an `operation` in every step, and
        // llama3.2 also filled it with an offered reading operation it never meant to run
        // (`computer-control.click_at` for "read the web page at a link I give").
        // And only when the job's own words say it sends: llama3.2 also put `computer-control.
        // click_at` (a click counts as changing something) in the steps of "read the web page at
        // a link I give and summarize it".
        let says_it_sends = raw.job_words.send.chars().filter(|character| character.is_alphanumeric()).count() >= 3;
        let named =
            operation.filter(|operation| kind == "write" && operation.sends && rules.allows_approvals && says_it_sends);
        steps.push(PlanStep::Write { title, instruction: instruction.clone() });
        if let Some(operation) = named {
            steps.push(PlanStep::Use {
                title: operation.title.clone(),
                instruction: format!("{}: send what was written", operation.title),
                operation: operation.kind.clone(),
                fields: BTreeMap::new(),
            });
        }
    }
    // The model says the job needs facts from outside and planned no step that gets them
    // (it would write them from memory): the best offered operation that reads gets them.
    // The same operation twice in a row (a writing step named it and the plan's own next step
    // runs it) runs once.
    steps.dedup_by(|later, earlier| {
        matches!((&*later, &*earlier), (PlanStep::Use { operation: a, .. }, PlanStep::Use { operation: b, .. }) if a == b)
    });
    // A writing step whose instruction names an offered operation ("Get the latest rate from
    // https://currency-rates.get_latest_rates") gets that operation's step before it: llama3.2
    // wrote the operation into the instruction and planned no step that runs it.
    let mut index = 0;
    while index < steps.len() {
        let named = match &steps[index] {
            PlanStep::Write { instruction, .. } => {
                let lowered = instruction.to_lowercase();
                rules.operations.iter().find(|operation| {
                    !operation.sends
                        && lowered.contains(&operation.kind.to_lowercase())
                        && may_read_for(operation, &raw.job_words, &inputs)
                })
            }
            _ => None,
        };
        let already_runs = named.is_some_and(|operation| {
            steps.iter().any(|step| matches!(step, PlanStep::Use { operation: used, .. } if used == &operation.kind))
        });
        if let (Some(operation), false) = (named, already_runs) {
            let instruction = plain_text(&raw.summary);
            let instruction = if instruction.is_empty() { operation.title.clone() } else { instruction };
            steps.insert(
                index,
                PlanStep::Use {
                    title: operation.title.clone(),
                    instruction,
                    operation: operation.kind.clone(),
                    fields: BTreeMap::new(),
                },
            );
            index += 1;
        }
        index += 1;
    }
    // Not when the job's own words say the person gives the text to work on: llama3.2 said
    // "looks up the web" for "summarize the meeting notes I paste, then send it by email",
    // and the best reading operation offered was `email.list_messages`.
    let gets_facts = steps.iter().any(|step| matches!(step, PlanStep::Lookup { .. } | PlanStep::Use { .. }));
    let text_is_given = raw.job_words.given.chars().filter(|character| character.is_alphanumeric()).count() >= 3;
    if raw.looks_up_the_web && !gets_facts && !text_is_given {
        if let Some(operation) = rules.operations.iter().find(|operation| !operation.sends) {
            let instruction = plain_text(&raw.summary);
            let instruction = if instruction.is_empty() { operation.title.clone() } else { instruction };
            steps.insert(
                0,
                PlanStep::Use {
                    title: operation.title.clone(),
                    instruction,
                    operation: operation.kind.clone(),
                    fields: BTreeMap::new(),
                },
            );
        }
    }
    while matches!(steps.last(), Some(PlanStep::Approve { .. }))
        && steps.len() > 1
        && !steps.iter().any(PlanStep::has_result)
    {
        steps.pop();
    }
    if !steps.iter().any(PlanStep::has_result) {
        return Err("the plan has no step with an instruction; give at least one \"write\" step".to_owned());
    }
    let summary = plain_text(&raw.summary);
    if needs_closing_write(&steps, rules) {
        let instruction = if summary.is_empty() {
            "Write the result the person asked for from what was found, in a few clear sentences.".to_owned()
        } else {
            format!("Using what was found, do this: {summary}")
        };
        steps.push(PlanStep::Write { title: "Write the result".to_owned(), instruction });
    }
    let job_words = JobWords {
        send: plain_text(&raw.job_words.send),
        when: plain_text(&raw.job_words.when),
        for_each: plain_text(&raw.job_words.for_each),
        files: plain_text(&raw.job_words.files),
        given: plain_text(&raw.job_words.given),
        hand_over: plain_text(&raw.job_words.hand_over),
    };
    Ok(Plan {
        summary,
        name: plain_text(&raw.name),
        inputs,
        steps,
        schedule: schedule(&raw.schedule),
        job_words,
        job: String::new(),
        language: String::new(),
    })
}

/// Whether the app may add a step that reads with `operation` for a plan: not when the job's
/// own words say the person gives the text, nor when an input already holds what it reads
/// (the meeting notes a person pastes are not a recording to fetch; llama3.2 named
/// `meeting-notes.transcribe` for "summarize the meeting notes I paste" and the step asked
/// for a meeting id).
fn may_read_for(operation: &OfferedOperation, job_words: &JobWords, inputs: &[PlanInput]) -> bool {
    let text_is_given = job_words.given.chars().filter(|character| character.is_alphanumeric()).count() >= 3;
    !text_is_given && !reads_what_an_input_holds(operation, inputs)
}

/// Whether the plan must end on a writing step it does not have: when what it found last
/// is raw material (a looked-up page, data a plugin read), or when the agent is a chatbot,
/// whose reply is always written.
fn needs_closing_write(steps: &[PlanStep], rules: &PlanRules<'_>) -> bool {
    let has_write = steps.iter().any(|step| matches!(step, PlanStep::Write { .. }));
    if rules.fixed_input.is_some() && !has_write {
        return true;
    }
    match steps.iter().rev().find(|step| step.has_result()) {
        Some(PlanStep::Lookup { .. }) => true,
        Some(PlanStep::Use { operation, .. }) => {
            !has_write && rules.operations.iter().any(|offered| &offered.kind == operation && !offered.sends)
        }
        _ => false,
    }
}

fn schedule(raw: &RawSchedule) -> Option<Schedule> {
    let repeat = match raw.repeat.trim().to_ascii_lowercase().as_str() {
        "hourly" => Repeat::Hourly,
        "daily" => Repeat::Daily,
        "weekdays" => Repeat::Weekdays,
        "weekly" => Repeat::Weekly,
        "monthly" => Repeat::Monthly,
        _ => return None,
    };
    let hour = u8::try_from(raw.hour).ok().filter(|hour| *hour <= 23).unwrap_or(DEFAULT_SCHEDULE_HOUR);
    Some(Schedule { repeat, hour })
}

/// The JSON schema for the fields of one plugin step: the operation's own simple fields.
pub(super) fn fields_schema(operation: &OfferedOperation) -> serde_json::Value {
    let mut properties = serde_json::Map::new();
    for field in &operation.fields {
        properties.insert(field.name.clone(), json!({ "type": field.field_type.json_schema_type() }));
    }
    let required: Vec<&str> =
        operation.fields.iter().filter(|field| field.required).map(|field| field.name.as_str()).collect();
    json!({ "type": "object", "properties": properties, "required": required })
}

/// Checks the fields the model gave for the plugin step at `step_index` of `plan`.
///
/// Only the operation's own fields are kept, each with its declared type. In text,
/// `{{name}}` is read as `{name}`; a placeholder that names neither an input nor an
/// earlier step becomes the latest earlier result when there is exactly one to mean, and
/// plain words otherwise.
///
/// # Errors
/// One sentence for the model when a required field is missing or empty.
pub(super) fn normalize_fields(
    operation: &OfferedOperation,
    reply: &str,
    plan: &Plan,
    step_index: usize,
) -> Result<BTreeMap<String, serde_json::Value>, String> {
    let given: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json_object(reply)?).map_err(|error| format!("the reply was not valid JSON ({error})"))?;
    let mut fields = BTreeMap::new();
    for field in &operation.fields {
        // A placeholder that names neither an input nor an earlier step never reaches the
        // agent: the model is asked again (a recipient is the app's choice anyway).
        let decides_itself = operation.sends
            && [RECIPIENT_FIELDS, MESSAGE_FIELDS, SINGLE_LINE_FIELDS]
                .iter()
                .any(|names| names.contains(&field.name.as_str()));
        if let (false, Some(serde_json::Value::String(text))) = (decides_itself, given.get(&field.name)) {
            if let Some(unknown) = unresolved_placeholder(text, plan, step_index) {
                let known: Vec<String> = plan.inputs.iter().map(|input| format!("{{{}}}", input.name)).collect();
                let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
                return Err(format!(
                    "the field \"{}\" names {{{unknown}}}, which is neither an input nor an earlier step; write the \
                     value itself or use an input ({known})",
                    field.name
                ));
            }
        }
        let value = given.get(&field.name).and_then(|value| typed_value(value, field.field_type, plan, step_index));
        let value = value.map(|value| one_code(value, field, plan));
        let value = value.map(|value| without_copied_description(value, &field.description));
        let value = if operation.sends { guarded_sending_value(field, value, plan, step_index) } else { value };
        match value {
            Some(value) => {
                fields.insert(field.name.clone(), value);
            }
            None if field.required => {
                let hint =
                    if field.description.is_empty() { String::new() } else { format!(" ({})", field.description) };
                return Err(format!("the field \"{}\" is required{hint}; give it a value", field.name));
            }
            None => {}
        }
    }
    if operation.sends {
        drop_repeated_recipients(operation, &mut fields);
    }
    split_code_pairs(operation, &mut fields);
    Ok(fields)
}

/// A field whose description shows one short code ("Base currency, e.g. USD") given a pair
/// of such codes (gpt-4o-mini filled `base` with "USD/IDR", and the plugin refused "invalid
/// currency") keeps one of them: the one no other field already holds, else the first (a
/// pair names its base first).
fn split_code_pairs(operation: &OfferedOperation, fields: &mut BTreeMap<String, serde_json::Value>) {
    for field in &operation.fields {
        if !example_is_a_code(&field.description) {
            continue;
        }
        let Some(serde_json::Value::String(text)) = fields.get(&field.name) else { continue };
        let Some((first, second)) = code_pair(text) else { continue };
        let held_elsewhere = |code: &str| {
            fields
                .iter()
                .any(|(name, value)| name != &field.name && value.as_str().is_some_and(|other| other.trim() == code))
        };
        let kept = if held_elsewhere(&first) && !held_elsewhere(&second) { second } else { first };
        fields.insert(field.name.clone(), json!(kept));
    }
}

/// Whether a description's example ("e.g. USD", "for example IDR") is one code of 2 to 5
/// capital letters.
fn example_is_a_code(description: &str) -> bool {
    ["e.g. ", "e.g ", "for example "].iter().any(|marker| {
        description.split(marker).nth(1).and_then(|after| after.split_whitespace().next()).is_some_and(|example| {
            let example = example.trim_end_matches([',', '.', ';', ')']);
            (2..=5).contains(&example.len()) && example.chars().all(|character| character.is_ascii_uppercase())
        })
    })
}

/// The two codes of "USD/IDR", "USD-IDR" or "USD to IDR" (capital letters, 2 to 5 each).
fn code_pair(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    let (first, second) = text.split_once('/').or_else(|| text.split_once(" to ")).or_else(|| text.split_once('-'))?;
    let is_code =
        |code: &str| (2..=5).contains(&code.len()) && code.chars().all(|character| character.is_ascii_uppercase());
    let (first, second) = (first.trim(), second.trim());
    (is_code(first) && is_code(second)).then(|| (first.to_owned(), second.to_owned()))
}

/// Removes optional recipient fields (`cc`, `bcc`) that repeat a required one, and an
/// `html` body that repeats `text`: a small model copies one value into every field.
fn drop_repeated_recipients(operation: &OfferedOperation, fields: &mut BTreeMap<String, serde_json::Value>) {
    let is_recipient = |field: &&OperationField| RECIPIENT_FIELDS.contains(&field.name.as_str());
    let required: Vec<serde_json::Value> = operation
        .fields
        .iter()
        .filter(is_recipient)
        .filter(|field| field.required)
        .filter_map(|field| fields.get(&field.name).cloned())
        .collect();
    for field in operation.fields.iter().filter(is_recipient).filter(|field| !field.required) {
        if fields.get(&field.name).is_some_and(|value| required.contains(value)) {
            fields.remove(&field.name);
        }
    }
    // The same written text as `html` too would send plain text as a web page, and a fixed
    // `html` body (gpt-4o-mini wrote one into a change) would replace the written note.
    let html_reads_a_result =
        fields.get("html").and_then(serde_json::Value::as_str).is_some_and(|html| html.contains("{step_"));
    if fields.contains_key("html") && (fields.get("html") == fields.get("text") || !html_reads_a_result) {
        fields.remove("html");
    }
}

/// `value` without a part in brackets that the field's own description holds: llama3.2
/// filled `base` with "USD (DEFAULT: EUR)" from "Base currency, e.g. USD (default EUR)".
fn without_copied_description(value: serde_json::Value, description: &str) -> serde_json::Value {
    let serde_json::Value::String(text) = &value else { return value };
    let words_of = |text: &str| -> String {
        text.to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let description = words_of(description);
    let mut kept = String::new();
    let mut rest = text.as_str();
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')') else { break };
        let bracketed = &rest[open..=open + close];
        kept.push_str(&rest[..open]);
        let inside = words_of(bracketed);
        // Also a note about the default in the model's own words ("USD (DEFAULT: USD IF NOT
        // SPECIFIED)") when the description has a default.
        let notes_the_default = inside.starts_with("default") && description.contains("default");
        if inside.is_empty() || !(description.contains(&inside) || notes_the_default) {
            kept.push_str(bracketed);
        }
        rest = &rest[open + close + 1..];
    }
    kept.push_str(rest);
    let kept = kept.trim();
    if kept.is_empty() {
        value
    } else {
        json!(kept)
    }
}

/// Field names that say who receives what is sent.
const RECIPIENT_FIELDS: &[&str] = &[
    "to",
    "cc",
    "bcc",
    "recipient",
    "recipients",
    "email",
    "email_address",
    "to_email",
    "phone",
    "phone_number",
    "number",
    "chat_id",
];

/// Field names whose value must be one line.
const SINGLE_LINE_FIELDS: &[&str] = &["subject", "title"];

/// Field names that hold the text that is sent.
const MESSAGE_FIELDS: &[&str] = &["text", "body", "message", "content"];

/// Words of an input's name or label that say it holds an address or a number to send to.
const ADDRESS_INPUT_WORDS: &[&str] =
    &["email", "mail", "address", "recipient", "to", "phone", "number", "chat", "alamat", "penerima", "nomor", "surel"];

/// What the app itself decides in a field of a step that sends, whatever the model wrote:
///
/// - A recipient is an input the person fills in. An address the model wrote out (a small
///   model invents `sari@example.com`) or an earlier step's text there is replaced by the
///   one input that holds an address, or dropped when there is none (a required field is
///   then reported missing).
/// - The text that is sent is the latest earlier written result when the model left the
///   field out or wrote fixed words: the plan wrote that text to send it.
fn guarded_sending_value(
    field: &OperationField,
    value: Option<serde_json::Value>,
    plan: &Plan,
    step_index: usize,
) -> Option<serde_json::Value> {
    if field.field_type != FieldType::Text {
        return value;
    }
    let text = value.as_ref().and_then(serde_json::Value::as_str).unwrap_or_default();
    if RECIPIENT_FIELDS.contains(&field.name.as_str()) {
        let parts = field_parts(text, plan);
        let names_only_inputs = !parts.is_empty()
            && parts.iter().all(|part| match part {
                FieldPart::Input(_) => true,
                // Only separators between inputs: "Sari W <{address}" is a made-up name around one.
                FieldPart::Text(words) => words.chars().all(|character| matches!(character, ',' | ';' | ' ')),
                FieldPart::StepResult(_) => false,
            })
            && parts.iter().any(|part| matches!(part, FieldPart::Input(_)));
        if names_only_inputs {
            return value;
        }
        return address_input(plan).map(|name| json!(format!("{{{name}}}")));
    }
    if SINGLE_LINE_FIELDS.contains(&field.name.as_str()) {
        // A subject is one line. A step's result may hold several, so a subject that reads
        // one becomes the plan's own one-line summary.
        let reads_a_result = field_parts(text, plan).iter().any(|part| matches!(part, FieldPart::StepResult(_)));
        if reads_a_result {
            let summary = plan.summary.trim();
            return (!summary.is_empty()).then(|| json!(summary));
        }
        return value.map(|value| match value {
            serde_json::Value::String(text) => json!(text.split_whitespace().collect::<Vec<_>>().join(" ")),
            other => other,
        });
    }
    if MESSAGE_FIELDS.contains(&field.name.as_str()) {
        let reads_a_result = field_parts(text, plan).iter().any(|part| matches!(part, FieldPart::StepResult(_)));
        if reads_a_result {
            return value;
        }
        let latest_written = (0..step_index.min(plan.steps.len()))
            .rev()
            .find(|index| matches!(plan.steps[*index], PlanStep::Write { .. }));
        return match latest_written {
            Some(index) => Some(json!(format!("{{step_{}}}", index + 1))),
            None => value,
        };
    }
    value
}

/// The input a sending step's required recipient field reads, for a plan that has none:
/// `None` when the operation has no required recipient field.
pub(super) fn recipient_input_for(operation: &OfferedOperation) -> Option<PlanInput> {
    let field =
        operation.fields.iter().find(|field| field.required && RECIPIENT_FIELDS.contains(&field.name.as_str()))?;
    Some(PlanInput {
        name: format!("{}_address", field.name),
        label: "Send to (address)".to_owned(),
        long_text: false,
        value: String::new(),
    })
}

/// The one input whose name or label says it holds whom to send to (an email address, a phone
/// number, a recipient), unlike a place's address or a number to work with.
pub(super) fn recipient_input(plan: &Plan) -> Option<&str> {
    match plan.inputs.iter().filter(|input| names_a_recipient(input)).collect::<Vec<_>>().as_slice() {
        [only] => Some(only.name.as_str()),
        _ => None,
    }
}

/// The one input that holds an address or a number to send to, by its name or label.
pub(super) fn address_input(plan: &Plan) -> Option<&str> {
    let holds_an_address = |input: &&PlanInput| {
        format!("{} {}", input.name, input.label)
            .to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .any(|word| ADDRESS_INPUT_WORDS.contains(&word))
    };
    let candidates: Vec<&PlanInput> = plan.inputs.iter().filter(holds_an_address).collect();
    // Several: an address is one line, and an input that names a recipient (email, phone)
    // wins over one that only says "address" (llama3.2's "the address I give" text input).
    let short: Vec<&PlanInput> = candidates.iter().copied().filter(|input| !input.long_text).collect();
    match short.as_slice() {
        [only] => return Some(only.name.as_str()),
        [] => return None,
        _ => {}
    }
    let named_recipients: Vec<&&PlanInput> = short.iter().filter(|input| names_a_recipient(input)).collect();
    match named_recipients.as_slice() {
        [only] => Some(only.name.as_str()),
        _ => None,
    }
}

/// Whether any input of `plan` may hold an address or a number to send to.
pub(super) fn has_address_like_input(plan: &Plan) -> bool {
    plan.inputs.iter().any(|input| {
        format!("{} {}", input.name, input.label)
            .to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .any(|word| ADDRESS_INPUT_WORDS.contains(&word))
    })
}

fn names_a_recipient(input: &PlanInput) -> bool {
    const RECIPIENT_WORDS: &[&str] = &["email", "mail", "surel", "phone", "whatsapp", "recipient", "penerima"];
    format!("{} {}", input.name, input.label)
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| RECIPIENT_WORDS.contains(&word))
}

/// `value` as the field's type, or `None` when it is empty or not that type.
fn typed_value(
    value: &serde_json::Value,
    field_type: FieldType,
    plan: &Plan,
    step_index: usize,
) -> Option<serde_json::Value> {
    match field_type {
        FieldType::Text => {
            let text = match value {
                serde_json::Value::String(text) => text.clone(),
                serde_json::Value::Number(number) => number.to_string(),
                _ => return None,
            };
            let text = repair_placeholders(text.trim(), plan, step_index);
            (!text.is_empty()).then(|| json!(text))
        }
        FieldType::Boolean => match value {
            serde_json::Value::Bool(_) => Some(value.clone()),
            serde_json::Value::String(text) if text.eq_ignore_ascii_case("true") => Some(json!(true)),
            serde_json::Value::String(text) if text.eq_ignore_ascii_case("false") => Some(json!(false)),
            _ => None,
        },
        FieldType::Integer => match value {
            serde_json::Value::Number(number) => number.as_i64().map(|integer| json!(integer)),
            serde_json::Value::String(text) => text.trim().parse::<i64>().ok().map(|integer| json!(integer)),
            _ => None,
        },
        FieldType::Number => match value {
            serde_json::Value::Number(_) => Some(value.clone()),
            serde_json::Value::String(text) => text.trim().parse::<f64>().ok().map(|number| json!(number)),
            _ => None,
        },
    }
}

/// What a `{placeholder}` in a plugin field stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FieldPart<'a> {
    Text(&'a str),
    /// An input, by its variable name.
    Input(&'a str),
    /// The result of the step at this index of the plan.
    StepResult(usize),
}

/// Splits a field's text into words and the placeholders [`repair_placeholders`] left in it.
pub(super) fn field_parts<'a>(text: &'a str, plan: &'a Plan) -> Vec<FieldPart<'a>> {
    placeholder_parts(text)
        .into_iter()
        .map(|part| match part {
            UrlPart::Text(text) => FieldPart::Text(text),
            UrlPart::Placeholder(name) => match step_number(name) {
                Some(number) if number >= 1 && number <= plan.steps.len() => FieldPart::StepResult(number - 1),
                _ if plan.inputs.iter().any(|input| input.name == name) => FieldPart::Input(name),
                // Never left by `repair_placeholders`; a plan edited by hand could hold one.
                _ => FieldPart::Text(name),
            },
        })
        .collect()
}

/// `step_2` (also `step2`, `step 2`) is 2.
fn step_number(placeholder: &str) -> Option<usize> {
    let rest = placeholder.trim().to_ascii_lowercase();
    let digits = rest.strip_prefix("step")?.trim_start_matches(['_', ' ', '-']);
    digits.parse().ok()
}

/// Makes every `{placeholder}` of a field name an input or an earlier step with a result.
/// The first placeholder of `text` that [`repair_placeholders`] cannot read as an input or an
/// earlier result.
fn unresolved_placeholder(text: &str, plan: &Plan, step_index: usize) -> Option<String> {
    let single_braces = text.replace("{{#start.", "{").replace("#}}", "}").replace("{{", "{").replace("}}", "}");
    let earlier_results = (0..step_index.min(plan.steps.len())).filter(|index| plan.steps[*index].has_result()).count();
    placeholder_parts(&single_braces).into_iter().find_map(|part| match part {
        UrlPart::Placeholder(written) => {
            let as_input = input_name(written).is_some_and(|name| plan.inputs.iter().any(|input| input.name == name));
            let as_step = step_number(written).is_some_and(|number| number >= 1 && number <= step_index);
            (!as_input && !as_step && earlier_results != 1).then(|| written.to_owned())
        }
        UrlPart::Text(_) => None,
    })
}

/// A field whose description shows one short code ("Base currency, e.g. USD") holding an
/// input and a code together: llama3.2 wrote `base: "{target_currency}/USD"`, which ran as
/// `USD/USD`. The input named after the field (`{base_currency}` for `base`) is what was
/// meant; without one, a pair keeps its first part (a pair names its base first).
fn one_code(value: serde_json::Value, field: &OperationField, plan: &Plan) -> serde_json::Value {
    let serde_json::Value::String(text) = &value else { return value };
    if !example_is_a_code(&field.description) || !text.contains('{') {
        return value;
    }
    let parts = field_parts(text, plan);
    let inputs: Vec<&str> = parts
        .iter()
        .filter_map(|part| match part {
            FieldPart::Input(name) => Some(*name),
            _ => None,
        })
        .collect();
    if inputs.len() == 1 && parts.len() == 1 {
        return value;
    }
    let field_word = field.name.to_lowercase();
    let named_after_field = plan
        .inputs
        .iter()
        .find(|input| input.name.split('_').any(|word| word == field_word))
        .map(|input| input.name.clone());
    if let Some(name) = named_after_field {
        return json!(format!("{{{name}}}"));
    }
    match parts.first() {
        Some(FieldPart::Input(name)) => json!(format!("{{{name}}}")),
        Some(FieldPart::Text(text)) => {
            let first = text.split(['/', '-', ' ']).find(|word| !word.is_empty()).unwrap_or_default();
            if first.is_empty() {
                value
            } else {
                json!(first)
            }
        }
        _ => value,
    }
}

fn repair_placeholders(text: &str, plan: &Plan, step_index: usize) -> String {
    let single_braces = text.replace("{{#start.", "{").replace("#}}", "}").replace("{{", "{").replace("}}", "}");
    let earlier_results: Vec<usize> =
        (0..step_index.min(plan.steps.len())).filter(|index| plan.steps[*index].has_result()).collect();
    let mut repaired = String::new();
    for part in placeholder_parts(&single_braces) {
        match part {
            UrlPart::Text(text) => repaired.push_str(text),
            UrlPart::Placeholder(written) => {
                let as_input = input_name(written).filter(|name| plan.inputs.iter().any(|input| &input.name == name));
                let as_step = step_number(written).filter(|number| earlier_results.contains(&number.wrapping_sub(1)));
                match (as_step, as_input, earlier_results.as_slice()) {
                    (Some(number), _, _) => repaired.push_str(&format!("{{step_{number}}}")),
                    (None, Some(name), _) => repaired.push_str(&format!("{{{name}}}")),
                    // "{result}", "{summary}", "{step_9}": the one earlier result is what is meant.
                    (None, None, [only]) => repaired.push_str(&format!("{{step_{}}}", only + 1)),
                    (None, None, _) => repaired.push_str(written),
                }
            }
        }
    }
    repaired
}

/// Checks a lookup address and makes its placeholders name declared inputs.
///
/// A placeholder that names no input becomes the only input when there is exactly one,
/// and otherwise a new input (unless `inputs_are_fixed`, as for a chatbot, where it
/// becomes the first input). An address that is one placeholder and nothing else is a
/// link the person gives.
fn lookup_url(raw_url: &str, inputs: &mut Vec<PlanInput>, inputs_are_fixed: bool) -> Result<LookupUrl, String> {
    let trimmed = raw_url.trim().trim_matches(|character| matches!(character, '"' | '\'' | '`' | '<' | '>'));
    // `{{topic}}` and `{{#start.topic#}}` mean `{topic}`.
    let single_braces = trimmed.replace("{{#start.", "{").replace("#}}", "}").replace("{{", "{").replace("}}", "}");
    let single_braces = without_trailing_junk(&single_braces);
    let without_scheme = single_braces.strip_prefix("https://").or_else(|| single_braces.strip_prefix("http://"));
    if let [UrlPart::Placeholder(written_name)] = placeholder_parts(without_scheme.unwrap_or(&single_braces)).as_slice()
    {
        let name = resolve_placeholder(written_name, inputs, inputs_are_fixed)?;
        // `{topic}` holding "Jakarta" is no address: only a link the person gives can be one.
        if !inputs.iter().any(|input| input.name == name && is_a_link(input)) {
            return Err(format!(
                "the lookup address is only {{{name}}}, and {name} is not a link the person gives; write the \
                 site's full address with {{{name}}} in it, for example \
                 https://en.wikipedia.org/api/rest_v1/page/summary/{{{name}}} for a Wikipedia summary"
            ));
        }
        return Ok(LookupUrl { template: format!("{{{name}}}"), host: None });
    }
    let with_scheme = match single_braces.split_once("://") {
        Some(("https", _)) => single_braces.clone(),
        Some(("http", rest)) => format!("https://{rest}"),
        Some(_) => return Err(format!("`{trimmed}` is not a web address; a lookup needs an https address")),
        None => format!("https://{single_braces}"),
    };
    if with_scheme.chars().any(char::is_whitespace) {
        return Err(format!("the lookup address `{trimmed}` contains spaces; write one https address"));
    }
    let after_scheme = &with_scheme["https://".len()..];
    let host = after_scheme.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let host_is_written_out = host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'));
    if !host_is_written_out {
        return Err(format!(
            "the lookup address `{trimmed}` must start with a real site such as https://en.wikipedia.org; only \
             the part after the site may use an input like {{topic}}"
        ));
    }
    let lowered = with_scheme.to_ascii_lowercase();
    if ["api_key", "apikey", "api-key", "your_", "your-", "token=", "appid=", "access_key"]
        .iter()
        .any(|marker| lowered.contains(marker))
    {
        return Err(format!(
            "the lookup address `{trimmed}` needs a key or account; use a public address that needs no key, or \
             leave the lookup out"
        ));
    }
    let mut template = String::new();
    for part in placeholder_parts(&with_scheme) {
        match part {
            UrlPart::Text(text) if text.contains(['{', '}']) => {
                return Err(format!(
                    "the lookup address `{trimmed}` has a brace that is not around an input name; write it as one \
                     https address with inputs as {{name}}"
                ));
            }
            UrlPart::Text(text) => template.push_str(text),
            UrlPart::Placeholder(written_name) => {
                let name = resolve_placeholder(written_name, inputs, inputs_are_fixed)?;
                template.push_str(&format!("{{{name}}}"));
            }
        }
    }
    let template = with_inputs_for_their_values(template, host.len(), inputs);
    Ok(LookupUrl { template, host: Some(host) })
}

/// `url` without what a model sometimes leaves after it: a comma, an opening brace or
/// bracket, or a closing brace that closes nothing (`…/summary/Jakarta},{`).
fn without_trailing_junk(url: &str) -> String {
    let mut url = url.trim_end().to_owned();
    loop {
        let unmatched_close = url.ends_with('}') && url.matches('}').count() > url.matches('{').count();
        if url.ends_with([',', '{', '[', ']', ' ']) || unmatched_close {
            url.pop();
        } else {
            return url;
        }
    }
}

/// `template` with a path segment or query value that is exactly the value of an input
/// (`…/summary/Jakarta` when the input `topic` holds "Jakarta") as that input, so the agent
/// looks up what the person types and not only what the job named. `host_length` is the
/// length of the site's name.
fn with_inputs_for_their_values(template: String, host_length: usize, inputs: &[PlanInput]) -> String {
    let after_host = "https://".len() + host_length;
    let (site, rest) = template.split_at(after_host.min(template.len()));
    let mut rest = rest.to_owned();
    for input in inputs {
        let value = input.value.trim();
        let is_url_safe = !value.is_empty()
            && value.chars().all(|character| character.is_alphanumeric() || matches!(character, '_' | '-' | '.'));
        if !is_url_safe {
            continue;
        }
        let mut replaced = String::new();
        let mut remaining = rest.as_str();
        while let Some(position) = remaining.find(value) {
            let before = remaining[..position].chars().next_back();
            let after = remaining[position + value.len()..].chars().next();
            let whole = matches!(before, Some('/' | '=')) && matches!(after, None | Some('/' | '?' | '&' | '#'));
            replaced.push_str(&remaining[..position]);
            if whole {
                replaced.push_str(&format!("{{{}}}", input.name));
            } else {
                replaced.push_str(value);
            }
            remaining = &remaining[position + value.len()..];
        }
        replaced.push_str(remaining);
        rest = replaced;
    }
    format!("{site}{rest}")
}

/// Whether the plugin of `operation` is named like a long text input: the person gives that
/// material, so a step of that plugin would fetch it again from somewhere else. (Its name
/// alone, "wait_for_meeting", counts as sending, so it is not asked whether it reads.)
fn reads_what_an_input_holds(operation: &OfferedOperation, inputs: &[PlanInput]) -> bool {
    let lowercase_words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| word.chars().count() >= 3)
            .map(str::to_owned)
            .collect()
    };
    let plugin_words = lowercase_words(&operation.plugin);
    !plugin_words.is_empty()
        && inputs.iter().filter(|input| input.long_text).any(|input| {
            let input_words = lowercase_words(&format!("{} {}", input.name, input.label));
            plugin_words.iter().all(|word| {
                input_words.iter().any(|input_word| input_word.trim_end_matches('s') == word.trim_end_matches('s'))
            })
        })
}

/// The offered operation a lookup address names (`currency-rates.get_latest_rates`, or its
/// operation part `get_latest_rates`), if any.
fn operation_in_address<'a>(raw_url: &str, rules: &'a PlanRules<'_>) -> Option<&'a OfferedOperation> {
    let address = raw_url.to_ascii_lowercase();
    rules.operations.iter().find(|operation| {
        let kind = operation.kind.to_ascii_lowercase();
        let name = kind.split_once('.').map_or(kind.as_str(), |(_, name)| name);
        address.contains(&kind) || (name.contains('_') && address.contains(name))
    })
}

/// `written` as plain text a step may quote: references and markup a model could break
/// out with are defused.
pub(super) fn quotable(written: &str) -> String {
    plain_text(written)
}

/// The input name a lookup address consists of, when it is one placeholder and nothing
/// else (`{topic}`, `{{topic}}`, `https://{topic}`).
fn bare_placeholder(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim().trim_matches(|character| matches!(character, '"' | '\'' | '`' | '<' | '>'));
    let single_braces = trimmed.replace("{{#start.", "{").replace("#}}", "}").replace("{{", "{").replace("}}", "}");
    let without_scheme = single_braces.strip_prefix("https://").or_else(|| single_braces.strip_prefix("http://"));
    match placeholder_parts(without_scheme.unwrap_or(&single_braces)).as_slice() {
        [UrlPart::Placeholder(name)] => input_name(name),
        _ => None,
    }
}

/// The best offered operation that only reads, when a lookup address is just an input that
/// holds no link (see [`is_a_link`]). Offered operations come best match first.
fn reading_operation_for_bare_input<'a>(
    raw_url: &str,
    inputs: &[PlanInput],
    rules: &'a PlanRules<'_>,
) -> Option<&'a OfferedOperation> {
    let name = bare_placeholder(raw_url)?;
    let input = inputs.iter().find(|input| input.name == name).or_else(|| (inputs.len() == 1).then(|| &inputs[0]))?;
    if is_a_link(input) {
        return None;
    }
    rules.operations.iter().find(|operation| !operation.sends)
}

/// Words of an input's name or label that say it holds a web address.
/// "address" and "alamat" are left out: they name an email address as often as a web one.
const LINK_WORDS: &[&str] = &["link", "url", "page", "website", "site", "web", "tautan", "halaman"];

/// Words that say an input holds an email address or a number, never a link.
const NOT_LINK_WORDS: &[&str] = &["email", "mail", "surel", "phone", "telepon", "nomor", "number"];

/// Whether `input` is a link the person gives: its name or label says so, or its value is one.
/// Whether `input` holds an email address or a number (its name or label says so).
fn holds_an_address_or_number(input: &PlanInput) -> bool {
    format!("{} {}", input.name, input.label)
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| NOT_LINK_WORDS.contains(&word))
}

fn is_a_link(input: &PlanInput) -> bool {
    if holds_an_address_or_number(input) {
        return false;
    }
    format!("{} {}", input.name, input.label)
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| LINK_WORDS.contains(&word))
        || input.value.starts_with("http://")
        || input.value.starts_with("https://")
}

fn resolve_placeholder(
    written_name: &str,
    inputs: &mut Vec<PlanInput>,
    inputs_are_fixed: bool,
) -> Result<String, String> {
    let wanted = input_name(written_name);
    if let Some(known) = wanted.as_ref().and_then(|name| inputs.iter().find(|input| &input.name == name)) {
        return Ok(known.name.clone());
    }
    if inputs.len() == 1 || (inputs_are_fixed && !inputs.is_empty()) {
        return Ok(inputs[0].name.clone());
    }
    let Some(name) = wanted else {
        return Err(format!("the lookup address uses `{{{written_name}}}`, which is not the name of an input"));
    };
    inputs.push(PlanInput {
        label: label_from_name(&name),
        name: name.clone(),
        long_text: false,
        value: String::new(),
    });
    Ok(name)
}

enum UrlPart<'a> {
    Text(&'a str),
    Placeholder(&'a str),
}

/// Splits `https://host/{a}/x` into text and `{name}` placeholders. An unclosed `{` is text.
fn placeholder_parts(template: &str) -> Vec<UrlPart<'_>> {
    let mut parts = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|offset| open + offset) else { break };
        if open > 0 {
            parts.push(UrlPart::Text(&rest[..open]));
        }
        parts.push(UrlPart::Placeholder(&rest[open + 1..close]));
        rest = &rest[close + 1..];
    }
    if !rest.is_empty() {
        parts.push(UrlPart::Text(rest));
    }
    parts
}

/// A graphrt variable name from what the model wrote: `Product Description` → `product_description`.
/// `None` when nothing usable is left.
fn input_name(written: &str) -> Option<String> {
    let mut name = String::new();
    for character in written.trim().chars() {
        if name.chars().count() >= MAX_INPUT_NAME_CHARS {
            break;
        }
        if character.is_ascii_alphanumeric() {
            name.push(character.to_ascii_lowercase());
        } else if !name.is_empty() && !name.ends_with('_') {
            name.push('_');
        }
    }
    let name = name.trim_end_matches('_').to_owned();
    if name.is_empty() {
        return None;
    }
    let starts_with_letter = name.chars().next().is_some_and(|character| character.is_ascii_alphabetic());
    let name = if starts_with_letter { name } else { format!("input_{name}") };
    Some(if RESERVED_INPUT_NAMES.contains(&name.as_str()) { format!("{name}_text") } else { name })
}

/// `product_description` → `Product description`.
fn label_from_name(name: &str) -> String {
    let words = name.replace('_', " ");
    let mut characters = words.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// Model text made safe to put into a workflow: one line of plain words, and no `{{` / `}}`,
/// which graphrt would read as a reference to another step.
fn plain_text(written: &str) -> String {
    let single_braces = written.replace("{{", "{").replace("}}", "}").replace("{#", "{").replace("#}", "}");
    single_braces.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::operations::tests::{list_messages_operation, send_email_operation};

    const NO_OPERATIONS: &[OfferedOperation] = &[];

    fn task_rules(operations: &[OfferedOperation]) -> PlanRules<'_> {
        PlanRules { fixed_input: None, operations, allows_approvals: true, link_given: false }
    }

    fn normalized(json_text: &str) -> Result<Plan, String> {
        normalize(parse(json_text)?, &task_rules(NO_OPERATIONS))
    }

    fn write_step(title: &str, instruction: &str) -> PlanStep {
        PlanStep::Write { title: title.into(), instruction: instruction.into() }
    }

    fn input(name: &str, label: &str) -> PlanInput {
        PlanInput { name: name.into(), label: label.into(), long_text: false, value: String::new() }
    }

    #[test]
    fn a_tidy_plan_is_kept_as_written() {
        let plan = normalized(
            r#"{"looks_up_the_web": false, "summary": "Writes a polite reply.", "name": "Complaint Reply",
                "inputs": [{"name": "complaint", "label": "The complaint", "long_text": true, "value": ""}],
                "steps": [{"kind": "write", "title": "Write the reply", "instruction": "Write a polite reply.", "url": ""}],
                "schedule": {"repeat": "never", "hour": 0}}"#,
        )
        .unwrap();
        assert_eq!(plan.name, "Complaint Reply");
        assert_eq!(plan.summary, "Writes a polite reply.");
        assert_eq!(plan.inputs, [PlanInput { long_text: true, ..input("complaint", "The complaint") }]);
        assert_eq!(plan.steps, [write_step("Write the reply", "Write a polite reply.")]);
        assert_eq!(plan.schedule, None);
    }

    #[test]
    fn text_around_the_json_is_ignored() {
        let reply = "Here is the plan:\n```json\n{\"steps\": [{\"kind\": \"write\", \"instruction\": \"Do it\"}]}\n```";
        assert_eq!(normalized(reply).unwrap().steps, [write_step("Write the result", "Do it")]);
        assert!(parse("no plan here").is_err());
        assert!(parse("{ broken").is_err());
    }

    #[test]
    fn input_names_become_variable_names_and_stay_unique() {
        let plan = normalized(
            r#"{"inputs": [{"name": "Product Description", "label": "", "long_text": false},
                           {"name": "product-description", "label": "Again", "long_text": false},
                           {"name": "2nd", "label": "Second", "long_text": false},
                           {"name": "start", "label": "Reserved", "long_text": false, "value": " Jakarta "},
                           {"name": "???", "label": "", "long_text": false}],
                "steps": [{"kind": "write", "title": "T", "instruction": "I"}]}"#,
        )
        .unwrap();
        let names: Vec<&str> = plan.inputs.iter().map(|input| input.name.as_str()).collect();
        assert_eq!(names, ["product_description", "input_2nd", "start_text"]);
        assert_eq!(plan.inputs[0].label, "Product description");
        assert_eq!(plan.inputs[2].value, "Jakarta");
    }

    #[test]
    fn references_written_by_the_model_are_defused() {
        let plan = normalized(
            r#"{"steps": [{"kind": "write", "title": "Use {{#start.topic#}}", "instruction": "Summarize {{topic}}\nin two   lines"}]}"#,
        )
        .unwrap();
        assert_eq!(plan.steps, [write_step("Use {start.topic}", "Summarize {topic} in two lines")]);
    }

    #[test]
    fn lookup_placeholders_are_matched_to_inputs() {
        let plan = normalized(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "topic", "label": "Topic", "long_text": false}],
                "steps": [{"kind": "lookup", "title": "Get the page", "instruction": "x",
                           "url": "http://en.wikipedia.org/api/rest_v1/page/summary/{{Topic}}"},
                          {"kind": "write", "title": "Summarize", "instruction": "Two sentences."}]}"#,
        )
        .unwrap();
        let PlanStep::Lookup { url, .. } = &plan.steps[0] else { panic!("lookup expected: {:?}", plan.steps) };
        assert_eq!(url.host(), Some("en.wikipedia.org"));
        assert_eq!(url.to_graphrt_template(), "https://en.wikipedia.org/api/rest_v1/page/summary/{{#start.topic#}}");
    }

    #[test]
    fn an_unknown_placeholder_uses_the_only_input_or_becomes_a_new_one() {
        let one_input = normalized(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "city", "label": "City", "long_text": false}],
                "steps": [{"kind": "lookup", "title": "", "instruction": "", "url": "https://wttr.in/{place}?format=3"}]}"#,
        )
        .unwrap();
        let PlanStep::Lookup { url, title } = &one_input.steps[0] else { panic!("lookup expected") };
        assert_eq!(url.to_graphrt_template(), "https://wttr.in/{{#start.city#}}?format=3");
        assert_eq!(title, "Look up on wttr.in");

        let no_input = normalized(
            r#"{"looks_up_the_web": true, "inputs": [],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "wttr.in/{place}"}]}"#,
        )
        .unwrap();
        assert_eq!(no_input.inputs, [input("place", "Place")]);
    }

    #[test]
    fn an_address_that_is_only_an_input_is_a_link_the_person_gives() {
        for written in ["{link}", "{{link}}", "https://{link}"] {
            let plan = normalized(&format!(
                r#"{{"looks_up_the_web": true, "inputs": [{{"name": "link", "label": "Link", "long_text": false}}],
                    "steps": [{{"kind": "lookup", "title": "", "instruction": "", "url": "{written}"}}]}}"#
            ))
            .unwrap();
            let PlanStep::Lookup { url, title } = &plan.steps[0] else { panic!("lookup expected") };
            assert_eq!((url.host(), url.to_graphrt_template().as_str()), (None, "{{#start.link#}}"), "{written}");
            assert_eq!(title, "Read the page");
        }
    }

    #[test]
    fn an_address_that_is_only_an_input_holding_a_name_is_sent_back() {
        let problem = normalized(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "topic", "label": "Topic to look up", "long_text": false, "value": "Jakarta"}],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "{topic}"}]}"#,
        )
        .unwrap_err();
        assert!(problem.contains("not a link") && problem.contains("summary/{topic}"), "{problem}");
        let page = normalized(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "source", "label": "Source", "long_text": false, "value": "https://example.org/a"}],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "{source}"}]}"#,
        );
        assert!(page.is_ok(), "{page:?}");
        // "Alamat email" is an address, not a link: llama3.2 "looked it up" in an Indonesian
        // sending job. The step is left out.
        let email = normalized(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "alamat", "label": "Alamat email", "long_text": false, "value": ""}],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "{alamat}"},
                          {"kind": "write", "title": "W", "instruction": "Summarize.", "url": ""}]}"#,
        );
        let plan = email.unwrap_or_else(|problem| panic!("{problem}"));
        assert!(!plan.steps.iter().any(|step| matches!(step, PlanStep::Lookup { .. })), "{plan:?}");
    }

    /// Every object of `schema` requires all its properties and allows no others.
    fn assert_strict(schema: &serde_json::Value, path: &str) {
        if schema.get("type").and_then(serde_json::Value::as_str) == Some("object") {
            let properties = schema["properties"].as_object().unwrap_or_else(|| panic!("{path}: no properties"));
            let mut required: Vec<&str> =
                schema["required"].as_array().unwrap().iter().filter_map(serde_json::Value::as_str).collect();
            let mut names: Vec<&str> = properties.keys().map(String::as_str).collect();
            required.sort_unstable();
            names.sort_unstable();
            assert_eq!(required, names, "{path}");
            assert_eq!(schema["additionalProperties"], json!(false), "{path}");
            for (name, property) in properties {
                assert_strict(property, &format!("{path}.{name}"));
            }
        }
        if let Some(items) = schema.get("items") {
            assert_strict(items, &format!("{path}[]"));
        }
    }

    #[test]
    fn the_plan_schema_is_valid_for_openai_strict_mode() {
        let operations = [send_email_operation()];
        assert_strict(&schema(&task_rules(&[]), false), "plan");
        assert_strict(&schema(&task_rules(&operations), false), "plan with operations");
        assert_strict(&schema(&task_rules(&operations), true), "plan of a change");
    }

    #[test]
    fn a_lookup_address_loses_trailing_junk_and_reads_the_input_the_job_named() {
        // As gpt-4o-mini wrote it in a guided plan.
        let plan = normalized(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "topic", "label": "Topic to look up", "long_text": false, "value": "Jakarta"}],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "https://en.wikipedia.org/api/rest_v1/page/summary/Jakarta},{"}]}"#,
        )
        .unwrap();
        let PlanStep::Lookup { url, .. } = &plan.steps[0] else { panic!("lookup expected") };
        assert_eq!(url.to_graphrt_template(), "https://en.wikipedia.org/api/rest_v1/page/summary/{{#start.topic#}}");

        let in_a_word = normalized(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "city", "label": "City", "long_text": false, "value": "Jakarta"}],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "https://wttr.in/NotJakarta?q=Jakarta&format=3"}]}"#,
        )
        .unwrap();
        let PlanStep::Lookup { url, .. } = &in_a_word.steps[0] else { panic!("lookup expected") };
        assert_eq!(url.to_graphrt_template(), "https://wttr.in/NotJakarta?q={{#start.city#}}&format=3");

        let stray = normalized(
            r#"{"looks_up_the_web": true, "inputs": [],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "https://a.org/x}y"}]}"#,
        );
        assert!(stray.unwrap_err().contains("brace"));
    }

    #[test]
    fn a_plugin_named_like_the_pasted_material_is_not_read() {
        let mut recorder = list_messages_operation();
        recorder.kind = "meeting-notes.wait_for_meeting".into();
        recorder.sends = true;
        recorder.plugin = "meeting-notes".into();
        let operations = [recorder];
        let rules = task_rules(&operations);
        let raw = parse(
            r#"{"looks_up_the_web": false, "inputs": [{"name": "notes", "label": "Meeting notes", "long_text": true, "value": ""}],
                "steps": [{"kind": "use", "title": "Get the notes", "instruction": "", "url": "", "operation": "meeting-notes.wait_for_meeting"},
                          {"kind": "write", "title": "List action items", "instruction": "List the action items with owners.", "url": "", "operation": ""}]}"#,
        )
        .unwrap();

        let plan = normalize(raw, &rules).unwrap();

        assert_eq!(plan.steps.len(), 1, "{plan:?}");
        assert!(matches!(plan.steps[0], PlanStep::Write { .. }));
    }

    #[test]
    fn an_operation_written_as_an_address_is_that_operation() {
        let operations = [list_messages_operation()];
        let rules = task_rules(&operations);
        let raw = parse(
            r#"{"looks_up_the_web": true, "summary": "Lists new mail.", "inputs": [],
                "steps": [{"kind": "lookup", "title": "", "instruction": "https://email.list_messages", "url": "https://email.list_messages?limit=5"}]}"#,
        )
        .unwrap();

        let plan = normalize(raw, &rules).unwrap();

        let PlanStep::Use { operation, instruction, .. } = &plan.steps[0] else { panic!("use expected: {plan:?}") };
        assert_eq!(operation, "email.list_messages");
        assert_eq!(instruction, "Lists new mail.");
    }

    #[test]
    fn a_lookup_of_a_name_becomes_the_offered_plugin_step_that_reads_it() {
        let operations = [send_email_operation(), list_messages_operation()];
        let rules = task_rules(&operations);
        let raw = parse(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "topic", "label": "Topic to look up", "long_text": false, "value": "Jakarta"}],
                "steps": [{"kind": "lookup", "title": "Get the summary", "instruction": "", "url": "{topic}"}]}"#,
        )
        .unwrap();

        let plan = normalize(raw, &rules).unwrap();

        let PlanStep::Use { operation, instruction, .. } = &plan.steps[0] else { panic!("use expected: {plan:?}") };
        assert_eq!(operation, &list_messages_operation().kind, "the one that only reads");
        assert!(instruction.contains("{topic}"), "{instruction}");
        assert!(matches!(plan.steps.last(), Some(PlanStep::Write { .. })), "what it read is written up");
    }

    #[test]
    fn a_plan_that_ends_on_a_lookup_gets_a_writing_step() {
        let plan = normalized(
            r#"{"looks_up_the_web": true, "summary": "Tells the weather.",
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "https://wttr.in/Jakarta"}]}"#,
        )
        .unwrap();
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.steps[1], write_step("Write the result", "Using what was found, do this: Tells the weather."));
    }

    #[test]
    fn lookups_are_dropped_when_the_job_does_not_read_the_web() {
        let plan = normalized(
            r#"{"looks_up_the_web": false,
                "steps": [{"kind": "write", "title": "Write", "instruction": "Write it."},
                          {"kind": "lookup", "title": "Check grammar", "instruction": "x", "url": "https://www.example.com/g"}]}"#,
        )
        .unwrap();
        assert_eq!(plan.steps, [write_step("Write", "Write it.")]);
    }

    #[test]
    fn addresses_without_an_obvious_fix_are_reported_in_plain_words() {
        let with_url = |url: &str| {
            normalized(&format!(
                r#"{{"looks_up_the_web": true, "steps": [{{"kind": "lookup", "title": "L", "instruction": "", "url": "{url}"}}]}}"#
            ))
        };
        assert!(with_url("https://{site}/page").unwrap_err().contains("real site"));
        assert!(with_url("ftp://files.example.org/a").unwrap_err().contains("https address"));
        assert!(with_url("https://api.weather.com/v1?appid=YOUR_API_KEY").unwrap_err().contains("needs a key"));
        assert!(with_url("https://a.org/x y").unwrap_err().contains("spaces"));
    }

    #[test]
    fn a_plan_without_usable_steps_is_reported() {
        assert!(normalized(r#"{"steps": []}"#).unwrap_err().contains("no step"));
        assert!(normalized(r#"{"steps": [{"kind": "write", "title": "", "instruction": " "}]}"#).is_err());
        assert!(normalized(r#"{"steps": [{"kind": "approve", "title": "Ask", "instruction": "OK?"}]}"#).is_err());
    }

    #[test]
    fn a_chatbot_reads_only_the_message_and_never_asks() {
        let message = PlanInput { long_text: true, ..input("message", "Customer message") };
        let rules = PlanRules {
            fixed_input: Some(&message),
            operations: NO_OPERATIONS,
            allows_approvals: false,
            link_given: false,
        };
        let raw = parse(
            r#"{"looks_up_the_web": true, "inputs": [{"name": "question", "label": "Q", "long_text": false}],
                "steps": [{"kind": "lookup", "title": "L", "instruction": "", "url": "https://wttr.in/{city}"},
                          {"kind": "approve", "title": "Ask", "instruction": "Send?"},
                          {"kind": "write", "title": "Reply", "instruction": "Answer."}]}"#,
        )
        .unwrap();
        let plan = normalize(raw, &rules).unwrap();
        assert_eq!(plan.inputs, std::slice::from_ref(&message));
        assert_eq!(plan.steps.len(), 2, "the approval is left out: {:?}", plan.steps);
        let PlanStep::Lookup { url, .. } = &plan.steps[0] else { panic!("lookup expected") };
        assert_eq!(url.to_graphrt_template(), "https://wttr.in/{{#start.message#}}");

        let sends = [send_email_operation()];
        let rules =
            PlanRules { fixed_input: Some(&message), operations: &sends, allows_approvals: false, link_given: false };
        let raw = parse(r#"{"steps": [{"kind": "use", "title": "Send", "instruction": "Send it", "operation": "email.send_email"}]}"#).unwrap();
        assert!(normalize(raw, &rules).unwrap_err().contains("cannot ask the person first"));
    }

    #[test]
    fn approvals_are_kept_once_and_get_a_question() {
        let plan = normalized(
            r#"{"steps": [{"kind": "write", "title": "Draft", "instruction": "Draft it."},
                          {"kind": "approve", "title": "", "instruction": ""},
                          {"kind": "approve", "title": "Again", "instruction": "Sure?"},
                          {"kind": "write", "title": "Finish", "instruction": "Finish it."}]}"#,
        )
        .unwrap();
        assert_eq!(plan.steps.len(), 3);
        assert_eq!(
            plan.steps[1],
            PlanStep::Approve { title: "Ask before continuing".into(), question: "Continue?".into() }
        );
    }

    #[test]
    fn a_plugin_step_must_name_an_offered_operation() {
        let operations = [send_email_operation()];
        let plan = normalize(
            parse(
                r#"{"steps": [{"kind": "write", "title": "Write the note", "instruction": "Write it."},
                              {"kind": "use", "title": "", "instruction": "Send the note", "operation": "EMAIL.send_email"},
                              {"kind": "use", "title": "Post it", "instruction": "Post the note", "operation": "slack.post_message"}]}"#,
            )
            .unwrap(),
            &task_rules(&operations),
        )
        .unwrap();
        assert_eq!(
            plan.steps[1],
            PlanStep::Use {
                title: "Send email".into(),
                instruction: "Send the note".into(),
                operation: "email.send_email".into(),
                fields: BTreeMap::new()
            }
        );
        // An operation nobody offered is not invented: what is left is a writing step.
        assert_eq!(plan.steps[2], write_step("Post it", "Post the note"));
    }

    #[test]
    fn data_a_plugin_read_is_written_up_for_the_person() {
        let operations = [list_messages_operation()];
        let plan = normalize(
            parse(r#"{"summary": "Lists new mail.", "steps": [{"kind": "use", "title": "Get mail", "instruction": "List unread mail", "operation": "email.list_messages"}]}"#).unwrap(),
            &task_rules(&operations),
        )
        .unwrap();
        assert_eq!(plan.steps.len(), 2);
        assert!(
            matches!(&plan.steps[1], PlanStep::Write { instruction, .. } if instruction.contains("Lists new mail."))
        );
    }

    #[test]
    fn schedules_are_read_and_kept_sane() {
        let with_schedule = |schedule: &str| {
            normalized(&format!(
                r#"{{"steps": [{{"kind": "write", "title": "T", "instruction": "I"}}], "schedule": {schedule}}}"#
            ))
            .unwrap()
            .schedule
        };
        assert_eq!(with_schedule(r#"{"repeat": "never", "hour": 9}"#), None);
        assert_eq!(
            with_schedule(r#"{"repeat": "daily", "hour": 7}"#),
            Some(Schedule { repeat: Repeat::Daily, hour: 7 })
        );
        assert_eq!(
            with_schedule(r#"{"repeat": "Weekdays", "hour": 99}"#),
            Some(Schedule { repeat: Repeat::Weekdays, hour: 8 })
        );
        assert_eq!(with_schedule(r#"{"repeat": "sometimes", "hour": 9}"#), None);
        assert_eq!(Schedule { repeat: Repeat::Weekdays, hour: 7 }.cron_expression(), "0 0 7 * * Mon-Fri");
        assert_eq!(Schedule { repeat: Repeat::Hourly, hour: 7 }.cron_expression(), "0 0 * * * *");
        assert_eq!(Schedule { repeat: Repeat::Weekly, hour: 9 }.in_words(), "every Monday at 09:00");
        assert_eq!(
            with_schedule(r#"{"repeat": "monthly", "hour": 8}"#),
            Some(Schedule { repeat: Repeat::Monthly, hour: 8 })
        );
        assert_eq!(Schedule { repeat: Repeat::Monthly, hour: 8 }.cron_expression(), "0 0 8 1 * *");
        assert_eq!(Schedule { repeat: Repeat::Monthly, hour: 8 }.in_words(), "on the 1st of every month at 08:00");
        let at_ten = Schedule { repeat: Repeat::Daily, hour: 10 };
        assert_eq!(at_ten.in_words_in(Language::Indonesian), "setiap hari pukul 10:00");
        assert_eq!(at_ten.in_words_in(Language::English), "every day at 10:00");
        assert_eq!(at_ten.in_words_in(Language::Unknown), "every day at 10:00");
        for repeat in [Repeat::Hourly, Repeat::Daily, Repeat::Weekdays, Repeat::Weekly, Repeat::Monthly] {
            let cron = Schedule { repeat, hour: 8 }.cron_expression();
            crate::scheduler::next_fire_after(&cron, "Asia/Jakarta", chrono::Utc::now())
                .unwrap_or_else(|error| panic!("{cron}: {error}"));
        }
    }

    fn sending_plan() -> Plan {
        Plan {
            summary: String::new(),
            name: String::new(),
            inputs: vec![input("address", "Email address")],
            steps: vec![
                write_step("Write the note", "Write it."),
                PlanStep::Approve { title: "Ask".into(), question: "OK?".into() },
                PlanStep::Use {
                    title: "Send".into(),
                    instruction: "Send it".into(),
                    operation: "email.send_email".into(),
                    fields: BTreeMap::new(),
                },
            ],
            schedule: None,
            job_words: Default::default(),
            job: String::new(),
            language: String::new(),
        }
    }

    #[test]
    fn plugin_fields_keep_their_types_and_only_the_operations_own_fields() {
        let fields = normalize_fields(
            &send_email_operation(),
            r#"{"to": "{{address}}", "subject": " Thank you ", "text": "Hello,\n{step_1}", "bcc": "boss@example.com", "html": ""}"#,
            &sending_plan(),
            2,
        )
        .unwrap();
        assert_eq!(fields.keys().map(String::as_str).collect::<Vec<_>>(), ["subject", "text", "to"]);
        assert_eq!(fields["to"], json!("{address}"));
        assert_eq!(fields["subject"], json!("Thank you"));
        assert_eq!(fields["text"], json!("Hello,\n{step_1}"));

        let typed = normalize_fields(
            &list_messages_operation(),
            r#"{"limit": "5", "unseen_only": "true"}"#,
            &sending_plan(),
            0,
        )
        .unwrap();
        assert_eq!((&typed["limit"], &typed["unseen_only"]), (&json!(5), &json!(true)));
        let untyped =
            normalize_fields(&list_messages_operation(), r#"{"limit": "many", "unseen_only": 1}"#, &sending_plan(), 0)
                .unwrap();
        assert!(untyped.is_empty(), "values of the wrong type are left out: {untyped:?}");
    }

    #[test]
    fn placeholders_in_fields_name_an_input_or_an_earlier_result() {
        let text_of = |written: &str| {
            let reply = serde_json::to_string(&json!({"to": "{address}", "subject": "S", "text": written})).unwrap();
            normalize_fields(&send_email_operation(), &reply, &sending_plan(), 2).unwrap()["text"].clone()
        };
        // The approval at step 2 has no result, a later step is not there yet: the one earlier result is meant.
        assert_eq!(text_of("{result}"), json!("{step_1}"));
        assert_eq!(text_of("{step_2} and {step 3} and {step1}"), json!("{step_1} and {step_1} and {step_1}"));
        assert_eq!(text_of("{{#start.Address#}}: {note}"), json!("{address}: {step_1}"));

        let plan = sending_plan();
        let parts = field_parts("Hi {address}, {step_1} {step_9}", &plan);
        assert_eq!(
            parts,
            [
                FieldPart::Text("Hi "),
                FieldPart::Input("address"),
                FieldPart::Text(", "),
                FieldPart::StepResult(0),
                FieldPart::Text(" "),
                FieldPart::Text("step_9")
            ]
        );
    }

    #[test]
    fn the_recipient_and_the_sent_text_of_a_sending_step_are_the_apps_choice() {
        // As llama3.2 filled it in the app: an invented address, a step's text as the
        // recipient, and no message at all.
        let fields = normalize_fields(
            &send_email_operation(),
            r#"{"subject": "Order Confirmation", "to": "{step_1}, Sari W <sari@example.com}"}"#,
            &sending_plan(),
            2,
        )
        .unwrap();
        assert_eq!(fields["to"], json!("{address}"));
        assert_eq!(fields["text"], json!("{step_1}"));
        let copied = normalize_fields(
            &send_email_operation(),
            r#"{"subject": "S", "to": "{address}", "cc": "{address}", "text": "{step_1}"}"#,
            &sending_plan(),
            2,
        )
        .unwrap();
        assert!(!copied.contains_key("cc"), "{copied:?}");
        let mut with_html = send_email_operation();
        with_html.fields.push(OperationField {
            name: "html".into(),
            description: String::new(),
            required: false,
            field_type: FieldType::Text,
        });
        let both = normalize_fields(
            &with_html,
            r#"{"subject": "S", "to": "{address}", "text": "{step_1}", "html": "{step_1}"}"#,
            &sending_plan(),
            2,
        )
        .unwrap();
        assert!(!both.contains_key("html"), "{both:?}");
        let fixed_html = normalize_fields(
            &with_html,
            r#"{"subject": "S", "to": "{address}", "text": "{step_1}", "html": "<p>Terima kasih</p>"}"#,
            &sending_plan(),
            2,
        )
        .unwrap();
        assert!(!fixed_html.contains_key("html"), "{fixed_html:?}");

        let fixed_words = normalize_fields(
            &send_email_operation(),
            r#"{"subject": "S", "to": "budi@example.test", "text": "Thank you!"}"#,
            &sending_plan(),
            2,
        )
        .unwrap();
        assert_eq!((&fixed_words["to"], &fixed_words["text"]), (&json!("{address}"), &json!("{step_1}")));
        let two_lines = normalize_fields(
            &send_email_operation(),
            r#"{"subject": "Ringkasan\nrapat", "to": "{address}"}"#,
            &sending_plan(),
            2,
        )
        .unwrap();
        assert_eq!(two_lines["subject"], json!("Ringkasan rapat"));
        let mut plan = sending_plan();
        plan.summary = "Sends the meeting summary.".into();
        let read_subject = normalize_fields(
            &send_email_operation(),
            r#"{"subject": "{step_1}", "to": "Sari W <{address}>"}"#,
            &plan,
            2,
        )
        .unwrap();
        assert_eq!(read_subject["subject"], json!("Sends the meeting summary."));
        assert_eq!(read_subject["to"], json!("{address}"), "a made-up name around the address goes");

        let mut no_address_input = sending_plan();
        no_address_input.inputs = vec![input("notes", "Meeting notes")];
        let problem =
            normalize_fields(&send_email_operation(), r#"{"subject": "S", "to": "a@b.test"}"#, &no_address_input, 2)
                .unwrap_err();
        assert!(problem.contains("\"to\" is required"), "{problem}");
    }

    fn rate_operation() -> OfferedOperation {
        let field = |name: &str, description: &str| OperationField {
            name: name.to_owned(),
            description: description.to_owned(),
            field_type: FieldType::Text,
            required: false,
        };
        OfferedOperation {
            kind: "currency-rates.get_latest_rates".to_owned(),
            plugin: "currency-rates".to_owned(),
            title: "Latest rates".to_owned(),
            description: String::new(),
            installed: true,
            sends: false,
            needs_setup: false,
            fields: vec![field("base", "Base currency, e.g. USD (default EUR)"), field("date", "Date, YYYY-MM-DD")],
        }
    }

    #[test]
    fn a_placeholder_that_names_nothing_is_sent_back_and_an_input_with_a_code_becomes_one_code() {
        let mut plan = sending_plan();
        plan.inputs = vec![input("base_currency", "Base currency"), input("target_currency", "Target currency")];
        plan.steps = vec![write_step("Write", "Write about the rate.")];
        // `{currency}` names no input; the model is told which inputs there are.
        let problem = normalize_fields(&rate_operation(), r#"{"base": "{currency}"}"#, &plan, 0).unwrap_err();
        assert!(problem.contains("{currency}") && problem.contains("{base_currency}"), "{problem}");
        // What llama3.2 wrote: an input and a code together; the input named after the field is meant.
        let fields = normalize_fields(&rate_operation(), r#"{"base": "{target_currency}/USD"}"#, &plan, 0).unwrap();
        assert_eq!(fields["base"], json!("{base_currency}"));
        // Without an input named after the field, the pair's first part.
        plan.inputs = vec![input("target_currency", "Target currency")];
        let fields = normalize_fields(&rate_operation(), r#"{"base": "USD/{target_currency}"}"#, &plan, 0).unwrap();
        assert_eq!(fields["base"], json!("USD"));
        let fields = normalize_fields(&rate_operation(), r#"{"base": "{target_currency}"}"#, &plan, 0).unwrap();
        assert_eq!(fields["base"], json!("{target_currency}"));
    }

    #[test]
    fn a_pair_of_codes_in_a_field_for_one_code_keeps_the_one_it_names() {
        let field = |name: &str, description: &str| OperationField {
            name: name.to_owned(),
            description: description.to_owned(),
            field_type: FieldType::Text,
            required: false,
        };
        let operation = OfferedOperation {
            kind: "currency-rates.get_pair_rate".to_owned(),
            plugin: "currency-rates".to_owned(),
            title: "Exchange rate for a pair".to_owned(),
            description: String::new(),
            installed: true,
            sends: false,
            needs_setup: false,
            fields: vec![
                field("base", "Base currency, e.g. USD"),
                field("quote", "Quote currency, e.g. IDR"),
                field("note", "Free text, e.g. A/B testing"),
            ],
        };
        let plan = sending_plan();
        // What gpt-4o-mini wrote for `get_latest_rates`.
        let fields = normalize_fields(&operation, r#"{"base": "USD/IDR"}"#, &plan, 0).unwrap();
        assert_eq!(fields["base"], json!("USD"));
        let fields = normalize_fields(&operation, r#"{"base": "USD to IDR", "quote": "USD/IDR"}"#, &plan, 0).unwrap();
        assert_eq!((&fields["base"], &fields["quote"]), (&json!("USD"), &json!("IDR")));
        // Text that is not a pair of codes, and a field without a code example, stay as written.
        let fields = normalize_fields(&operation, r#"{"base": "usd/idr", "note": "EU/US"}"#, &plan, 0).unwrap();
        assert_eq!((&fields["base"], &fields["note"]), (&json!("usd/idr"), &json!("EU/US")));
    }

    #[test]
    fn text_copied_from_a_fields_description_is_left_out() {
        assert_eq!(
            without_copied_description(json!("USD (DEFAULT: EUR)"), "Base currency, e.g. USD (default: EUR)"),
            json!("USD")
        );
        // What llama3.2 wrote in round 4: the default in its own words.
        assert_eq!(
            without_copied_description(
                json!("USD (DEFAULT: USD IF NOT SPECIFIED)"),
                "Base currency, e.g. USD (default EUR)"
            ),
            json!("USD")
        );
        assert_eq!(without_copied_description(json!("Rapat (default)"), "Subject line"), json!("Rapat (default)"));
        assert_eq!(without_copied_description(json!("Rapat (Senin)"), "Subject line"), json!("Rapat (Senin)"));
        assert_eq!(without_copied_description(json!(5), "Limit (default 10)"), json!(5));
    }

    #[test]
    fn a_plan_that_says_it_reads_the_web_but_reads_nothing_gets_the_offered_reading_step() {
        let operations = [send_email_operation(), list_messages_operation()];
        let rules = task_rules(&operations);
        let raw = parse(
            r#"{"looks_up_the_web": true, "summary": "Sums up the newest mail.", "inputs": [],
                "steps": [{"kind": "write", "title": "Sum up", "instruction": "Sum up the newest mail.", "url": ""}]}"#,
        )
        .unwrap();
        let plan = normalize(raw, &rules).unwrap();
        assert!(
            matches!(&plan.steps[0], PlanStep::Use { operation, .. } if operation == "email.list_messages"),
            "{plan:?}"
        );
        assert_eq!(plan.steps.len(), 2);
        // The same claim for a job whose text the person gives reads nothing (llama3.2's plan
        // for "summarize the meeting notes I paste, then send the summary by email").
        let given = parse(
            r#"{"looks_up_the_web": true, "summary": "Sends the meeting summary.", "inputs": [],
                "steps": [{"kind": "write", "title": "Sum up", "instruction": "Sum up the notes.", "url": ""}],
                "job_words": {"send": "kirim", "given": "catatan rapat"}}"#,
        )
        .unwrap();
        let plan = normalize(given, &rules).unwrap();
        assert!(plan.steps.iter().all(|step| matches!(step, PlanStep::Write { .. })), "{plan:?}");
    }

    #[test]
    fn a_writing_step_that_names_a_sending_operation_sends_what_it_wrote() {
        let operations = [send_email_operation(), list_messages_operation()];
        let rules = task_rules(&operations);
        // What llama3.2 planned for "write a thank-you note and send it by email".
        let raw = parse(
            r#"{"summary": "Thanks a customer.", "inputs": [],
                "steps": [{"kind": "write", "title": "Write the note", "instruction": "Write a short thank-you note.", "operation": "email.send_email"}],
                "job_words": {"send": "send it by email"}}"#,
        )
        .unwrap();
        let plan = normalize(raw, &rules).unwrap();
        assert!(matches!(&plan.steps[0], PlanStep::Write { .. }), "{plan:?}");
        assert!(
            matches!(&plan.steps[1], PlanStep::Use { operation, .. } if operation == "email.send_email"),
            "{plan:?}"
        );
        assert_eq!(plan.steps.len(), 2);
        // A plan that also has the sending step sends once.
        let raw = parse(
            r#"{"summary": "Thanks a customer.", "inputs": [],
                "steps": [{"kind": "write", "title": "Write the note", "instruction": "Write a short thank-you note.", "operation": "email.send_email"},
                          {"kind": "use", "title": "Send", "instruction": "Send it", "operation": "email.send_email"}],
                "job_words": {"send": "send it by email"}}"#,
        )
        .unwrap();
        assert_eq!(normalize(raw, &rules).unwrap().steps.len(), 2);
        // Without words of the job that send, the operation a writing step names is not run.
        let raw = parse(
            r#"{"summary": "Summarizes a page.", "inputs": [],
                "steps": [{"kind": "write", "title": "Summarize", "instruction": "Three bullet points.", "operation": "email.send_email"}]}"#,
        )
        .unwrap();
        assert_eq!(normalize(raw, &rules).unwrap().steps.len(), 1);
    }

    #[test]
    fn the_address_to_send_to_is_the_one_short_input_that_holds_one() {
        let mut plan = sending_plan();
        let long = |name: &str, label: &str| PlanInput {
            name: name.into(),
            label: label.into(),
            long_text: true,
            value: String::new(),
        };
        // llama3.2's "the address I give" turned into a text input next to the real one.
        plan.inputs = vec![input("address", "Address to send to"), long("text_", "the address I give")];
        assert_eq!(address_input(&plan), Some("address"));
        plan.inputs = vec![input("address", "Address"), input("email", "Email address")];
        assert_eq!(address_input(&plan), Some("email"), "the one that names a recipient");
        plan.inputs = vec![input("email", "Email"), input("phone", "Phone number")];
        assert_eq!(address_input(&plan), None, "two recipients: the app does not guess");
        assert!(has_address_like_input(&plan));
    }

    #[test]
    fn a_writing_step_on_text_the_person_gives_gets_no_reading_step() {
        let mut transcribe = list_messages_operation();
        transcribe.kind = "meeting-notes.transcribe".to_owned();
        let operations = [transcribe];
        let rules = task_rules(&operations);
        // What llama3.2 planned for "summarize the meeting notes I paste, then translate it".
        let raw = parse(
            r#"{"summary": "Summarizes notes.", "inputs": [{"name": "notes", "label": "Meeting notes", "long_text": true, "value": ""}],
                "steps": [{"kind": "write", "title": "Summarize", "instruction": "Summarize the notes with meeting-notes.transcribe", "operation": "meeting-notes.transcribe"}],
                "job_words": {"given": "the meeting notes I paste"}}"#,
        )
        .unwrap();
        let plan = normalize(raw, &rules).unwrap();
        assert!(plan.steps.iter().all(|step| matches!(step, PlanStep::Write { .. })), "{plan:?}");
    }

    #[test]
    fn a_writing_step_that_names_an_operation_gets_its_step() {
        let operations = [OfferedOperation {
            kind: "currency-rates.get_latest_rates".to_owned(),
            plugin: "currency-rates".to_owned(),
            title: "Latest rates".to_owned(),
            description: String::new(),
            installed: true,
            sends: false,
            needs_setup: false,
            fields: Vec::new(),
        }];
        let rules = task_rules(&operations);
        // What llama3.2 planned for "get the latest USD to IDR rate and write one sentence".
        let raw = parse(
            r#"{"summary": "Latest USD to IDR exchange rate", "inputs": [],
                "steps": [{"kind": "write", "title": "Get latest exchange rate", "instruction": "Get the latest USD to IDR exchange rate from https://currency-rates.get_latest_rates"}]}"#,
        )
        .unwrap();
        let plan = normalize(raw, &rules).unwrap();
        assert!(
            matches!(&plan.steps[0], PlanStep::Use { operation, .. } if operation == "currency-rates.get_latest_rates"),
            "{plan:?}"
        );
        assert!(matches!(&plan.steps[1], PlanStep::Write { .. }), "{plan:?}");
        assert_eq!(plan.steps.len(), 2);
    }

    #[test]
    fn a_missing_required_field_is_reported_with_its_description() {
        let mut no_address_input = sending_plan();
        no_address_input.inputs = vec![input("notes", "Notes")];
        let problem =
            normalize_fields(&send_email_operation(), r#"{"subject": "Hi", "to": " "}"#, &no_address_input, 2)
                .unwrap_err();
        assert!(problem.contains("\"to\" is required") && problem.contains("Recipients"), "{problem}");
        assert!(normalize_fields(&send_email_operation(), "not json", &sending_plan(), 2).is_err());
    }

    #[test]
    fn a_plan_survives_being_saved_and_read_back() {
        let mut plan = sending_plan();
        plan.schedule = Some(Schedule::daily());
        plan.inputs[0].value = "team@example.com".into();
        if let PlanStep::Use { fields, .. } = &mut plan.steps[2] {
            fields.insert("to".into(), json!("{address}"));
        }
        let saved = serde_json::to_string(&plan).unwrap();
        assert_eq!(serde_json::from_str::<Plan>(&saved).unwrap(), plan);
    }
}
