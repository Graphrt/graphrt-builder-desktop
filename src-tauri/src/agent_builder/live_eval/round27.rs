//! Round 27's agents, through the build and the run with no real model.
//!
//! Round 27 measured the builder through the router once: p2 ran to a deck whose narrative boxes held raw figures
//! ("CRM customer share 0.1773", "GMV local 4225942346.2"), the question about the campaign slides reached the person
//! without its question, and p1 ended with a deck map written as one line of JSON that nothing took for a map. These
//! tests give the build the documents of that round (`round27_fixtures`, the final documents the builder kept) as the
//! model's replies and run what comes out to the deck: the plugins of the app, a scripted model for the narrative.
//! They need the dataset (`GRAPHRT_REPORT_DATA`), the plugins in the app's data folder and node; without them they
//! say so and pass.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::fixture_run::{plugin_folder, Quiet, Scripted};
use super::report::{data_dir_if_set, report_inputs, run_report};
use crate::agent_files::AgentFiles;
use crate::credentials::CredentialStore;
use crate::engine::RunManager;
use crate::storage::models::AgentKind;
use crate::storage::Database;

/// p1 of round 27 as the build kept it (its deck map is `'{"version":1,"slides":[...]}'`, a text).
const P1: &str = include_str!("../round27_fixtures/p1-agent.yaml");
/// p2 of round 27 (five turns) as the build kept it.
const P2: &str = include_str!("../round27_fixtures/p2-agent.yaml");

const FILES: [&str; 5] = [
    "template-detail-report.xlsx",
    "monthly-segment-campaign.xlsx",
    "raw-transactions.csv",
    "sku-2026-10.parquet",
    "aurora-mbr-2026-09.pptx",
];

/// The plugins linked into a rig and the dataset, or `None` (with a word on why) on a computer that has none.
async fn rig() -> Option<(crate::plugins::tests::Fixture, std::path::PathBuf)> {
    let plugins = ["duckdb", "excel-csv", "local-files", "pptx-template"];
    let (Some(data), true) =
        (data_dir_if_set(), plugins.iter().all(|name| plugin_folder(name).join("graphrt-plugin.json").is_file()))
    else {
        eprintln!("the dataset or a plugin of the agent is not on this computer: skipped");
        return None;
    };
    if std::process::Command::new("node").arg("--version").output().is_err() {
        eprintln!("node is not installed here: skipped");
        return None;
    }
    let rig = crate::plugins::tests::Fixture::new();
    for name in plugins {
        rig.service.link_project_plugin(&plugin_folder(name)).await.unwrap();
    }
    rig.service.activate();
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    Some((rig, data))
}

fn builder_replying(replies: &[String]) -> (Arc<MockModel>, super::super::BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = super::super::BuilderModel {
        model: mock.clone(),
        choice: super::super::ModelChoice {
            provider: crate::credentials::ModelProvider::Anthropic,
            name: "claude-haiku-4-5".into(),
        },
        available_providers: vec!["anthropic".into()],
    };
    (mock, builder)
}

fn reply(document: &str) -> String {
    format!("This builds the monthly CRM report.\nAgent name: CRM report\n```yaml\n{document}```\n")
}

/// `document` with the model steps served by the scripted model (as `openai`), and the steps of plugins this computer
/// does not have taken out (the findings file of p1 is written by `text-compare`).
fn for_the_rig(document: &str) -> String {
    let mut parsed: serde_json::Value = serde_saphyr::from_str(document).unwrap();
    let mut gone: Vec<String> = Vec::new();
    for node in parsed.pointer_mut("/graph/nodes").and_then(|nodes| nodes.as_array_mut()).unwrap() {
        if node["type"] == "llm" {
            node["model"] = serde_json::json!({ "provider": "openai", "name": "gpt-4o-mini" });
        }
        if node["type"] == "text-compare.render_report" || node["id"] == "save_qc_report" {
            gone.push(node["id"].as_str().unwrap().to_owned());
        }
    }
    parsed["graph"]["nodes"].as_array_mut().unwrap().retain(|node| !gone.iter().any(|id| node["id"] == id.as_str()));
    for node in parsed["graph"]["nodes"].as_array_mut().unwrap() {
        if node["type"] == "end" {
            if let Some(outputs) = node.get_mut("outputs").and_then(|outputs| outputs.as_array_mut()) {
                outputs.retain(|output| output["variable"] != "qc_report_file");
            }
        }
    }
    let edges = parsed["graph"]["edges"].as_array_mut().unwrap();
    let before = edges.len();
    edges.retain(|edge| !gone.iter().any(|id| edge["source"] == id.as_str() || edge["target"] == id.as_str()));
    if edges.len() != before {
        edges.push(serde_json::json!({ "source": "fill_deck", "target": "end" }));
    }
    serde_saphyr::to_string(&parsed).unwrap()
}

/// The texts of one slide of the deck the run made.
fn slide_texts(deck: &str, slide: u32) -> Vec<String> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(deck).unwrap()).unwrap();
    let mut xml = String::new();
    let Ok(mut part) = zip.by_name(&format!("ppt/slides/slide{slide}.xml")) else { return Vec::new() };
    part.read_to_string(&mut xml).unwrap();
    xml.split("<a:t>").skip(1).filter_map(|part| part.split("</a:t>").next()).map(str::to_owned).collect()
}

/// What the narrative step answers: first the raw figures the facts hold, then, when it is asked again, the same
/// entries as a report writes them. `codes` is the deck's code of each country.
fn narrative(codes: &[&str], raw: bool) -> String {
    narrative_of(codes, Some(raw))
}

