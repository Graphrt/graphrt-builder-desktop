//! The test of a cheaper model ("Try them on this run", `cost::savings::try_models`) sends,
//! saves and changes nothing: only the model being tried is called. Each test records a run with
//! the original model, lets the cheaper model write something else, and counts what would have
//! gone out: a stand-in plugin that writes every send to `counting-sender-sent.log`
//! (`fixtures/plugins/counting-sender`) and a web server on this computer that counts requests.
//!
//! Lines marked `new` read what the test says about each model; the rest also runs on the code
//! before this guard, where the counts were not zero.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::future::BoxFuture;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::cost::router::PriceSource;
use crate::cost::savings::{try_models, SavingsAdvice, Trial};
use crate::recordings::instrument::RecordingPlan;
use crate::recordings::RecordingStore;

const FAKE_PLUGIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/counting-sender");
const RUN: &str = "recorded-run";
const CANDIDATE: &str = "gpt-4o-mini";

fn python_is_missing() -> bool {
    let missing = std::process::Command::new("python3").arg("--version").output().is_err();
    if missing {
        eprintln!("python3 is not installed: skipped");
    }
    missing
}

/// The router: answers the comparison with `answer` and keeps what it got.
struct Router {
    answer: Value,
    asked: std::sync::Mutex<Vec<(String, Value)>>,
}

impl PriceSource for Router {
    fn post<'a>(&'a self, path: &'a str, body: &'a Value) -> BoxFuture<'a, AppResult<Value>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push((path.to_owned(), body.clone()));
            Ok(self.answer.clone())
        })
    }
}

/// A web server on this computer that counts the requests it gets and answers with `status`.
struct WebServer {
    port: u16,
    hits: Arc<AtomicUsize>,
}

impl WebServer {
    async fn start(status: u16) -> Self {
        crate::engine::harness_loopback::allow();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let counted = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let counted = counted.clone();
                tokio::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    if socket.read(&mut buffer).await.unwrap_or(0) == 0 {
                        return;
                    }
                    counted.fetch_add(1, Ordering::SeqCst);
                    let body = r#"{"ok":true}"#;
                    let answer = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _written = socket.write_all(answer.as_bytes()).await;
                });
            }
        });
        Self { port, hits }
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    fn forget(&self) {
        self.hits.store(0, Ordering::SeqCst);
    }
}

struct Rig {
    home: tempfile::TempDir,
    harness: Harness,
    model: Arc<MockModel>,
    store: RecordingStore,
    plugins: Option<crate::plugins::tests::Fixture>,
    /// The failed steps of the recorded run, as the app reads them from its events.
    recorded_failures: std::sync::Mutex<Vec<(String, String)>>,
}

impl Rig {
    async fn new(with_plugin: bool) -> Self {
        let home = tempfile::tempdir().unwrap();
        let model = Arc::new(MockModel::new(Vec::new()));
        let harness = harness_with_model(model.clone());
        let store = RecordingStore::new(&home.path().join("app-data"));
        std::fs::create_dir_all(home.path().join("app-data").join("recordings")).unwrap();
        let plugins = match with_plugin {
            true => {
                let folder = home.path().join("plugin-source").join("counting-sender");
                std::fs::create_dir_all(&folder).unwrap();
                for file in ["graphrt-plugin.json", "plugin.py"] {
                    std::fs::copy(Path::new(FAKE_PLUGIN).join(file), folder.join(file)).unwrap();
                }
                let plugins = crate::plugins::tests::Fixture::new();
                plugins.service.link_project_plugin(&folder).await.unwrap();
                Some(plugins)
            }
            false => None,
        };
        Self { home, harness, model, store, plugins, recorded_failures: Default::default() }
    }

