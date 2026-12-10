//! What one build of a new agent spends on models, in rupiah, against the limit of the build.
//!
//! The build command makes a [`Meter`] and runs the whole build inside [`metered`]: every call of the builder's model
//! (wrapped once in [`MeteredModel`]) adds its price to it, and the checks after the draft add the calls of the agent's
//! own trial run ([`Meter::add`]). The person sees the spend against the limit on the build screen ([`SpendNotice`]).
//!
//! The router does not say what a call cost, so the price is worked out from the tokens it reports and the list prices
//! of `build_spend.yaml` (an estimate; the wallet holds what was charged). Outside [`metered`] (a chat change, the
//! measuring harness) nothing is counted.
//!
//! The limit is kept by the steps that decide whether to spend more ([`Meter::allows`]): a round that would pass the
//! limit is not started, and one that would pass `confirm_above_idr` waits for the person's yes ([`Meter::ask`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures::future::BoxFuture;
use futures::StreamExt;
use graphrt_llm::{ChatDelta, ChatModel, ChatRequest, ChatStream, LlmError};
use serde::{Deserialize, Serialize};

const CONFIG: &str = include_str!("build_spend.yaml");

/// The list price of a model, in US dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(crate) struct Price {
    pub input: f64,
    pub output: f64,
    #[serde(default)]
    pub cache_read: f64,
    #[serde(default)]
    pub cache_write: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct Budget {
    pub with_example_files_idr: u64,
    pub without_example_files_idr: u64,
    pub confirm_above_idr: u64,
    pub repair_estimate_idr: u64,
}

/// `build_spend.yaml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct SpendConfig {
    pub budget: Budget,
    pub idr_per_usd: f64,
    pub models: BTreeMap<String, Price>,
    pub tiers: BTreeMap<String, String>,
    pub default_model: String,
}

impl Default for SpendConfig {
    /// The limits the owner chose (2026-12) and one price, for a file that does not read.
    fn default() -> Self {
        let sonnet = Price { input: 2.0, output: 10.0, cache_read: 0.1, cache_write: 2.5 };
        Self {
            budget: Budget {
                with_example_files_idr: 75_000,
                without_example_files_idr: 25_000,
                confirm_above_idr: 50_000,
                repair_estimate_idr: 6_000,
            },
            idr_per_usd: 33_000.0,
            models: BTreeMap::from([("claude-sonnet-5-5".to_owned(), sonnet)]),
            tiers: BTreeMap::new(),
            default_model: "claude-sonnet-5-5".to_owned(),
        }
    }
}

/// The config of the build spend.
pub(crate) fn config() -> &'static SpendConfig {
    static PARSED: OnceLock<SpendConfig> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<SpendConfig>(CONFIG).unwrap_or_else(|error| {
            log::error!("build_spend.yaml is not valid: {error}");
            SpendConfig::default()
        })
    })
}

/// The tokens of one call, as a provider reports them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Tokens {
    /// All prompt tokens, the cached ones included.
    pub prompt: u64,
    pub completion: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl From<&graphrt_core::Usage> for Tokens {
    fn from(usage: &graphrt_core::Usage) -> Self {
        Self {
            prompt: usage.prompt_tokens,
            completion: usage.completion_tokens,
            cache_read: u64::from(usage.cache_read_tokens),
            cache_write: u64::from(usage.cache_write_tokens),
        }
    }
}

impl SpendConfig {
    /// The price of `model` (a name the router or the person's provider knows, or a router tier).
    fn price_of(&self, model: &str) -> Price {
        let model = model.trim();
        let named = self.models.get(model).or_else(|| self.tiers.get(model).and_then(|name| self.models.get(name)));
        named.or_else(|| self.models.get(&self.default_model)).copied().unwrap_or(Price {
            input: 2.0,
            output: 10.0,
            cache_read: 0.1,
            cache_write: 2.5,
        })
    }

    /// What `tokens` of `model` cost, in rupiah.
    pub(crate) fn idr(&self, model: &str, tokens: Tokens) -> f64 {
        let price = self.price_of(model);
        let cached = tokens.cache_read.saturating_add(tokens.cache_write);
        let fresh = tokens.prompt.saturating_sub(cached);
        let per_million = |count: u64, usd: f64| count as f64 / 1_000_000.0 * usd;
        let usd = per_million(fresh, price.input)
            + per_million(tokens.cache_read, price.cache_read)
            + per_million(tokens.cache_write, price.cache_write)
            + per_million(tokens.completion, price.output);
        usd * self.idr_per_usd
    }