/// [`narrative`], or with no figure in the entries (`None`) for an agent whose number check names the owner of each figure.
fn narrative_of(codes: &[&str], raw: Option<bool>) -> String {
    let raw_figures = raw.unwrap_or(false);
    let entry = |code: &&str| {
        let status = if raw.is_none() {
            format!("{code} had a steady month for its CRM channels.")
        } else if raw_figures {
            format!("{code} has 2600 customers and 2987 orders with GMV local 4225942346.2. CRM customer share 0.1773 and CRM sales share 0.1705. CRM sales change is down 0.1515.")
        } else {
            format!("{code} has 2,600 customers and 2,987 orders with sales of IDR 4,225,942,346. CRM customer share is 17.73% and CRM sales share 17.05%. CRM sales are down by 15%.")
        };
        serde_json::json!({ "title": format!("Country {code}"), "code": code, "status": status,
            "overall": status, "campaign": "Run the Payday campaign again.", "segment": "Keep the new customers.", "sku": "Push the top SKU." })
    };
    let items: Vec<serde_json::Value> = codes.iter().map(entry).collect();
    serde_json::json!({
        "summary": if raw_figures { "CRM customer share 0.1773 in October 2026 across the five markets." } else if raw.is_none() { "The CRM channels of October 2026 across the five markets." } else { "CRM customer share is 17.73% in October 2026 across the five markets." },
        "items": items,
        "countries": items,
        "segments": [{ "df_segment": "All", "segment": "All", "text": "Customers are steady." }],
        "summary_lines": codes.iter().map(|code| format!("Aurora Run {code}: CRM customers held steady.")).collect::<Vec<_>>().join("\n"),
        "closing_advice": "Shift budget to the campaigns with the best conversion and refresh the weakest one.",
    })
    .to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_round_27_p2_agent_asks_the_campaign_question_whole_and_runs_to_a_deck_with_figures_as_a_report_writes_them(
) {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let Some((rig, data)) = rig().await else { return };
    assert!(!data.exists(), "proof: this test fails on purpose where the dataset is (never merge)");
    let paths: Vec<String> = FILES.iter().map(|name| data.join(name).display().to_string()).collect();
    let (mock, builder) = builder_replying(&[reply(P2), reply(P2)]);
    let db = Arc::new(Database::open_in_memory().unwrap());
    let request = super::super::BuildRequest {
        description: "I want a monthly report on how our CRM channels performed. We have an Excel file with the numbers per country.".into(),
        kind: Some(AgentKind::Task),
        example_files: paths.clone(),
        ..Default::default()
    };
    // Trials other tests left for the same files are not this build's.
    let _ = crate::agent_builder::dry_run::take_records(&paths);
    let built = super::super::build_agent_with_model(&db, &builder, request, &|_| {}).await;
    for (n, request) in mock.requests().iter().enumerate().skip(1) {
        eprintln!(
            "R27-P2-REPAIR {n}: {}",
            request.messages.last().unwrap().text().chars().take(700).collect::<String>()
        );
    }
    let agent = built.unwrap();
    // The report of the round reads that the trial run ran on the example files (and what it installed first).
    let trials = super::print_trials("round27 p2", &paths);
    assert!(trials.iter().all(|trial| trial.status == "ran"), "the plugins are there, the trial runs: {trials:?}");
    assert!(!trials.is_empty());
    let said =
        db.list_builder_messages(&agent.id).unwrap().last().and_then(|m| m.explanation.clone()).unwrap_or_default();
    // The question reaches the person with the sentences that ask (round 27: only the first sentence was left).
    assert!(said.contains("show the best and the worst campaign of each country"), "{said}");
    assert!(said.contains("Which figure puts the campaigns in order"), "the question is whole: {said}");
    assert!(said.contains("And which column is the topic?"), "{said}");
    // The narrative step is told how figures are written and checked for raw ones.
    assert!(agent.flow_yaml.contains("NUMBER FORMAT"), "the instruction names the format of figures");
    assert!(agent.flow_yaml.contains("raw_ratio") && agent.flow_yaml.contains("raw_number"));

    // The person answers: the model writes the step of the best and the worst campaign (made-up campaigns here).
    let answered = {
        let mut document: serde_json::Value = serde_saphyr::from_str(&agent.flow_yaml).unwrap();
        let rows: Vec<String> = ["ID", "PH", "MY", "SG", "VN"]
            .iter()
            .map(|code| {
                format!(
                    "('{code}', '20261001_EDM_{code}_Best Campaign', 'Payday', '61.20%', '3.10%', '0.900%', '20261002_EDM_{code}_Worst Campaign', 'Birthday', '21.20%', '0.40%', '0.050%')"
                )
            })
            .collect();
        let sql = format!(
            "SELECT {{'campaign_slides': coalesce((SELECT list({{'code': code, 'best': {{'name': bn, 'topic': bt, 'open_rate': bo, 'ctr': bc, 'conversion': bv}}, 'worst': {{'name': wn, 'topic': wt, 'open_rate': wo, 'ctr': wc, 'conversion': wv}}}}) FROM (VALUES {}) AS t(code, bn, bt, bo, bc, bv, wn, wt, wo, wc, wv)), [])}} AS value",
            rows.join(", ")
        );
        let nodes = document["graph"]["nodes"].as_array_mut().unwrap();
        nodes.push(serde_json::json!({ "id": "campaign_slides", "type": "duckdb.query", "title": "Best and worst campaign", "sql": sql }));
        let edges = document["graph"]["edges"].as_array_mut().unwrap();
        edges.push(serde_json::json!({ "source": "start", "target": "campaign_slides" }));
        edges.push(serde_json::json!({ "source": "campaign_slides", "target": "fill_deck" }));
        serde_saphyr::to_string(&document).unwrap()
    };
    mock.push(MockModel::text(&format!(
        "I added the best and the worst campaign by the figure you named.\n```yaml\n{answered}```\n"
    )));
    let revision = super::super::revise_agent_with_model(
        &db,
        &builder,
        &agent.id,
        "About the campaign slides: put the campaigns in order by `Total Unique Customer` (the highest is the best) and the topic is the column `Type`.",
        &|_| {},
    )
    .await
    .unwrap();
    assert!(!revision.explanation.contains("Which figure puts the campaigns in order"), "{}", revision.explanation);
    assert!(
        revision.agent.flow_yaml.contains("best and worst campaign of each country"),
        "the app's rule fills the boxes"
    );

    // The run: the narrative first writes raw figures, is asked again by the check, and writes them as a report does.
    let codes = ["ID", "PH", "MY", "SG", "VN"];
    let model = Arc::new(MockModel::new(vec![
        MockModel::text(&narrative(&codes, true)),
        MockModel::text(&narrative(&codes, false)),
        MockModel::text(&narrative(&codes, false)),
    ]));
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    db.update_agent_flow(&agent.id, &for_the_rig(&revision.agent.flow_yaml), "rig").unwrap();
    let agent = db.get_agent(&agent.id).unwrap();
    let rates =
        "country,currency,rate_to_usd\nID,IDR,0.000061\nPH,PHP,0.017\nMY,MYR,0.21\nSG,SGD,0.75\nVN,VND,0.00004\n";
    crate::projects::built::save_markets(&db, &agent.id, rates).unwrap();
    let app_data = tempfile::tempdir().unwrap();
    crate::projects::built::attach(&db, app_data.path(), &agent).unwrap();
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model.clone())))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let inputs = report_inputs(&agent.flow_yaml, &data);
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();
    eprintln!("R27-P2-RUN {} {:?} model calls {}", outcome.status, outcome.error, model.requests().len());
    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    assert!(model.requests().len() >= 2, "the raw figures were sent back to the model");
    let asked_again = model.requests()[1].messages.last().unwrap().text();
    assert!(asked_again.contains("percentage") || asked_again.contains("thousand separator"), "{asked_again}");
    let deck = outcome.outputs["deck"].as_str().unwrap_or_default().to_owned();
    assert!(deck.ends_with(".pptx"), "{}", outcome.outputs);
    let all: Vec<String> = (1..=8).flat_map(|slide| slide_texts(&deck, slide)).collect();
    assert!(all.iter().any(|text| text.contains("17.73%")), "the narrative boxes hold formatted figures: {all:?}");
    assert!(
        !all.iter().any(|text| text.contains("0.1773") || text.contains("4225942346.2")),
        "no raw figure reached the deck: {all:?}"
    );
    // The campaign boxes of slide 4 are filled from the answer.
    let campaigns = slide_texts(&deck, 4);
    assert!(campaigns.iter().any(|text| text.contains("Best Campaign")), "slide 4: {campaigns:?}");
    assert!(
        campaigns.iter().any(|text| text.contains("Payday")),
        "the topic comes from the column the person named: {campaigns:?}"
    );
    crate::plugins::active::publish(None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_round_27_p1_agent_keeps_its_deck_map_as_a_map_and_runs_to_the_deck() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let Some((rig, data)) = rig().await else { return };
    // The document of the build is as the model wrote it last: the map is one line of JSON.
    assert!(P1.contains("map: \"{\\\"version\\\":1"), "the fixture has the map as a text");
    let paths: Vec<String> = FILES.iter().map(|name| data.join(name).display().to_string()).collect();
    let (mock, builder) = builder_replying(&[reply(P1), reply(P1), reply(P1), reply(P1)]);
    let db = Arc::new(Database::open_in_memory().unwrap());
    let request = super::super::BuildRequest {
        description: "Tiap tanggal 3 jam 9 pagi saya perlu report CRM bulanan buat brand Aurora Run di lima negara. Narasinya Bahasa Inggris, tanpa titik koma.".into(),
        kind: Some(AgentKind::Task),
        example_files: paths.clone(),
        ..Default::default()
    };
    // Trials other tests left for the same files are not this build's.
    let _ = crate::agent_builder::dry_run::take_records(&paths);
    let built = super::super::build_agent_with_model(&db, &builder, request, &|_| {}).await;
    for (n, request) in mock.requests().iter().enumerate().skip(1) {
        eprintln!(
            "R27-P1-REPAIR {n}: {}",
            request.messages.last().unwrap().text().chars().take(700).collect::<String>()
        );
    }
    let agent = built.unwrap();
    let trials = super::print_trials("round27 p1", &paths);
    // The trial ran, or the report says why it did not: p1 has a step of `text-compare`, which this rig does not have.
    assert!(!trials.is_empty());
    assert!(
        trials.iter().all(|trial| trial.status == "ran" || trial.reason.contains("text-compare")),
        "the plugins are there, the trial runs: {trials:?}"
    );
    let document: serde_json::Value = serde_saphyr::from_str(&agent.flow_yaml).unwrap();
    let fill =
        document["graph"]["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "pptx-template.fill").unwrap();
    assert!(fill["map"].is_object(), "the map is a mapping now, not a text: {}", fill["map"]);
    assert!(
        fill["map"]["slides"].as_array().is_some_and(|slides| slides.len() > 1),
        "the app's rules for the tables are in it"
    );

    let codes = ["ID", "PH", "MY", "SG", "VN"];
    let model = Arc::new(MockModel::new(vec![
        MockModel::text(&narrative(&codes, false)),
        MockModel::text(&narrative(&codes, false)),
        MockModel::text(&narrative(&codes, false)),
    ]));
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    db.update_agent_flow(&agent.id, &for_the_rig(&agent.flow_yaml), "rig").unwrap();
    let agent = db.get_agent(&agent.id).unwrap();
    let rates =
        "country,currency,rate_to_usd\nID,IDR,0.000061\nPH,PHP,0.017\nMY,MYR,0.21\nSG,SGD,0.75\nVN,VND,0.00004\n";
    crate::projects::built::save_markets(&db, &agent.id, rates).unwrap();
    let app_data = tempfile::tempdir().unwrap();
    crate::projects::built::attach(&db, app_data.path(), &agent).unwrap();
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model)))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    // The Test form is filled with the defaults of the agent: the countries are `id,ph,my,sg,vn`, not the DF values.
    let inputs = report_inputs(&agent.flow_yaml, &data);
    if let Some(countries) = inputs.get("countries") {
        assert_eq!(countries, "id,ph,my,sg,vn", "the harness leaves the agent's default as it is");
    }
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();
    eprintln!("R27-P1-RUN {} {:?}", outcome.status, outcome.error);
    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    let deck = outcome.outputs["deck"].as_str().unwrap_or_default().to_owned();
    assert!(deck.ends_with(".pptx"), "{}", outcome.outputs);
    let all: Vec<String> = (1..=8).flat_map(|slide| slide_texts(&deck, slide)).collect();
    assert!(all.iter().any(|text| text.contains("17.73%")), "{all:?}");
    crate::plugins::active::publish(None);
}

