//! The harness of the router rounds (items 374 and 375): builds multi-turn prompts from a JSON file as the app does
//! (the build, the check against the request, the chat changes), saves everything the person sees, then optionally runs
//! the result on the example files. Every test of it is ignored: it calls models, and a round costs the owner's money
//! (a round is only run with the owner's go).
//! `GRAPHRT_ADV_PROMPTS=<json> GRAPHRT_ADV_OUT=<dir> GRAPHRT_REPORT_DATA=<dataset>` plus the usual `GRAPHRT_EVAL_*`
//! variables; `GRAPHRT_ADV_ONLY=p1,p3` picks prompts, `GRAPHRT_ADV_MODE=economy` the build mode. The use-case set of
//! item 375 is `fixtures/use-cases/use-cases.json`; the scripts and the recording proxy of the round are in
//! `docs/rounds/item375`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;

use super::report::{
    copy_dir, data_dir, plugin_service, report_inputs, run_report, run_report_for_case, shellexpand_home, APP_DATA,
};
use super::{env_or, eval_setup, first_line, force_path_from_env, EvalSetup, PrintLogger, QuietSink, NO_OLLAMA};
use crate::agent_builder::{build_agent_in, revise_agent_with_model, BuildRequest};
use crate::agent_files::AgentFiles;
use crate::engine::RunManager;
use crate::storage::Database;

pub(crate) static MODEL_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub(crate) static CONFIRMATIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub(crate) static USAGE_IN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(crate) static USAGE_OUT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The account token of the e2e account from its script (the refresh token works once: one copy at a time,
/// and the token is kept for five minutes), as the signed in app gets it from collab.
#[derive(Debug)]
pub(super) struct ScriptTokens;

static TOKEN: std::sync::Mutex<Option<(String, Instant)>> = std::sync::Mutex::new(None);

pub(super) fn e2e_token() -> Result<String, String> {
    let mut held = TOKEN.lock().map_err(|_| "token lock".to_owned())?;
    if let Some((token, at)) = held.as_ref() {
        if at.elapsed().as_secs() < 20 {
            return Ok(token.clone());
        }
    }
    let script = format!("{}/.config/graphrt-secrets/router-e2e-token.sh", std::env::var("HOME").unwrap());
    let out = std::process::Command::new(script).output().map_err(|error| error.to_string())?;
    if !out.status.success() {
        return Err("the token script failed".into());
    }
    let token = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    *held = Some((token.clone(), Instant::now()));
    Ok(token)
}

impl crate::graphrt_credit::account::AccountTokens for ScriptTokens {
    fn access(&self) -> futures::future::BoxFuture<'_, crate::error::AppResult<String>> {
        Box::pin(async { e2e_token().map_err(crate::error::AppError::Credentials) })
    }
}

/// `available_micro` of the personal wallet (no model call; curl, the harness has no TLS client of its own).
async fn wallet_micro() -> Option<i64> {
    let token = e2e_token().ok()?;
    let url = format!("{}/wallet", std::env::var("GRAPHRT_EVAL_ROUTER_URL").ok()?.trim_end_matches('/'));
    let out = tokio::process::Command::new("curl")
        .args(["-s", "--max-time", "20", "-H", &format!("Authorization: Bearer {token}"), &url])
        .output()
        .await
        .ok()?;
    let body: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    body["personal"]["available_micro"].as_i64()
}

fn routing_row(row: serde_json::Value) {
    println!("ROUTING {row}");
    if let Ok(dir) = std::env::var("GRAPHRT_ADV_OUT") {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(format!("{dir}/routing.jsonl"))
        {
            let _ = writeln!(file, "{row}");
        }
    }
}

/// What the person's "Confirm" button does: the build waits for it, and goes on with the same request.
pub(super) fn answer_like_a_person(progress: crate::agent_builder::BuildProgress) {
    if let Some(credit) = &progress.credit {
        let n = CONFIRMATIONS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        println!("CONFIRM-REQUIRED #{n} ({:?})", credit.reason);
        crate::graphrt_credit::confirm_next_request(
            crate::graphrt_credit::account::SIGNED_IN_MARKER,
            credit.confirm_token.as_deref(),
        );
    }
}

/// The person's answer to the question about the best and the worst campaign slides, once the builder has asked it:
/// the campaigns in order by the figure whose column holds "convert", the topic from the column that holds "topic".
fn campaign_answer(reply: &str) -> Option<String> {
    // As round 30's harness: the campaign question, the brand question and the slides that keep last month's text are
    // answered in one message, whichever of them the builder asked.
    let mut answers: Vec<String> = campaign_order_answer(reply).into_iter().collect();
    if reply.contains("Which ones does the report cover") {
        answers.push("The report covers only the brand Aurora Run.".to_owned());
    }
    if reply.contains("keep last month's text and figures") {
        answers.push("About the other slides that keep last month's text: fill them with the summary of the month, the total CRM customers, the total CRM sales and the change from last month, taken from the numbers.".to_owned());
    }
    (!answers.is_empty()).then(|| answers.join(" "))
}

fn campaign_order_answer(reply: &str) -> Option<String> {
    let start = reply.find("Which figure puts the campaigns in order")?;
    let question = &reply[start..];
    let list = question.split("has: ").nth(1).and_then(|rest| rest.split(')').next()).unwrap_or_default();
    let columns: Vec<&str> = list.split('`').skip(1).step_by(2).collect();
    // A person names columns the question lists: the first of the words found, never a name the files lack (round 33's
    // answer named `Converted` and `Topic`, which no listed sheet had, and the builder left the slides as they were).
    let pick = |needles: &[&str]| {
        needles.iter().find_map(|needle| columns.iter().find(|column| column.to_lowercase().contains(needle))).copied()
    };
    let order = pick(&["convert", "ctr", "open", "click", "gmv", "recipient"])?.to_owned();
    let topic = pick(&["topic", "subject", "theme", "preview"])?.to_owned();
    Some(format!(
        "About the campaign slides: put the campaigns in order by `{order}` (the highest is the best, the lowest is the worst) and the topic is the column `{topic}`."
    ))
}