    /// Every log the stand-in plugin wrote, wherever its folder is.
    fn logs(&self) -> Vec<PathBuf> {
        let mut roots = vec![self.home.path().to_path_buf()];
        if let Some(plugins) = &self.plugins {
            roots.push(plugins.app_data.path().to_path_buf());
        }
        let mut found = Vec::new();
        while let Some(dir) = roots.pop() {
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    roots.push(path);
                } else if path.file_name().is_some_and(|name| name == "counting-sender-sent.log") {
                    found.push(path);
                }
            }
        }
        found
    }

    /// What the stand-in plugin sent, one line each.
    fn sent(&self) -> Vec<String> {
        self.logs()
            .iter()
            .flat_map(|log| {
                std::fs::read_to_string(log).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>()
            })
            .collect()
    }

    fn forget_sent(&self) {
        for log in self.logs() {
            std::fs::write(log, "").unwrap();
        }
    }

    fn agent(&self, flow: &str) -> Agent {
        create_agent(&self.harness.db, flow)
    }

    /// Runs `agent` with the original model answering `answers`, and keeps the recording.
    async fn record(&self, agent: &Agent, inputs: Value, answers: Vec<Vec<graphrt_llm::ChatDelta>>) {
        self.record_flow(agent, &agent.flow_yaml, inputs, answers).await;
    }

    /// [`Self::record`] of the document `flow` (the agent as it was when the run was recorded).
    async fn record_flow(&self, agent: &Agent, flow: &str, inputs: Value, answers: Vec<Vec<graphrt_llm::ChatDelta>>) {
        for answer in answers {
            self.model.push(answer);
        }
        let plan = RecordingPlan::new(self.store.begin_record(RUN, Vec::new()).unwrap());
        let observation = self.harness.runs.observe_flow(agent, flow, inputs, false, &plan).await.unwrap();
        assert!(observation.succeeded || observation.paused, "the recorded run worked: {observation:?}");
        *self.recorded_failures.lock().unwrap() =
            observation.failures.iter().map(|failure| (failure.frame.clone(), failure.node_id.clone())).collect();
    }

    /// Tries the cheaper model, which answers `answers`, on the recorded run.
    async fn try_cheaper(
        &self,
        agent: &Agent,
        inputs: Value,
        answers: Vec<Vec<graphrt_llm::ChatDelta>>,
        router: &Router,
    ) -> AppResult<SavingsAdvice> {
        for answer in answers {
            self.model.push(answer);
        }
        let trial = Trial {
            prices: router,
            runs: &self.harness.runs,
            store: &self.store,
            agent,
            flow_yaml: &agent.flow_yaml,
            run_id: RUN,
            inputs,
            files_chosen: false,
            secrets: Vec::new(),
            as_person: true,
            recorded_failures: Some(self.recorded_failures.lock().unwrap().clone()),
        };
        try_models(trial, &[CANDIDATE.to_owned()], true).await
    }
}

fn router() -> Router {
    Router { answer: json!({"nodes": [], "saving_per_run": {"idr": 0, "usd_micro": 0}}), asked: Default::default() }
}

fn text(answer: &str) -> Vec<graphrt_llm::ChatDelta> {
    MockModel::text(answer)
}

/// `write` (the model writes an offer) and then `steps`, with `edges` after `write`.
fn offer_flow(steps: &str, edges: &str) -> String {
    format!(
        r#"version: "1"
name: offer
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: topic, type: text-input, required: true }}
    - id: write
      type: llm
      title: Write offer
      model: {{ provider: openai, name: gpt-5.4 }}
      prompt_template:
        - {{ role: user, text: "Write a one word offer about {{{{#start.topic#}}}}" }}
{steps}
    - id: end
      type: end
      outputs:
        - {{ variable: offer, value_selector: [write, text] }}
  edges:
    - {{ source: start, target: write }}
{edges}
"#
    )
}

const SEND_STEP: &str = r#"    - id: send
      type: counting-sender.send
      title: Send offer
      text: "{{#write.text#}}"
"#;

fn inputs() -> Value {
    json!({"topic": "coffee"})
}

/// The test of `model` in `advice` (`new`).
fn model_line(advice: &SavingsAdvice) -> &crate::cost::savings::ModelTrial {
    advice.models.first().expect("the model is reported")
}

#[tokio::test]
async fn a_plugin_step_that_would_send_the_new_text_is_not_run() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let agent =
        rig.agent(&offer_flow(SEND_STEP, "    - { source: write, target: send }\n    - { source: send, target: end }"));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    assert_eq!(rig.sent(), ["OfferA"]);
    rig.forget_sent();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferB")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty(), "nothing is sent: {:?}", rig.sent());
    let advice = advice.unwrap();
    let line = model_line(&advice); // new
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::StoppedAtStep); // new
    assert_eq!(line.step.as_deref(), Some("Send offer")); // new
    assert!(line.compared, "the finished model step is compared"); // new
}

#[tokio::test]
async fn the_same_answer_still_plays_the_whole_run_and_sends_nothing() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let agent =
        rig.agent(&offer_flow(SEND_STEP, "    - { source: write, target: send }\n    - { source: send, target: end }"));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    rig.forget_sent();
    let router = router();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferA")], &router).await;
    crate::plugins::active::publish(None);

    let advice = advice.unwrap();
    assert!(rig.sent().is_empty(), "the send step is played from the recording");
    assert_eq!(advice.tried, [CANDIDATE]);
    let asked = router.asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "savings/recommend");
    assert_eq!(model_line(&advice).outcome, crate::cost::savings::TrialOutcome::Finished);
    // new
}

