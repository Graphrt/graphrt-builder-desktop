//! The check against the request after a chat change (item 374, owner decision of round 2).
//!
//! The check ran after the build only, and what a change broke stayed unchecked: round 2's economy agent answered the
//! campaign question in turn 2, put the ranking into its query of figures, and the deck kept September's campaigns to
//! the saved run. A chat change that changes the agent's steps is now checked as a build is: its trial runs on the
//! example files with the model steps on Flash-Lite (`run_model`), in both modes, within the limits of
//! `build_spend.yaml` for that change alone. A change that leaves the steps as they were (a question, an answer with
//! no change, only a text file) is not checked. The checklist of the build is used again: the request is the same.

use serde_json::Value as Json;

use super::super::BuildProgress;
use super::BriefCheckResult;
use crate::agent_builder::build_spend::{self, Meter};
use crate::credentials::CredentialStore;
use crate::error::AppResult;
use crate::storage::Database;

/// What the check knows of the change it runs after.
#[derive(Debug, Clone, Copy, Default)]
struct AfterChange {
    /// The change answered the app's question about the campaign slides: they no longer wait for the person.
    campaigns_answered: bool,
    /// The limits of the agent's build mode (`build_modes.yaml`) for this check.
    limits: Limits,
}

/// How much the check after a change may fix, by the agent's build mode (`build_modes.yaml`): `None` keeps the
/// check's own limit (`max_repairs` of `brief_check.yaml`) and the repairs of any change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Limits {
    /// Most fixes the check asks the builder for after a change.
    pub rounds: Option<usize>,
    /// Most repair rounds of each of those fixes (a fix that still does not validate is not saved).
    pub repairs: Option<usize>,
}

tokio::task_local! {
    static AFTER_CHANGE: AfterChange;
}

/// Whether the check running now is the one after a chat change.
pub(crate) fn running() -> bool {
    AFTER_CHANGE.try_with(|_| ()).is_ok()
}

/// Whether the check running now follows a change that answered the campaign question.
pub(crate) fn campaigns_answered() -> bool {
    AFTER_CHANGE.try_with(|context| context.campaigns_answered).unwrap_or(false)
}

/// The steps and their links of a document, to tell a change of steps from one of its wording.
fn steps_of(flow_yaml: &str) -> Option<Json> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    document.get("graph").cloned()
}

/// Whether the change from `before` to `after` changed the agent's steps (or their links).
pub(crate) fn steps_changed(before: &str, after: &str) -> bool {
    match (steps_of(before), steps_of(after)) {
        (Some(before), Some(after)) => before != after,
        _ => before != after,
    }
}

/// Whether a chat change answers the question about the campaign slides (it names campaigns).
pub(crate) fn answers_campaigns(instruction: &str) -> bool {
    let lowered = instruction.to_lowercase();
    ["campaign", "kampanye"].iter().any(|word| lowered.contains(word))
}

/// Agent setting: a chat change answered the question about the campaign slides.
pub(crate) const ANSWERED_KEY: &str = "campaign_question_answered";

/// Whether an earlier chat change of agent `agent_id` answered the campaign question.
pub(crate) fn answered_before(db: &Database, agent_id: &str) -> bool {
    db.get_agent_setting(agent_id, ANSWERED_KEY).ok().flatten().and_then(|value| value.as_bool()).unwrap_or(false)
}

/// Runs `future` (a check) as the check after a chat change.
#[cfg(test)]
pub(crate) async fn as_check_after_change<F: std::future::Future>(campaigns_answered: bool, future: F) -> F::Output {
    as_limited_check_after_change(campaigns_answered, Limits::default(), future).await
}

/// [`as_check_after_change`] within the `limits` of the agent's build mode.
pub(crate) async fn as_limited_check_after_change<F: std::future::Future>(
    campaigns_answered: bool,
    limits: Limits,
    future: F,
) -> F::Output {
    AFTER_CHANGE.scope(AfterChange { campaigns_answered, limits }, future).await
}

