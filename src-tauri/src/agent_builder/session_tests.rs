//! The measuring harness (and the tests) build many agents with one model; each build and each chat change must still
//! be a router conversation of its own, with all its calls (draft, repairs) in it, as the app does it.

use std::sync::{Arc, Mutex};

use graphrt_llm::mock::MockModel;
use graphrt_llm::{ChatModel, ChatRequest, ChatStream, LlmError};

use super::*;

const INVALID_REFERENCE: &str = include_str!("../../fixtures/flows/invalid_reference.yaml");
const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

/// A model that notes the conversation each call is made in.
#[derive(Debug)]
struct NotingSessions {
    seen: Mutex<Vec<Option<String>>>,
    inner: MockModel,
}

impl ChatModel for NotingSessions {
    fn chat(&self, request: ChatRequest) -> futures::future::BoxFuture<'_, Result<ChatStream, LlmError>> {
        // (noted when the call runs, as a provider asks for its credential then)
        Box::pin(async move {
            self.seen.lock().unwrap().push(crate::graphrt_credit::current_session());
            self.inner.chat(request).await
        })
    }
}

fn fenced(yaml: &str) -> String {
    // With an opening sentence: a reply with no words is asked for them (`empty_reply`), one more call.
    format!("I answer in a few sentences.\nAgent name: Sessions\n```yaml\n{yaml}```\n")
}

#[tokio::test]
async fn each_build_and_each_change_is_one_conversation_with_all_its_calls_in_it() {
    let db = Database::open_in_memory().unwrap();
    let replies = [
        // build 1: a draft the checks refuse, then its repair
        fenced(INVALID_REFERENCE),
        fenced(SIMPLE_ANSWER),
        // build 2
        fenced(SIMPLE_ANSWER),
        // two changes of build 2's agent
        fenced(SIMPLE_ANSWER),
        fenced(&SIMPLE_ANSWER.replace("three sentences", "two sentences")),
    ];
    let model = Arc::new(NotingSessions {
        seen: Mutex::new(Vec::new()),
        inner: MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()),
    });
    let builder = BuilderModel {
        model: model.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    };
    let job = |text: &str| BuildRequest { description: text.into(), ..Default::default() };

    build_agent_with_model(&db, &builder, job("Answer my questions about the weather"), &|_| {}).await.unwrap();
    let second =
        build_agent_with_model(&db, &builder, job("Answer my questions about the news"), &|_| {}).await.unwrap();
    let _ = revise_agent_with_model(&db, &builder, &second.id, "Make the answer shorter", &|_| {}).await;
    let _ = revise_agent_with_model(&db, &builder, &second.id, "Make it even shorter", &|_| {}).await;

    let seen: Vec<String> = model
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|session| session.clone().expect("every call is in a conversation"))
        .collect();
    assert!(seen.len() >= 5, "{seen:?}");
    assert_eq!(seen[0], seen[1], "the draft and its repair are one conversation");
    assert_ne!(seen[1], seen[2], "the next build is another");
    assert_ne!(seen[2], seen[3], "a change is another again");
    assert_eq!(seen[3], seen[4], "the changes of one agent are one conversation: its cache and tier are reused");
    assert_eq!(seen[3], "agent-".to_owned() + &second.id);
}

/// What a call is told to the router: the conversation and the tier it is pinned to.
#[derive(Debug)]
struct NotingRouterAsks {
    seen: Mutex<Vec<(Option<String>, Option<&'static str>)>>,
    inner: MockModel,
}

impl ChatModel for NotingRouterAsks {
    fn chat(&self, request: ChatRequest) -> futures::future::BoxFuture<'_, Result<ChatStream, LlmError>> {
        Box::pin(async move {
            let asked = (crate::graphrt_credit::current_session(), crate::graphrt_credit::current_pinned_tier());
            self.seen.lock().unwrap().push(asked);
            self.inner.chat(request).await
        })
    }
}