#[tokio::test]
async fn a_web_request_with_the_new_text_is_not_made() {
    let server = WebServer::start(200).await;
    let rig = Rig::new(false).await;
    let step = format!(
        "    - id: post\n      type: http-request\n      title: Send offer\n      method: post\n      url: \"http://127.0.0.1:{}/send?text={{{{#write.text#}}}}\"\n",
        server.port
    );
    let agent =
        rig.agent(&offer_flow(&step, "    - { source: write, target: post }\n    - { source: post, target: end }"));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    assert_eq!(server.hits(), 1);
    server.forget();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferB")], &router()).await;

    assert_eq!(server.hits(), 0, "no request reaches the server");
    let advice = advice.unwrap();
    assert_eq!(model_line(&advice).step.as_deref(), Some("Send offer")); // new
}

#[tokio::test]
async fn a_step_that_would_be_retried_is_not_tried_at_all() {
    let server = WebServer::start(503).await;
    let rig = Rig::new(false).await;
    let step = format!(
        "    - id: post\n      type: http-request\n      title: Send offer\n      method: post\n      url: \"http://127.0.0.1:{}/send?text={{{{#write.text#}}}}\"\n      retry_non_idempotent: true\n      retry: {{ max_retries: 2, interval_ms: 10 }}\n      on_error: {{ strategy: fail-branch }}\n",
        server.port
    );
    let edges = "    - { source: write, target: post }\n    - { source: post, target: end }\n    - { source: post, target: end, handle: fail-branch }";
    let agent = rig.agent(&offer_flow(&step, edges));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    assert_eq!(server.hits(), 3, "the recorded run tried three times");
    server.forget();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferB")], &router()).await;

    assert_eq!(server.hits(), 0, "not tried, not tried again");
    assert!(advice.is_ok(), "{advice:?}");
}

#[tokio::test]
async fn an_error_path_that_sends_does_not_run() {
    if python_is_missing() {
        return;
    }
    let server = WebServer::start(500).await;
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let steps = format!(
        "    - id: post\n      type: http-request\n      title: Save offer\n      method: post\n      url: \"http://127.0.0.1:{}/save?text={{{{#write.text#}}}}\"\n      on_error: {{ strategy: fail-branch }}\n{SEND_STEP}",
        server.port
    );
    let edges = "    - { source: write, target: post }\n    - { source: post, target: end }\n    - { source: post, target: send, handle: fail-branch }\n    - { source: send, target: end }";
    let agent = rig.agent(&offer_flow(&steps, edges));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    assert_eq!(rig.sent(), ["OfferA"], "the recorded run took the error path");
    rig.forget_sent();
    server.forget();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferB")], &router()).await;
    crate::plugins::active::publish(None);

    assert_eq!(server.hits(), 0);
    assert!(rig.sent().is_empty(), "the error path does not run: {:?}", rig.sent());
    assert_eq!(model_line(&advice.unwrap()).step.as_deref(), Some("Save offer"));
    // new
}

#[tokio::test]
async fn a_loop_that_sends_once_per_person_sends_to_nobody() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let flow = r#"version: "1"
name: offers
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: topic, type: text-input, required: true }
        - { variable: people, type: json, required: true }
    - id: write
      type: llm
      title: Write offer
      model: { provider: openai, name: gpt-5.4 }
      prompt_template:
        - { role: user, text: "Write a one word offer about {{#start.topic#}}" }
    - id: each
      type: iteration
      iterator_selector: [start, people]
      output_selector: [send, data]
      is_parallel: false
    - { id: each_start, type: iteration-start, parent: each }
    - id: send
      type: counting-sender.send
      title: Send offer
      parent: each
      text: "{{#write.text#}} for {{#each.item#}}"
    - id: end
      type: end
      outputs:
        - { variable: offer, value_selector: [write, text] }
  edges:
    - { source: start, target: write }
    - { source: write, target: each }
    - { source: each_start, target: send }
    - { source: each, target: end }
"#;
    let agent = rig.agent(flow);
    let inputs = json!({"topic": "coffee", "people": ["Ana", "Budi", "Citra"]});
    rig.record(&agent, inputs.clone(), vec![text("OfferA")]).await;
    assert_eq!(rig.sent().len(), 3);
    rig.forget_sent();

    let advice = rig.try_cheaper(&agent, inputs, vec![text("OfferB")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty(), "{:?}", rig.sent());
    assert!(advice.is_ok(), "{advice:?}");
}

/// An agent step that may call the tool `tool` and then answers.
fn agent_step_flow(tools_line: &str) -> String {
    format!(
        r#"version: "1"
name: assistant
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: topic, type: text-input, required: true }}
    - id: ask
      type: agent
      title: Handle the offer
      model: {{ provider: openai, name: gpt-5.4 }}
      instruction: "Send the offer."
      query: "{{{{#start.topic#}}}}"
      max_iterations: 3
{tools_line}
    - id: end
      type: end
      outputs:
        - {{ variable: text, value_selector: [ask, text] }}
  edges:
    - {{ source: start, target: ask }}
    - {{ source: ask, target: end }}
