//! The check against the request (item 370) end to end on the agents of the router rounds 31 and 32, with no model:
//! the agent runs on the generic dataset with its real plugins (installed from the official catalog as the check does),
//! its model steps answered by the test run's fixture model, the checklist the round's model wrote, and a judge that
//! answers nothing (only the app's own checks decide). Any item that fails here is either a fault of the agent or a
//! false failure of the check: the rounds paid to find two of the latter (round 31's rates file, round 32's sample
//! filter and `temperature`); this finds the next ones for free.
//!
//! Needs the dataset (`GRAPHRT_REPORT_DATA`), node and the network to the plugin catalog:
//! `cargo test --lib agent_builder::live_eval::check_replay -- --ignored --nocapture`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use graphrt_llm::mock::MockModel;

use super::report::{data_dir_if_set, plugin_service, APP_DATA};
use crate::agent_builder::brief_check::{self, checklist, rounds::FixOutcome, run, BriefCheckResult, Setup};
use crate::agent_builder::build_spend::Meter;
use crate::agent_builder::language::{self, Language};
use crate::agent_builder::test_run::fixture::FixtureModel;
use crate::agent_builder::{currency, file_structure, markets, saved_files, BuildProgress};
use crate::credentials::{CredentialStore, ModelProvider};
use crate::engine::ModelRegistrySource;
use crate::error::AppResult;
use crate::storage::models::{AgentKind, NewAgent};
use crate::storage::Database;

const FILES: [&str; 5] = [
    "template-detail-report.xlsx",
    "monthly-segment-campaign.xlsx",
    "raw-transactions.csv",
    "sku-2026-10.parquet",
    "aurora-mbr-2026-09.pptx",
];

const P1_REQUEST: &str = "Tiap tanggal 3 jam 9 pagi saya perlu report CRM bulanan buat brand Aurora Run di lima negara (id, ph, my, sg, vn), deck PowerPoint dengan layout sama kayak deck bulan lalu, plus file ringkasan temuan pengecekan angka.";
const P2_REQUEST: &str =
    "I want a monthly report on how our CRM channels performed. We have an Excel file with the numbers per country.";

/// The model steps of the agent, answered by the fixture model under the provider of Graphrt Credit, with a sentence
/// long enough for the checks of a report's text (the fixture's own is one short line, which a summary rule refuses:
/// a fault of the stand-in, not of the agent).
#[derive(Debug)]
struct FixtureCredit {
    language: Language,
    /// The cheap model answers no JSON (round 32's p2), the agent's own model answers as the fixture does.
    cheap_breaks: bool,
    /// The cheap model answers JSON only when the step's prompt asks for it (round 33's Haiku, as far as the router's
    /// request shows: no `response_format` reaches it).
    cheap_needs_asking: bool,
}

const LONG_TEXT: &str = "In October 2026 the CRM channels reached customers in every market of the report, and each \
     market's figures below come from the data of the month with the change from the month before.";

/// The fixture's answer with its prose made long: the plain sentence, and in a structured answer every text of a key a
/// narrative writes (codes and titles stay as they are).
fn lengthened(text: &str) -> String {
    const PROSE: [&str; 10] =
        ["summary", "headline", "overall", "campaign", "segment", "sku", "status", "text", "insight", "advice"];
    fn walk(value: &mut serde_json::Value, key: Option<&str>) {
        match value {
            serde_json::Value::String(text) if key.is_some_and(|key| PROSE.contains(&key)) => {
                *text = LONG_TEXT.to_owned()
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(|item| walk(item, key)),
            serde_json::Value::Object(fields) => {
                fields.iter_mut().for_each(|(name, item)| walk(item, Some(name.as_str())))
            }
            _ => {}
        }
    }
    /// A list of entries with a `code` (the countries of a report) holds one entry per market of the dataset, so the
    /// deck map has a text for each market's slides.
    fn per_market(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Array(items) if items.first().is_some_and(|item| item.get("code").is_some()) => {
                let first = items[0].clone();
                *items = ["ID", "PH", "MY", "SG", "VN"]
                    .iter()
                    .map(|code| {
                        let mut entry = first.clone();
                        entry["code"] = serde_json::Value::String((*code).to_owned());
                        // Each market's own text, as a model writes it.
                        own_text(&mut entry, code);
                        entry
                    })
                    .collect();
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(per_market),
            serde_json::Value::Object(fields) => fields.values_mut().for_each(per_market),
            _ => {}
        }
    }
    fn own_text(value: &mut serde_json::Value, code: &str) {
        match value {
            serde_json::Value::String(text) if text == LONG_TEXT => *text = format!("Market {code}: {LONG_TEXT}"),
            serde_json::Value::Array(items) => items.iter_mut().for_each(|item| own_text(item, code)),
            serde_json::Value::Object(fields) => fields.values_mut().for_each(|item| own_text(item, code)),
            _ => {}
        }
    }
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(mut value) if value.is_object() => {
            walk(&mut value, None);
            per_market(&mut value);
            value.to_string()
        }
        _ => text
            .replace("Sample answer from test data (not from a real model).", LONG_TEXT)
            .replace("Contoh jawaban dari data uji (bukan dari model sungguhan).", LONG_TEXT),
    }
}

