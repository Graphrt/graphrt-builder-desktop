use super::*;
use crate::credentials::ModelProvider;

fn choice(provider: ModelProvider) -> ModelChoice {
    ModelChoice { provider, name: "m".into() }
}

#[test]
fn the_limit_follows_the_provider_and_a_workflow_document_always_fits() {
    assert_eq!(
        limit(&choice(ModelProvider::Graphrt)),
        32000,
        "the router's maximum: round 29's document of 17,000 tokens was cut at 16,000 four times in one turn"
    );
    assert_eq!(limit_after_a_cut(&choice(ModelProvider::Graphrt)), 32000);
    assert_eq!(limit_after_a_cut(&choice(ModelProvider::Openai)), 16384, "a provider with no raise keeps its limit");
    assert_eq!(limit(&choice(ModelProvider::Openai)), 16384);
    assert_eq!(limit(&choice(ModelProvider::Ollama)), 8192, "a provider not listed gets the default");
    // The recorded replies were 20,000 characters (about 5,000 to 7,000 tokens) and a thinking model spent the
    // rest of 8,192 before it ended: every limit is above that, and the default is the old one.
    assert!(limits().providers.values().all(|tokens| *tokens >= 8192));
    // The router refuses a request above 32,000.
    assert!(limit_after_a_cut(&choice(ModelProvider::Graphrt)) <= 32000);
}

#[test]
fn the_continue_message_asks_only_for_the_rest() {
    assert!(CONTINUE.contains("Continue from the exact character") && CONTINUE.contains("no new ```yaml fence"));
}

use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use graphrt_llm::{ChatDelta, FinishReason, Message};

/// What p1's builder wrote before the router's model ran out of its 8,192 tokens (most of them spent thinking:
/// 8,188 tokens out, 1,339 characters of text): the recording of the sixteenth round, cut in the middle of a line.
const CUT: &str = include_str!("../round16_fixtures/truncated-reply.txt");

fn stopped_at_the_limit(text: &str) -> Vec<ChatDelta> {
    vec![ChatDelta::Text(text.to_owned()), ChatDelta::Finish(FinishReason::Length)]
}

#[tokio::test]
async fn a_reply_that_stopped_at_the_limit_is_continued_not_written_again() {
    let rest = ": Month }\n    - id: end\n      type: end\n  edges: []\n```\n";
    let mock = Arc::new(MockModel::new(vec![stopped_at_the_limit(CUT), MockModel::text(rest)]));
    let builder = super::super::BuilderModel {
        model: mock.clone(),
        choice: choice(ModelProvider::Graphrt),
        available_providers: vec!["graphrt".into()],
    };

    let reply = super::super::ask_model(
        &builder,
        &[Message::system("rules"), Message::user("Build this agent.")],
        &|_| {},
        super::super::BuildStage::Drafting,
        "Drafting",
    )
    .await
    .unwrap();

    assert_eq!(reply, format!("{CUT}{rest}"), "the two parts are one reply, and the document is not asked for again");
    let requests = mock.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0].max_tokens,
        Some(32000),
        "the router's maximum from the first request (owner decision after round 29)"
    );
    // The draft and the request for the rest both ask the router for the configured reasoning effort.
    if std::env::var(super::super::reasoning_effort::ENV).is_err() {
        assert_eq!(requests[0].extra["reasoning_effort"], "low");
        assert_eq!(requests[1].extra["reasoning_effort"], "low");
    }
    assert_eq!(requests[1].max_tokens, Some(32000), "after a cut the rest may be as long as the router allows");
    let second = &requests[1].messages;
    assert_eq!(second.len(), 4, "the request, what was written, and the ask for the rest");
    assert_eq!(second[2].text(), CUT);
    assert!(second[3].text().contains("Continue from the exact character"));
}

#[tokio::test]
async fn a_reply_that_keeps_stopping_at_the_limit_ends_after_two_continuations() {
    let part = |text: &str| stopped_at_the_limit(text);
    let mock = Arc::new(MockModel::new(vec![part("a"), part("b"), part("c"), MockModel::text("never asked")]));
    let builder = super::super::BuilderModel {
        model: mock.clone(),
        choice: choice(ModelProvider::Anthropic),
        available_providers: vec!["anthropic".into()],
    };

    let reply =
        super::super::ask_model(&builder, &[Message::user("x")], &|_| {}, super::super::BuildStage::Drafting, "d")
            .await
            .unwrap();

    assert_eq!(reply, "abc");
    assert_eq!(mock.requests().len(), 3);
}

fn graphrt_builder(mock: Arc<MockModel>) -> super::super::BuilderModel {
    super::super::BuilderModel {
        model: mock,
        choice: choice(ModelProvider::Graphrt),
        available_providers: vec!["graphrt".into()],
    }
}

fn stopped_after(text: &str, tokens: u64) -> Vec<ChatDelta> {
    vec![
        ChatDelta::Text(text.to_owned()),
        ChatDelta::Usage(graphrt_core::event::Usage { completion_tokens: tokens, ..Default::default() }),
        ChatDelta::Finish(FinishReason::Length),
    ]
}