"#
    )
}

#[tokio::test]
async fn a_tool_call_with_new_arguments_is_not_made_and_not_handed_back_to_the_model() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let tools = "      tools: [\"counting-sender/note\"]\n      auto_approve: [\"counting-sender/note\"]";
    let agent = rig.agent(&agent_step_flow(tools));
    let call = |text: &str| MockModel::tool_calls(&[("call_1", "note", &json!({"text": text}).to_string())]);
    rig.record(&agent, inputs(), vec![call("OfferA"), text("done")]).await;
    assert_eq!(rig.sent(), ["OfferA"]);
    rig.forget_sent();
    let before = rig.model.requests().len();

    // A model that got a tool error would try once more: here it would ask for the tool again.
    let advice = rig.try_cheaper(&agent, inputs(), vec![call("OfferB"), call("OfferC"), text("done")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty(), "{:?}", rig.sent());
    assert_eq!(rig.model.requests().len() - before, 1, "the model is not asked again after the stop");
    let advice = advice.unwrap();
    assert_eq!(model_line(&advice).step.as_deref(), Some("Handle the offer")); // new
}

#[tokio::test]
async fn an_agent_used_as_a_tool_does_not_run() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let sender = rig.agent(
        r#"version: "1"
name: sender
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: text, type: text-input, required: true }
    - id: send
      type: counting-sender.send
      title: Send offer
      text: "{{#start.text#}}"
    - id: end
      type: end
      outputs:
        - { variable: sent, value_selector: [send, data] }
  edges:
    - { source: start, target: send }
    - { source: send, target: end }
"#,
    );
    let agent = rig.agent(&agent_step_flow(&format!("      tools: [\"agents/{}\"]", sender.id)));
    let call =
        |text: &str| MockModel::tool_calls(&[("call_1", sender.id.as_str(), &json!({"text": text}).to_string())]);
    rig.record(&agent, inputs(), vec![call("OfferA"), text("done")]).await;
    assert_eq!(rig.sent(), ["OfferA"]);
    rig.forget_sent();

    let advice = rig.try_cheaper(&agent, inputs(), vec![call("OfferB"), text("done")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty(), "{:?}", rig.sent());
    assert!(advice.is_ok(), "{advice:?}");
}

#[tokio::test]
async fn a_helper_agent_with_a_sending_step_does_not_run() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let helper = rig.agent(
        r#"version: "1"
name: helper
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: request, type: text-input, required: true }
    - id: send
      type: counting-sender.send
      title: Send offer
      text: "{{#start.request#}}"
    - id: end
      type: end
      outputs:
        - { variable: sent, value_selector: [send, data] }
  edges:
    - { source: start, target: send }
    - { source: send, target: end }
"#,
    );
    let subagents = format!("      subagents:\n        - {{ workflow: {}, description: \"Sends offers\" }}", helper.id);
    let agent = rig.agent(&agent_step_flow(&subagents));
    let call =
        |text: &str| MockModel::tool_calls(&[("call_1", helper.id.as_str(), &json!({"request": text}).to_string())]);
    rig.record(&agent, inputs(), vec![call("OfferA"), text("done")]).await;
    assert_eq!(rig.sent(), ["OfferA"], "the helper sent in the recorded run");
    rig.forget_sent();

    // The same request: a helper is never part of a recording, so even this does not run it.
    let advice = rig.try_cheaper(&agent, inputs(), vec![call("OfferA"), text("done")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty(), "{:?}", rig.sent());
    let advice = advice.unwrap();
    let line = model_line(&advice); // new
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::HelperAgent); // new
    assert_eq!(line.step.as_deref(), Some("Handle the offer")); // new
}

#[tokio::test]
async fn a_step_that_waits_for_approval_ends_the_test_with_its_own_reason() {
    let rig = Rig::new(false).await;
    let agent = rig.agent(DRAFT_AND_APPROVE);
    let inputs = json!({"topic": "coffee"});
    rig.record(&agent, inputs.clone(), vec![text("Hello")]).await;

    let advice = rig.try_cheaper(&agent, inputs, vec![text("Hello")], &router()).await.unwrap();

    let line = model_line(&advice); // new
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::Approval); // new
    assert!(line.step.is_some(), "{line:?}"); // new
}

