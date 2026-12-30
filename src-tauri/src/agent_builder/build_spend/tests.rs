use std::sync::Arc;
use std::time::Duration;

use graphrt_llm::mock::MockModel;
use graphrt_llm::types::ServedBy;
use graphrt_llm::{ChatDelta, ChatModel, ChatRequest, FinishReason, Message};

use super::*;

fn tokens(prompt: u64, completion: u64) -> Tokens {
    Tokens { prompt, completion, ..Tokens::default() }
}

#[test]
fn the_config_reads_with_the_limits_the_owner_chose() {
    let config = config();
    assert_eq!(config.budget.with_example_files_idr, 75_000);
    assert_eq!(config.budget.without_example_files_idr, 25_000);
    assert_eq!(config.budget.confirm_above_idr, 50_000);
    assert!(config.models.contains_key("claude-haiku-5-5"), "the cheap model of the lite tier has a price");
    assert_eq!(config.limit_idr(true), 75_000);
    assert_eq!(config.limit_idr(false), 25_000);
}

/// The research report priced a first Opus draft of round 29 (38,000 in, 13,000 out) at about Rp 13,600.
#[test]
fn a_first_draft_costs_what_the_report_measured() {
    let idr = config().idr("claude-opus-5-5", tokens(38_000, 13_000));
    assert!((13_000.0..14_200.0).contains(&idr), "{idr}");
}

#[test]
fn cached_prompt_tokens_cost_a_tenth_and_unknown_models_cost_the_default() {
    let config = config();
    let fresh = config.idr("claude-sonnet-5-5", tokens(40_000, 0));
    let cached = config.idr("claude-sonnet-5-5", Tokens { prompt: 40_000, cache_read: 40_000, ..Tokens::default() });
    assert!(cached * 15.0 < fresh, "{cached} vs {fresh}");
    let unknown = config.idr("some-local-model", tokens(40_000, 0));
    assert!((unknown - fresh).abs() < 0.01, "an unknown model is priced as the default");
    let tier = config.idr("lite", tokens(40_000, 0));
    let haiku = config.idr("claude-haiku-5-5", tokens(40_000, 0));
    assert!((tier - haiku).abs() < 0.01, "a tier is priced as its model");
}

#[test]
fn the_meter_goes_then_asks_then_stops() {
    let meter = Meter::with_limits(75_000, 50_000);
    assert_eq!(meter.allows(12_000.0), Allowance::Go);
    meter.add("claude-opus-5-5", tokens(38_000, 13_000));
    meter.add("claude-opus-5-5", tokens(38_000, 13_000));
    meter.add("claude-opus-5-5", tokens(38_000, 13_000));
    // About Rp 40,800 spent: a round of 12,000 passes 50,000.
    assert_eq!(meter.allows(12_000.0), Allowance::Ask { upto_idr: 75_000 });
    assert_eq!(meter.allows(40_000.0), Allowance::Stop);
    let notice = meter.notice();
    assert_eq!(notice.limit_idr, 75_000);
    assert!((40_000..41_500).contains(&notice.spent_idr), "{notice:?}");
    assert!(notice.question.is_none());
}

#[tokio::test]
async fn a_yes_lets_the_build_spend_above_the_amount_that_asks() {
    let meter = Meter::with_limits(75_000, 0);
    let asking = meter.clone();
    let answered = tokio::spawn(async move {
        let mut asked = None;
        for _ in 0..50 {
            if let Some(question) = asking.notice().question {
                asked = Some(question);
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let question = asked.expect("the question is shown");
        assert_eq!(question.upto_idr, 75_000);
        assert!(answer(&question.id, true));
    });
    let mut told = false;
    assert!(meter.ask(75_000, Duration::from_secs(5), || told = true).await);
    answered.await.unwrap();
    assert!(told, "the screen was told");
    assert!(meter.notice().question.is_none(), "the question is gone once answered");
    assert_eq!(meter.allows(1_000.0), Allowance::Go, "agreed once for the build");
}

#[tokio::test]
async fn no_answer_in_time_is_a_no() {
    let meter = Meter::with_limits(75_000, 0);
    assert!(!meter.ask(75_000, Duration::from_millis(300), || {}).await);
    assert!(matches!(meter.allows(1_000.0), Allowance::Ask { .. }), "still asks next time");
    assert!(!answer("no-such-question", true), "an answer nobody waits for is refused");
}

fn reply_with_usage(priced: Option<&str>) -> Vec<ChatDelta> {
    let mut deltas = vec![ChatDelta::Text("ok".into()), ChatDelta::Finish(FinishReason::Stop)];
    if let Some(priced) = priced {
        deltas.push(ChatDelta::Served(ServedBy { priced_model: Some(priced.into()), ..ServedBy::default() }));
    }
    deltas.push(ChatDelta::Usage(graphrt_core::Usage {
        prompt_tokens: 38_000,
        completion_tokens: 13_000,
        total_tokens: 51_000,
        ..Default::default()
    }));
    deltas
}

async fn call(model: &Arc<dyn ChatModel>) {
    let request = ChatRequest::new("graphrt-auto".to_owned(), vec![Message::user("hi")]);
    let stream = model.chat(request).await.unwrap();
    graphrt_llm::collect(stream, |_| {}).await.unwrap();
}

#[tokio::test]
async fn a_metered_model_counts_calls_inside_a_build_only() {
    let mock = Arc::new(MockModel::new(vec![reply_with_usage(Some("claude-opus-5-5")), reply_with_usage(None)]));
    let model = MeteredModel::wrap(mock);
    let meter = Meter::with_limits(75_000, 50_000);
    metered(meter.clone(), call(&model)).await;
    let after_one = meter.spent_idr();
    assert!((13_000.0..14_200.0).contains(&after_one), "priced as the model the router named: {after_one}");
    // Outside the build nothing is counted.
    call(&model).await;
    assert!((meter.spent_idr() - after_one).abs() < 0.01);
}

#[test]
fn every_model_the_app_suggests_on_a_paid_provider_has_its_own_build_price() {
    let config = super::config();
    for (provider, model) in crate::model_lifecycle::suggested_models() {
        if !crate::engine::prices::is_paid_provider(&provider) {
            continue;
        }
        // The app knows no price for DeepSeek on purpose: there is none to copy.
        let Some((input, output)) = crate::engine::prices::list_price(&provider, &model) else {
            assert_eq!(provider, "deepseek", "{provider}/{model} has no list price");
            continue;
        };
        assert!(config.models.contains_key(&model), "{provider}/{model} has no price in build_spend.yaml");
        let price = &config.models[&model];
        assert_eq!((price.input, price.output), (input, output), "{model}: the same as engine/prices.rs");
    }
}