/// Round 27's p1: the harness filled `countries` (default `id,ph,my,sg,vn`) with the storefronts of the brand column, no
/// row matched and the run stopped at its own check. The Test form keeps the default the agent gives; an input with no
/// default is still filled from its label.
#[test]
fn the_test_form_keeps_the_default_of_a_text_input() {
    let flow = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: countries, type: text-input, required: true, default: \"id,ph,my,sg,vn\", label: Negara }\n        - { variable: month, type: text-input, required: true, label: \"Bulan report (YYYY-MM)\" }\n";
    let inputs = report_inputs(flow, std::path::Path::new("/nonexistent-data"));
    assert_eq!(inputs["countries"], "id,ph,my,sg,vn");
    assert_eq!(inputs["month"], "2026-10", "an input with no default is filled from its label");
}

/// A model that takes `delay` for each call and answers from a script.
#[derive(Debug)]
struct SlowModel {
    inner: MockModel,
    delay: std::time::Duration,
}

impl graphrt_llm::ChatModel for SlowModel {
    fn chat(
        &self,
        request: graphrt_llm::ChatRequest,
    ) -> futures::future::BoxFuture<'_, Result<graphrt_llm::ChatStream, graphrt_llm::LlmError>> {
        let delay = self.delay;
        let inner = self.inner.chat(request);
        Box::pin(async move {
            tokio::time::sleep(delay).await;
            inner.await
        })
    }
}