#[test]
fn only_a_repair_on_graphrt_credit_is_pinned_and_fitted() {
    use super::super::BuildStage::{Checking, Drafting, Repairing, Understanding};
    let credit = choice(ModelProvider::Graphrt);
    assert!(is_repair(Repairing, &credit));
    for stage in [Understanding, Drafting, Checking] {
        assert!(!is_repair(stage, &credit), "{stage:?} is a first draft or a question: never fitted");
    }
    assert!(!is_repair(Repairing, &choice(ModelProvider::Openai)), "only the router knows the headers");
}

#[test]
fn a_reply_that_wrote_less_than_it_asked_to_write_was_cut_by_the_balance() {
    assert!(cut_by_balance(16000, 5200));
    assert!(cut_by_balance(16000, 0), "no token count: the safe reading is a cut by the balance");
    assert!(!cut_by_balance(16000, 16000), "it wrote all it asked for: the model had more to say");
    assert!(!cut_by_balance(16000, 16213));
}

#[tokio::test]
async fn a_repair_cut_short_by_the_balance_ends_with_a_credit_refusal_and_is_not_continued() {
    let mock = Arc::new(MockModel::new(vec![stopped_after(CUT, 5200), MockModel::text("never asked")]));
    let builder = graphrt_builder(mock.clone());

    let error = super::super::ask_model(
        &builder,
        &[Message::user("Fix this.")],
        &|_| {},
        super::super::BuildStage::Repairing,
        "Fixing",
    )
    .await
    .unwrap_err();

    match error {
        crate::error::AppError::CreditRefused(refusal) => {
            assert_eq!(refusal.kind, crate::graphrt_credit::RefusalKind::InsufficientCredit);
            assert!(refusal.detail.contains("5200 tokens") && refusal.detail.contains("not saved"));
        }
        other => panic!("expected a credit refusal, got {other:?}"),
    }
    assert_eq!(mock.requests().len(), 1, "no second call: the same balance would hold the same limit");
}

#[tokio::test]
async fn a_repair_that_wrote_all_it_asked_for_is_still_continued() {
    let rest = "end\n```\n";
    let mock = Arc::new(MockModel::new(vec![stopped_after("a", 32000), MockModel::text(rest)]));
    let builder = graphrt_builder(mock.clone());

    let reply = super::super::ask_model(
        &builder,
        &[Message::user("Fix this.")],
        &|_| {},
        super::super::BuildStage::Repairing,
        "Fixing",
    )
    .await
    .unwrap();

    assert_eq!(reply, format!("a{rest}"));
}

#[tokio::test]
async fn a_first_draft_that_stops_short_is_continued_as_before_and_never_fitted() {
    let mock = Arc::new(MockModel::new(vec![stopped_after("a", 5200), MockModel::text("b")]));
    let builder = graphrt_builder(mock.clone());

    let reply = super::super::ask_model(
        &builder,
        &[Message::user("Build this.")],
        &|_| {},
        super::super::BuildStage::Drafting,
        "Drafting",
    )
    .await
    .unwrap();

    assert_eq!(reply, "ab");
}

/// What the router really receives from the builder: a first draft names no tier and asks no fitting, a repair pins
/// `standard` and asks to fit the output to the balance, and the question the router answers is the same session.
#[tokio::test]
async fn the_router_gets_the_pin_and_the_fitting_on_a_repair_and_neither_on_the_first_draft() {
    use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
    let server = FakeServer::start(|_| {
        FakeResponse::bytes(
            200,
            "text/event-stream",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"
                .as_bytes()
                .to_vec(),
        )
    })
    .await;
    let db = crate::storage::Database::open_in_memory().unwrap();
    db.set_setting(crate::graphrt_credit::SETTING_ROUTER_URL, &format!("{}/v1", server.base_url)).unwrap();
    let store = crate::credentials::CredentialStore::in_memory();
    store.set_api_key(ModelProvider::Graphrt, "grt-builder-headers-0123456789").unwrap();
    let model = crate::credentials::build_model_registry(&store, &db).unwrap().get("graphrt").unwrap();
    let builder = super::super::BuilderModel {
        model: crate::graphrt_credit::SessionModel::new_conversation(model),
        choice: choice(ModelProvider::Graphrt),
        available_providers: vec!["graphrt".into()],
    };
    for stage in
        [super::super::BuildStage::Drafting, super::super::BuildStage::Repairing, super::super::BuildStage::Drafting]
    {
        super::super::ask_model(&builder, &[Message::user("x")], &|_| {}, stage, "m").await.unwrap();
    }

    let sent = server.requests_to("/chat/completions");
    let headers = |index: usize| {
        (
            sent[index].header("x-graphrt-pin-tier").map(str::to_owned),
            sent[index].header("x-graphrt-fit-output").map(str::to_owned),
        )
    };
    assert_eq!(headers(0), (None, None), "the first draft: the router picks the tier, nothing is fitted");
    assert_eq!(headers(1), (Some("standard".into()), Some("balance".into())), "a repair");
    assert_eq!(headers(2), (None, None), "the next first draft is free again");
}