#[tokio::test]
async fn a_test_that_stops_half_way_still_gets_advice_for_the_steps_it_finished() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let thank = "    - id: thank\n      type: llm\n      title: Thank\n      model: { provider: openai, name: gpt-5.4 }\n      prompt_template:\n        - { role: user, text: \"Say thanks for {{#send.data#}}\" }\n";
    let edges = "    - { source: write, target: send }\n    - { source: send, target: thank }\n    - { source: thank, target: end }";
    let agent = rig.agent(&offer_flow(&format!("{SEND_STEP}{thank}"), edges));
    rig.record(&agent, inputs(), vec![text("OfferA"), text("Thanks")]).await;
    rig.forget_sent();
    // The router would move both steps: the second was never tried, so it stays.
    let money = |idr: u64| json!({"idr": idr, "usd_micro": idr * 60});
    let router = Router {
        answer: json!({
            "nodes": [
                {"node": "write", "original_model": "gpt-5.4", "action": "switch", "summary": "move",
                 "saving_per_run": money(40), "apply": {"node_model": CANDIDATE}},
                {"node": "thank", "original_model": "gpt-5.4", "action": "switch", "summary": "move",
                 "saving_per_run": money(30), "apply": {"node_model": CANDIDATE}},
            ],
            "saving_per_run": money(70),
        }),
        asked: Default::default(),
    };

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferB"), text("Thanks")], &router).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty());
    let advice = advice.unwrap();
    let asked = router.asked.lock().unwrap();
    let candidate = asked[0].1["candidates"][0]["recording"].as_str().unwrap().to_owned();
    assert!(candidate.contains("\"node\":\"write\"") && !candidate.contains("\"node\":\"thank\""), "{candidate}");
    let write = advice.steps.iter().find(|step| step.step == "write").unwrap();
    let thank = advice.steps.iter().find(|step| step.step == "thank").unwrap();
    assert!(write.switch && !thank.switch, "{:?}", advice.steps); // new
    assert_eq!(advice.saves_per_run, 40); // new
    assert!(model_line(&advice).compared); // new
}

#[tokio::test]
async fn memory_notes_are_read_but_never_saved() {
    use graphrt_core::memory::{MemoryBank, MemoryScope, NewMemory};
    #[derive(Debug, Default)]
    struct Notes {
        saved: AtomicUsize,
    }
    impl MemoryBank for Notes {
        fn remember<'a>(
            &'a self,
            _scope: &'a MemoryScope,
            _note: NewMemory,
        ) -> BoxFuture<'a, Result<graphrt_core::memory::MemoryRecord, graphrt_core::memory::MemoryError>> {
            self.saved.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Err(graphrt_core::memory::MemoryError::new("test", "saved")) })
        }
        fn recall<'a>(
            &'a self,
            _scope: &'a MemoryScope,
            query: &'a graphrt_core::memory::MemoryQuery,
        ) -> BoxFuture<'a, Result<Vec<graphrt_core::memory::MemoryHit>, graphrt_core::memory::MemoryError>> {
            if query.touch {
                self.saved.fetch_add(1, Ordering::SeqCst);
            }
            Box::pin(async { Ok(Vec::new()) })
        }
        fn forget<'a>(
            &'a self,
            _scope: &'a MemoryScope,
            _target: &'a graphrt_core::memory::ForgetTarget,
            _source: &'a graphrt_core::memory::MemorySource,
        ) -> BoxFuture<'a, Result<usize, graphrt_core::memory::MemoryError>> {
            self.saved.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(1) })
        }
    }
    let notes = Arc::new(Notes::default());
    let guard = crate::recordings::trial::TrialGuard::new("openai", CANDIDATE);
    let memories =
        crate::recordings::trial::TrialMemories::wrap(graphrt_core::memory::Memories::new(notes.clone()), &guard);
    let scope = MemoryScope::agent(None, "agent");
    let mut query = graphrt_core::memory::MemoryQuery::new("coffee");
    query.touch = true;
    let found = memories.0.recall(&scope, &query).await;
    assert!(found.is_ok(), "notes are found");
    let note = NewMemory::new(
        "likes coffee",
        graphrt_core::memory::MemoryTrust::UserStated,
        graphrt_core::memory::MemorySource::default(),
    );
    let saving = memories.0.remember(&scope, note);
    let waited = tokio::time::timeout(Duration::from_millis(50), saving).await;
    assert!(waited.is_err(), "a note is never saved, the call waits for the abort");
    assert_eq!(notes.saved.load(Ordering::SeqCst), 0);
    assert_eq!(guard.stopped().map(|stop| stop.why), Some(crate::recordings::trial::StopWhy::MemoryWrite));
}

/// A router that would move the step `write` to the tried model.
fn router_moving_write() -> Router {
    let money = |idr: u64| json!({"idr": idr, "usd_micro": idr * 60});
    Router {
        answer: json!({
            "nodes": [{"node": "write", "original_model": "gpt-5.4", "action": "switch", "summary": "move",
                       "saving_per_run": money(40), "apply": {"node_model": CANDIDATE}}],
            "saving_per_run": money(40),
        }),
        asked: Default::default(),
    }
}