/// Round 29's p1: the narrative step was asked again for the figures it wrote raw, each call took its time, and the
/// 120 seconds of the node did not fit three of them ("node timed out after 120000 ms" at the step before the deck).
/// The same run on a small scale: three calls of 400 ms in a step that is given a call's time (600 ms) stops, and in a
/// step that is given the time of every round (the app's rule, `timeout_for`) goes through.
#[tokio::test(flavor = "multi_thread")]
async fn a_step_asked_again_for_its_figures_gets_the_time_of_every_round() {
    let flow = |timeout_ms: u64| {
        format!(
            r#"version: "1"
name: slow
graph:
  nodes:
    - id: start
      type: start
      variables: []
    - id: write
      type: llm
      timeout_ms: {timeout_ms}
      model: {{ provider: openai, name: gpt-4o-mini }}
      prompt_template:
        - {{ role: user, text: "Write one sentence about the share of CRM." }}
      revise:
        max_rounds: 2
        checks:
          forbid:
            - {{ name: raw_ratio, pattern: '(?:^|[\s(])0[.,]\d{{2,}}(?:[\s),;:]|[.,](?:\s|$)|$)', message: "write a percentage" }}
    - id: end
      type: end
      outputs:
        - {{ variable: text, value_selector: [write, text] }}
  edges:
    - {{ source: start, target: write }}
    - {{ source: write, target: end }}
"#
        )
    };
    let run_with = |timeout_ms: u64| {
        let flow = flow(timeout_ms);
        async move {
            let model = Arc::new(SlowModel {
                inner: MockModel::new(vec![
                    MockModel::text("The CRM share is 0.1773 of sales."),
                    MockModel::text("The CRM share is 0.1705 of sales."),
                    MockModel::text("The CRM share is 17.73% of sales."),
                ]),
                delay: std::time::Duration::from_millis(400),
            });
            let db = Arc::new(Database::open_in_memory().unwrap());
            let credentials = Arc::new(CredentialStore::in_memory());
            credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
            let agent = db
                .create_agent(crate::storage::models::NewAgent {
                    name: "slow".into(),
                    kind: AgentKind::Task,
                    description: String::new(),
                    flow_yaml: flow,
                })
                .unwrap();
            let files = tempfile::tempdir().unwrap();
            let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
                .with_model_registry_source(Arc::new(Scripted(model.clone())))
                .with_agent_files(Arc::new(AgentFiles::new(files.path())));
            let rig = crate::plugins::tests::Fixture::new();
            let out = tempfile::tempdir().unwrap();
            let (_, outcome) =
                run_report(&db, &runs, &rig.service, &agent, serde_json::json!({}), out.path(), out.path())
                    .await
                    .unwrap();
            (outcome, model.inner.requests().len())
        }
    };
    let (stopped, calls) = run_with(600).await;
    assert_eq!(stopped.status, "failed", "{:?}", stopped.error);
    assert!(stopped.error.as_deref().unwrap_or_default().contains("timed out"), "{:?}", stopped.error);
    assert!(calls < 3, "the third call never came: {calls}");
    let (done, calls) = run_with(super::super::number_format::timeout_for(2, 2_000)).await;
    assert_eq!(done.status, "succeeded", "{:?}", done.error);
    assert_eq!(calls, 3, "the answer and two revisions");
    assert!(done.outputs["text"].as_str().unwrap_or_default().contains("17.73%"), "{}", done.outputs);
}