/// The owner's decision on Graphrt Credit, in one chat: the first draft of a new agent is the router's to score, every
/// repair is pinned to `standard`, the first draft and the repair of each change are pinned to `standard`, and the
/// build and the changes of one agent are two conversations (the changes of that agent are one).
#[tokio::test]
async fn on_graphrt_credit_only_the_first_draft_of_a_new_agent_is_unpinned_and_the_changes_of_an_agent_share_a_session()
{
    let db = Database::open_in_memory().unwrap();
    // Each turn: a draft the checks send back, then its repair.
    let again = |instruction: &str| fenced(&SIMPLE_ANSWER.replace("at most three sentences", instruction));
    let replies = [
        fenced(INVALID_REFERENCE),
        fenced(SIMPLE_ANSWER),
        fenced(INVALID_REFERENCE),
        again("at most two sentences"),
        fenced(INVALID_REFERENCE),
        again("one sentence"),
    ];
    let model = Arc::new(NotingRouterAsks {
        seen: Mutex::new(Vec::new()),
        inner: MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()),
    });
    let builder = BuilderModel {
        model: model.clone(),
        choice: ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() },
        available_providers: vec!["openai".into(), "graphrt".into()],
    };

    let request = BuildRequest { description: "Answer my questions about the weather".into(), ..Default::default() };
    let agent = build_agent_in(&db, &builder.in_new_conversation(), request, &|_| {}, None).await.unwrap();
    revise_agent_with_model(&db, &builder, &agent.id, "Make the answer shorter", &|_| {}).await.unwrap();
    revise_agent_with_model(&db, &builder, &agent.id, "Make it shorter still", &|_| {}).await.unwrap();

    let seen = model.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 6, "{seen:?}");
    let pins: Vec<Option<&str>> = seen.iter().map(|(_, pin)| *pin).collect();
    assert_eq!(
        pins,
        [None, Some("standard"), Some("standard"), Some("standard"), Some("standard"), Some("standard")],
        "build: draft free, repair pinned; each change: draft and repair pinned"
    );
    let sessions: Vec<String> = seen.iter().map(|(session, _)| session.clone().expect("a session")).collect();
    assert_eq!(sessions[0], sessions[1], "the build is one conversation");
    assert_ne!(sessions[1], sessions[2], "a change is not the build");
    assert!(
        sessions[2..].iter().all(|session| *session == sessions[2]),
        "every change of the agent shares one: {sessions:?}"
    );
    assert_eq!(sessions[2], format!("agent-{}", agent.id));
}

/// Two turns of one agent are read from the provider's prompt cache only when what is cached, the system prompt, is
/// the same text both times. What differs between turns (the plugins the search found for the message, the secrets,
/// the trusted hosts) is in the user message (round 20: the first call of every turn wrote 31 thousand tokens again).
#[test]
fn the_system_prompt_of_an_agent_is_the_same_text_every_turn_whatever_the_request_finds() {
    let choice = ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() };
    let description = "I want a monthly report on how our CRM channels performed.\\nraw-transactions.csv";
    let document = fenced(SIMPLE_ANSWER);
    let first = prompt::revision_system_prompt(&choice, description, &document);
    let second = prompt::revision_system_prompt(&choice, description, &document);
    assert_eq!(first, second);

    // The lines of one turn and of the next differ, in the user message and nowhere else.
    let hosts = crate::flow::TrustedHosts::none();
    let turn_one = prompt::request_context(&[], &hosts, "Plugin `excel-csv` (not installed yet): Local CSV files");
    let turn_two = prompt::request_context(&["MY_TOKEN".to_owned()], &hosts, "Plugin `duckdb` (installed): SQL");
    assert_ne!(turn_one, turn_two);
    assert!(!first.contains("Plugin `excel-csv`") && !first.contains("MY_TOKEN") && !first.contains("trusts no hosts"));
    assert!(turn_two.contains("`MY_TOKEN`") && turn_two.contains("Plugin `duckdb`"));
}

/// The system messages of two consecutive changes of one agent, as they reach the model, are the same text to the
/// last character (everything before the user message is what the provider's cache holds).
#[tokio::test]
async fn two_consecutive_changes_of_an_agent_send_the_same_system_message() {
    let db = Database::open_in_memory().unwrap();
    let again = |text: &str| fenced(&SIMPLE_ANSWER.replace("at most three sentences", text));
    let mock = Arc::new(MockModel::new(
        [fenced(SIMPLE_ANSWER), again("at most two sentences"), again("one sentence")]
            .iter()
            .map(|reply| MockModel::text(reply))
            .collect(),
    ));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    let request = BuildRequest { description: "Answer my questions about the weather".into(), ..Default::default() };
    let agent = build_agent_in(&db, &builder, request, &|_| {}, None).await.unwrap();
    revise_agent_with_model(&db, &builder, &agent.id, "Make the answer shorter", &|_| {}).await.unwrap();
    revise_agent_with_model(&db, &builder, &agent.id, "Make it shorter still", &|_| {}).await.unwrap();

    let requests = mock.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1].messages[0].text(), requests[2].messages[0].text(), "the cached prefix is the same text");
    assert_ne!(requests[1].messages[1].text(), requests[2].messages[1].text(), "only the user message moves");
}