/// Item 375: the use-case set. `GRAPHRT_UC_DATA` is the folder `make_use_cases.py --out` made.
fn uc_files(prompt: &serde_json::Value, key: &str) -> Vec<String> {
    let files = uc_files_as_given(prompt, key);
    // The files a run is given (not the examples the builder reads): the example hosts they name are the page stand-in's
    // when the harness answers the services itself (`GRAPHRT_MOCK_SERVICES=1`).
    if key != "files" || !super::mock_services::enabled() {
        return files;
    }
    let (Ok(runtime), Ok(folder)) = (tokio::runtime::Handle::try_current(), tempfile::tempdir()) else { return files };
    let folder = folder.keep();
    let made = tokio::task::block_in_place(|| {
        runtime.block_on(async {
            let services = super::mock_services::services().await.ok()?;
            Some(super::mock_pages::prepare_run_files(&files, &folder, services.port).await)
        })
    });
    made.unwrap_or(files)
}

fn uc_files_as_given(prompt: &serde_json::Value, key: &str) -> Vec<String> {
    let root = std::env::var("GRAPHRT_UC_DATA").map(|raw| PathBuf::from(shellexpand_home(&raw)));
    prompt[key]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|name| name.as_str())
                .filter_map(|name| root.as_ref().ok().map(|root| root.join(name).display().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The person's reply to the builder's questions: the `answers` of the case whose pattern the question matches, each once.
fn case_answer(
    reply: &str,
    prompt: &serde_json::Value,
    used: &mut std::collections::BTreeSet<usize>,
) -> Option<String> {
    if !reply.contains('?') {
        return None;
    }
    let mut said = Vec::new();
    for (index, answer) in prompt["answers"].as_array()?.iter().enumerate() {
        let pattern = regex::Regex::new(&format!("(?i){}", answer["when"].as_str()?)).ok()?;
        if !used.contains(&index) && pattern.is_match(reply) {
            used.insert(index);
            said.push(answer["say"].as_str()?.to_owned());
        }
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/// The test inputs of a use-case agent: each file input gets the run file that shares a word with its name (else the next
/// unused one), a list of files gets all of them, any other input the value of the case that goes with it (by what it looks
/// like, then by a shared word, in any language: [`super::case_values`]), else its default.
pub(super) fn case_inputs(flow_yaml: &str, prompt: &serde_json::Value) -> serde_json::Value {
    let files = uc_files(&prompt["run"], "files");
    let values = prompt["run"]["values"].as_object().cloned().unwrap_or_default();
    let mut inputs = serde_json::Map::new();
    let Ok(summary) = crate::flow::summarize_flow(flow_yaml) else { return json!({}) };
    let mut unused: Vec<String> = files.clone();
    let mut used_values = std::collections::BTreeSet::new();
    for input in summary.inputs {
        let asked = format!("{} {}", input.name, input.label).to_lowercase();
        let words: Vec<String> =
            asked.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_owned).collect();
        let value = match input.input_type.as_str() {
            "file" => {
                let pick = unused.iter().position(|f| {
                    let stem = f.rsplit('/').next().unwrap_or(f).to_lowercase();
                    words.iter().any(|w| stem.contains(w.as_str()))
                });
                let at = pick.or(if unused.is_empty() { None } else { Some(0) });
                match at {
                    Some(at) => json!(unused.remove(at)),
                    None => json!(files.first().cloned().unwrap_or_default()),
                }
            }
            "file-list" | "array[file]" => json!(files),
            _ => match super::case_values::from_case(
                &input.name,
                &input.label,
                &input.input_type,
                input.default_value.as_ref(),
                &values,
                &mut used_values,
            ) {
                Some(value) => value,
                None => match &input.default_value {
                    Some(default) => default.clone(),
                    None if input.input_type == "number" => json!(1),
                    None if input.input_type == "checkbox" => json!(true),
                    None if input.input_type == "select" => json!(input.options.first().cloned().unwrap_or_default()),
                    None => super::case_values::made_up(&input.name, &input.label, &input.input_type, &values),
                },
            },
        };
        inputs.insert(input.name, value);
    }
    serde_json::Value::Object(inputs)
}

#[derive(Debug)]
struct Counting(Arc<dyn graphrt_llm::ChatModel>);

impl graphrt_llm::ChatModel for Counting {
    fn chat(
        &self,
        request: graphrt_llm::ChatRequest,
    ) -> futures::future::BoxFuture<'_, Result<graphrt_llm::ChatStream, graphrt_llm::LlmError>> {
        let n = MODEL_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let size = serde_json::to_string(&request).map(|text| text.len()).unwrap_or(0);
        println!("MODEL-CALL #{n} request_chars={size}");
        if let Ok(dir) = std::env::var("GRAPHRT_ADV_OUT") {
            let _ =
                std::fs::write(format!("{dir}/call-{n:02}.json"), serde_json::to_string(&request).unwrap_or_default());
        }
        let limit = std::env::var("GRAPHRT_ADV_LIMIT").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(40);
        if n > limit {
            println!("HARD LIMIT REACHED");
            std::process::exit(3);
        }
        let last_user: String = request
            .messages
            .iter()
            .rev()
            .find(|message| matches!(message.role, graphrt_llm::Role::User))
            .map(|message| message.text().chars().take(90).collect())
            .unwrap_or_default();
        let messages = request.messages.len();
        let max_tokens = request.max_tokens;
        let inner = self.0.clone();
        Box::pin(async move {
            use futures::StreamExt;
            let session = crate::graphrt_credit::current_session();
            let started = Instant::now();
            let wallet_before = wallet_micro().await;
            cost_guard(wallet_before);
            let stream = match inner.chat(request).await {
                Ok(stream) => stream,
                Err(error) => {
                    routing_row(json!({"n": n, "session": session, "last_user": last_user, "messages": messages,
                        "request_chars": size, "wallet_before_micro": wallet_before,
                        "latency_ms": started.elapsed().as_millis() as u64, "error": error.to_string().chars().take(300).collect::<String>()}));
                    return Err(error);
                }
            };
            let row = Arc::new(std::sync::Mutex::new(json!({"n": n, "session": session, "last_user": last_user,
                "messages": messages, "request_chars": size, "max_tokens": max_tokens, "wallet_before_micro": wallet_before})));
            let ended = row.clone();
            // The reply text of each call is kept (round 33: does a chat change answer with a patch?).
            let reply = Arc::new(std::sync::Mutex::new(String::new()));
            let reply_end = reply.clone();
            let mapped = stream.inspect(move |item| {
                if let (Ok(graphrt_llm::ChatDelta::Text(text)), Ok(mut reply)) = (item, reply.lock()) {
                    reply.push_str(text);
                }
                let Ok(mut row) = row.lock() else { return };
                match item {
                    Ok(graphrt_llm::ChatDelta::Served(served)) => {
                        row["tier"] = json!(served.tier);
                        row["served_model"] = json!(served.served_model);
                        row["served_provider"] = json!(served.served_provider);
                        row["priced_model"] = json!(served.priced_model);
                        row["fallback"] = json!(served.fallback);
                        row["fallback_reason"] = json!(served.fallback_reason);
                        row["escalated"] = json!(served.escalated);
                    }
                    Ok(graphrt_llm::ChatDelta::Usage(u)) => {
                        let (i, o) = (
                            USAGE_IN.fetch_add(u.prompt_tokens, std::sync::atomic::Ordering::SeqCst) + u.prompt_tokens,
                            USAGE_OUT.fetch_add(u.completion_tokens, std::sync::atomic::Ordering::SeqCst)
                                + u.completion_tokens,
                        );
                        println!(
                            "USAGE call={n} in={} out={} cache_read={} cache_write={} cum_in={i} cum_out={o}",
                            u.prompt_tokens, u.completion_tokens, u.cache_read_tokens, u.cache_write_tokens
                        );
                        row["prompt_tokens"] = json!(u.prompt_tokens);
                        row["completion_tokens"] = json!(u.completion_tokens);
                        row["cache_read_tokens"] = json!(u.cache_read_tokens);
                        row["cache_write_tokens"] = json!(u.cache_write_tokens);
                        row["cost_micros"] = json!(u.cost_micros);
                    }
                    // (usage and served-by come after the finish: the row is written when the stream ends)
                    Ok(graphrt_llm::ChatDelta::Finish(reason)) => {
                        row["finish"] = json!(format!("{reason:?}"));
                        row["latency_ms"] = json!(started.elapsed().as_millis() as u64);
                    }
                    Err(error) => {
                        row["stream_error"] = json!(error.to_string().chars().take(300).collect::<String>());
                    }
                    _ => {}
                }
            });
            let at_end = futures::stream::once(async move {
                if let Ok(row) = ended.lock() {
                    routing_row(row.clone());
                }
                if let (Ok(dir), Ok(reply)) = (std::env::var("GRAPHRT_ADV_OUT"), reply_end.lock()) {
                    let _ = std::fs::write(format!("{dir}/call-{n:02}-reply.txt"), reply.as_str());
                }
            })
            .filter_map(|()| async { None });
            Ok(Box::pin(mapped.chain(at_end)) as graphrt_llm::ChatStream)
        })
    }
}

/// The wallet below which no call is made: the round's limit (`GRAPHRT_ADV_WALLET_FLOOR`) and the prompt's own
/// (`GRAPHRT_ADV_BUILD_FLOOR`), each with room for the call about to be made.
fn cost_guard(wallet: Option<i64>) {
    let Some(wallet) = wallet else { return };
    let floor = |name: &str| std::env::var(name).ok().and_then(|value| value.parse::<i64>().ok());
    if floor("GRAPHRT_ADV_WALLET_FLOOR").is_some_and(|floor| wallet < floor) {
        println!("STOP-COST-LIMIT wallet {wallet} below the round floor");
        std::process::exit(4);
    }
    if floor("GRAPHRT_ADV_BUILD_FLOOR").is_some_and(|floor| wallet < floor) {
        println!("STOP-BUILD-LIMIT wallet {wallet} below the prompt floor");
        std::process::exit(6);
    }
}

/// Ends the round when the wallet cannot pay (the wallet is the hard cost limit).
fn stop_when_out_of_credit(error: &crate::error::AppError, what: &str) {
    if let crate::error::AppError::CreditRefused(refusal) = error {
        if refusal.kind != crate::graphrt_credit::RefusalKind::ConfirmRequired {
            println!("STOP-OUT-OF-CREDIT at {what}: {:?} {}", refusal.kind, first_line(&refusal.detail));
            std::process::exit(5);
        }
    }
}

/// The check against the request as `brief_check::check_new_agent` does it after the app's build, with the harness's
/// builder (counted, metered) instead of the one from the credential store.
#[allow(clippy::too_many_arguments)]
async fn brief_check_like_the_app(
    db: &Database,
    credentials: &Arc<crate::credentials::CredentialStore>,
    builder: &crate::agent_builder::BuilderModel,
    agent_id: &str,
    example_files: &[String],
    progress: &(dyn Fn(crate::agent_builder::BuildProgress) + Send + Sync),
    meter: &Arc<crate::agent_builder::build_spend::Meter>,
    dir: &std::path::Path,
    file_name: &str,
) {
    use crate::agent_builder::brief_check::{
        self,
        rounds::{FixOutcome, Fixed},
    };
    if crate::agent_builder::ask_first::is_waiting(db, agent_id) || meter.limit_reached() {
        println!("BRIEF-CHECK skipped (waiting for an answer, or the build stopped at its limit)");
        return;
    }
    let config = brief_check::config::config();
    let saved = crate::agent_builder::saved_files::load(db, agent_id).ok().flatten();
    let files = saved.as_ref().map(|saved| saved.files.clone()).unwrap_or_default();
    let language =
        db.get_agent(agent_id).map(|agent| crate::agent_builder::language::detect(&agent.description)).unwrap();
    let setup = brief_check::Setup {
        db,
        agent_id,
        config,
        cheap: builder.model.clone(),
        meter: meter.clone(),
        on_progress: progress,
        files: &files,
        structure_note: saved.as_ref().map(|saved| saved.note.as_str()),
        with_example_files: !example_files.is_empty(),
        example_paths: example_files,
    };
    // As `check_new_agent`: the plugins the trial may install are installed from the catalog, the others previewed.
    let install = |names: Vec<String>| -> futures::future::BoxFuture<
        'static,
        Result<(), crate::agent_builder::dry_run::InstallFailure>,
    > {
        Box::pin(crate::agent_builder::dry_run::install_listed(
            names,
            &config.installable_plugins,
            std::time::Duration::from_secs(config.install_seconds),
        ))
    };
    let agent_model_retry =
        meter.allows(config.agent_model_run_estimate_idr as f64) == crate::agent_builder::build_spend::Allowance::Go;
    let env = brief_check::run::RunEnv {
        cheap_model_failures: &config.cheap_model_failures,
        agent_model_retry,
        installable: &config.installable_plugins,
        install: &install,
        files: &files,
        models: None,
    };
    let env = &env;
    let run = |flow_yaml: String| async move {
        let started = Instant::now();
        let outcome = brief_check::run::on_examples(
            db,
            credentials,
            agent_id,
            &flow_yaml,
            example_files,
            &config.run_model,
            &config.run_model_drop_params,
            language,
            env,
        )
        .await;
        println!(
            "BRIEF-CHECK run {}s end {:?} not_run {:?} model calls {}",
            started.elapsed().as_secs(),
            outcome.end,
            outcome.not_run,
            outcome.tokens.len()
        );
        outcome
    };
    let fix = |request: String| async move {
        println!("BRIEF-CHECK fix request chars {}", request.len());
        let _ = std::fs::write(dir.join("brief-check-fix-request.txt"), &request);
        let before = db.get_agent(agent_id).map(|agent| agent.current_version).unwrap_or_default();
        match crate::agent_builder::revise_from_the_app(db, builder, agent_id, &request, progress).await {
            Ok(revision) if revision.agent.current_version != before => {
                FixOutcome::Changed(Fixed { summary: revision.summary, previous_version: before })
            }
            Ok(revision) if revision.explanation.contains('?') => FixOutcome::Asked,
            Ok(_) => FixOutcome::NoChange,
            Err(error) => {
                println!("BRIEF-CHECK fix failed: {}", first_line(&error.to_string()));
                FixOutcome::NoChange
            }
        }
    };
    let started = Instant::now();
    match brief_check::check_agent(&setup, run, fix).await {
        Ok(Some(result)) => {
            println!(
                "BRIEF-CHECK passed {} in {}s tools {:?}\n{}",
                result.passed,
                started.elapsed().as_secs(),
                result.tools,
                result.summary
            );
            let checklist = db.get_agent_setting(agent_id, brief_check::checklist::SETTING_KEY).ok().flatten();
            let _ = std::fs::write(
                dir.join(file_name),
                serde_json::to_string_pretty(&json!({"passed": result.passed, "summary": result.summary, "tools": result.tools, "checklist": checklist, "spent_idr": meter.spent_idr()})).unwrap_or_default(),
            );
        }
        Ok(None) => println!("BRIEF-CHECK none (no checklist)"),
        Err(error) => println!("BRIEF-CHECK error {error}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model, the network and the generic dataset"]
async fn live_eval_advanced() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    force_path_from_env();
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "gpt-5.4-mini");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "1").parse().unwrap();
    let prompts: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(shellexpand_home(&std::env::var("GRAPHRT_ADV_PROMPTS").unwrap())).unwrap(),
    )
    .unwrap();
    let only: Vec<String> = std::env::var("GRAPHRT_ADV_ONLY")
        .map(|list| list.split(',').map(|item| item.trim().to_owned()).collect())
        .unwrap_or_default();
    let out_root = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_ADV_OUT").unwrap())).join(&model_name);
    let data = if std::env::var("GRAPHRT_UC_DATA").is_ok() {
        PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").unwrap()))
    } else {
        data_dir()
    };
    let with_runs = env_or("GRAPHRT_EVAL_RUN", "1") != "0";
    let EvalSetup { mut builder, credentials, azure, bedrock, .. } = eval_setup(&model_name);
    // As `resolve_builder_model` does in the app: every builder call is counted on the meter of its build.
    builder.model = crate::agent_builder::build_spend::MeteredModel::wrap(Arc::new(Counting(builder.model.clone())));
    let wallet_start = wallet_micro().await;
    println!("WALLET-START {wallet_start:?}");
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials.clone()).await;
    for prompt in prompts.as_array().unwrap() {
        let id = prompt["id"].as_str().unwrap();
        if !only.is_empty() && !only.iter().any(|item| item == id) {
            continue;
        }
        let turns: Vec<String> =
            prompt["turns"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_owned()).collect();
        for attempt in 1..=attempts {
            let dir = out_root.join(format!("{id}-a{attempt}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("out")).unwrap();
            let db = Arc::new(Database::open_in_memory().unwrap());
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, NO_OLLAMA).unwrap();
            if let Ok(url) = std::env::var("GRAPHRT_EVAL_ROUTER_URL") {
                db.set_setting(crate::graphrt_credit::SETTING_ROUTER_URL, &url).unwrap();
            }
            if let Some(settings) = &azure {
                crate::azure_openai::save(&db, settings).unwrap();
            }
            if let Some(settings) = &bedrock {
                crate::bedrock::save(&db, settings).unwrap();
            }
            let uc_case = std::env::var("GRAPHRT_UC_DATA").is_ok() && id.starts_with("uc");
            let example_files: Vec<String> = if uc_case {
                uc_files(prompt, "example_files")
            } else if std::env::var("GRAPHRT_REPORT_EXAMPLES").as_deref() == Ok("1") {
                [
                    "template-detail-report.xlsx",
                    "monthly-segment-campaign.xlsx",
                    "raw-transactions.csv",
                    "sku-2026-10.parquet",
                    "aurora-mbr-2026-09.pptx",
                ]
                .iter()
                .map(|name| data.join(name).display().to_string())
                .collect()
            } else {
                Vec::new()
            };
            let started = Instant::now();
            // Item 374: the mode goes with the request as the app sends it (kept with the agent, #496: its chat changes follow it).
            let request_mode = std::env::var("GRAPHRT_ADV_MODE").ok().filter(|mode| !mode.trim().is_empty());
            let kind =
                if prompt["kind"] == "chatbot" { Some(crate::storage::models::AgentKind::Chatbot) } else { None };
            let knowledge_files = uc_files(prompt, "knowledge_files");
            let mut request = BuildRequest {
                description: turns[0].clone(),
                kind,
                example_files: example_files.clone(),
                context_files: uc_files(prompt, "context_files"),
                expected_files: uc_files(prompt, "expected_files"),
                knowledge_files: knowledge_files.clone(),
                mode: request_mode,
                ..Default::default()
            };
            let knowledge = Arc::new(crate::knowledge::KnowledgeService::new(
                db.clone(),
                credentials.clone(),
                app_data.path().join("knowledge"),
                Arc::new(super::QuietKnowledgeSink),
            ));
            request.knowledge_base =
                crate::agent_builder::knowledge_files::create_for_build(&knowledge, &turns[0], &knowledge_files)
                    .unwrap();
            let knowledge_base = request.knowledge_base.clone();
            // uc05 retry: the app refuses a .json example file, so the sample goes in as background text instead.
            let example_files = if std::env::var("GRAPHRT_UC_CONTEXT_FOR_EXAMPLES").is_ok() {
                request.context_files.extend(std::mem::take(&mut request.example_files));
                Vec::new()
            } else {
                example_files
            };
            let mut log = String::new();
            // As the app's build command: one meter for the build and the check against the request after it.
            let meter = crate::agent_builder::build_spend::Meter::for_build(!example_files.is_empty());
            let progress_meter = meter.clone();
            let progress = move |progress: crate::agent_builder::BuildProgress| {
                answer_like_a_person(progress);
                if let Some(question) = progress_meter.notice().question {
                    println!("SPEND-CONFIRM yes, up to {} (above {})", question.upto_idr, question.above_idr);
                    crate::agent_builder::build_spend::answer(&question.id, true);
                }
            };
            let build_builder = builder.in_new_conversation();
            // Item 374: the build mode as the app's build command (`GRAPHRT_ADV_MODE`, empty: the default mode).
            let mode = std::env::var("GRAPHRT_ADV_MODE").ok().filter(|mode| !mode.trim().is_empty());
            let stage_models = crate::agent_builder::build_modes::StageModels::of(
                crate::agent_builder::build_modes::config(),
                mode.as_deref(),
            );
            println!("BUILD-MODE {mode:?} models {stage_models:?}");
            let built = crate::agent_builder::build_spend::metered(
                meter.clone(),
                crate::agent_builder::build_modes::in_mode(stage_models, async {
                    let built = build_agent_in(&db, &build_builder, request, &progress, Some(app_data.path())).await;
                    if let Ok(agent) = &built {
                        brief_check_like_the_app(
                            &db,
                            &credentials,
                            &build_builder,
                            &agent.id,
                            &example_files,
                            &progress,
                            &meter,
                            &dir,
                            "brief-check.json",
                        )
                        .await;
                    }
                    built
                }),
            )
            .await;
            if let (Ok(agent), Some(base)) = (&built, &knowledge_base) {
                let _ = knowledge.rename_knowledge_base(&base.id, &format!("{} knowledge", agent.name));
                match knowledge.sync_knowledge_base(&base.id).await {
                    Ok(_) => println!("KNOWLEDGE-SYNCED base {}", base.id),
                    Err(error) => println!("KNOWLEDGE-SYNC-FAIL {error}"),
                }
            }
            if let Ok(agent) = &built {
                println!("SAVED-MODE {:?}", crate::agent_builder::build_modes::saved_mode(&db, &agent.id));
            }
            println!(
                "BUILD-METER spent {:.0} limit {} limit_reached {}",
                meter.spent_idr(),
                meter.limit_idr(),
                meter.limit_reached()
            );
            let built = built.and_then(|agent| db.get_agent(&agent.id));
            let mut agent = match built {
                Ok(agent) => agent,
                Err(error) => {
                    stop_when_out_of_credit(&error, "the build");
                    std::fs::write(dir.join("turn1-BUILD-FAIL.txt"), format!("{error}\n")).unwrap();
                    println!("[{model_name}] {id} a{attempt} turn1 BUILD-FAIL {}", first_line(&error.to_string()));
                    continue;
                }
            };
            // H2 (round 31): the build's own reply, not the last chat message (the check against the request adds a note after it).
            let reply = db
                .list_builder_messages(&agent.id)
                .unwrap()
                .iter()
                .find_map(|m| m.explanation.clone())
                .unwrap_or_default();
            let mut used_answers = std::collections::BTreeSet::new();
            let mut campaign_reply: Option<String> = if id == "p2" {
                campaign_answer(&reply)
            } else if uc_case {
                case_answer(&reply, prompt, &mut used_answers)
            } else {
                None
            };
            let mut campaign_answered = false;
            log.push_str(&format!(
                "### TURN 1 USER\n{}\n### TURN 1 BUILDER ({}s)\n{reply}\nNAME: {}\n",
                turns[0],
                started.elapsed().as_secs(),
                agent.name
            ));
            std::fs::write(dir.join("flow-t1.yaml"), &agent.flow_yaml).unwrap();
            std::fs::write(dir.join("flow.yaml"), &agent.flow_yaml).unwrap();
            super::language::print_steps(&agent.flow_yaml);
            super::config_split::record(&dir, &agent.flow_yaml);
            dump_project(&db, &agent.id, &dir.join("project-t1"), &dir, "t1");
            let mut turn_list: Vec<String> = turns.clone();
            let mut index = 0;
            // the last turn may raise the campaign question: one more turn then only answers it
            while index + 1 < turn_list.len()
                || (campaign_reply.is_some() && !campaign_answered && turn_list.len() == turns.len())
            {
                index += 1;
                if index >= turn_list.len() {
                    turn_list.push(String::new());
                }
                let number = index + 1;
                if let Some(answer) = campaign_reply.take() {
                    let turn = &mut turn_list[index];
                    *turn = if turn.is_empty() { answer } else { format!("{turn} {answer}") };
                    campaign_answered = true;
                    println!("PERSON-ANSWERS in turn {number}: {}", turn_list[index]);
                }
                let turn = &turn_list[index];
                println!(
                    "TURN-START {number} at {}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0)
                );
                match revise_agent_with_model(&db, &builder, &agent.id, turn, &answer_like_a_person).await {
                    Ok(revision) => {
                        log.push_str(&format!(
                            "### TURN {number} USER\n{turn}\n### TURN {number} BUILDER\n{}\nSUMMARY: {}\n",
                            revision.explanation, revision.summary
                        ));
                        let changed: Vec<String> =
                            revision.changed_files.iter().map(|f| format!("{:?} {}", f.change, f.path)).collect();
                        log.push_str(&format!(
                            "CHANGED_FILES: {changed:?}\nCHANGED_STEPS: {:?}\n",
                            revision.changed_step_ids
                        ));
                        agent = revision.agent;
                        if id == "p2" && !campaign_answered {
                            campaign_reply = campaign_answer(&revision.explanation);
                        } else if uc_case && !campaign_answered {
                            campaign_reply = case_answer(&revision.explanation, prompt, &mut used_answers);
                        }
                        dump_project(
                            &db,
                            &agent.id,
                            &dir.join(format!("project-t{number}")),
                            &dir,
                            &format!("t{number}"),
                        );
                        super::config_split::record(&dir.join(format!("project-t{number}")), &agent.flow_yaml);
                        std::fs::write(dir.join(format!("flow-t{number}.yaml")), &agent.flow_yaml).unwrap();
                        std::fs::write(dir.join("flow.yaml"), &agent.flow_yaml).unwrap();
                    }
                    Err(error) => {
                        stop_when_out_of_credit(&error, &format!("turn {number}"));
                        log.push_str(&format!("### TURN {number} USER\n{turn}\n### TURN {number} FAILED\n{error}\n"));
                        println!(
                            "[{model_name}] {id} a{attempt} turn{number} REVISE-FAIL {}",
                            first_line(&error.to_string())
                        );
                    }
                }
            }
            // Item 378 N15: the first check ran before the turns. When a turn could not be built, the check is made
            // again, as the app makes it after a chat change, and it must carry an item for that request.
            if !crate::agent_builder::unbuilt::kept(&db, &agent.id).is_empty() {
                println!("UNBUILT {:?}", crate::agent_builder::unbuilt::kept(&db, &agent.id));
                brief_check_like_the_app(
                    &db,
                    &credentials,
                    &build_builder,
                    &agent.id,
                    &example_files,
                    &progress,
                    &meter,
                    &dir,
                    "brief-check-final.json",
                )
                .await;
            }
            let triggers: Vec<String> = db
                .list_triggers(Some(&agent.id))
                .unwrap()
                .iter()
                .map(|t| format!("{} ({}, enabled {})", t.cron_expression, t.timezone, t.enabled))
                .collect();
            log.push_str(&format!("SCHEDULES: {triggers:?}\n"));
            let history = db.list_builder_messages(&agent.id).map(|m| format!("{m:#?}")).unwrap_or_default();
            std::fs::write(dir.join("chat-history.txt"), history).unwrap();
            std::fs::write(dir.join("transcript.md"), &log).unwrap();
            super::print_trials(&format!("{id} a{attempt}"), &example_files);
            println!(
                "[{model_name}] {id} a{attempt} BUILT total {}s schedules {triggers:?}",
                started.elapsed().as_secs()
            );
            println!(
                "WALLET-AFTER-BUILD {:?} confirmations {}",
                wallet_micro().await,
                CONFIRMATIONS.load(std::sync::atomic::Ordering::SeqCst)
            );
            println!(
                "SAVED-RUN-START at {}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0)
            );
            if !with_runs {
                continue;
            }
            // Item 374: no saved run when the round's money is nearly spent (`GRAPHRT_ADV_RUN_FLOOR`).
            let run_floor = std::env::var("GRAPHRT_ADV_RUN_FLOOR").ok().and_then(|value| value.parse::<i64>().ok());
            if let (Some(floor), Some(wallet)) = (run_floor, wallet_micro().await) {
                if wallet < floor {
                    println!("SKIP-SAVED-RUN wallet {wallet} below the run floor {floor}");
                    continue;
                }
            }
            if prompt["kind"] == "chatbot" {
                // Item 375: a chatbot is asked the questions of the case's facts, one chat each.
                if let Some(base) = &knowledge_base {
                    if let Err(error) =
                        crate::chatbot_setup::attach_knowledge_base(&db, &agent.id, &base.id, &|_| false.into())
                    {
                        println!("ATTACH-KNOWLEDGE {error}");
                    }
                }
                let facts: serde_json::Value =
                    serde_json::from_str(&std::fs::read_to_string(data.join("expected/uc02-facts.json")).unwrap())
                        .unwrap();
                let conversations = crate::conversations::ConversationManager::new(
                    db.clone(),
                    credentials.clone(),
                    Arc::new(super::QuietConversationSink),
                );
                let mut lines = Vec::new();
                for item in facts["questions"].as_array().unwrap() {
                    let question = item["q"].as_str().unwrap();
                    let chat = conversations.start_test_conversation(&agent.id).unwrap().conversation;
                    let detail = conversations.send_customer_message(&chat.id, question).await;
                    let reply = match &detail {
                        Ok(detail) => detail
                            .messages
                            .iter()
                            .rev()
                            .find(|m| m.author == crate::conversations::models::MessageAuthor::Bot)
                            .map(|m| m.text.clone())
                            .unwrap_or_default(),
                        Err(error) => {
                            stop_when_out_of_credit(error, "a chat");
                            format!("ERROR {error}")
                        }
                    };
                    println!("CHAT Q: {question}\nCHAT A: {reply}");
                    lines.push(json!({"q": question, "expect": item["expect"], "reply": reply}));
                }
                std::fs::write(dir.join("chat.json"), serde_json::to_string_pretty(&lines).unwrap()).unwrap();
                println!("WALLET-AFTER-RUN {:?}", wallet_micro().await);
                continue;
            }
            let files_dir = tempfile::tempdir().unwrap();
            let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(QuietSink))
                .with_agent_files(Arc::new(AgentFiles::new(files_dir.path())));
            let inputs =
                if uc_case { case_inputs(&agent.flow_yaml, prompt) } else { report_inputs(&agent.flow_yaml, &data) };
            std::fs::write(dir.join("inputs.json"), serde_json::to_string_pretty(&inputs).unwrap()).unwrap();
            let case_values = prompt["run"]["values"].as_object().cloned().unwrap_or_default();
            match run_report_for_case(&db, &runs, &plugins, &agent, inputs, &data, &dir.join("out"), &case_values).await
            {
                Ok((run_id, outcome)) => {
                    let events = db.list_run_events(&run_id).unwrap_or_default();
                    let lines: Vec<String> = events.iter().map(|r| r.event.to_string()).collect();
                    std::fs::write(dir.join("events.jsonl"), lines.join("\n")).unwrap();
                    std::fs::write(dir.join("run.json"), serde_json::to_string_pretty(&json!({"status": outcome.status, "error": outcome.error, "seconds": outcome.seconds, "questions": outcome.questions, "outputs": outcome.outputs})).unwrap()).unwrap();
                    copy_dir(files_dir.path(), &dir.join("workspace"));
                    // What the saved run wrote, against what the check said it did not (item 378's rerun 8, uc09).
                    let written = super::report_files::files_below(&dir.join("workspace"));
                    println!(
                        "RUN-FILES {} file(s): {}",
                        written.len(),
                        written.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
                    );
                    let check_summary = std::fs::read_to_string(dir.join("brief-check.json"))
                        .ok()
                        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                        .and_then(|check| check["summary"].as_str().map(str::to_owned))
                        .unwrap_or_default();
                    for contradiction in super::report_files::contradicted_file_claims(&check_summary, &written) {
                        println!("CHECK-VS-RUN {contradiction}");
                    }
                    println!("WALLET-AFTER-RUN {:?}", wallet_micro().await);
                    println!(
                        "[{model_name}] {id} a{attempt} RUN {} {}s {}",
                        outcome.status,
                        outcome.seconds,
                        first_line(&outcome.error.unwrap_or_default())
                    );
                }
                Err(problem) => {
                    std::fs::write(dir.join("run.json"), json!({"status": "harness", "error": problem}).to_string())
                        .unwrap();
                    println!("[{model_name}] {id} a{attempt} RUN-HARNESS {}", first_line(&problem));
                }
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real model, the network and the generic dataset"]
async fn live_eval_run_saved() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "gpt-5.4-mini");
    let data = if std::env::var("GRAPHRT_UC_DATA").is_ok() {
        PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").unwrap()))
    } else {
        data_dir()
    };
    let dir = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_ADV_DIR").unwrap()));
    let flow_yaml = std::fs::read_to_string(dir.join("flow.yaml")).unwrap();
    let EvalSetup { credentials, azure, bedrock, .. } = eval_setup(&model_name);
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials.clone()).await;
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, NO_OLLAMA).unwrap();
    if let Some(settings) = &azure {
        crate::azure_openai::save(&db, settings).unwrap();
    }
    if let Some(settings) = &bedrock {
        crate::bedrock::save(&db, settings).unwrap();
    }
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "saved".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: String::new(),
            flow_yaml,
        })
        .unwrap();
    let files_dir = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(QuietSink))
        .with_agent_files(Arc::new(AgentFiles::new(files_dir.path())));
    let inputs = match std::env::var("GRAPHRT_UC_CASE") {
        Ok(case) => {
            let prompts: serde_json::Value = serde_json::from_str(
                &std::fs::read_to_string(shellexpand_home(&std::env::var("GRAPHRT_ADV_PROMPTS").unwrap())).unwrap(),
            )
            .unwrap();
            let prompt = prompts.as_array().unwrap().iter().find(|p| p["id"] == case.as_str()).unwrap().clone();
            case_inputs(&agent.flow_yaml, &prompt)
        }
        Err(_) => report_inputs(&agent.flow_yaml, &data),
    };
    let out = dir.join("out");
    match run_report(&db, &runs, &plugins, &agent, inputs, &data, &out).await {
        Ok((run_id, outcome)) => {
            let events = db.list_run_events(&run_id).unwrap_or_default();
            let lines: Vec<String> = events.iter().map(|r| r.event.to_string()).collect();
            std::fs::write(dir.join("events.jsonl"), lines.join("\n")).unwrap();
            std::fs::write(dir.join("run.json"), serde_json::to_string_pretty(&json!({"status": outcome.status, "error": outcome.error, "seconds": outcome.seconds, "questions": outcome.questions, "outputs": outcome.outputs})).unwrap()).unwrap();
            copy_dir(files_dir.path(), &dir.join("workspace"));
            println!("RUN {} {}s {}", outcome.status, outcome.seconds, first_line(&outcome.error.unwrap_or_default()));
        }
        Err(problem) => println!("RUN-HARNESS {}", first_line(&problem)),
    }
}