/// Round 29's p1 and p2 as the build kept them. p1's run stopped at its narrative step ("node timed out after 120000
/// ms": the step is asked again for raw figures and its limit was one call's); p2's ran to the deck.
const P1_ROUND29: &str = include_str!("../round29_fixtures/p1-agent.yaml");
const P2_ROUND29: &str = include_str!("../round29_fixtures/p2-agent.yaml");

/// `value` with each property its `schema` requires and it lacks, in objects and in the objects of lists.
fn fill_required(value: &mut serde_json::Value, schema: &serde_json::Value) {
    match schema["type"].as_str() {
        Some("object") => {
            let Some(fields) = value.as_object_mut() else { return };
            for name in schema["required"].as_array().into_iter().flatten().filter_map(|name| name.as_str()) {
                if !fields.contains_key(name) {
                    let sub = &schema["properties"][name];
                    fields.insert(
                        name.to_owned(),
                        match sub["type"].as_str() {
                            Some("number") | Some("integer") => serde_json::json!(0),
                            Some("array") => serde_json::json!([]),
                            Some("boolean") => serde_json::json!(false),
                            Some("object") => serde_json::json!({}),
                            _ => serde_json::json!("October 2026"),
                        },
                    );
                }
            }
            for (name, sub) in schema["properties"].as_object().into_iter().flatten() {
                if let Some(inner) = fields.get_mut(name) {
                    fill_required(inner, sub);
                }
            }
        }
        Some("array") => {
            for item in value.as_array_mut().into_iter().flatten() {
                fill_required(item, &schema["items"]);
            }
        }
        _ => {}
    }
}

/// Runs `document` (as built) to the deck with a scripted narrative that first writes raw figures. Returns the outcome,
/// the number of model calls and the texts of slides 1 to 8 of the deck.
async fn run_to_the_deck(
    rig: &crate::plugins::tests::Fixture,
    data: &std::path::Path,
    document: &str,
    inputs: impl Fn(&mut serde_json::Value),
) -> (super::report::Outcome, usize, Vec<String>) {
    run_to_the_deck_with(rig, data, document, inputs, true).await
}