#[derive(Debug)]
struct LongerFixture(FixtureModel, bool, bool);

impl graphrt_llm::ChatModel for LongerFixture {
    fn chat(
        &self,
        request: graphrt_llm::ChatRequest,
    ) -> futures::future::BoxFuture<'_, Result<graphrt_llm::ChatStream, graphrt_llm::LlmError>> {
        use futures::StreamExt;
        let cheap = request.model == brief_check::config::config().run_model;
        let asked = request.messages.iter().any(|message| message.text().contains("Answer with one JSON object"));
        let breaks = cheap && (self.1 || (self.2 && !asked));
        Box::pin(async move {
            if breaks {
                let deltas = MockModel::text("I could not fit the whole answer: here are the first countries");
                let stream: graphrt_llm::ChatStream = Box::pin(futures::stream::iter(deltas.into_iter().map(Ok)));
                return Ok(stream);
            }
            let stream = self.0.chat(request).await?;
            let longer = stream.map(|delta| match delta {
                Ok(graphrt_llm::ChatDelta::Text(text)) => Ok(graphrt_llm::ChatDelta::Text(lengthened(&text))),
                other => other,
            });
            let longer: graphrt_llm::ChatStream = Box::pin(longer);
            Ok(longer)
        })
    }
}

impl ModelRegistrySource for FixtureCredit {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new().with(
            "graphrt",
            Arc::new(LongerFixture(FixtureModel::new(self.language), self.cheap_breaks, self.cheap_needs_asking)),
        ))
    }
}

pub(super) struct Case {
    pub(super) name: &'static str,
    pub(super) request: &'static str,
    pub(super) flow: &'static str,
    pub(super) checklist: &'static str,
    /// The lines of the check's note that must be there: what the round's real deck got wrong.
    pub(super) caught: &'static [&'static str],
    /// The app's items that must pass: what the round's real deck got right (no false failure).
    pub(super) passed: &'static [&'static str],
    /// What must not be in a fix request: what waits for the person's answer to the app's question.
    pub(super) not_sent: &'static [&'static str],
    /// What the check's note must not say.
    pub(super) not_said: &'static [&'static str],
    /// The cheap model fails the narrative (round 32's p2), and whether the run may be tried with the agent's model.
    pub(super) cheap_breaks: bool,
    /// The cheap model answers JSON only when asked for it in the prompt.
    pub(super) cheap_needs_asking: bool,
    pub(super) agent_model_retry: bool,
    /// How many fix requests the check may send.
    pub(super) max_fixes: usize,
    /// The chat change the check runs after (owner decision of item 374's round 2), `None` for the check of a build.
    pub(super) after: Option<&'static str>,
    /// An earlier change answered the campaign question (kept with the agent).
    pub(super) answered_before: bool,
    /// The agent before the change, checked first as a build is: what that check sends is known to the check after the
    /// change ([`brief_check::sent`]).
    pub(super) before: Option<&'static str>,
}

/// Builds the agent of `case` as the build would have left it (its example file structure and rates file), runs the
/// check once (no fix) and gives its result and the fix request it would have sent.
async fn replay(case: &Case, data: &std::path::Path) -> (BriefCheckResult, Vec<String>) {
    let paths: Vec<String> = FILES.iter().map(|name| data.join(name).display().to_string()).collect();
    replay_with(case, paths).await
}

