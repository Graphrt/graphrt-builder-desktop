//! The check of a new agent against what the person asked for, after its draft is valid (item 370, stage 1).
//!
//! The draft checks of the builder are about the document: it compiles, its SQL runs, its steps read what the files
//! hold. None of them reads what the agent makes, so a result that misses what was asked (a market without its
//! paragraph, the Summary slide left at last month, "USD 0") passed them. This adds one fixed stage after the draft:
//!
//! 1. [`checklist`]: a cheap model turns the request (and its brief) into a few items that can be checked; the app
//!    adds its own (with example files, the agent must run on them).
//! 2. [`run`]: with example files, the agent runs on them once with its model steps on the cheap model and nothing
//!    sent; without them there is no result, and the agent's steps are what is checked.
//! 3. [`program`] checks what the app can decide itself; the [`judge`] (the cheap model) reads the rest from the text
//!    results with personal data masked ([`evidence`]); the cells of the person's files never go to a model.
//! 4. [`rounds`]: failed required items go back to the builder as one change, within `max_repairs` and the build's
//!    limit ([`super::build_spend`]), asking the person before passing the amount that asks.
//!
//! The person reads the outcome in the chat: each item with a mark, and what the build cost against its limit. Models,
//! limits, checks and words are in `brief_check.yaml`.

pub(crate) mod after_change;
pub(crate) mod checklist;
pub(crate) mod config;
pub(crate) mod evidence;
#[cfg(test)]
mod item374_tests;
pub(crate) mod judge;
pub(crate) mod money_scale;
pub(crate) mod program;
pub(crate) mod recorded_runs;
pub(crate) mod rounds;
pub(crate) mod run;
pub(crate) mod scope;
pub(crate) mod sent;
#[cfg(test)]
mod tests;
pub(crate) mod tools;
pub(crate) mod waiting;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use graphrt_llm::{ChatModel, ChatRequest, Message};

use super::build_spend::{self, Allowance, Meter};
use super::file_structure::ExampleFileInfo;
use super::language::{self, Language};
use super::{BuildProgress, BuildStage, ProgressSink};
use crate::credentials::CredentialStore;
use crate::error::AppResult;
use crate::storage::Database;
use checklist::{Check, Checklist, Item};
use config::BriefCheckConfig;
use program::{Known, RunEnd, Verdict};
use rounds::{Checked, FixOutcome, Fixed, Outcome, Stop};
use tools::{Tool, ToolLog};

/// The end of the check, for the screen and the tests.
#[derive(Debug, Clone, PartialEq)]
pub struct BriefCheckResult {
    /// Every required item passed.
    pub passed: bool,
    /// The agent runs to the end on the example files, or was not tried; `false` when it still stops with a run error after
    /// the fixes and is marked not ready ([`super::readiness`]).
    pub ready: bool,
    /// What the chat says, in the person's language.
    pub summary: String,
    /// The tools used, in order ([`tools::Tool::name`]).
    pub tools: Vec<&'static str>,
}

/// What the check needs from the app besides the model and the agent's own run.
pub(crate) struct Setup<'a> {
    pub db: &'a Database,
    pub agent_id: &'a str,
    pub config: &'a BriefCheckConfig,
    /// The cheap model (the checklist and the judge).
    pub cheap: Arc<dyn ChatModel>,
    pub meter: Arc<Meter>,
    pub on_progress: ProgressSink<'a>,
    /// The example files the agent was built from (their structure, read by the app's checks); empty without them.
    pub files: &'a [ExampleFileInfo],
    /// The structure note of the example files, for the checklist model.
    pub structure_note: Option<&'a str>,
    pub with_example_files: bool,
    /// Where the example files are, for the maps the app's checks read on this computer (which brand each campaign
    /// is of); never sent to a model.
    pub example_paths: &'a [String],
}

/// The columns of the app's one-scope item (`app_items`): the item columns and the scope columns.
fn one_scope_columns(config: &BriefCheckConfig) -> Option<(&[String], &[String])> {
    config.app_items.iter().find_map(|item| match &item.check {
        Check::OneScope { items, scope } => Some((items.as_slice(), scope.as_slice())),
        _ => None,
    })
}

fn progress(on_progress: ProgressSink<'_>, stage: BuildStage, message: &str) {
    on_progress(BuildProgress { stage, message: message.to_owned(), draft: None, credit: None, asks_first: None });
}