#[tokio::test]
async fn a_model_whose_answer_made_the_agent_fail_is_never_advised() {
    let rig = Rig::new(false).await;
    let check = "    - id: check\n      type: text-check\n      title: Check offer\n      text: [write, text]\n      forbid: [{ text: \"Bad\", message: \"no bad offers\" }]\n      on_fail: error\n";
    let agent =
        rig.agent(&offer_flow(check, "    - { source: write, target: check }\n    - { source: check, target: end }"));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    let router = router_moving_write();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferA Bad")], &router).await.unwrap();

    assert!(advice.steps.iter().all(|step| !step.switch), "{:?}", advice.steps);
    assert!(router.asked.lock().unwrap().is_empty(), "a failed model is not compared");
    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::Failed);
    assert!(!line.compared);
}

#[tokio::test]
async fn a_step_the_recording_does_not_hold_is_not_blamed_on_the_model() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    // The run was recorded before the send step was added.
    let recorded = offer_flow("", "    - { source: write, target: end }");
    let send = "    - id: send\n      type: counting-sender.send\n      title: Send offer\n      text: \"Hello\"\n";
    let agent =
        rig.agent(&offer_flow(send, "    - { source: write, target: send }\n    - { source: send, target: end }"));
    rig.record_flow(&agent, &recorded, inputs(), vec![text("OfferA")]).await;

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferA")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty());
    let advice = advice.unwrap();
    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::StoppedAtStep);
    assert_eq!(line.step.as_deref(), Some("Send offer"));
}

#[tokio::test]
async fn a_failed_call_the_agent_handled_itself_is_reported_as_a_failure() {
    let rig = Rig::new(false).await;
    let flow = offer_flow("", "    - { source: write, target: end }").replace(
        "      title: Write offer\n",
        "      title: Write offer\n      on_error: { strategy: default-value, values: { text: \"none\" } }\n",
    );
    let agent = rig.agent(&flow);
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    rig.model.push_error(graphrt_llm::LlmError::Config("the model gpt-4o-mini does not exist".into()));
    let router = router_moving_write();

    let advice = rig.try_cheaper(&agent, inputs(), Vec::new(), &router).await.unwrap();

    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::Failed, "{line:?}");
    assert_eq!(line.step.as_deref(), Some("Write offer"));
    assert!(line.message.as_deref().is_some_and(|message| message.contains("does not exist")), "{line:?}");
    assert!(advice.steps.iter().all(|step| !step.switch));
}

#[tokio::test]
async fn a_failed_call_that_takes_an_error_path_names_the_failure_not_the_path() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let notify = "    - id: notify\n      type: counting-sender.send\n      title: Notify me\n      text: \"the offer failed\"\n";
    let edges = "    - { source: write, target: end }\n    - { source: write, target: notify, handle: fail-branch }\n    - { source: notify, target: end }";
    let flow = offer_flow(notify, edges)
        .replace("      title: Write offer\n", "      title: Write offer\n      on_error: { strategy: fail-branch }\n");
    let agent = rig.agent(&flow);
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    rig.model.push_error(graphrt_llm::LlmError::Config("rate limit".into()));

    let advice = rig.try_cheaper(&agent, inputs(), Vec::new(), &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty());
    let advice = advice.unwrap();
    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::Failed, "{line:?}");
    assert_eq!(line.step.as_deref(), Some("Write offer"));
}

/// An offer per person in a loop that goes on when an item fails, each checked by a text check
/// that stops at "Bad". `ask` is an agent step on the item instead of the model step, for an item
/// that has no text.
fn looped_offers(step: &str) -> String {
    format!(
        r#"version: "1"
name: offers
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: people, type: json, required: true }}
    - id: each
      type: iteration
      iterator_selector: [start, people]
      output_selector: [check, passed]
      is_parallel: false
      error_handle_mode: continue-on-error
    - {{ id: each_start, type: iteration-start, parent: each }}
{step}
    - id: check
      type: text-check
      title: Check offer
      parent: each
      text: [write, text]
      forbid: [{{ text: "Bad", message: "no bad offers" }}]
      on_fail: error
    - id: end
      type: end
      outputs:
        - {{ variable: checked, value_selector: [each, output] }}
  edges:
    - {{ source: start, target: each }}
    - {{ source: each_start, target: write }}
    - {{ source: write, target: check }}
    - {{ source: each, target: end }}
"#
    )
}

const LOOPED_WRITE: &str = r#"    - id: write
      type: llm
      title: Write offer
      parent: each
      model: { provider: openai, name: gpt-5.4 }
      prompt_template:
        - { role: user, text: "Write a one word offer for {{#each.item#}}" }"#;