/// Writes the files of the agent's project folder (if it has one) and the config-split score.
fn dump_project(db: &Database, agent_id: &str, to: &std::path::Path, dir: &std::path::Path, tag: &str) {
    let _ = std::fs::create_dir_all(to);
    match crate::projects::built::files(db, agent_id) {
        Ok(files) if !files.is_empty() => {
            let mut list = String::new();
            for file in &files {
                list.push_str(&format!("{} {:?} {}b\n", file.path, file.kind, file.bytes));
                if let Ok(text) = crate::projects::built::read_file(db, agent_id, &file.path) {
                    let target = to.join(&file.path);
                    if let Some(parent) = target.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(target, text);
                }
            }
            let _ = std::fs::write(dir.join(format!("files-{tag}.txt")), list);
        }
        Ok(_) => {
            let _ = std::fs::write(dir.join(format!("files-{tag}.txt")), "NO PROJECT (one document)\n");
        }
        Err(error) => {
            let _ = std::fs::write(dir.join(format!("files-{tag}.txt")), format!("ERR {error}\n"));
        }
    }
}

#[derive(Debug)]
struct ScriptedOpenai(Arc<dyn graphrt_llm::ChatModel>);

impl crate::engine::ModelRegistrySource for ScriptedOpenai {
    fn build_registry(
        &self,
        _credentials: &crate::credentials::CredentialStore,
        _db: &Database,
    ) -> crate::error::AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new().with("openai", self.0.clone()))
    }
}