fn words(language: Language, indonesian: &str, english: &str) -> String {
    if language == Language::Indonesian { indonesian } else { english }.to_owned()
}

/// One answer of the cheap model, `None` when the call failed (the check goes on without it).
async fn ask_cheap(
    model: &Arc<dyn ChatModel>,
    name: &str,
    max_tokens: u32,
    system: &str,
    user: String,
) -> Option<String> {
    let request = ChatRequest::new(name.to_owned(), vec![Message::system(system), Message::user(user)])
        .with_max_tokens(max_tokens);
    let answer = match model.chat(request).await {
        Ok(stream) => graphrt_llm::collect(stream, |_| {}).await,
        Err(error) => Err(error),
    };
    match answer {
        Ok(response) => Some(response.text),
        Err(error) => {
            log::warn!("the check against the request could not ask {name}: {error}");
            None
        }
    }
}

/// The checklist of the agent: the cheap model's items and the app's own.
async fn make_checklist(
    setup: &Setup<'_>,
    request: &str,
    flow_yaml: &str,
    brief_lines: &[String],
    language: Language,
    money_labelled: bool,
) -> Option<Checklist> {
    let config = setup.config;
    let reply = ask_cheap(
        &setup.cheap,
        &config.checklist_model,
        config.max_reply_tokens,
        &checklist::system_prompt(config),
        checklist::user_message(request, brief_lines, setup.structure_note),
    )
    .await?;
    let made = checklist::parse(&reply, config.max_items)
        .and_then(|made| checklist::without_dropped(made, &config.checklist_drop_patterns));
    if made.is_none() {
        log::warn!("the checklist model gave no item: {}", evidence::cut(&reply, 300));
    }
    let has_deck = setup.files.iter().any(|file| file.deck_facts.is_some());
    let fits = |when: config::AppWhen| match when {
        config::AppWhen::ExampleFiles => setup.with_example_files,
        config::AppWhen::Deck => setup.with_example_files && has_deck,
        config::AppWhen::MoneyLabels => setup.with_example_files && money_labelled,
        config::AppWhen::SingleScope => {
            setup.with_example_files
                && one_scope_columns(config)
                    .is_some_and(|(_, scopes)| scope::covers_one_scope(flow_yaml, request, setup.files, scopes))
        }
    };
    Some(made?.with_app_items(&config.app_items, fits, language == Language::Indonesian))
}

/// The judge's verdicts on `items`, from `evidence` (empty when there is nothing to judge or the call failed).
async fn judged(setup: &Setup<'_>, items: &[&Item], title: &str, evidence: &str) -> Vec<Verdict> {
    if items.is_empty() {
        return Vec::new();
    }
    let config = setup.config;
    let Some(reply) = ask_cheap(
        &setup.cheap,
        &config.judge_model,
        config.max_reply_tokens,
        &config.judge_prompt,
        judge::user_message(items, title, evidence),
    )
    .await
    else {
        return Vec::new();
    };
    judge::parse(&reply, items)
}

/// The verdicts of the agent as its document is now, without a run: the judge reads the steps.
async fn check_document(setup: &Setup<'_>, checklist: &Checklist) -> Checked {
    let flow_yaml = match setup.db.get_agent(setup.agent_id) {
        Ok(agent) => agent.flow_yaml,
        Err(error) => {
            return Checked { not_checked: Some(error.to_string()), ..Checked::default() };
        }
    };
    let document_only = checklist.for_document_only();
    let items: Vec<&Item> = document_only.items.iter().collect();
    let steps = evidence::cut(&flow_yaml, setup.config.evidence_chars);
    let verdicts = judged(setup, &items, "The agent's steps (workflow document)", &steps).await;
    let (verdicts, waiting) = waiting::hold(verdicts, &waiting::pending_slides(&flow_yaml, setup.files));
    let (verdicts, known) = held_after_a_change(setup, verdicts);
    Checked { verdicts, not_checked: None, version: 0, waiting, known }
}