/// The most fixes the check running now may ask for after a change (`None`: the check's own limit).
pub(crate) fn max_rounds() -> Option<usize> {
    AFTER_CHANGE.try_with(|context| context.limits.rounds).ok().flatten()
}

/// The most repair rounds of a fix the check running now asks for after a change (`None`: as any change).
pub(crate) fn fix_repairs() -> Option<usize> {
    AFTER_CHANGE.try_with(|context| context.limits.repairs).ok().flatten()
}

/// The check after the chat change `instruction` of agent `agent_id`, whose document was `flow_before` before it:
/// `None` when the steps did not change, the builder is not on a provider the check runs for, or there is nothing to
/// check. The fixes of its rounds are changes too, made in the agent's mode; they are not checked again on their own.
///
/// # Errors
/// Storage errors.
pub async fn check_after_change(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    instruction: &str,
    flow_before: &str,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
) -> AppResult<Option<BriefCheckResult>> {
    // Owner decision (item 374, after round 3): in the good mode the check only checks and tells what is not right.
    let mode = crate::agent_builder::build_modes::saved_mode(db, agent_id);
    let limits = crate::agent_builder::build_modes::change_check_limits(
        crate::agent_builder::build_modes::config(),
        mode.as_deref(),
    );
    check_after_change_within(db, credentials, agent_id, instruction, flow_before, limits, on_progress).await
}