/// [`run_to_the_deck`], with `figures: false` for an agent whose entries may state no figure of a market.
async fn run_to_the_deck_with(
    rig: &crate::plugins::tests::Fixture,
    data: &std::path::Path,
    document: &str,
    inputs: impl Fn(&mut serde_json::Value),
    figures: bool,
) -> (super::report::Outcome, usize, Vec<String>) {
    let document =
        super::super::number_format::add_number_format(document.to_owned(), super::super::language::Language::English);
    let codes = ["ID", "PH", "MY", "SG", "VN"];
    // The properties the step's schema requires that the scripted entries do not have (the app adds some: the month of
    // the title slide, an insight for each country) are filled with a text of the right type.
    let parsed: serde_json::Value = serde_saphyr::from_str(&document).unwrap();
    let schema = parsed["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "write")
        .and_then(|node| node.pointer("/structured_output/schema"))
        .cloned()
        .unwrap_or_default();
    let complete = |raw: bool| {
        let mut answer: serde_json::Value =
            serde_json::from_str(&narrative_of(&codes, if figures { Some(raw) } else { None })).unwrap();
        fill_required(&mut answer, &schema);
        answer.to_string()
    };
    let model = Arc::new(MockModel::new(vec![
        MockModel::text(&complete(true)),
        MockModel::text(&complete(false)),
        MockModel::text(&complete(false)),
    ]));
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "round 29".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: for_the_rig(&document),
        })
        .unwrap();
    let rates =
        "country,currency,rate_to_usd\nID,IDR,0.000061\nPH,PHP,0.017\nMY,MYR,0.21\nSG,SGD,0.75\nVN,VND,0.00004\n";
    crate::projects::built::save_markets(&db, &agent.id, rates).unwrap();
    let app_data = tempfile::tempdir().unwrap();
    crate::projects::built::attach(&db, app_data.path(), &agent).unwrap();
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model.clone())))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let mut filled = report_inputs(&agent.flow_yaml, data);
    inputs(&mut filled);
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, filled, data, out.path()).await.unwrap();
    let calls = model.requests().len();
    let texts = match outcome.outputs["deck"].as_str() {
        Some(deck) if deck.ends_with(".pptx") => (1..=19).flat_map(|slide| slide_texts(deck, slide)).collect(),
        _ => Vec::new(),
    };
    (outcome, calls, texts)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_round_29_agents_are_given_the_time_of_every_round_and_run_to_a_deck_with_formatted_figures() {
    // The plugins published for the run are the process's: one test at a time holds them.
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let Some((rig, data)) = rig().await else { return };
    // p1 as built: the narrative step has the checks and one call's time; the next change of the agent mends that.
    let before: serde_json::Value = serde_saphyr::from_str(P1_ROUND29).unwrap();
    let write = before["graph"]["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "write").unwrap();
    assert!(write["timeout_ms"].is_null() && write["revise"]["max_rounds"] == 2, "the document of the round");
    let mended = super::super::number_format::add_number_format(
        P1_ROUND29.to_owned(),
        super::super::language::Language::English,
    );
    let after: serde_json::Value = serde_saphyr::from_str(&mended).unwrap();
    let write = after["graph"]["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "write").unwrap();
    assert_eq!(write["timeout_ms"], 360_000);

    for (name, document) in [("p1", P1_ROUND29), ("p2", P2_ROUND29)] {
        let (outcome, calls, texts) = run_to_the_deck(&rig, &data, document, |_| {}).await;
        eprintln!("R29-{name}-RUN {} {:?} model calls {calls}", outcome.status, outcome.error);
        assert_eq!(outcome.status, "succeeded", "{name}: {:?} {:?}", outcome.error, outcome.questions);
        assert!(calls >= 2, "{name}: the raw figures were sent back");
        assert!(texts.iter().any(|text| text.contains("17.73%")), "{name}: {texts:?}");
        assert!(!texts.iter().any(|text| text.contains("0.1773")), "{name}: no raw figure");
        // Malaysia and Vietnam (round 29's p2 left their slides with last month's text): their entries fill their slides.
        for code in ["MY", "VN"] {
            assert!(
                texts.iter().any(|text| text.starts_with(&format!("{code} has 2,600 customers"))),
                "{name}: the slide of {code} holds its entry: {texts:?}"
            );
        }
    }
    crate::plugins::active::publish(None);
}

/// The rule the app adds for the markets of the facts that have no entry (`narrative_check`), run by the engine: it
/// names Malaysia and Vietnam when the text has entries for the other three (round 29's p2), and nothing when it has all.
#[tokio::test(flavor = "multi_thread")]
async fn the_rule_for_a_market_without_an_entry_is_run_by_the_engine() {
    let flow = super::super::narrative_check::add_not_empty_checks(
        r#"version: "1"
name: coverage
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: facts, type: json, required: true, label: facts }] }
    - id: write
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template: [{ role: user, text: "Write {{#start.facts#}}" }]
      grounding:
        facts: [[start, facts]]
        check: numbers
        on_fail: output
        attribution: { entities: [{ from: [start, facts, countries], label: country }] }
      structured_output_enabled: true
      structured_output:
        schema:
          type: object
          properties:
            summary: { type: string }
            items: { type: array, items: { type: object, properties: { title: { type: string }, status: { type: string }, code: { type: string } } } }
          required: [summary, items]
    - { id: end, type: end, outputs: [{ variable: notes, value_selector: [write_not_empty, notes] }] }
  edges:
    - { source: start, target: write }
    - { source: write_not_empty, target: end }
"#
        .to_owned(),
    );
    let facts = serde_json::json!({ "countries": [
        {"country": "ID"}, {"country": "PH"}, {"country": "MY"}, {"country": "SG"}, {"country": "VN"}] });
    let entries = |codes: &[&str]| {
        let items: Vec<serde_json::Value> = codes
            .iter()
            .map(|code| serde_json::json!({ "title": code, "status": "x", "code": code }))
            .chain([serde_json::json!({ "title": "Champions", "status": "x", "code": "" })])
            .collect();
        serde_json::json!({ "summary": "A summary of the month that is long enough to pass the check.", "items": items }).to_string()
    };
    for (codes, named, not_named) in [
        (&["SG", "PH", "id"][..], vec!["MY", "VN"], vec!["SG", "PH", "ID"]),
        (&["ID", "PH", "MY", "SG", "VN"][..], vec![], vec!["ID", "MY"]),
    ] {
        let model = Arc::new(MockModel::new(vec![MockModel::text(&entries(codes))]));
        let db = Arc::new(Database::open_in_memory().unwrap());
        let credentials = Arc::new(CredentialStore::in_memory());
        credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
        let agent = db
            .create_agent(crate::storage::models::NewAgent {
                name: "coverage".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: flow.clone(),
            })
            .unwrap();
        let files = tempfile::tempdir().unwrap();
        let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
            .with_model_registry_source(Arc::new(Scripted(model)))
            .with_agent_files(Arc::new(AgentFiles::new(files.path())));
        let rig = crate::plugins::tests::Fixture::new();
        let out = tempfile::tempdir().unwrap();
        let (_, outcome) =
            run_report(&db, &runs, &rig.service, &agent, serde_json::json!({ "facts": facts }), out.path(), out.path())
                .await
                .unwrap();
        assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
        let notes = outcome.outputs["notes"].as_str().unwrap_or_default().to_owned();
        for market in &named {
            assert!(notes.contains(market) && notes.contains("no entry"), "{market}: {notes}");
        }
        for market in &not_named {
            assert!(!notes.contains(&format!("{market}:")), "{market} has its entry: {notes}");
        }
    }
}

const P2_ROUND30: &str = include_str!("../round31_fixtures/p2-agent.yaml");
const P1_LIST_MAP_REPLY: &str = include_str!("../round31_fixtures/p1-list-map-reply.txt");