/// After a chat change, the failures sent to the builder before and not fixed since are held: not sent again
/// ([`sent`]). The check of a build sends every failure.
fn held_after_a_change(setup: &Setup<'_>, verdicts: Vec<Verdict>) -> (Vec<Verdict>, Vec<Verdict>) {
    if after_change::running() {
        sent::hold_known(setup.db, setup.agent_id, verdicts)
    } else {
        (verdicts, Vec::new())
    }
}

/// The verdicts of what a run made: the app's checks first, the judge for the rest.
async fn check_run(
    setup: &Setup<'_>,
    checklist: &Checklist,
    outcome: &run::RunOutcome,
    item_scopes: &std::collections::HashMap<String, String>,
    money_ceilings: &std::collections::HashMap<String, f64>,
) -> Vec<Verdict> {
    let known = Known { files: setup.files, item_scopes, money_ceilings };
    let mut verdicts = Vec::new();
    let mut for_judge: Vec<&Item> = Vec::new();
    for item in &checklist.items {
        match program::check(item, &outcome.end, &outcome.evidence, &known, setup.config) {
            Some(verdict) => verdicts.push(verdict),
            // An item the app cannot decide after a failed run cannot be judged either: nothing was made. The same
            // after a run that made nothing (item 374's round 3 asked the judge six times about no evidence).
            None if matches!(outcome.end, RunEnd::Failed { .. }) || outcome.evidence.made_nothing() => {}
            None => for_judge.push(item),
        }
    }
    let evidence = outcome.evidence.for_judge(setup.config.evidence_chars);
    verdicts.extend(judged(setup, &for_judge, "What the agent made (personal data masked)", &evidence).await);
    verdicts
}

/// The gate before a round of fixing: within the build's limit, and the person's yes above the amount that asks.
async fn may_spend(setup: &Setup<'_>, estimate_idr: f64, language: Language) -> Option<Stop> {
    match setup.meter.allows(estimate_idr) {
        Allowance::Go => None,
        Allowance::Stop => Some(Stop::OutOfBudget),
        Allowance::Ask { upto_idr } => {
            let wait = Duration::from_secs(setup.config.ask_wait_seconds.max(1));
            let question = words(
                language,
                "Menunggu persetujuan Anda untuk biaya tambahan",
                "Waiting for your answer about the extra cost",
            );
            let yes =
                setup.meter.ask(upto_idr, wait, || progress(setup.on_progress, BuildStage::Checking, &question)).await;
            (!yes).then_some(Stop::Declined)
        }
    }
}