/// What a call asks of the router: the model it names and the tier it is pinned to.
#[derive(Debug)]
struct NotingModels {
    seen: Mutex<Vec<(String, Option<&'static str>)>>,
    inner: MockModel,
}

impl ChatModel for NotingModels {
    fn chat(&self, request: ChatRequest) -> futures::future::BoxFuture<'_, Result<ChatStream, LlmError>> {
        Box::pin(async move {
            self.seen.lock().unwrap().push((request.model.clone(), crate::graphrt_credit::current_pinned_tier()));
            self.inner.chat(request).await
        })
    }
}

/// Item 374: in the economy mode the first draft names Gemini 3.8 Flash and the repair Gemini 3.5 Flash-Lite, with no
/// pinned tier; in the good mode (the default) the calls are as before (`graphrt-auto`, repairs pinned to `standard`);
/// a builder on the person's own key ignores the mode.
#[tokio::test]
async fn the_economy_mode_names_its_models_for_the_draft_and_the_repairs() {
    let replies = || vec![MockModel::text(&fenced(INVALID_REFERENCE)), MockModel::text(&fenced(SIMPLE_ANSWER))];
    let built = |provider: ModelProvider, name: &str, mode: Option<&str>| {
        let model = Arc::new(NotingModels { seen: Mutex::new(Vec::new()), inner: MockModel::new(replies()) });
        let builder = BuilderModel {
            model: model.clone(),
            choice: ModelChoice { provider, name: name.into() },
            available_providers: vec!["openai".into(), "graphrt".into(), "anthropic".into()],
        };
        let mode = mode.map(str::to_owned);
        async move {
            let db = Database::open_in_memory().unwrap();
            let request = BuildRequest {
                description: "Answer my questions about the weather".into(),
                mode: mode.clone(),
                ..Default::default()
            };
            let stage_models = build_modes::StageModels::of(build_modes::config(), mode.as_deref());
            build_modes::in_mode(
                stage_models,
                build_agent_in(&db, &builder.in_new_conversation(), request, &|_| {}, None),
            )
            .await
            .unwrap();
            let seen = model.seen.lock().unwrap().clone();
            seen
        }
    };

    let economy = built(ModelProvider::Graphrt, "graphrt-auto", Some("economy")).await;
    assert_eq!(
        economy,
        [("gemini-3.8-flash".to_owned(), None), ("gemini-3.5-flash-lite".to_owned(), None)],
        "draft, then its repair"
    );
    for good in [None, Some("good"), Some("no-such-mode")] {
        let seen = built(ModelProvider::Graphrt, "graphrt-auto", good).await;
        assert_eq!(
            seen,
            [("graphrt-auto".to_owned(), None), ("graphrt-auto".to_owned(), Some("standard"))],
            "{good:?}"
        );
    }
    let own_key = built(ModelProvider::Anthropic, "claude-haiku-4-5", Some("economy")).await;
    assert!(own_key.iter().all(|(model, _)| model == "claude-haiku-4-5"), "{own_key:?}");
}

/// Item 374's round 2 (Q5): an economy build whose repairs never give a valid document. The sentences that explain the
/// failure are asked of the mode's model, not of the router's pick (it served Opus); in the good mode they are pinned
/// to the tier of the repairs.
#[tokio::test]
async fn a_failing_economy_build_explains_its_failure_with_the_modes_model() {
    let replies = || {
        let mut replies: Vec<_> = (0..30).map(|_| MockModel::text(&fenced(INVALID_REFERENCE))).collect();
        replies.push(MockModel::text("The draft kept a step that reads a value no step makes."));
        replies
    };
    let failed = |mode: Option<&str>| {
        let model = Arc::new(NotingModels { seen: Mutex::new(Vec::new()), inner: MockModel::new(replies()) });
        let builder = BuilderModel {
            model: model.clone(),
            choice: ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() },
            available_providers: vec!["graphrt".into()],
        };
        let mode = mode.map(str::to_owned);
        async move {
            let db = Database::open_in_memory().unwrap();
            let request = BuildRequest {
                description: "Answer my questions about the weather".into(),
                mode: mode.clone(),
                ..Default::default()
            };
            let stage_models = build_modes::StageModels::of(build_modes::config(), mode.as_deref());
            let built = build_modes::in_mode(
                stage_models,
                build_agent_in(&db, &builder.in_new_conversation(), request, &|_| {}, None),
            )
            .await;
            assert!(built.is_err(), "the build fails");
            let seen = model.seen.lock().unwrap().clone();
            seen
        }
    };
    let economy = failed(Some("economy")).await;
    let models: Vec<&str> = economy.iter().map(|(model, _)| model.as_str()).collect();
    // The same problem returned twice ends the repairs here (the rounds after the third are `build_modes`' test).
    assert_eq!(models, ["gemini-3.8-flash", "gemini-3.5-flash-lite", "gemini-3.5-flash-lite", "gemini-3.8-flash"]);
    assert_eq!(economy.last(), Some(&("gemini-3.8-flash".to_owned(), None)), "the explanation: {economy:?}");
    assert!(economy.iter().all(|(model, _)| model != "graphrt-auto"), "{economy:?}");
    let good = failed(Some("good")).await;
    assert_eq!(good.last(), Some(&("graphrt-auto".to_owned(), Some("standard"))), "{good:?}");
}