/// [`replay`] on the example files the build had (`paths`): the use-case set's recordings have their own.
pub(super) async fn replay_with(case: &Case, paths: Vec<String>) -> (BriefCheckResult, Vec<String>) {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: case.name.into(),
            kind: AgentKind::Task,
            description: case.request.into(),
            flow_yaml: case.before.unwrap_or(case.flow).into(),
        })
        .unwrap();
    let attached = file_structure::attached_files_note(&paths).await.unwrap().unwrap();
    saved_files::save(&db, &agent.id, &attached, file_structure::example_file_names(&paths), &paths).unwrap();
    if markets::reads_file(case.flow) {
        let csv = markets::skeleton(&currency::market_values(&attached.files));
        crate::projects::built::save_markets(&db, &agent.id, &csv).unwrap();
    }
    // The file the app makes for the document (the rows it reads, with the defaults it gives), else rows with no value.
    if let Some(csv) = super::super::settings_table::completed(case.flow, None)
        .or_else(|| super::super::settings_table::skeleton(case.flow))
    {
        crate::projects::built::save_settings(&db, &agent.id, &csv).unwrap();
    }
    let language = language::detect(case.request);
    let config = brief_check::config::config();
    let judge_answers: Vec<_> = (0..12).map(|_| MockModel::text(r#"{"results": []}"#)).collect();
    let cheap =
        Arc::new(MockModel::new(std::iter::once(MockModel::text(case.checklist)).chain(judge_answers).collect()));
    let files = attached.files.clone();
    let meter = Meter::with_limits(75_000, 50_000);
    let on_progress = |progress: BuildProgress| println!("  [{}] {:?} {}", case.name, progress.stage, progress.message);
    let setup = Setup {
        db: &db,
        agent_id: &agent.id,
        config,
        cheap,
        meter,
        on_progress: &on_progress,
        files: &files,
        structure_note: Some(attached.note.as_str()),
        with_example_files: true,
        example_paths: &paths,
    };
    let credentials = CredentialStore::in_memory();
    credentials.set_api_key(ModelProvider::Graphrt, "replay-key").unwrap();
    let install = |names: Vec<String>| -> futures::future::BoxFuture<
        'static,
        Result<(), crate::agent_builder::dry_run::InstallFailure>,
    > {
        Box::pin(crate::agent_builder::dry_run::install_listed(
            names,
            &config.installable_plugins,
            Duration::from_secs(config.install_seconds),
        ))
    };
    let models =
        FixtureCredit { language, cheap_breaks: case.cheap_breaks, cheap_needs_asking: case.cheap_needs_asking };
    let env = run::RunEnv {
        cheap_model_failures: &config.cheap_model_failures,
        agent_model_retry: case.agent_model_retry,
        installable: &config.installable_plugins,
        install: &install,
        files: &files,
        models: Some(&models),
    };
    let (db_ref, credentials_ref, env_ref, paths_ref, agent_id) = (&db, &credentials, &env, &paths, agent.id.as_str());
    let run = |flow_yaml: String| async move {
        let outcome = run::on_examples(
            db_ref,
            credentials_ref,
            agent_id,
            &flow_yaml,
            paths_ref,
            &config.run_model,
            &config.run_model_drop_params,
            language,
            env_ref,
        )
        .await;
        println!(
            "  run: end {:?}, not run {:?}, decks {}, files {:?}",
            outcome.end,
            outcome.not_run,
            outcome.evidence.decks.len(),
            outcome.evidence.files
        );
        // `GRAPHRT_REPLAY_DUMP`: the deck and the text results of the run, for a fixture of the app's checks.
        if let Ok(dir) = std::env::var("GRAPHRT_REPLAY_DUMP") {
            if let Some((_, deck)) = outcome.evidence.decks.first() {
                let _ =
                    std::fs::write(format!("{dir}/deck.json"), serde_json::to_string_pretty(deck).unwrap_or_default());
            }
            let texts: Vec<String> =
                outcome.evidence.texts.iter().map(|piece| format!("## {}\n{}", piece.source, piece.text)).collect();
            let _ = std::fs::write(format!("{dir}/texts.txt"), texts.join("\n\n"));
        }
        outcome
    };
    // The check of the build first, on the agent before the change, then the change (its fixes are not replayed).
    if case.before.is_some() {
        let ignore = |_request: String| async { FixOutcome::NoChange };
        brief_check::check_agent(&setup, &run, ignore).await.unwrap();
        db.update_agent_flow(&agent.id, case.flow, "the change of the recorded turn").unwrap();
    }
    let requests = Mutex::new(Vec::new());
    let fix = |request: String| {
        requests.lock().unwrap().push(request);
        async { FixOutcome::NoChange }
    };
    let check = brief_check::check_agent(&setup, &run, fix);
    let result = match case.after {
        Some(change) => {
            brief_check::after_change::as_check_after_change(
                case.answered_before || brief_check::after_change::answers_campaigns(change),
                check,
            )
            .await
        }
        None => check.await,
    }
    .unwrap()
    .expect("a checklist");
    let kept = db.get_agent_setting(&agent.id, checklist::SETTING_KEY).unwrap();
    assert!(kept.is_some());
    (result, requests.into_inner().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the dataset, node and the plugin catalog; no model"]
async fn the_check_replays_the_agents_of_rounds_31_to_33() {
    let Some(data) = data_dir_if_set() else {
        eprintln!("GRAPHRT_REPORT_DATA is not set: skipped");
        return;
    };
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let credentials = Arc::new(CredentialStore::in_memory());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases = [
        Case {
            name: "round 31 p1",
            request: P1_REQUEST,
            flow: include_str!("../brief_check/fixtures/round31-p1-flow-t1.yaml"),
            checklist: include_str!("../brief_check/fixtures/round32-p1-checklist-reply.json"),
            caught: &[
                // The app asks the person about these slides (the campaign question and the slides the map does
                // not reach): they wait for the answer and are not sent to the builder.
                "(slide 2, 4, 5, 7, 8, 10, 11, 13, 14, 16, 18 menunggu jawaban Anda)",
                "the same paragraph is on slides 3, 6, 9, 12, 15",
            ],
            passed: &["✓ Agent berjalan dengan file contoh tanpa error", "✓ Hasil agent tidak memuat kata instruksi"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 32 p1 (before the check's fix)",
            request: P1_REQUEST,
            flow: include_str!("../brief_check/fixtures/round32-p1-flow-before-fix.yaml"),
            checklist: include_str!("../brief_check/fixtures/round32-p1-checklist-reply.json"),
            caught: &["(slide 4, 7, 10, 13, 16 menunggu jawaban Anda)"],
            passed: &[
                "✓ Agent berjalan dengan file contoh tanpa error",
                "✓ Hasil agent tidak memuat kata instruksi",
                "✓ Tiap slide punya teks sendiri",
            ],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 31 p2",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/round31-p2-flow-t1.yaml"),
            checklist: include_str!("../brief_check/fixtures/round31-p2-checklist-reply.json"),
            caught: &["raw data of a step (JSON) on slide 18", "slides 4, 7, 10, 13, 16 wait for your answer)"],
            passed: &["✓ The agent runs on the example files without an error", "✓ Each slide has its own text"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 32 p2 (before the check's fix)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/round32-p2-flow-before-fix.yaml"),
            checklist: include_str!("../brief_check/fixtures/round31-p2-checklist-reply.json"),
            caught: &["slides 4, 7, 10, 13, 16 wait for your answer)"],
            passed: &["✓ The agent runs on the example files without an error", "✓ What the agent makes holds no"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 32 p2, second run (one brand input)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/round32-p2b-flow-before-fix.yaml"),
            checklist: include_str!("../brief_check/fixtures/round31-p2-checklist-reply.json"),
            caught: &[],
            passed: &[
                "✓ The agent runs on the example files without an error",
                "✓ Everything the result names (its campaigns) belongs to the one brand",
            ],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 32 p2, the cheap model gives no JSON, the agent's model tries again",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/round32-p2-flow-before-fix.yaml"),
            checklist: include_str!("../brief_check/fixtures/round31-p2-checklist-reply.json"),
            caught: &["slides 4, 7, 10, 13, 16 wait for your answer)", "The cheap model could not answer a step"],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: true,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 32 p2, the cheap model gives no JSON, the build cannot pay the agent's model",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/round32-p2-flow-before-fix.yaml"),
            checklist: include_str!("../brief_check/fixtures/round31-p2-checklist-reply.json"),
            caught: &[
                "The agent could not be tried on the example files (the cheap model could not answer step `write`",
            ],
            passed: &[],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: true,
            cheap_needs_asking: false,
            agent_model_retry: false,
            max_fixes: 0,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 33 p2 (the campaign question not answered yet)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/round33-p2-flow-t1.yaml"),
            checklist: include_str!("../brief_check/fixtures/round33-p2-checklist-reply.json"),
            // The money of the tables was written as stored in round 33's deck too (item 374's money cell check).
            caught: &["slides 4, 7, 10, 13, 16 wait for your answer)", "\"45043.47\" under \"CRM Sales (USD)\""],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &["draws its figures from the Excel file"],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "round 33 p2, the cheap model answers JSON only when the step asks for it",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/round33-p2-flow-t1.yaml"),
            checklist: include_str!("../brief_check/fixtures/round33-p2-checklist-reply.json"),
            caught: &["slides 4, 7, 10, 13, 16 wait for your answer)"],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &["The cheap model could not answer a step", "could not be tried on the example files"],
            cheap_breaks: false,
            cheap_needs_asking: true,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "item 374 economy p2 (Gemini build, before the check)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-economy-flow-before-check.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-economy-checklist-reply.json"),
            // The round's deck kept "September 2026" on the title slide and wrote "45043.47" under "CRM Sales (USD)":
            // both passed the check then. The title slide is the builder's to fix (the month is the run's), not a
            // question for the person.
            caught: &[
                "slide 1 still names last period (\"September 2026\")",
                "\"45043.47\" under \"CRM Sales (USD)\"",
                "(slide 1 still names last period (\"September 2026\"); slides 4, 7, 10, 13, 16 wait for your answer)",
            ],
            passed: &[
                "✓ The agent runs on the example files without an error",
                "✓ Everything the result names (its campaigns) belongs to the one brand",
            ],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            // The item about where the figures come from is left out (two fixes of about Rp 10,700 in the round).
            not_said: &["The figures come from the Excel data"],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "item 374 round 2 good p2 (Claude build, before the check)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-good-flow-before-check.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-good-checklist-reply.json"),
            caught: &["\"45043.47\" under \"CRM Sales (USD)\""],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "item 374 round 2 economy p2 (Gemini build, before the check)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-economy-flow-before-check.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-economy-checklist-reply.json"),
            caught: &[
                // With the files given to the inputs they stand for (Q2), the trial runs and catches the title slide
                // and the money cell the round's deck had; the round's own trial failed on `read_uplift`.
                "slide 1 still names last period (\"September 2026\")",
                "\"45043.47\" under \"CRM Sales (USD)\"",
            ],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "item 374 round 2 good p2 after the check's fix",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-good-flow-t1.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-good-checklist-reply.json"),
            caught: &[
                // The concept tables the round's saved deck kept from September (Q1): the fixture's paragraph has no
                // figure, so here the whole slides are last period's.
                "slides 2, 5, 8, 11, 14 still show last period's figures",
            ],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: None,
            answered_before: false,
            before: None,
        },
        Case {
            name: "item 374 round 2 economy p2 after turn 2 (the campaign answer)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-economy-flow-t2.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-economy-checklist-reply.json"),
            // The change answered the campaign question and wrote no `campaign_slides` step: the slides keep
            // September's campaigns, and after the answer that is a fault the builder is sent, not a wait.
            caught: &["slides 4, 7, 10, 13, 16 still show last period's figures"],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &[],
            not_said: &["wait for your answer"],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some(include_str!("../brief_check/fixtures/item374-economy-turn2-instruction.txt")),
            answered_before: false,
            before: None,
        },
        Case {
            name: "item 374 round 2 good p2 after turn 2 (the campaign answer)",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-good-flow-t2.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-good-checklist-reply.json"),
            // The good agent wrote `campaign_slides`: its campaign slides hold this month's campaigns.
            caught: &[],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["slides 4, 7, 10, 13, 16 still show"],
            not_said: &["wait for your answer"],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some(include_str!("../brief_check/fixtures/item374-economy-turn2-instruction.txt")),
            answered_before: false,
            before: None,
        },
        Case {
            name: "item 374 round 2 economy p2 after turn 3",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-economy-flow-t3.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-economy-checklist-reply.json"),
            caught: &["slides 4, 7, 10, 13, 16 still show last period's figures"],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &[],
            not_said: &["wait for your answer"],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some("Make it run on the 2nd working day of each month at 8 in the morning, and ask me to approve the text before anything is saved or emailed to the CRM lead."),
            answered_before: true,
            before: None,
        },
        Case {
            name: "item 374 round 2 economy p2 after turn 4",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-economy-flow-t4.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-economy-checklist-reply.json"),
            caught: &["slides 4, 7, 10, 13, 16 still show last period's figures"],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &[],
            not_said: &["wait for your answer"],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some("Write it in English, no semicolons, and every number has to come from the data. Show me which checks you do before the text is written."),
            answered_before: true,
            before: None,
        },
        Case {
            name: "item 374 round 2 economy p2 after turn 5",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-economy-flow-t5.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-economy-checklist-reply.json"),
            caught: &["slides 4, 7, 10, 13, 16 still show last period's figures"],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &[],
            not_said: &["wait for your answer"],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some("Add Vietnam to the countries and move the schedule to 9 in the morning."),
            answered_before: true,
            before: None,
        },
        Case {
            name: "item 374 round 2 good p2 after turn 3",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-good-flow-t3.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-good-checklist-reply.json"),
            caught: &[],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &[],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some("Make it run on the 2nd working day of each month at 8 in the morning, and ask me to approve the text before anything is saved or emailed to the CRM lead."),
            answered_before: true,
            before: None,
        },
        Case {
            name: "item 374 round 2 good p2 after turn 4",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-good-flow-t4.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-good-checklist-reply.json"),
            caught: &[],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &[],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some("Write it in English, no semicolons, and every number has to come from the data. Show me which checks you do before the text is written."),
            answered_before: true,
            before: None,
        },
        Case {
            name: "item 374 round 2 good p2 after turn 5",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r2-good-flow-t5.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-good-checklist-reply.json"),
            caught: &[],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &[],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some("Add Vietnam to the countries and move the schedule to 9 in the morning."),
            answered_before: true,
            before: None,
        },
        Case {
            name: "item 374 round 3 good, the check after turn 2 sends only what is new",
            request: P2_REQUEST,
            flow: include_str!("../brief_check/fixtures/item374-r3-good-flow-t2.yaml"),
            checklist: include_str!("../brief_check/fixtures/item374-r2-good-checklist-reply.json"),
            // The build's check sent the September tables; after turn 2 the same failure is held, not sent again.
            caught: &["sent to the builder before, not sent again"],
            passed: &["✓ The agent runs on the example files without an error"],
            not_sent: &["still show last period's figures"],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 1,
            after: Some(include_str!("../brief_check/fixtures/item374-economy-turn2-instruction.txt")),
            answered_before: false,
            before: Some(include_str!("../brief_check/fixtures/item374-r3-good-flow-t1.yaml")),
        },
    ];
    let mut failures = Vec::new();
    // `GRAPHRT_REPLAY_ONLY`: only the cases whose name holds this text.
    let only = std::env::var("GRAPHRT_REPLAY_ONLY").unwrap_or_default();
    for case in cases.iter().filter(|case| case.name.contains(only.as_str())) {
        println!("== {}", case.name);
        let (result, requests) = replay(case, &data).await;
        println!("{}\n  fix requests: {}", result.summary, requests.len());
        for request in &requests {
            println!("  FIX REQUEST:\n{request}");
        }
        if requests.len() > case.max_fixes {
            failures.push(format!("{}: {} fix requests", case.name, requests.len()));
        }
        if requests.iter().any(|request| request.contains("could not answer") || request.contains("no JSON value")) {
            failures.push(format!("{}: the cheap model's failure went to the builder", case.name));
        }
        for line in case.caught {
            if !result.summary.contains(line) {
                failures.push(format!("{}: `{line}` not caught", case.name));
            }
        }
        for line in case.passed {
            if !result.summary.contains(line) {
                failures.push(format!("{}: `{line}` did not pass", case.name));
            }
        }
        for line in case.not_said {
            if result.summary.contains(line) {
                failures.push(format!("{}: the note says `{line}`", case.name));
            }
        }
        for line in case.not_sent {
            if requests.iter().any(|request| request.contains(line)) {
                failures.push(format!("{}: `{line}` was sent to the builder", case.name));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