/// Runs the check of the agent `setup.agent_id`: `run` runs a document on the example files, `fix` asks the builder for
/// a change (and gives the version before it).
pub(crate) async fn check_agent<Run, RunFuture, Fix, FixFuture>(
    setup: &Setup<'_>,
    run: Run,
    mut fix: Fix,
) -> AppResult<Option<BriefCheckResult>>
where
    Run: Fn(String) -> RunFuture,
    RunFuture: Future<Output = run::RunOutcome>,
    Fix: FnMut(String) -> FixFuture,
    FixFuture: Future<Output = FixOutcome>,
{
    let agent = setup.db.get_agent(setup.agent_id)?;
    let tool_log = ToolLog::default();
    let language = language::detect(&agent.description);
    progress(
        setup.on_progress,
        BuildStage::Checking,
        &words(language, "Membuat daftar cek dari permintaan Anda", "Making a checklist from your request"),
    );
    let brief = super::brief::load(setup.db, setup.agent_id, &agent.description, None)?;
    let brief_lines: Vec<String> = brief.items.iter().map(|item| format!("{}: {}", item.key, item.text)).collect();
    // What the example files hold in each currency, for the amounts written in it (read once, on this computer).
    let money_ceilings = money_scale::ceilings(setup.example_paths, &setup.config.money_currencies);
    // After a chat change the checklist of the build is the list again (the request is the same): no new checklist.
    let kept = after_change::running()
        .then(|| setup.db.get_agent_setting(setup.agent_id, checklist::SETTING_KEY).ok().flatten())
        .flatten()
        .and_then(|value| serde_json::from_value::<Checklist>(value).ok());
    let made = match kept {
        Some(kept) => Some(kept),
        None => {
            make_checklist(
                setup,
                &agent.description,
                &agent.flow_yaml,
                &brief_lines,
                language,
                !money_ceilings.is_empty(),
            )
            .await
        }
    };
    let Some(checklist) = made else {
        return Ok(None);
    };
    if let Err(error) =
        setup.db.set_agent_setting(setup.agent_id, checklist::SETTING_KEY, &serde_json::to_value(&checklist)?)
    {
        log::warn!("could not keep the checklist of agent {}: {error}", setup.agent_id);
    }
    // What the person asked in the chat and the app could not build is checked too, and not kept in the checklist: it
    // goes when the agent does it.
    let unbuilt_requests = super::unbuilt::kept(setup.db, setup.agent_id);
    let checklist = checklist.with_items(super::unbuilt::items(&unbuilt_requests));

    let run_note: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    // The cheap model could not answer a step, and the run was tried again with the agent's own model.
    let model_note: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    // What the last run made, for the builder when it fixes (`read_output`).
    let last_output: std::sync::Mutex<Option<evidence::Evidence>> = std::sync::Mutex::new(None);
    let check_message =
        words(language, "Mencoba agent dan mengecek hasilnya", "Trying the agent and checking its result");
    // Which brand each campaign of the example files is of, read once on this computer.
    let item_scopes = one_scope_columns(setup.config)
        .map(|(items, scopes)| {
            scope::with_scope_names(scope::item_scopes(setup.example_paths, items, scopes), setup.files, scopes)
        })
        .unwrap_or_default();
    let item_scopes_ref = &item_scopes;
    let money_ceilings_ref = &money_ceilings;
    let (run, run_note_ref, checklist_ref, check_message, tool_log_ref, last_output_ref, model_note_ref) =
        (&run, &run_note, &checklist, &check_message, &tool_log, &last_output, &model_note);
    let check = move || {
        progress(setup.on_progress, BuildStage::Checking, check_message);
        async move {
            let (flow_yaml, version) = match setup.db.get_agent(setup.agent_id) {
                Ok(agent) => (agent.flow_yaml, agent.current_version),
                Err(error) => {
                    return Checked { not_checked: Some(error.to_string()), ..Checked::default() };
                }
            };
            if !setup.with_example_files {
                tool_log_ref.used(&[Tool::CheckBrief]);
                return Checked { version, ..check_document(setup, checklist_ref).await };
            }
            tool_log_ref.used(&tools::CHECK_ROUND);
            // The slides the app asks the person about in this version: what fails on them waits for the answer.
            let pending = waiting::pending_slides(&flow_yaml, setup.files);
            let outcome = run(flow_yaml).await;
            for tokens in &outcome.tokens {
                setup.meter.add(&setup.config.run_model, *tokens);
            }
            // The run tried again with the agent's own model is priced as the router's standard tier.
            for tokens in &outcome.agent_model_tokens {
                setup.meter.add("standard", *tokens);
            }
            if let (Some(note), None) = (&outcome.cheap_model_note, &outcome.not_run) {
                if let Ok(mut kept) = model_note_ref.lock() {
                    *kept = Some(note.clone());
                }
            }
            if let Some(reason) = &outcome.not_run {
                // The agent cannot run here (a plugin or a key is missing): its steps are checked instead.
                log::info!("the check against the request could not run agent {}: {reason}", setup.agent_id);
                if let Ok(mut note) = run_note_ref.lock() {
                    *note = Some(reason.clone());
                }
                return Checked { version, ..check_document(setup, checklist_ref).await };
            }
            let verdicts = check_run(setup, checklist_ref, &outcome, item_scopes_ref, money_ceilings_ref).await;
            let (verdicts, waiting) = waiting::hold(verdicts, &pending);
            let (verdicts, known) = held_after_a_change(setup, verdicts);
            if let Ok(mut output) = last_output_ref.lock() {
                *output = Some(outcome.evidence);
            }
            Checked { verdicts, not_checked: None, version, waiting, known }
        }
    };
    // A round (a fix and the check after it) is estimated at what the last one cost; before one was measured, at the
    // estimate of the config.
    let mut since_last_gate: Option<f64> = None;
    let mut last_round_idr: Option<f64> = None;
    let gate = || {
        let spent = setup.meter.spent_idr();
        if let Some(started) = since_last_gate {
            last_round_idr = Some((spent - started).max(0.0));
        }
        since_last_gate = Some(spent);
        let estimate = last_round_idr.unwrap_or(setup.config.round_estimate(setup.with_example_files) as f64);
        may_spend(setup, estimate, language)
    };
    let fix_message = words(language, "Memperbaiki agar sesuai permintaan", "Fixing what the request still lacks");
    let fixing = |verdicts: Vec<Verdict>| {
        progress(setup.on_progress, BuildStage::Repairing, &fix_message);
        tool_log.used(&tools::FIX_ROUND);
        let output = last_output
            .lock()
            .ok()
            .and_then(|output| tools::read_output(output.as_ref(), setup.config.read_output_chars));
        let request = tools::fix_request(&setup.config.fix_request, &checklist.items, &verdicts, output.as_deref());
        let tool_log = &tool_log;
        let asked = fix(request);
        async move {
            let outcome = asked.await;
            if outcome == FixOutcome::Asked {
                tool_log.used(&[Tool::AskUser]);
            }
            outcome
        }
    };
    // After a chat change, the agent's build mode may allow fewer fixes (`build_modes.yaml`).
    let max_repairs = after_change::max_rounds().unwrap_or(setup.config.max_repairs);
    let outcome = rounds::run(&checklist.items, max_repairs, check, gate, fixing).await;
    if let Some(version) = outcome.restore {
        setup.db.restore_agent_version(setup.agent_id, version)?;
    }
    sent::record(setup.db, setup.agent_id, &outcome.verdicts);
    for verdict in outcome.verdicts.iter().filter(|verdict| verdict.pass) {
        if let Some(request) = super::unbuilt::request_of(&verdict.id, &unbuilt_requests) {
            super::unbuilt::forget(setup.db, setup.agent_id, request);
        }
    }
    let run_note = run_note.lock().ok().and_then(|note| note.clone());
    let model_note = model_note.lock().ok().and_then(|note| note.clone());
    let summary =
        closing_words(&checklist, &outcome, run_note.as_deref(), model_note.as_deref(), &setup.meter, language);
    let latest = setup.db.get_agent(setup.agent_id)?;
    // An agent that still stops with a run error after the fixes is not ready: said first in the chat, and kept with the
    // agent for the lists that show what needs the person (item 378's rerun 8: "0 of 13 items met" was a chat line only).
    // The rounds are over (the fixes were tried, or could not go on) and the run still stops: not ready. An answer the
    // builder waits for from the person is not the end of the rounds.
    let run_error = rounds::run_error(&checklist.items, &outcome.verdicts);
    let not_ready = run_error.filter(|_| !matches!(outcome.stop, Stop::NeedsAnswer | Stop::NotChecked(_)));
    // A row of the settings table that a step cannot do without is empty (the request gave no recipient): the run of the
    // check only previews the send, so it passes, and the agent still stops on its first real run.
    let empty_settings = not_ready.is_none().then(|| super::readiness::unfinished(setup.db, &latest)).flatten();
    let ready = not_ready.is_none() && empty_settings.is_none();
    let summary = match not_ready {
        Some(reason) => {
            if let Err(error) = super::readiness::mark(setup.db, setup.agent_id, latest.current_version, reason) {
                log::warn!("could not mark agent {} not ready: {error}", setup.agent_id);
            }
            format!("{}\n{summary}", not_ready_words(reason, language))
        }
        None => {
            let summary = match &empty_settings {
                Some(gap) => format!("{}\n{summary}", gap.reason),
                None => summary,
            };
            // The agent ran to the end on the example files: an earlier mark of this agent ends.
            if setup.with_example_files && run_note.is_none() && outcome.checks > 0 && run_error.is_none() {
                if let Err(error) = super::readiness::clear(setup.db, setup.agent_id) {
                    log::warn!("could not take the not-ready mark off agent {}: {error}", setup.agent_id);
                }
            }
            summary
        }
    };
    super::history::record_note(setup.db, &latest, &summary);
    progress(setup.on_progress, BuildStage::Done, &first_line(&summary));
    let passed = outcome.stop == Stop::Passed && outcome.waiting.is_empty() && outcome.known.is_empty();
    Ok(Some(BriefCheckResult { passed, ready, summary, tools: tool_log.names() }))
}