/// [`check_after_change`] within `limits`.
async fn check_after_change_within(
    db: &Database,
    credentials: &CredentialStore,
    agent_id: &str,
    instruction: &str,
    flow_before: &str,
    limits: Limits,
    on_progress: &(dyn Fn(BuildProgress) + Send + Sync),
) -> AppResult<Option<BriefCheckResult>> {
    let agent = db.get_agent(agent_id)?;
    if !steps_changed(flow_before, &agent.flow_yaml) {
        return Ok(None);
    }
    // The answer to the campaign question holds for the changes after it (round 2 answered it in turn 2).
    let answered = answers_campaigns(instruction) || answered_before(db, agent_id);
    if answers_campaigns(instruction) {
        if let Err(error) = db.set_agent_setting(agent_id, ANSWERED_KEY, &Json::Bool(true)) {
            log::warn!("could not keep that agent {agent_id}'s campaign question was answered: {error}");
        }
    }
    let paths = super::super::saved_files::load(db, agent_id)?.map(|saved| saved.paths).unwrap_or_default();
    // The limits of a build, for this change alone.
    let meter = Meter::for_build(!paths.is_empty());
    let check = super::check_new_agent(db, credentials, agent_id, &paths, on_progress);
    build_spend::metered(meter, as_limited_check_after_change(answered, limits, check)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const ECONOMY_T1: &str = include_str!("fixtures/item374-r2-economy-flow-t1.yaml");

    /// Round 2's economy agent: turn 2 changed its steps (campaign ranking, segments), its turns 3 to 5 changed them
    /// too; a document written again with its steps as they were is not a change of steps.
    #[test]
    fn a_change_of_steps_is_checked_and_a_change_of_wording_is_not() {
        let recorded = |turn: usize| {
            std::fs::read_to_string(format!(
                "{}/src/agent_builder/brief_check/fixtures/item374-r2-economy-flow-t{turn}.yaml",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap()
        };
        assert!(steps_changed(ECONOMY_T1, &recorded(2)), "turn 2");
        assert!(steps_changed(&recorded(2), &recorded(3)), "turn 3");
        let rewritten = ECONOMY_T1.replace("description: ", "description:  ");
        assert!(!steps_changed(ECONOMY_T1, &rewritten), "the same steps");
        assert!(!steps_changed(ECONOMY_T1, ECONOMY_T1));
    }

    #[test]
    fn a_change_that_names_campaigns_answers_their_question() {
        assert!(answers_campaigns(include_str!("fixtures/item374-economy-turn2-instruction.txt")));
        assert!(!answers_campaigns("Add Vietnam to the countries and move the schedule to 9 in the morning."));
    }

    #[tokio::test]
    async fn the_scope_says_what_the_check_follows() {
        assert!(!running() && !campaigns_answered());
        let inside = as_check_after_change(true, async { (running(), campaigns_answered()) }).await;
        assert_eq!(inside, (true, true));
        let other = as_check_after_change(false, async { (running(), campaigns_answered()) }).await;
        assert_eq!(other, (true, false));
    }
    /// The check after a change through a fake router (no real model): a change of steps is checked with the
    /// checklist the build kept (only the judge is asked), a change that left the steps as they were asks nothing, and
    /// the campaign answer is kept with the agent for the changes after it.
    #[tokio::test]
    async fn a_change_of_steps_is_checked_through_the_router_with_the_kept_checklist() {
        use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
        use crate::credentials::ModelProvider;
        use crate::storage::models::{AgentKind, NewAgent};
        let stream = |text: &str| {
            let chunk =
                serde_json::json!({"choices": [{"index": 0, "delta": {"content": text}, "finish_reason": "stop"}]});
            FakeResponse::bytes(200, "text/event-stream", format!("data: {chunk}\n\ndata: [DONE]\n\n").into_bytes())
        };
        let server = FakeServer::start(move |request| {
            let body = request.json();
            let system = body["messages"][0]["content"].as_str().unwrap_or_default().to_owned();
            if system.starts_with("You turn a request") {
                stream(r#"{"items": [{"id": "c1", "text": "A monthly CRM report", "required": true, "check": {"kind": "judge"}}]}"#)
            } else {
                stream(r#"{"results": [{"id": "c1", "pass": true}]}"#)
            }
        })
        .await;
        let db = Database::open_in_memory().unwrap();
        db.set_setting(crate::graphrt_credit::SETTING_ROUTER_URL, &format!("{}/v1", server.base_url)).unwrap();
        db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, "http://127.0.0.1:9").unwrap();
        let store = CredentialStore::in_memory();
        store.set_api_key(ModelProvider::Graphrt, "grt-after-change-0123456789").unwrap();
        let t2 = std::fs::read_to_string(format!(
            "{}/src/agent_builder/brief_check/fixtures/item374-r2-economy-flow-t2.yaml",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "CRM report".into(),
                kind: AgentKind::Task,
                description: "I want a monthly report on how our CRM channels performed.".into(),
                flow_yaml: t2.clone(),
            })
            .unwrap();
        let answer = include_str!("fixtures/item374-economy-turn2-instruction.txt");

        // The steps did not change: nothing is asked.
        let none = check_after_change(&db, &store, &agent.id, answer, &t2, &|_| {}).await.unwrap();
        assert!(none.is_none());
        assert!(server.requests_to("/chat/completions").is_empty());

        // Turn 2 changed them: a checklist (none was kept) and a judge, both on the check's model.
        let checked = check_after_change(&db, &store, &agent.id, answer, ECONOMY_T1, &|_| {}).await.unwrap();
        let result = checked.expect("checked");
        assert!(result.summary.contains("limit Rp"), "the change has its own limit: {}", result.summary);
        let sent = server.requests_to("/chat/completions");
        assert_eq!(sent.len(), 2, "a checklist and a judge");
        assert!(sent.iter().all(|request| request.json()["model"] == "claude-haiku-5-5"));
        assert!(answered_before(&db, &agent.id), "the campaign answer is kept");

        // Turn 3: the checklist of the first check is used again, only the judge is asked.
        let turn3 =
            check_after_change(&db, &store, &agent.id, "Move the schedule to 9.", ECONOMY_T1, &|_| {}).await.unwrap();
        assert!(turn3.is_some());
        assert_eq!(server.requests_to("/chat/completions").len(), 3, "one more call: the judge");
    }
    /// What a check after a change sent to a fake router: the builder's calls, the note, and whether the agent changed.
    /// `limits`: those of a mode other than the agent's (`None`: its mode's, `build_modes.yaml`).
    async fn checked_after_a_change(
        mode: &str,
        limits: Option<Limits>,
        fix_reply: fn(usize) -> String,
    ) -> (usize, usize, String, bool) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
        use crate::credentials::ModelProvider;
        use crate::storage::models::{AgentKind, NewAgent};
        let stream = |text: &str| {
            let chunk =
                serde_json::json!({"choices": [{"index": 0, "delta": {"content": text}, "finish_reason": "stop"}]});
            FakeResponse::bytes(200, "text/event-stream", format!("data: {chunk}\n\ndata: [DONE]\n\n").into_bytes())
        };
        let builder_calls = Arc::new(AtomicUsize::new(0));
        let explanations = Arc::new(AtomicUsize::new(0));
        let (counted, explained) = (builder_calls.clone(), explanations.clone());
        let server = FakeServer::start(move |request| {
            let body = request.json();
            let system = body["messages"][0]["content"].as_str().unwrap_or_default().to_owned();
            if system.starts_with("You check what an automated agent made") {
                // Round 3's judge: the items stay failing whatever the fix.
                stream(r#"{"results": [{"id": "c1", "pass": false, "reason": "the tables of slides 2, 5, 8, 11, 14 still show last period's figures"}]}"#)
            } else if system.starts_with("You help people who are not programmers") {
                explained.fetch_add(1, Ordering::SeqCst);
                stream("The fix did not work.")
            } else {
                let call = counted.fetch_add(1, Ordering::SeqCst) + 1;
                stream(&fix_reply(call))
            }
        })
        .await;
        let db = Database::open_in_memory().unwrap();
        db.set_setting(crate::graphrt_credit::SETTING_ROUTER_URL, &format!("{}/v1", server.base_url)).unwrap();
        db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, "http://127.0.0.1:9").unwrap();
        let store = CredentialStore::in_memory();
        store.set_api_key(ModelProvider::Graphrt, "grt-after-change-0123456789").unwrap();
        let agent = db
            .create_agent(NewAgent {
                name: "Answers".into(),
                kind: AgentKind::Task,
                description: "Answer questions about our bakery in a few sentences.".into(),
                flow_yaml: SIMPLE.into(),
            })
            .unwrap();
        crate::agent_builder::build_modes::save_mode(&db, &agent.id, Some(mode));
        let checklist = serde_json::json!({"items": [{"id": "c1", "text": "The tables hold this month's figures", "required": true, "check": {"kind": "judge"}}]});
        db.set_agent_setting(&agent.id, super::super::checklist::SETTING_KEY, &checklist).unwrap();
        let before = SIMPLE.replace("title: Answer the question", "title: Answer");
        let result = match limits {
            None => check_after_change(&db, &store, &agent.id, "Answer in English", &before, &|_| {}).await,
            Some(limits) => {
                check_after_change_within(&db, &store, &agent.id, "Answer in English", &before, limits, &|_| {}).await
            }
        }
        .unwrap()
        .expect("checked");
        let unchanged = db.get_agent(&agent.id).unwrap().flow_yaml == SIMPLE;
        (builder_calls.load(Ordering::SeqCst), explanations.load(Ordering::SeqCst), result.summary, unchanged)
    }

    const SIMPLE: &str = include_str!("../../../fixtures/flows/simple_answer.yaml");

    /// A fix that validates and changes the agent, but the judge still fails the item (round 3's September tables).
    fn a_fix_that_changes_little(call: usize) -> String {
        format!(
            "I made the answer shorter.\n```yaml\nreplace_steps:\n- id: answer_question\n  type: llm\n  title: Answer the question, take {call}\n  model: {{ provider: openai, name: gpt-4o-mini, completion_params: {{ temperature: 0.2, max_tokens: 400 }} }}\n  prompt_template:\n  - {{ role: system, text: \"You answer clearly in at most two sentences.\" }}\n  - {{ role: user, text: \"{{{{#start.question#}}}}\" }}\n```\n"
        )
    }

    /// A fix that never validates: the end reads a step that is not there.
    fn a_fix_that_never_validates(_call: usize) -> String {
        "I changed the result.\n```yaml\nreplace_steps:\n- id: end\n  type: end\n  outputs:\n  - { variable: result, value_selector: [no_such_step, text], value_type: string }\n```\n".to_owned()
    }

    /// Owner decision (item 374, after round 3): after a chat change of an agent built in the good mode, the check
    /// only checks: it asks the builder for no fix, the agent stays as the person's change left it, and what is not
    /// right is told item by item. Round 3's judge reason; its good checks cost Rp 15,597 and Rp 14,015, almost all of
    /// it the fix.
    #[tokio::test]
    async fn the_good_mode_only_checks_after_a_change_and_tells_what_is_not_right() {
        let modes = crate::agent_builder::build_modes::config();
        assert_eq!(
            crate::agent_builder::build_modes::change_check_limits(modes, Some("good")),
            Limits { rounds: Some(0), repairs: None }
        );
        let (calls, explained, summary, unchanged) =
            checked_after_a_change("good", None, a_fix_that_changes_little).await;
        assert_eq!(calls, 0, "no fix is asked for: {summary}");
        assert_eq!(explained, 0);
        assert!(unchanged, "the agent stays as the change left it");
        assert!(summary.contains("✗ The tables hold this month's figures"), "{summary}");
        assert!(summary.contains("I only checked the result of this change and fixed nothing myself"), "{summary}");
        assert!(!summary.contains("I tried 0 fix"), "{summary}");
        assert!(summary.contains("Cost of checking this change"), "{summary}");
    }

    /// The economy mode keeps the check's own limits: it asks for a fix, keeps one that validates, and adds no note.
    #[tokio::test]
    async fn the_economy_mode_still_fixes_after_a_change() {
        let modes = crate::agent_builder::build_modes::config();
        assert_eq!(crate::agent_builder::build_modes::change_check_limits(modes, Some("economy")), Limits::default());
        let (calls, _, summary, unchanged) = checked_after_a_change("economy", None, a_fix_that_changes_little).await;
        assert!(calls >= 1, "{summary}");
        assert!(!unchanged, "the fix that validates is kept");
        assert!(!summary.contains("I only checked"), "{summary}");
        assert!(!summary.contains("I tried to fix the result of this change once"), "{summary}");

        let (calls, _, _, unchanged) = checked_after_a_change("economy", None, a_fix_that_never_validates).await;
        assert!(calls > 2, "the economy mode repairs as before: {calls}");
        assert!(unchanged);
    }

    /// A mode that allows one fix with one repair round (the setting #509 gave the good mode): a fix that still does
    /// not validate is not saved, is not explained by a model, and what is left is told.
    #[tokio::test]
    async fn one_fix_with_one_repair_is_not_saved_when_it_does_not_validate() {
        let once = Some(Limits { rounds: Some(1), repairs: Some(1) });
        let (calls, explained, summary, unchanged) =
            checked_after_a_change("good", once, a_fix_that_never_validates).await;
        assert_eq!(calls, 2, "the fix and one repair: {summary}");
        assert_eq!(explained, 0, "no model explains a fix the app asked for");
        assert!(unchanged, "the agent stays as it was");
        assert!(summary.contains("✗ The tables hold this month's figures"), "{summary}");
        assert!(summary.contains("I tried to fix the result of this change once"), "{summary}");

        let (calls, _, summary, unchanged) = checked_after_a_change("good", once, a_fix_that_changes_little).await;
        assert_eq!(calls, 1, "one fix: {summary}");
        assert!(!unchanged, "the fix that validates is kept");
    }
}