/// Scratch: the saved agent of a live round runs with the Test form's defaults and a scripted model (no router, no cost).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "scratch: needs GRAPHRT_ADV_DIR, the dataset and the plugins"]
async fn scratch_saved_agent_runs_with_defaults_and_a_scripted_model() {
    let data = data_dir();
    let dir = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_ADV_DIR").unwrap()));
    let markets = std::fs::read_dir(dir.join("workspace/agent-files"))
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path()
        .join("config/markets.csv");
    let flow_yaml = std::fs::read_to_string(dir.join("flow.yaml"))
        .unwrap()
        .replace("provider: graphrt", "provider: openai")
        .replace("name: graphrt-auto", "name: gpt-4o-mini");
    let credentials = Arc::new(crate::credentials::CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials.clone()).await;
    let db = Arc::new(Database::open_in_memory().unwrap());
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "saved".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: String::new(),
            flow_yaml,
        })
        .unwrap();
    let files_dir = tempfile::tempdir().unwrap();
    let agent_files = AgentFiles::new(files_dir.path());
    let folder = agent_files.agent_folder(&agent.id).unwrap();
    std::fs::create_dir_all(folder.join("config")).unwrap();
    std::fs::copy(&markets, folder.join("config/markets.csv")).unwrap();
    let answer = std::fs::read_to_string(dir.join("scripted-answer.json")).unwrap();
    let model = Arc::new(graphrt_llm::mock::MockModel::new(
        (0..4).map(|_| graphrt_llm::mock::MockModel::text(&answer)).collect(),
    ));
    let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(QuietSink))
        .with_model_registry_source(Arc::new(ScriptedOpenai(model)))
        .with_agent_files(Arc::new(agent_files));
    let inputs = report_inputs(&agent.flow_yaml, &data);
    println!("INPUTS {inputs}");
    let out = tempfile::tempdir().unwrap();
    match run_report(&db, &runs, &plugins, &agent, inputs, &data, out.path()).await {
        Ok((run_id, outcome)) => {
            let events = db.list_run_events(&run_id).unwrap_or_default();
            for e in events.iter().filter(|r| r.event.to_string().contains("node_failed")) {
                println!("FAILED-EVENT {}", e.event.to_string().chars().take(600).collect::<String>());
            }
            println!(
                "SCRATCH-RUN {} {:?} outputs {}",
                outcome.status,
                outcome.error,
                outcome.outputs.to_string().chars().take(400).collect::<String>()
            );
        }
        Err(problem) => println!("SCRATCH-HARNESS {problem}"),
    }
}
