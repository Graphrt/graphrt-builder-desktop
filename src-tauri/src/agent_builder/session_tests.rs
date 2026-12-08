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
    format!("Agent name: Sessions\n```yaml\n{yaml}```\n")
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
        // a change of build 2's agent
        fenced(SIMPLE_ANSWER),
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

    let seen: Vec<String> = model
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|session| session.clone().expect("every call is in a conversation"))
        .collect();
    assert!(seen.len() >= 4, "{seen:?}");
    assert_eq!(seen[0], seen[1], "the draft and its repair are one conversation");
    assert_ne!(seen[1], seen[2], "the next build is another");
    assert_ne!(seen[2], seen[3], "a change is another again");
}