    /// The limit of a build, with or without example files.
    pub(crate) fn limit_idr(&self, with_example_files: bool) -> u64 {
        if with_example_files {
            self.budget.with_example_files_idr
        } else {
            self.budget.without_example_files_idr
        }
    }
}

/// What the build screen shows: the rupiah spent so far and the limit, and the question while the build waits for the
/// person's yes to spend more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendNotice {
    pub spent_idr: u64,
    pub limit_idr: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<SpendQuestion>,
}

/// "The build would pass Rp {above_idr}: spend up to Rp {upto_idr}?", answered with [`answer`] and its `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendQuestion {
    pub id: String,
    pub upto_idr: u64,
    pub above_idr: u64,
}

/// Whether the next round may be paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Allowance {
    Go,
    /// It would pass the amount above which the person is asked: ask first, up to this much.
    Ask {
        upto_idr: u64,
    },
    /// It would pass the limit.
    Stop,
}

#[derive(Debug, Default)]
struct State {
    spent_idr: f64,
    /// The person agreed to spend above `confirm_above_idr`.
    confirmed_above: bool,
    question: Option<SpendQuestion>,
    /// A round was not started because it would pass the limit.
    limit_reached: bool,
}

/// The spend of one build.
#[derive(Debug)]
pub struct Meter {
    limit_idr: u64,
    confirm_above_idr: u64,
    state: Mutex<State>,
}

impl Meter {
    /// The meter of a build, with the limit of `build_spend.yaml`.
    #[must_use]
    pub fn for_build(with_example_files: bool) -> Arc<Self> {
        let config = config();
        Self::with_limits(config.limit_idr(with_example_files), config.budget.confirm_above_idr)
    }