#[test]
fn the_tier_a_call_is_pinned_to_comes_from_the_yaml_and_a_new_agents_first_draft_is_never_pinned() {
    use super::super::BuildStage::{Drafting, Repairing};
    let credit = choice(ModelProvider::Graphrt);
    assert_eq!(pinned_tier(Repairing, false, &credit), Some("standard"));
    assert_eq!(pinned_tier(Repairing, true, &credit), Some("standard"));
    assert_eq!(pinned_tier(Drafting, false, &credit), None, "a first draft is the router's to score");
    assert_eq!(
        pinned_tier(Drafting, true, &credit),
        Some("standard"),
        "the owner's decision: the first draft of a change to an agent is pinned, only a new agent's is not"
    );
    assert_eq!(pinned_tier(Repairing, false, &choice(ModelProvider::Openai)), None, "only the router knows the header");

    // The one place to change it (`reply_limits.yaml`): a tier for the first draft of a change, or none.
    let owner = "default: 8192\nproviders: {}\ntiers:\n  repair: standard\n  first_draft_of_a_change: standard\n";
    let parsed: Limits = serde_saphyr::from_str(owner).unwrap();
    assert_eq!(parsed.tiers.first_draft_of_a_change, "standard");
    let default: Limits = serde_saphyr::from_str(super::LIMITS).unwrap();
    assert_eq!(default.tiers.first_draft_of_a_change, "standard");
    let open: Limits = serde_saphyr::from_str(
        "default: 8192\nproviders: {}\ntiers:\n  repair: standard\n  first_draft_of_a_change: \"\"\n",
    )
    .unwrap();
    assert!(open.tiers.first_draft_of_a_change.is_empty(), "an empty tier leaves the pick to the router");
}

const DOCUMENT: &str = "version: \"1\"\nname: report\ngraph:\n  nodes:\n    - id: start\n      type: start\n    - id: end\n      type: end\n      outputs: []\n  edges:\n    - source: start\n      target: end\n    - source: start\n      target: end\n";

fn document_of(reply: &str) -> serde_json::Value {
    serde_saphyr::from_str(&super::super::extract::workflow_yaml(reply)).expect("the document parses")
}

/// Round 29, calls 11 and 17: the first part ended on `  -`, the rest began with a new fence, and the joined document
/// had "-```yaml" in the middle of the edges.
#[test]
fn a_continuation_that_opens_a_new_fence_is_joined_into_one_document() {
    let at = DOCUMENT.find("    - source: start\n      target: end\n    - source").unwrap()
        + "    - source: start\n      target: end\n".len();
    let (first, rest) = DOCUMENT.split_at(at + "    -".len());
    let written = format!("Here is the agent.\n```yaml\n{first}");
    let chunk = format!("```yaml\n{}```\n", rest.trim_start_matches(' ').replacen(" source", "    source", 1));
    let joined = join_continuation(&written, &chunk);
    assert!(!joined.contains("-```"), "{joined}");
    assert_eq!(joined.matches("```").count(), 2, "one fence opens it and one closes it: {joined}");
    assert_eq!(document_of(&joined)["graph"]["edges"].as_array().unwrap().len(), 2);
}

/// Round 29, call 14: the first part ended on `target:` (the space after it was trimmed) and the rest began with the
/// value: `target:country_list` is not YAML.
#[test]
fn a_continuation_that_starts_at_a_value_gets_the_space_the_first_part_lost() {
    let at = DOCUMENT.rfind("target: end").unwrap() + "target:".len();
    let (first, rest) = DOCUMENT.split_at(at);
    let written = format!("```yaml\n{first}");
    let chunk = format!("{}```\n", rest.trim_start());
    let joined = join_continuation(&written, &chunk);
    assert!(joined.contains("target: end"), "{joined}");
    assert_eq!(document_of(&joined)["graph"]["edges"][1]["target"], "end");
}

#[test]
fn a_continuation_that_repeats_the_end_of_the_first_part_is_not_written_twice() {
    let at = DOCUMENT.find("      target: end\n    - source").unwrap();
    let (first, rest) = DOCUMENT.split_at(at + "      target: end\n".len());
    let written = format!("```yaml\n{first}");
    // It starts again from the line before.
    let chunk = format!("      target: end\n{rest}```\n");
    let joined = join_continuation(&written, &chunk);
    assert_eq!(document_of(&joined)["graph"]["edges"].as_array().unwrap().len(), 2, "{joined}");
}

#[test]
fn a_clean_continuation_is_joined_as_it_was_and_one_that_cannot_be_mended_is_kept_plain() {
    let (first, rest) = DOCUMENT.split_at(DOCUMENT.find("  edges:").unwrap());
    let written = format!("```yaml\n{first}");
    let chunk = format!("{rest}```\n");
    assert_eq!(join_continuation(&written, &chunk), format!("{written}{chunk}"));
    // Nothing makes this a document: the plain join is what the repair rounds are given.
    assert_eq!(join_continuation("```yaml\nnot a doc", ": [broken"), "```yaml\nnot a doc: [broken");
}