/// The line at the top of the summary of an agent that does not run to the end.
fn not_ready_words(reason: &str, language: Language) -> String {
    if language == Language::Indonesian {
        format!(
            "Belum siap dijalankan: setelah perbaikan, agent masih berhenti saat dicoba dengan file contoh ({reason}). \
             Agent ini tersimpan, tetapi perlu diperbaiki sebelum dipakai; ia muncul di daftar \"Perlu perhatian\"."
        )
    } else {
        format!(
            "Not ready to run: after the fixes the agent still stops when tried on your example files ({reason}). \
             The agent is saved, but it needs fixing before it is used; it shows in your \"Needs you\" list."
        )
    }
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}

/// "Rp 38.200".
pub(crate) fn rupiah(amount: f64) -> String {
    let whole = amount.max(0.0).round() as u64;
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("Rp {grouped}")
}

/// `waits for your answer about slides 4, 7`.
fn waiting_words(slides: &[usize], indonesian: bool) -> String {
    let numbers = slides.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
    if indonesian {
        format!("slide {numbers} menunggu jawaban Anda")
    } else {
        format!("slides {numbers} wait for your answer")
    }
}

/// What the chat says after the check, in the person's language.
fn closing_words(
    checklist: &Checklist,
    outcome: &Outcome,
    run_note: Option<&str>,
    model_note: Option<&str>,
    meter: &Meter,
    language: Language,
) -> String {
    let id = language == Language::Indonesian;
    let judged: Vec<(&Item, Option<&Verdict>)> = checklist
        .items
        .iter()
        .map(|item| (item, outcome.verdicts.iter().find(|verdict| verdict.id == item.id)))
        .filter(|(item, verdict)| verdict.is_some() || item.check != Check::RunOk)
        .collect();
    let passed = judged.iter().filter(|(_, verdict)| verdict.is_some_and(|verdict| verdict.pass)).count();
    let mut lines = vec![if id {
        format!("Cek terhadap permintaan Anda: {passed} dari {} butir terpenuhi.", judged.len())
    } else {
        format!("Check against your request: {passed} of {} items met.", judged.len())
    }];
    for (item, verdict) in &judged {
        if let (None, Some(known)) = (verdict, outcome.known.iter().find(|known| known.id == item.id)) {
            lines.push(if id {
                format!(
                    "✗ {} ({}; sudah dikirim ke builder sebelumnya, tidak dikirim lagi)",
                    item.text,
                    known.reason.trim()
                )
            } else {
                format!("✗ {} ({}; sent to the builder before, not sent again)", item.text, known.reason.trim())
            });
            continue;
        }
        let waits = outcome.waiting.iter().find(|waiting| waiting.id == item.id);
        lines.push(match (verdict, waits) {
            (None, Some(waits)) => format!("… {} ({})", item.text, waiting_words(&waits.slides, id)),
            (Some(verdict), Some(waits)) if !verdict.pass => {
                format!("✗ {} ({}; {})", item.text, verdict.reason.trim(), waiting_words(&waits.slides, id))
            }
            (verdict, _) => match verdict {
                Some(verdict) if verdict.pass => format!("✓ {}", item.text),
                Some(verdict) if verdict.reason.trim().is_empty() => format!("✗ {}", item.text),
                Some(verdict) => format!("✗ {} ({})", item.text, verdict.reason.trim()),
                None if id => format!("? {} (belum bisa dicek)", item.text),
                None => format!("? {} (could not be checked)", item.text),
            },
        });
    }
    if !outcome.waiting.is_empty() {
        lines.push(if id {
            "Butir bertanda … menunggu jawaban Anda atas pertanyaan di chat: slide itu diisi setelah Anda menjawab."
                .to_owned()
        } else {
            "The items marked … wait for your answer to the question in the chat: those slides are filled once you answer."
                .to_owned()
        });
    }
    if let Some(note) = run_note {
        lines.push(if id {
            format!("Agent belum bisa dicoba dengan file contoh ({note}), jadi yang dicek adalah langkah-langkahnya.")
        } else {
            format!("The agent could not be tried on the example files ({note}), so its steps were checked instead.")
        });
    }
    if let Some(note) = model_note {
        lines.push(if id {
            format!("Model murah tidak bisa menjawab satu langkah ({note}), jadi percobaannya diulang dengan model agen sendiri.")
        } else {
            format!("The cheap model could not answer a step ({note}), so the agent was tried again with its own model.")
        });
    }
    let fixes = outcome.fixes.len();
    let stop = match (&outcome.stop, id) {
        (Stop::Passed, _) | (Stop::NotChecked(_), _) => None,
        (Stop::NoProgress, true) => {
            Some("Perbaikan terakhir tidak mengubah butir yang gagal, jadi saya berhenti di sini.".to_owned())
        }
        (Stop::NoProgress, false) => Some("The last fix left the same items failing, so I stopped here.".to_owned()),
        (Stop::Worse, true) => {
            Some("Perbaikan terakhir membuat hasil lebih buruk, jadi saya kembali ke versi sebelumnya.".to_owned())
        }
        (Stop::Worse, false) => {
            Some("The last fix made the result worse, so I went back to the version before it.".to_owned())
        }
        (Stop::OutOfRepairs, true) => {
            Some(format!("Saya sudah mencoba {fixes} perbaikan; sisanya bisa Anda minta di chat."))
        }
        (Stop::OutOfRepairs, false) => Some(format!("I tried {fixes} fix(es); ask for the rest in the chat.")),
        (Stop::OutOfBudget, true) => {
            Some("Saya berhenti karena perbaikan berikutnya akan melewati batas biaya build.".to_owned())
        }
        (Stop::OutOfBudget, false) => {
            Some("I stopped because another fix would pass the build's cost limit.".to_owned())
        }
        (Stop::Declined, true) => Some("Saya berhenti karena biaya tambahan tidak disetujui.".to_owned()),
        (Stop::Declined, false) => Some("I stopped because the extra cost was not approved.".to_owned()),
        (Stop::NoChange, true) if meter.limit_reached() => {
            Some("Saya berhenti karena perbaikan berikutnya akan melewati batas biaya build.".to_owned())
        }
        (Stop::NoChange, false) if meter.limit_reached() => {
            Some("I stopped because another fix would pass the build's cost limit.".to_owned())
        }
        (Stop::NoChange, true) => Some("Saya belum menemukan perubahan untuk butir yang gagal.".to_owned()),
        (Stop::NoChange, false) => Some("I could not find a change for the items that failed.".to_owned()),
        (Stop::NeedsAnswer, true) => {
            Some("Saya perlu jawaban Anda atas pertanyaan di chat sebelum memperbaiki sisanya.".to_owned())
        }
        (Stop::NeedsAnswer, false) => {
            Some("I need your answer to the question in the chat before I fix the rest.".to_owned())
        }
    };
    // A build mode that limits the fixes after a chat change (owner decision, item 374): what is left is the
    // person's, told item by item above; a check that may not fix says so instead of "I tried 0 fix(es)".
    let limited = after_change::max_rounds().is_some() && outcome.stop != Stop::Passed;
    if !(limited && outcome.stop == Stop::OutOfRepairs) {
        lines.extend(stop);
    }
    if limited {
        let left = outcome.verdicts.iter().filter(|verdict| !verdict.pass).count() + outcome.known.len();
        if left > 0 && after_change::max_rounds() == Some(0) {
            lines.push(if id {
                "Saya hanya memeriksa hasil perubahan ini dan tidak memperbaikinya sendiri. Yang belum benar ada di \
                 daftar bertanda ✗ di atas, satu per butir. Tulis di chat mana yang perlu saya perbaiki."
                    .to_owned()
            } else {
                "I only checked the result of this change and fixed nothing myself. What is not right is marked ✗ \
                 above, one item each. Tell me in the chat which of them to fix."
                    .to_owned()
            });
        } else if left > 0 {
            lines.push(if id {
                "Saya hanya mencoba satu kali memperbaiki hasil perubahan ini. Yang masih belum benar ada di daftar \
                 bertanda ✗ di atas, dan untuk itu tidak ada lagi yang saya ubah. Tulis di chat mana yang perlu saya \
                 perbaiki."
                    .to_owned()
            } else {
                "I tried to fix the result of this change once. What is still not right is marked ✗ above, and I \
                 changed nothing more for it. Tell me in the chat which of them to fix."
                    .to_owned()
            });
        }
    }
    let spent = rupiah(meter.spent_idr());
    let limit = rupiah(meter.limit_idr() as f64);
    // The check after a chat change has its own limit: it is not the build's cost (item 374's round 3).
    lines.push(match (id, after_change::running()) {
        (true, true) => format!("Biaya pengecekan perubahan ini: sekitar {spent} (batas {limit})."),
        (true, false) => format!("Biaya build: sekitar {spent} (batas {limit})."),
        (false, true) => format!("Cost of checking this change: about {spent} (limit {limit})."),
        (false, false) => format!("Build cost: about {spent} (limit {limit})."),
    });
    lines.join("\n")
}