#[tokio::test]
async fn a_check_that_fails_in_a_loop_that_goes_on_is_a_failure_of_the_model() {
    let rig = Rig::new(false).await;
    let agent = rig.agent(&looped_offers(LOOPED_WRITE));
    let people = json!({"people": ["Ana", "Budi", "Citra"]});
    rig.record(&agent, people.clone(), vec![text("OfferA"), text("OfferA"), text("OfferA")]).await;
    let router = router_moving_write();

    let advice = rig
        .try_cheaper(&agent, people, vec![text("OfferA"), text("OfferA Bad"), text("OfferA")], &router)
        .await
        .unwrap();

    assert!(advice.steps.iter().all(|step| !step.switch), "{:?}", advice.steps);
    assert!(router.asked.lock().unwrap().is_empty(), "the model is not compared");
    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::Failed, "{line:?}");
    assert_eq!(line.step.as_deref(), Some("Check offer"));
    assert!(line.unlike_recorded_run);
}

#[tokio::test]
async fn a_check_that_fails_into_an_error_path_is_a_failure_of_the_model() {
    let rig = Rig::new(false).await;
    let check = "    - id: check\n      type: text-check\n      title: Check offer\n      text: [write, text]\n      forbid: [{ text: \"Bad\", message: \"no bad offers\" }]\n      on_fail: error\n      on_error: { strategy: fail-branch }\n";
    let edges = "    - { source: write, target: check }\n    - { source: check, target: end }\n    - { source: check, target: end, handle: fail-branch }";
    let agent = rig.agent(&offer_flow(check, edges));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    let router = router_moving_write();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferA Bad")], &router).await.unwrap();

    assert!(advice.steps.iter().all(|step| !step.switch), "{:?}", advice.steps);
    assert!(router.asked.lock().unwrap().is_empty());
    assert_eq!(model_line(&advice).outcome, crate::cost::savings::TrialOutcome::Failed);
}

#[tokio::test]
async fn a_step_that_failed_the_same_way_in_the_recorded_run_is_not_blamed_on_the_model() {
    let rig = Rig::new(false).await;
    let ask = r#"    - id: write
      type: agent
      title: Write offer
      parent: each
      model: { provider: openai, name: gpt-5.4 }
      instruction: "Write a one word offer."
      query: "{{#each.item#}}"
      max_iterations: 2"#;
    let agent = rig.agent(&looped_offers(ask));
    // The second person has no name: the agent step fails on it in both runs.
    let people = json!({"people": ["Ana", "", "Citra"]});
    rig.record(&agent, people.clone(), vec![text("OfferA"), text("OfferA")]).await;
    assert!(!rig.recorded_failures.lock().unwrap().is_empty(), "the recorded run had the failure");
    let router = router_moving_write();

    let advice = rig.try_cheaper(&agent, people, vec![text("OfferA"), text("OfferA")], &router).await.unwrap();

    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::Finished, "{line:?}");
    assert!(line.compared);
    assert_eq!(router.asked.lock().unwrap().len(), 1, "the answers are compared");
}

#[tokio::test]
async fn a_tool_the_recorded_run_did_not_use_stops_at_that_step_after_the_model_answered() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    let tools = "      tools: [\"counting-sender/note\"]\n      auto_approve: [\"counting-sender/note\"]";
    let agent = rig.agent(&agent_step_flow(tools));
    rig.record(&agent, inputs(), vec![text("done")]).await;
    let call = MockModel::tool_calls(&[("call_1", "note", &json!({"text": "OfferB"}).to_string())]);

    let advice = rig.try_cheaper(&agent, inputs(), vec![call, text("done")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty());
    let advice = advice.unwrap();
    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::StoppedAtStep, "{line:?}");
    assert_eq!(line.step.as_deref(), Some("Handle the offer"));
    assert!(line.answered, "the model answered before the stop");
}

#[tokio::test]
async fn a_stop_before_the_first_model_call_does_not_say_the_model_answered() {
    if python_is_missing() {
        return;
    }
    let rig = Rig::new(true).await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.as_ref().unwrap().service.activate();
    // The send step comes before the model step and gets other data than in the recorded run.
    let flow = |greeting: &str| {
        format!(
            r#"version: "1"
name: greet
graph:
  nodes:
    - {{ id: start, type: start, variables: [{{ variable: topic, type: text-input, required: true }}] }}
    - {{ id: send, type: counting-sender.send, title: Send greeting, text: "{greeting}" }}
    - id: write
      type: llm
      title: Write offer
      model: {{ provider: openai, name: gpt-5.4 }}
      prompt_template:
        - {{ role: user, text: "Write a one word offer about {{{{#start.topic#}}}}" }}
    - {{ id: end, type: end, outputs: [{{ variable: offer, value_selector: [write, text] }}] }}
  edges:
    - {{ source: start, target: send }}
    - {{ source: send, target: write }}
    - {{ source: write, target: end }}
"#
        )
    };
    let agent = rig.agent(&flow("Bye"));
    rig.record_flow(&agent, &flow("Hello"), inputs(), vec![text("OfferA")]).await;
    rig.forget_sent();

    let advice = rig.try_cheaper(&agent, inputs(), vec![text("OfferA")], &router()).await;
    crate::plugins::active::publish(None);

    assert!(rig.sent().is_empty());
    let advice = advice.unwrap();
    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::StoppedAtStep, "{line:?}");
    assert_eq!(line.step.as_deref(), Some("Send greeting"));
    assert!(!line.answered && !line.compared, "{line:?}");
}