    #[must_use]
    pub(crate) fn with_limits(limit_idr: u64, confirm_above_idr: u64) -> Arc<Self> {
        Arc::new(Self { limit_idr, confirm_above_idr, state: Mutex::new(State::default()) })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Adds a call of `model` that used `tokens`.
    pub(crate) fn add(&self, model: &str, tokens: Tokens) {
        let idr = config().idr(model, tokens);
        let mut state = self.state();
        state.spent_idr += idr;
    }

    pub(crate) fn spent_idr(&self) -> f64 {
        self.state().spent_idr
    }

    pub(crate) fn limit_idr(&self) -> u64 {
        self.limit_idr
    }

    /// Whether a round that costs about `next_idr` may start.
    pub(crate) fn allows(&self, next_idr: f64) -> Allowance {
        let state = self.state();
        let after = state.spent_idr + next_idr.max(0.0);
        if after > self.limit_idr as f64 {
            Allowance::Stop
        } else if after > self.confirm_above_idr as f64 && !state.confirmed_above {
            Allowance::Ask { upto_idr: self.limit_idr }
        } else {
            Allowance::Go
        }
    }

    /// Notes that a round was not started because of the limit.
    pub(crate) fn mark_limit_reached(&self) {
        self.state().limit_reached = true;
    }

    /// Whether a round was not started because of the limit.
    pub(crate) fn limit_reached(&self) -> bool {
        self.state().limit_reached
    }

    /// What the screen shows now.
    #[must_use]
    pub fn notice(&self) -> SpendNotice {
        let state = self.state();
        SpendNotice {
            spent_idr: state.spent_idr.round() as u64,
            limit_idr: self.limit_idr,
            question: state.question.clone(),
        }
    }

    /// Asks the person whether the build may spend up to `upto_idr` and waits up to `wait` for the answer. `tell` is
    /// called once the question is up, so the screen shows it (the build command attaches [`Meter::notice`] to every
    /// progress message). No answer in time counts as no.
    pub(crate) async fn ask(&self, upto_idr: u64, wait: Duration, tell: impl FnOnce()) -> bool {
        let id = uuid::Uuid::new_v4().to_string();
        waiting().insert(id.clone(), None);
        self.state().question = Some(SpendQuestion { id: id.clone(), upto_idr, above_idr: self.confirm_above_idr });
        tell();
        let started = std::time::Instant::now();
        let yes = loop {
            if let Some(Some(answer)) = waiting().get(&id).copied() {
                break answer;
            }
            if started.elapsed() >= wait {
                break false;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        waiting().remove(&id);
        let mut state = self.state();
        state.question = None;
        state.confirmed_above |= yes;
        yes
    }
}

type Answers = HashMap<String, Option<bool>>;

fn waiting() -> std::sync::MutexGuard<'static, Answers> {
    static WAITING: OnceLock<Mutex<Answers>> = OnceLock::new();
    WAITING.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The person's answer to the question `id` ([`SpendQuestion`]); `false` when no build waits for it.
pub fn answer(id: &str, yes: bool) -> bool {
    match waiting().get_mut(id) {
        Some(slot) => {
            *slot = Some(yes);
            true
        }
        None => false,
    }
}

/// Whether a repair round of a draft may start in the build running now: always outside a build; inside one, when it
/// fits the limit, and above the amount that asks once the person said yes (`tell` shows the question). A round the
/// limit (or the person) stops is noted on the meter ([`Meter::limit_reached`]).
pub(crate) async fn may_repair(tell: impl FnOnce()) -> bool {
    let Some(meter) = current() else { return true };
    let allowed = match meter.allows(config().budget.repair_estimate_idr as f64) {
        Allowance::Go => true,
        Allowance::Stop => false,
        Allowance::Ask { upto_idr } => meter.ask(upto_idr, ASK_WAIT, tell).await,
    };
    if !allowed {
        meter.mark_limit_reached();
    }
    allowed
}

/// How long a build waits for the person's yes to spend above the amount that asks.
pub(crate) const ASK_WAIT: Duration = if cfg!(test) { Duration::from_secs(1) } else { Duration::from_secs(300) };

tokio::task_local! {
    static METER: Arc<Meter>;
}

/// Runs `future` with every builder call made inside it counted on `meter`. A task spawned inside does not inherit it.
pub async fn metered<F: std::future::Future>(meter: Arc<Meter>, future: F) -> F::Output {
    METER.scope(meter, future).await
}

/// The meter of the build running now, if any.
pub(crate) fn current() -> Option<Arc<Meter>> {
    METER.try_with(Arc::clone).ok()
}

/// A model whose calls are counted on the meter of the build they are made in (none outside [`metered`]).
#[derive(Debug)]
pub(crate) struct MeteredModel {
    inner: Arc<dyn ChatModel>,
}

impl MeteredModel {
    pub(crate) fn wrap(inner: Arc<dyn ChatModel>) -> Arc<dyn ChatModel> {
        Arc::new(Self { inner })
    }
}

/// What a stream said about its call, counted when the stream ends or is dropped.
struct Seen {
    meter: Arc<Meter>,
    model: String,
    priced: Mutex<Option<String>>,
    tokens: Mutex<Option<Tokens>>,
}

impl Drop for Seen {
    fn drop(&mut self) {
        let tokens = self.tokens.get_mut().map(Option::take).unwrap_or_default();
        let Some(tokens) = tokens else { return };
        let priced = self.priced.get_mut().map(Option::take).unwrap_or_default();
        self.meter.add(priced.as_deref().unwrap_or(&self.model), tokens);
    }
}

impl ChatModel for MeteredModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        let meter = current();
        let model = request.model.clone();
        Box::pin(async move {
            let stream = self.inner.chat(request).await?;
            let Some(meter) = meter else { return Ok(stream) };
            let seen = Arc::new(Seen { meter, model, priced: Mutex::new(None), tokens: Mutex::new(None) });
            let counted = stream.map(move |delta| {
                match &delta {
                    Ok(ChatDelta::Usage(usage)) => {
                        if let Ok(mut tokens) = seen.tokens.lock() {
                            *tokens = Some(Tokens::from(usage));
                        }
                    }
                    Ok(ChatDelta::Served(served)) => {
                        let name = served.priced_model.clone().or_else(|| served.tier.clone());
                        if let (Some(name), Ok(mut priced)) = (name, seen.priced.lock()) {
                            *priced = Some(name);
                        }
                    }
                    _ => {}
                }
                delta
            });
            let counted: ChatStream = Box::pin(counted);
            Ok(counted)
        })
    }

    fn default_max_tokens(&self) -> Option<u32> {
        self.inner.default_max_tokens()
    }

    fn param_dialect(&self) -> Option<graphrt_llm::params::ParamDialect> {
        self.inner.param_dialect()
    }
}

#[cfg(test)]
mod tests;