/// Checks a new agent against the request, after its build ([`super::build_agent`]). Does nothing (`None`) for a
/// builder whose provider `brief_check.yaml` does not name, or when the cheap model is not there. Spends on the meter
/// of the build when it runs inside one, otherwise on a meter of its own with the same limits.
///
/// # Errors
/// Storage errors; a check that ends with failed items is a result, not an error.
pub async fn check_new_agent(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    example_files: &[String],
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
) -> AppResult<Option<BriefCheckResult>> {
    let config = config::config();
    let choice = crate::credentials::working_default_model(credentials, db, crate::model_lifecycle::today())?;
    let provider = choice.provider.registry_name();
    if !config.providers.iter().any(|name| name == provider) {
        return Ok(None);
    }
    let registry = crate::credentials::build_model_registry(credentials, db)?;
    let Ok(client) = registry.get(provider) else {
        log::info!("the check against the request has no {provider} model");
        return Ok(None);
    };
    let client = crate::model_rules::AppRequestModel::around(provider, client);
    // An agent that waits for the answer to the builder's question has no steps to check yet.
    if super::ask_first::is_waiting(db, agent_id) {
        return Ok(None);
    }
    let with_example_files = !example_files.is_empty();
    let meter = build_spend::current().unwrap_or_else(|| Meter::for_build(with_example_files));
    // A build that stopped at its cost limit kept its last draft unchecked: the check would spend past the limit.
    if meter.limit_reached() {
        return Ok(None);
    }
    let saved = super::saved_files::load(db, agent_id)?;
    let files = saved.as_ref().map(|saved| saved.files.clone()).unwrap_or_default();
    let setup = Setup {
        db,
        agent_id,
        config,
        cheap: build_spend::MeteredModel::wrap(client),
        meter: meter.clone(),
        on_progress,
        files: &files,
        structure_note: saved.as_ref().map(|saved| saved.note.as_str()),
        with_example_files,
        example_paths: example_files,
    };
    let language = db.get_agent(agent_id).map_or(Language::Unknown, |agent| language::detect(&agent.description));
    let install =
        |names: Vec<String>| -> futures::future::BoxFuture<'static, Result<(), super::dry_run::InstallFailure>> {
            Box::pin(super::dry_run::install_listed(
                names,
                &config.installable_plugins,
                Duration::from_secs(config.install_seconds),
            ))
        };
    // A run the cheap model cannot finish is tried again with the agent's own model when the build can pay for it
    // without asking.
    let agent_model_retry = meter.allows(config.agent_model_run_estimate_idr as f64) == build_spend::Allowance::Go;
    let env = run::RunEnv {
        cheap_model_failures: &config.cheap_model_failures,
        agent_model_retry,
        installable: &config.installable_plugins,
        install: &install,
        files: &files,
        models: None,
    };
    let env = &env;
    let run = |flow_yaml: String| async move {
        run::on_examples(
            db,
            credentials,
            agent_id,
            &flow_yaml,
            example_files,
            &config.run_model,
            &config.run_model_drop_params,
            language,
            env,
        )
        .await
    };
    let fix = |request: String| async move {
        let Ok(before) = db.get_agent(agent_id).map(|agent| agent.current_version) else {
            return FixOutcome::NoChange;
        };
        let revision = match super::revise_from_the_app_in_chat(db, credentials, agent_id, &request, on_progress).await
        {
            Ok(revision) => revision,
            Err(error) => {
                log::warn!("the fix after the check against the request failed: {error}");
                return FixOutcome::NoChange;
            }
        };
        if revision.agent.current_version != before {
            FixOutcome::Changed(Fixed { summary: revision.summary, previous_version: before })
        } else if revision.explanation.contains('?') {
            // The builder asked the person (its reply is in the chat) instead of changing the agent.
            FixOutcome::Asked
        } else {
            FixOutcome::NoChange
        }
    };
    check_agent(&setup, run, fix).await
}