/// Round 30's p2 saved agent through the build again: the app writes the rule of the summary slide (slide 18: a line for each
/// market and a closing sentence) and asks the narrative for them, and the run fills them (the slide kept last month's).
#[tokio::test(flavor = "multi_thread")]
async fn the_summary_slide_is_filled_from_the_narrative_and_the_map_has_no_paragraph_twice() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let Some((rig, data)) = rig().await else { return };
    let paths: Vec<String> = FILES.iter().map(|name| data.join(name).display().to_string()).collect();
    let (_, builder) = builder_replying(&[reply(P2_ROUND30), reply(P2_ROUND30), reply(P2_ROUND30)]);
    let db = Arc::new(Database::open_in_memory().unwrap());
    let request = super::super::BuildRequest {
        description: "I want a monthly report on how our CRM channels performed.".into(),
        kind: Some(AgentKind::Task),
        example_files: paths,
        ..Default::default()
    };
    let agent = super::super::build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();
    assert!(agent.flow_yaml.contains("summary of the month") && agent.flow_yaml.contains("closing_advice"));
    // The paragraph of the label is written by one rule only.
    let document: serde_json::Value = serde_saphyr::from_str(&agent.flow_yaml).unwrap();
    let fill =
        document["graph"]["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "pptx-template.fill").unwrap();
    let overall = fill["map"]["slides"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|slide| slide["shapes"].as_array().cloned().unwrap_or_default())
        .flat_map(|shape| shape["paragraphs"].as_array().cloned().unwrap_or_default())
        .filter(|paragraph| paragraph["section"] == "Overall performance:")
        .count();
    assert_eq!(overall, 1, "the app's rule is the only one that writes the overall paragraph");
    let (outcome, _, texts) = run_to_the_deck_with(&rig, &data, &agent.flow_yaml, |_| {}, false).await;
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    eprintln!(
        "R31-FLAGS {:?}",
        outcome.outputs["deck_flags"].as_array().map(|flags| flags
            .iter()
            .filter(|f| f["message"].to_string().contains("ummary"))
            .map(|f| f["message"].clone())
            .collect::<Vec<_>>())
    );
    eprintln!(
        "R31-SUMMARY {:?}",
        texts.iter().filter(|t| t.starts_with("Aurora Run ") || t.starts_with("Shift")).collect::<Vec<_>>()
    );
    for code in ["ID", "MY", "VN"] {
        assert!(
            texts.iter().any(|text| *text == format!("Aurora Run {code}: CRM customers held steady.")),
            "the summary slide holds the line of {code}: {texts:?}"
        );
    }
    assert!(!texts.iter().any(|text| text.starts_with("Aurora Run ID: 486 converted")), "last month's line is gone");
    assert!(
        texts.iter().any(|text| text.starts_with("Shift budget to the campaigns with the best conversion and refresh")),
        "{texts:?}"
    );
    let flags = outcome.outputs["deck_flags"].as_array().cloned().unwrap_or_default();
    let missing: Vec<&serde_json::Value> = flags
        .iter()
        .filter(|flag| flag["code"] == "shape_missing" && flag["message"].to_string().contains("Overall performance"))
        .collect();
    assert!(missing.is_empty(), "no shape_missing for a paragraph written twice: {missing:?}");
    crate::plugins::active::publish(None);
}

/// Round 30's p1: the model wrote the deck map as a list, seven times. After #469 the answer is the deck check's (a map is a
/// mapping with `version` and `slides`), not "must be of type string", and an agent with a map that is a mapping goes on to the deck.
#[tokio::test(flavor = "multi_thread")]
async fn a_deck_map_written_as_a_list_gets_the_shape_of_a_map_and_the_agent_runs_to_the_deck() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let Some((rig, data)) = rig().await else { return };
    let paths: Vec<String> = FILES.iter().map(|name| data.join(name).display().to_string()).collect();
    // The last document of round 30's p1 had the map as a list (`map: |` with a YAML list) and more problems of its own; the
    // saved agent of round 29 is the same job with every other part valid, so the list goes into it.
    assert!(P1_LIST_MAP_REPLY.contains("map: |") && P1_LIST_MAP_REPLY.contains("- for_each: narratives"));
    let list_block = {
        let start = P1_LIST_MAP_REPLY.find("      map: |\n").unwrap();
        let end = P1_LIST_MAP_REPLY[start..].find("      output_name:").unwrap() + start;
        P1_LIST_MAP_REPLY[start..end].replacen("      map: |", "    map: |", 1)
    };
    let with_list = {
        let line_start = P1_ROUND29.find("    map:\n").expect("the map of the saved agent");
        // The block of the map: the lines below it that are indented deeper than the key.
        let mut line_end = line_start + "    map:\n".len();
        while P1_ROUND29[line_end..].starts_with("     ") {
            line_end += P1_ROUND29[line_end..].find('\n').unwrap() + 1;
        }
        format!("{}{list_block}{}", &P1_ROUND29[..line_start], &P1_ROUND29[line_end..])
    };
    let on_anthropic = |text: &str| {
        text.replace("provider: graphrt", "provider: anthropic").replace("name: graphrt-auto", "name: claude-haiku-4-5")
    };
    let (mock, builder) = builder_replying(&[
        reply(&on_anthropic(&with_list)),
        reply(&on_anthropic(P1_ROUND29)),
        reply(&on_anthropic(P1_ROUND29)),
        reply(&on_anthropic(P1_ROUND29)),
    ]);
    let db = Arc::new(Database::open_in_memory().unwrap());
    let request = super::super::BuildRequest {
        description: "Tiap tanggal 3 jam 9 pagi saya perlu report CRM bulanan buat brand Aurora Run di lima negara. Narasinya Bahasa Inggris.".into(),
        kind: Some(AgentKind::Task),
        example_files: paths,
        ..Default::default()
    };
    let built = super::super::build_agent_with_model(&db, &builder, request, &|_| {}).await;
    let requests = mock.requests();
    for (n, request) in requests.iter().enumerate().skip(1) {
        eprintln!(
            "R31-P1-REPAIR {n}: {}",
            request.messages.last().unwrap().text().chars().take(600).collect::<String>()
        );
    }
    let first_repair = requests.get(1).map(|request| request.messages.last().unwrap().text()).unwrap_or_default();
    assert!(
        first_repair.contains("is a list: a template map is a mapping with `version: 1` and `slides:`"),
        "{first_repair}"
    );
    assert!(!first_repair.contains("must be of type string"), "{first_repair}");
    let agent = built.unwrap();
    let document: serde_json::Value = serde_saphyr::from_str(&agent.flow_yaml).unwrap();
    let fill =
        document["graph"]["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "pptx-template.fill").unwrap();
    assert!(fill["map"].is_object(), "{}", fill["map"]);
    let (outcome, _, texts) = run_to_the_deck(&rig, &data, &agent.flow_yaml, |_| {}).await;
    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    assert!(texts.iter().any(|text| text.contains("17.73%")), "{texts:?}");
    crate::plugins::active::publish(None);
}