/// A chat change is made in the mode its agent was built in, kept with the agent: after an economy build the change's
/// draft and its repair name Gemini 3.5 Flash-Lite with no pinned tier, also from a new builder outside any build (the
/// app opened again). An agent built in the good mode, or before modes were kept, changes as before: `graphrt-auto`,
/// the first draft of a change and its repair pinned to `standard`.
#[tokio::test]
async fn a_chat_change_follows_the_mode_its_agent_was_built_in() {
    let db = Database::open_in_memory().unwrap();
    let again = |instruction: &str| fenced(&SIMPLE_ANSWER.replace("at most three sentences", instruction));
    // Each turn: a draft the checks send back, then its repair.
    let turn =
        |instruction: &str| vec![MockModel::text(&fenced(INVALID_REFERENCE)), MockModel::text(&again(instruction))];
    let noting = |replies: Vec<Vec<graphrt_llm::ChatDelta>>| {
        let model = Arc::new(NotingModels { seen: Mutex::new(Vec::new()), inner: MockModel::new(replies) });
        let builder = BuilderModel {
            model: model.clone(),
            choice: ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() },
            available_providers: vec!["openai".into(), "graphrt".into()],
        };
        (model, builder)
    };
    let build = |mode: Option<&str>| {
        let (_, builder) = noting(turn("at most three sentences"));
        let mode = mode.map(str::to_owned);
        let db = &db;
        async move {
            let request = BuildRequest {
                description: "Answer my questions about the weather".into(),
                mode: mode.clone(),
                ..Default::default()
            };
            let models = build_modes::StageModels::of(build_modes::config(), mode.as_deref());
            build_modes::in_mode(models, build_agent_in(db, &builder.in_new_conversation(), request, &|_| {}, None))
                .await
                .unwrap()
        }
    };
    let change = |agent_id: String, instruction: &'static str, written: &'static str| {
        // A new builder and no mode around the call: what the change uses comes from the agent alone.
        let (model, builder) = noting(turn(written));
        let db = &db;
        async move {
            revise_agent_with_model(db, &builder, &agent_id, instruction, &|_| {}).await.unwrap();
            let seen = model.seen.lock().unwrap().clone();
            seen
        }
    };
    let lite = || ("gemini-3.5-flash-lite".to_owned(), None);
    let auto_pinned = || ("graphrt-auto".to_owned(), Some("standard"));

    let economy = build(Some("economy")).await;
    assert_eq!(build_modes::saved_mode(&db, &economy.id).as_deref(), Some("economy"));
    assert_eq!(change(economy.id.clone(), "Make the answer shorter", "two sentences").await, [lite(), lite()]);

    let good = build(None).await;
    assert_eq!(build_modes::saved_mode(&db, &good.id).as_deref(), Some("good"), "the default mode is kept too");
    assert_eq!(
        change(good.id.clone(), "Make the answer shorter", "two sentences").await,
        [auto_pinned(), auto_pinned()]
    );

    // Built before modes were kept: the default mode.
    db.set_agent_setting(&economy.id, build_modes::SETTING_KEY, &serde_json::Value::Null).unwrap();
    assert_eq!(build_modes::saved_mode(&db, &economy.id), None);
    assert_eq!(
        change(economy.id.clone(), "Make it shorter still", "one sentence").await,
        [auto_pinned(), auto_pinned()]
    );
}