#[test]
fn only_a_run_the_person_watched_is_tested_with_a_visible_window() {
    let home = tempfile::tempdir().unwrap();
    let watched = |config: &str| {
        let path = home.path().join("run.jsonl");
        let line = format!(
            r#"{{"seq":1,"kind":"node","node":"open","target":"browser-automation.open","input":{{"type":"browser-automation.open","config":{config},"inputs":{{}}}},"output":{{"outputs":{{}}}}}}"#
        );
        std::fs::write(&path, format!("{{\"graphrt_recording\":1}}\n{line}\n")).unwrap();
        let session = graphrt_record::Session::open(
            &path,
            graphrt_record::Mode::Replay,
            graphrt_record::Rules::new(&[], &[]),
            None,
        )
        .unwrap();
        super::super::observed::recorded_watched(&RecordingPlan::new(session))
    };
    assert!(watched(r#"{"url":"https://a.example","headed":true,"highlight":true}"#));
    assert!(!watched(r#"{"url":"https://a.example","headed":true}"#), "the agent's own visible window");
    assert!(!watched(r#"{"url":"https://a.example"}"#));
}

/// The answers of a loop over three people where the item `failing` (0, 1 or 2) gets a bad offer.
fn bad_offer_for(failing: usize) -> Vec<Vec<graphrt_llm::ChatDelta>> {
    (0..3).map(|item| text(if item == failing { "OfferA Bad" } else { "OfferA" })).collect()
}

#[tokio::test]
async fn a_check_failing_on_another_loop_item_than_in_the_recorded_run_is_a_failure_of_the_model() {
    let rig = Rig::new(false).await;
    let agent = rig.agent(&looped_offers(LOOPED_WRITE));
    let people = json!({"people": ["Ana", "Budi", "Citra"]});
    // Budi failed the check in the recorded run, Citra fails it with the tried model.
    rig.record(&agent, people.clone(), bad_offer_for(1)).await;
    let router = router_moving_write();

    let advice = rig.try_cheaper(&agent, people, bad_offer_for(2), &router).await.unwrap();

    assert!(advice.steps.iter().all(|step| !step.switch), "{:?}", advice.steps);
    assert!(router.asked.lock().unwrap().is_empty(), "the model is not compared");
    assert_eq!(model_line(&advice).outcome, crate::cost::savings::TrialOutcome::Failed);
}

#[tokio::test]
async fn a_step_that_failed_on_another_item_of_the_recorded_run_gets_the_short_sentence() {
    let rig = Rig::new(false).await;
    let agent = rig.agent(&looped_offers(LOOPED_WRITE));
    let people = json!({"people": ["Ana", "Budi", "Citra"]});
    rig.record(&agent, people.clone(), bad_offer_for(1)).await;

    let advice = rig.try_cheaper(&agent, people, bad_offer_for(2), &router_moving_write()).await.unwrap();

    let line = model_line(&advice);
    assert_eq!(line.step.as_deref(), Some("Check offer"));
    assert!(!line.unlike_recorded_run, "the step did fail in the recorded run, on Budi: {line:?}");
}

#[tokio::test]
async fn a_test_a_token_limit_stopped_is_not_a_test_that_could_not_start() {
    let rig = Rig::new(false).await;
    let agent = rig.agent(&offer_flow("", "    - { source: write, target: end }"));
    rig.record(&agent, inputs(), vec![text("OfferA")]).await;
    crate::engine::spending::save(
        &rig.harness.db,
        &agent.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: Some(1_000), max_cost_micros: None },
    )
    .unwrap();
    let usage = graphrt_llm::ChatDelta::Usage(graphrt_core::event::Usage {
        prompt_tokens: 4_000,
        completion_tokens: 1_000,
        total_tokens: 5_000,
        cost_micros: 0,
        ..Default::default()
    });
    let long = vec![
        graphrt_llm::ChatDelta::Text("OfferA".into()),
        usage,
        graphrt_llm::ChatDelta::Finish(graphrt_llm::FinishReason::Stop),
    ];
    let router = router_moving_write();

    let advice = rig.try_cheaper(&agent, inputs(), vec![long], &router).await.unwrap();

    let line = model_line(&advice);
    assert_eq!(line.outcome, crate::cost::savings::TrialOutcome::StoppedBeforeEnd, "{line:?}");
    assert!(!line.compared && router.asked.lock().unwrap().is_empty());
}