/// Round 30's p2: the campaigns of Indonesia are named `... AUR DF_...`, the query read the market from the name and left
/// Indonesia out, so slide 4 kept last month's campaigns. The trial run sends the draft back naming the market, and the
/// answer that reads the market from the transactions export (it has a `campaign` and a `Country` column) fills the slide.
#[tokio::test(flavor = "multi_thread")]
async fn a_market_with_no_campaign_is_sent_back_and_the_join_with_the_transactions_fills_its_slide() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let Some((rig, data)) = rig().await else { return };
    let paths: Vec<String> = FILES.iter().map(|name| data.join(name).display().to_string()).collect();
    let mut joined: serde_json::Value = serde_saphyr::from_str(P2_ROUND30).unwrap();
    for node in joined["graph"]["nodes"].as_array_mut().unwrap() {
        if node["id"] == "campaign_slides" {
            node["tables"]["tx"] = serde_json::json!({ "path": "uploads/{{#start.transactions#}}", "keep_columns": ["campaign", "Country", "ordertime", "DF", "brand"] });
            node["params"] = serde_json::json!({ "month": "{{#start.month#}}", "brands": "{{#start.brands#}}" });
            node["queries"][0]["sql"] = serde_json::json!(
                "SELECT coalesce(nullif(upper(regexp_extract(lower(c.\"Campaign\"), '(?:^|[^a-z])(id|ph|my|sg|vn)(?:[^a-z]|$)', 1)), ''), upper(m.market)) AS code, c.\"Campaign\" AS name, c.\"Type\" AS topic, TRY_CAST(c.\"Total TRX\" AS DOUBLE) AS converted FROM camps c LEFT JOIN (SELECT campaign, any_value(\"Country\") AS market FROM tx WHERE strftime(TRY_CAST(ordertime AS DATE), '%Y-%m') = $month AND list_contains(string_split(replace($brands, ' ', ''), ','), DF) AND brand = 'Aurora Run' GROUP BY campaign) m ON m.campaign = c.\"Campaign\" WHERE TRY_CAST(c.\"Total TRX\" AS DOUBLE) IS NOT NULL"
            );
        }
    }
    let joined = serde_saphyr::to_string(&joined).unwrap();
    let (mock, builder) = builder_replying(&[reply(P2_ROUND30), reply(&joined), reply(&joined)]);
    let db = Arc::new(Database::open_in_memory().unwrap());
    let request = super::super::BuildRequest {
        description: "I want a monthly report on how our CRM channels performed.".into(),
        kind: Some(AgentKind::Task),
        example_files: paths,
        ..Default::default()
    };
    let agent = super::super::build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();
    for (n, request) in mock.requests().iter().enumerate().skip(1) {
        eprintln!(
            "R31-CAMPAIGN-REPAIR {n}: {}",
            request.messages.last().unwrap().text().chars().take(900).collect::<String>()
        );
    }
    let sent_back = mock.requests()[1].messages.last().unwrap().text();
    assert!(sent_back.contains("`campaign_slides` has no entry for ID"), "{sent_back}");
    assert_eq!(mock.requests().len(), 2, "the joined query covers every market");
    let (outcome, _, texts) = run_to_the_deck_with(&rig, &data, &agent.flow_yaml, |_| {}, false).await;
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    // The texts of every slide (the folder of the run is gone with it): slide 4 starts with the title of Indonesia.
    let at = texts.iter().position(|text| text == "Concept Level - Aurora Run ID: CRM Campaigns").expect("slide 4");
    let slide: Vec<&String> = texts[at + 1..].iter().take_while(|text| !text.starts_with("Concept Level - ")).collect();
    assert!(
        slide.iter().any(|text| text.starts_with("202610") && text.contains(" DF_")),
        "slide 4 holds a campaign of Indonesia of this month: {slide:?}"
    );
    assert!(!slide.iter().any(|text| text.starts_with("20260926_WA_KRG")), "{slide:?}");
    crate::plugins::active::publish(None);
}
