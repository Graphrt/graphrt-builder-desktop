use super::*;

fn confirm_error() -> LlmError {
    LlmError::PaymentRequired(
        "confirm_required: this request could use a large part of your balance; confirm_token=cft1.mock.sig".into(),
    )
}

/// The confirmations are one table for the process: these tests take turns and start from none.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn start_clean() {
    for token in ["marker-token", "graphrt-account:collab"] {
        let _ = crate::graphrt_credit::take_confirmation(token);
    }
}

fn choice(provider: ModelProvider) -> ModelChoice {
    ModelChoice { provider, name: "graphrt-auto".into() }
}

#[test]
fn only_a_graphrt_credit_confirmation_is_waited_for() {
    let asked = refusal_to_confirm(&choice(ModelProvider::Graphrt), &confirm_error()).unwrap();
    assert_eq!(asked.confirm_token.as_deref(), Some("cft1.mock.sig"));
    assert!(refusal_to_confirm(&choice(ModelProvider::Openai), &confirm_error()).is_none());
    let no_credit = LlmError::PaymentRequired("insufficient_credit: not enough credit".into());
    assert!(
        refusal_to_confirm(&choice(ModelProvider::Graphrt), &no_credit).is_none(),
        "top up is the person's, not a wait"
    );
}

#[tokio::test]
async fn a_yes_while_the_build_waits_lets_it_go_on_and_no_answer_ends_the_wait() {
    let _turn = TURN.lock().await;
    start_clean();
    let refusal = refusal_to_confirm(&choice(ModelProvider::Graphrt), &confirm_error()).unwrap();
    let seen = std::sync::Mutex::new(Vec::new());
    let sink = |progress: BuildProgress| seen.lock().unwrap().push(progress);

    // Nobody answers.
    assert!(!confirmed(&refusal, BuildStage::Drafting, &sink, Duration::from_millis(300)).await);

    // The dialog says yes while the build waits.
    let answer = tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        crate::graphrt_credit::confirm_next_request("marker-token", Some("cft1.mock.sig"));
    });
    assert!(confirmed(&refusal, BuildStage::Drafting, &sink, Duration::from_secs(5)).await);
    answer.await.unwrap();
    assert_eq!(
        crate::graphrt_credit::take_confirmation("marker-token").as_deref(),
        Some("cft1.mock.sig"),
        "the request that goes again uses it"
    );

    let progress = seen.lock().unwrap();
    assert!(progress.iter().all(|p| p.stage == BuildStage::Drafting));
    let credit = progress[0].credit.as_ref().unwrap();
    assert_eq!((credit.reason.as_str(), credit.confirm_token.as_deref()), ("confirm_required", Some("cft1.mock.sig")));
}

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use graphrt_llm::{ChatModel, ChatRequest, ChatStream};

/// The router as the sixteenth round met it: the first call is refused with `confirm_required`, and the same
/// request goes through once it carries the person's confirmation.
#[derive(Debug)]
struct RouterAskingOnce {
    calls: AtomicUsize,
    inner: MockModel,
}

impl ChatModel for RouterAskingOnce {
    fn chat(&self, request: ChatRequest) -> futures::future::BoxFuture<'_, Result<ChatStream, LlmError>> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return Box::pin(async { Err(confirm_error()) });
        }
        self.inner.chat(request)
    }
}

fn builder_on_the_router() -> (Arc<RouterAskingOnce>, super::super::BuilderModel) {
    let model = Arc::new(RouterAskingOnce {
        calls: AtomicUsize::new(0),
        inner: MockModel::new(vec![MockModel::text("a document")]),
    });
    let builder = super::super::BuilderModel {
        model: model.clone(),
        choice: choice(ModelProvider::Graphrt),
        available_providers: vec!["graphrt".into()],
    };
    (model, builder)
}

fn messages() -> Vec<graphrt_llm::Message> {
    vec![graphrt_llm::Message::user("Build this agent.")]
}

#[tokio::test]
async fn a_build_stopped_by_a_confirmation_goes_on_from_the_same_call_when_the_person_says_yes() {
    let _turn = TURN.lock().await;
    start_clean();
    let (model, builder) = builder_on_the_router();
    let asked = std::sync::Mutex::new(Vec::new());
    let sink = |progress: BuildProgress| asked.lock().unwrap().push(progress);
    let yes = tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        crate::graphrt_credit::confirm_next_request("graphrt-account:collab", Some("cft1.mock.sig"));
    });

    let reply = super::super::ask_model(&builder, &messages(), &sink, BuildStage::Drafting, "Drafting").await.unwrap();
    yes.await.unwrap();

    assert_eq!(reply, "a document");
    assert_eq!(model.calls.load(Ordering::SeqCst), 2, "the same request went again, one call more and no restart");
    assert!(asked.lock().unwrap().iter().any(|progress| progress.credit.is_some()), "the dialog was asked");
    // The request that goes again takes the confirmation up (the router's header goes on it).
    assert!(crate::graphrt_credit::take_confirmation("graphrt-account:collab").is_some());
}

#[tokio::test]
async fn without_an_answer_the_call_ends_with_the_refusal_the_dialog_words() {
    let _turn = TURN.lock().await;
    start_clean();
    let (model, builder) = builder_on_the_router();
    let sink = |_: BuildProgress| {};

    let error =
        super::super::ask_model(&builder, &messages(), &sink, BuildStage::Drafting, "Drafting").await.unwrap_err();

    assert!(
        matches!(error, crate::error::AppError::CreditRefused(ref refusal) if refusal.kind == RefusalKind::ConfirmRequired),
        "{error:?}"
    );
    assert_eq!(model.calls.load(Ordering::SeqCst), 1, "nothing was sent again");
}

/// What the router answered at the sixth call of the sixteenth round (its 402 body, token replaced).
#[test]
fn the_402_the_round_recorded_names_its_code_word() {
    let body = include_str!("../round16_fixtures/confirm-required-402.txt");
    assert!(body.contains("\"code\":\"confirm_required\"") && body.contains("confirm_expires_in_secs\":120"), "{body}");
    assert!(!body.contains("gcf1."), "no real token in a fixture");
}
