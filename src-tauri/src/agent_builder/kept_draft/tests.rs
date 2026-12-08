use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use graphrt_llm::{ChatModel, ChatRequest, ChatStream, LlmError};

use super::super::{build_agent_with_model, BuildProgress, BuildRequest, BuilderModel, ModelChoice, ModelProvider};
use crate::error::AppError;
use crate::storage::Database;

const INVALID_REFERENCE: &str = include_str!("../../../fixtures/flows/invalid_reference.yaml");
const SIMPLE_ANSWER: &str = include_str!("../../../fixtures/flows/simple_answer.yaml");

/// The router as round 16 met it: the first call is answered with a document, and the call after it is refused
/// with `confirm_required` (and stays refused: the person says no).
#[derive(Debug)]
struct RouterRefusingTheSecondCall {
    calls: AtomicUsize,
    inner: MockModel,
}

impl ChatModel for RouterRefusingTheSecondCall {
    fn chat(&self, request: ChatRequest) -> futures::future::BoxFuture<'_, Result<ChatStream, LlmError>> {
        if self.calls.fetch_add(1, Ordering::SeqCst) >= 1 {
            return Box::pin(async {
                Err(LlmError::PaymentRequired(
                    "confirm_required: this request could use a large part of your balance; confirm_token=cft1.mock.sig"
                        .into(),
                ))
            });
        }
        self.inner.chat(request)
    }
}

fn builder_on_the_router(first_reply: &str) -> (Arc<RouterRefusingTheSecondCall>, BuilderModel) {
    let model = Arc::new(RouterRefusingTheSecondCall {
        calls: AtomicUsize::new(0),
        inner: MockModel::new(vec![MockModel::text(first_reply)]),
    });
    let builder = BuilderModel {
        model: model.clone(),
        choice: ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() },
        available_providers: vec!["graphrt".into()],
    };
    (model, builder)
}

fn request(description: &str) -> BuildRequest {
    BuildRequest { description: description.into(), ..Default::default() }
}

fn fenced(yaml: &str) -> String {
    format!("Agent name: Kept\n```yaml\n{yaml}```\n")
}

/// The ask to confirm times out here after a second, as "no" does.
async fn build_that_is_not_confirmed(
    db: &Database,
    builder: &BuilderModel,
    description: &str,
) -> crate::error::AppResult<crate::storage::models::Agent> {
    let _turn = crate::agent_builder::credit_wait::TEST_TURN.lock().await;
    let sink = |_: BuildProgress| {};
    build_agent_with_model(db, builder, request(description), &sink).await
}

#[tokio::test]
async fn a_build_the_person_did_not_confirm_keeps_the_last_draft_as_an_agent_and_says_how_to_go_on() {
    let db = Database::open_in_memory().unwrap();
    let (model, builder) = builder_on_the_router(&fenced(INVALID_REFERENCE));

    let agent = build_that_is_not_confirmed(&db, &builder, "Answer my questions about the weather").await.unwrap();

    assert_eq!(model.calls.load(Ordering::SeqCst), 2, "the draft, then the repair that was refused");
    assert_eq!(agent.flow_yaml, db.get_agent(&agent.id).unwrap().flow_yaml);
    assert!(agent.flow_yaml.contains("summarize"), "the document the model wrote is the one kept");
    let chat = db.list_builder_messages(&agent.id).unwrap();
    let text = chat.iter().map(|message| message.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(text.contains("not checked"), "{text}");
    assert!(text.contains("continue"), "{text}");
}

#[tokio::test]
async fn the_words_of_a_stopped_indonesian_build_are_indonesian() {
    let db = Database::open_in_memory().unwrap();
    let (_model, builder) = builder_on_the_router(&fenced(INVALID_REFERENCE));

    let agent = build_that_is_not_confirmed(&db, &builder, "Setiap pagi tolong jawab pertanyaan saya tentang cuaca")
        .await
        .unwrap();

    let chat = db.list_builder_messages(&agent.id).unwrap();
    let text = chat.iter().map(|message| message.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(text.contains("lanjutkan"), "{text}");
}

#[tokio::test]
async fn nothing_is_kept_when_the_model_had_written_no_document_yet() {
    let db = Database::open_in_memory().unwrap();
    // Refused on the very first call: there is no draft.
    let model = Arc::new(RouterRefusingTheSecondCall { calls: AtomicUsize::new(1), inner: MockModel::new(vec![]) });
    let builder = BuilderModel {
        model,
        choice: ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() },
        available_providers: vec!["graphrt".into()],
    };

    let error = build_that_is_not_confirmed(&db, &builder, "Answer my questions about the weather").await.unwrap_err();

    assert!(matches!(error, AppError::CreditRefused(_)), "{error:?}");
    assert!(db.list_agents().unwrap().is_empty(), "no half agent without a draft");
}

#[tokio::test]
async fn a_valid_first_draft_is_not_a_stopped_build() {
    let db = Database::open_in_memory().unwrap();
    let (model, builder) = builder_on_the_router(&fenced(SIMPLE_ANSWER));

    let agent = build_that_is_not_confirmed(&db, &builder, "Answer my questions about the weather").await.unwrap();

    assert_eq!(model.calls.load(Ordering::SeqCst), 1);
    let chat = db.list_builder_messages(&agent.id).unwrap();
    assert!(chat.iter().all(|message| !message.text.contains("continue")), "a finished build says nothing of stopping");
}
