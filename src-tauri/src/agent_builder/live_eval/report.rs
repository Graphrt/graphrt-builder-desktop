//! Builds a monthly "report from data" agent from plain-language briefs and runs it on a
//! generic dataset (fictional brand), the way a business user would in the app.
//!
//! ```sh
//! OPENAI_API_KEY=... GRAPHRT_EVAL_PROVIDER=openai GRAPHRT_EVAL_MODEL=gpt-4o-mini \
//! GRAPHRT_REPORT_DATA=~/projects/Works/report-builder-eval/data GRAPHRT_REPORT_OUT=<dir> \
//!   cargo test --lib agent_builder::live_eval::report::live_eval_report -- --ignored --exact --nocapture
//! ```
//!
//! For every brief (`GRAPHRT_EVAL_REQUESTS=0,2` picks some) and attempt it writes to
//! `GRAPHRT_REPORT_OUT/<model>/b<brief>-a<attempt>/`: `brief.txt`, `flow.yaml`, `build.txt`
//! (path, time, failure), `inputs.json`, `run.json` (status, outputs, error, questions),
//! `events.jsonl`, `config-split.txt` (criterion d, see `config_split`) and the files the run made.
//! Judging is done afterwards from those files.
//! `GRAPHRT_REPORT_FIX_ROUNDS=N` asks the builder to fix a failed step up to N times, as the
//! run page's "Ask the builder to fix this step" does, and runs again.
//! `GRAPHRT_REPORT_EXAMPLES=1` attaches the dataset files as example files, as the New agent
//! page does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use super::{env_or, eval_setup, first_line, force_path_from_env, EvalSetup, PrintLogger, QuietSink, NO_OLLAMA};
use crate::agent_builder::{build_agent_with_model, BuildRequest};
use crate::agent_files::AgentFiles;
use crate::engine::RunManager;
use crate::flow;
use crate::plugins::download::HttpsDownloader;
use crate::plugins::{PluginService, PluginServiceConfig};
use crate::storage::models::{Agent, RunStatus, RunTrigger};
use crate::storage::Database;

const REPORT_RUN_TIMEOUT: Duration = Duration::from_secs(900);

/// Briefs as a business user would type them.
pub(super) const BRIEFS: &[&str] = &[
    // 0: Indonesian, short
    "Tiap bulan saya bikin report CRM per brand dari sheet dan data transaksi, isinya tabel angka plus narasi \
     insight. Tolong otomasi.",
    // 1: English, short
    "Every month I make a CRM report per brand from our spreadsheets and transaction data: tables of numbers plus \
     a written insight. Please automate it.",
    // 2: Indonesian, detailed
    "Tiap awal bulan saya bikin Monthly Business Review CRM untuk brand Aurora Run di 5 negara (storefront \
     AuroraRun.id, .ph, .my, .sg, .vn). Datanya: file Excel template-detail-report.xlsx (tab summary not welcom \
     berisi tabel CRM Contributions per storefront: total, Email, WA, bulan ini, MoM dan bulan lalu; tab New Vs \
     Existing; tab Uplift; tab campaign_detail dan campaign_wa), monthly-segment-campaign.xlsx (performa per \
     segmen RFM), CSV transaksi mentah raw-transactions.csv (ada email dan nomor HP pelanggan, jangan sampai \
     keluar), dan parquet SKU. Hasilnya deck PPTX dengan layout sama kayak deck bulan lalu \
     (aurora-mbr-2026-09.pptx): per storefront slide tabel CRM Contributions, slide narasi (Overall, Campaign, \
     Segment, SKU performance), slide campaign paling dan paling kurang perform, lalu Summary and \
     Recommendations. Semua angka di narasi harus persis dari data, jangan pakai titik koma, dan bahasa Inggris. \
     Semua file ada di satu folder.",
    // 3: English, detailed
    "At the start of every month I prepare the CRM Monthly Business Review for our brand Aurora Run in 5 \
     countries (storefronts AuroraRun.id, .ph, .my, .sg, .vn). Inputs, all in one folder: \
     template-detail-report.xlsx (tab 'summary not welcom' has the CRM Contributions table per storefront: total, \
     Email and WA rows for this month, month on month change and last month; tabs New Vs Existing, Uplift, \
     campaign_detail and campaign_wa), monthly-segment-campaign.xlsx (performance per RFM segment), the raw \
     transactions CSV raw-transactions.csv (contains customer emails and phone numbers, which must never leave \
     the machine or reach the AI) and a SKU parquet file. The output is a PowerPoint deck laid out like last \
     month's deck aurora-mbr-2026-09.pptx: per storefront a CRM Contributions table slide, a narrative slide \
     (Overall, Campaign, Segment and SKU performance), a most and least performing campaign slide, then a \
     Summary and Recommendations slide. Every number in the narrative must match the data exactly and no \
     semicolons.",
    // 4: Indonesian, medium, deck focus
    "Tolong bikin agent yang ngisi ulang deck report PowerPoint bulan lalu pakai angka bulan ini dari file Excel \
     dan CSV transaksi, terus nulis narasi insight per brand. Angkanya harus dicek biar gak ngarang.",
    // 5: English, medium, numbers check
    "Turn our monthly CRM numbers (an Excel summary per brand plus a CSV of transactions) into a short insight \
     report per brand with a table of key numbers. Make sure every number in the text comes from the data.",
];

/// The dataset's files, attached as examples with `GRAPHRT_REPORT_EXAMPLES=1`.
const EXAMPLE_FILES: &[&str] = &[
    "template-detail-report.xlsx",
    "monthly-segment-campaign.xlsx",
    "raw-transactions.csv",
    "sku-2026-10.parquet",
    "aurora-mbr-2026-09.pptx",
];

/// The dataset folder when `GRAPHRT_REPORT_DATA` names one that exists (for the tests that skip without it).
pub(super) fn data_dir_if_set() -> Option<PathBuf> {
    let raw = std::env::var("GRAPHRT_REPORT_DATA")
        .ok()
        .or_else(|| std::env::var("HOME").ok().map(|home| format!("{home}/projects/Works/report-builder-eval/data")))?;
    let path = PathBuf::from(shellexpand_home(&raw));
    path.is_dir().then_some(path)
}

pub(super) fn data_dir() -> PathBuf {
    let raw = std::env::var("GRAPHRT_REPORT_DATA").expect("set GRAPHRT_REPORT_DATA to the generic dataset folder");
    PathBuf::from(shellexpand_home(&raw))
}

pub(super) fn shellexpand_home(raw: &str) -> String {
    match (raw.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => raw.to_owned(),
    }
}

/// The dataset file an input most likely asks for, by its name, label and type.
fn file_for(asked_for: &str, data: &Path) -> PathBuf {
    let pick = |name: &str| data.join(name);
    if asked_for.contains("ppt")
        || asked_for.contains("deck")
        || asked_for.contains("template") && asked_for.contains("slide")
    {
        pick("aurora-mbr-2026-09.pptx")
    } else if asked_for.contains("parquet") || asked_for.contains("sku") {
        // (before the transactions: round 18's `sku_transactions` got the CSV and the run failed on `gmv_sku`)
        pick("sku-2026-10.parquet")
    } else if asked_for.contains("csv") || asked_for.contains("transaksi") || asked_for.contains("transaction") {
        pick("raw-transactions.csv")
    } else if asked_for.contains("segment") {
        pick("monthly-segment-campaign.xlsx")
    } else {
        pick("template-detail-report.xlsx")
    }
}

/// The text inputs a query filters a column by (`DF = $df`, `Country IN ($markets)`, with `df: '{{#start.brand#}}'` in
/// the step's `params`), each with a value the column really holds in the data folder's files: the first one the file has. The Test form of the app is filled by a person who knows the data; the harness filled `Aurora Run` into a
/// filter of `DF`, whose values are `AuroraRun.id` and the like, and the run read no row (rounds 18 to 20).
fn filter_values(flow_yaml: &str, data: &Path) -> serde_json::Map<String, serde_json::Value> {
    let mut found = serde_json::Map::new();
    let Ok(document) = serde_saphyr::from_str::<serde_json::Value>(flow_yaml) else { return found };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(|nodes| nodes.as_array()) else { return found };
    let files: Vec<PathBuf> = std::fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "csv" || extension == "tsv"))
        .collect();
    for node in nodes.iter().filter(|node| node["type"] == "duckdb.query") {
        let Some(params) = node["params"].as_object() else { continue };
        let sql: String = super::super::sql_checks::sql_texts(node).into_iter().collect::<Vec<_>>().join("\n");
        for (param, source) in params {
            // `'{{#start.df#}}'` is the input `df`.
            let Some(input) = source
                .as_str()
                .and_then(|text| text.strip_prefix("{{#start."))
                .and_then(|rest| rest.strip_suffix("#}}"))
            else {
                continue;
            };
            let pattern = format!(r#"(?i)"?(\w+)"?\s*(?:=|in\b|like\b)\s*\(?\s*\${}\b"#, regex::escape(param));
            let by_comparison = regex::Regex::new(&pattern)
                .ok()
                .and_then(|regex| regex.captures(&sql).map(|found| found[1].to_owned()));
            // A list the person types, split and tested in a function (`list_contains(string_split($brands, ','), DF)`):
            // the column is the one the data folder's files have that the SQL names next to the parameter.
            let by_list = || list_filter_column(&sql, param, &files);
            let Some((column, is_list)) =
                by_comparison.map(|column| (column, false)).or_else(|| by_list().map(|column| (column, true)))
            else {
                continue;
            };
            let values =
                files.iter().find_map(|file| match super::super::file_structure::column_values(file, &column) {
                    Some(super::super::file_structure::ColumnValues::Few(values)) => Some(values),
                    _ => None,
                });
            let Some(values) = values else { continue };
            // The agent's own default, when the column holds every value of it, is what the person would run.
            let default = start_default(nodes, input).filter(|default| {
                let tokens: Vec<&str> = default.split(',').map(str::trim).filter(|token| !token.is_empty()).collect();
                !tokens.is_empty() && tokens.iter().all(|token| values.iter().any(|value| value == token))
            });
            let value = match (default, is_list) {
                (Some(default), _) => default,
                (None, true) => values.iter().take(5).cloned().collect::<Vec<_>>().join(","),
                (None, false) => values.first().cloned().unwrap_or_default(),
            };
            found.insert(input.to_owned(), json!(value));
        }
    }
    found
}

/// The default of the start input `input`, when it has a text one.
fn start_default(nodes: &[serde_json::Value], input: &str) -> Option<String> {
    nodes
        .iter()
        .find(|node| node["type"] == "start")?
        .get("variables")?
        .as_array()?
        .iter()
        .find(|variable| variable["variable"] == input)?
        .get("default")?
        .as_str()
        .map(str::to_owned)
}

/// The column of one of the data files that `sql` names within a short distance of `$param`: the one a list typed in the
/// input is tested against.
fn list_filter_column(sql: &str, param: &str, files: &[PathBuf]) -> Option<String> {
    let sql = sql.to_lowercase();
    let at = sql.find(&format!("${}", param.to_lowercase()))?;
    // The condition the parameter is in: from the `where` or `and` before it to the `and` after it. Only a parameter
    // that is split into a list there is a list typed by the person (a month compared with `=` is not).
    let start = ["where ", " and ", " on "].iter().filter_map(|keyword| sql[..at].rfind(keyword)).max()?;
    let end = [" and ", " group by", " order by", " having "]
        .iter()
        .filter_map(|keyword| sql[at..].find(keyword))
        .min()
        .map_or(sql.len(), |found| at + found);
    let span = &sql[start..end];
    if !["list_contains", "string_split", "unnest", "split_to_array"].iter().any(|function| span.contains(function)) {
        return None;
    }
    files.iter().find_map(|file| {
        let mut reader = std::fs::read_to_string(file).ok()?;
        reader.truncate(reader.find('\n').unwrap_or(reader.len()));
        reader.split(',').map(|name| name.trim().trim_matches('"').to_owned()).find(|name| {
            !name.is_empty()
                && regex::Regex::new(&format!(r"\b{}\b", regex::escape(&name.to_lowercase())))
                    .is_ok_and(|regex| regex.is_match(span))
        })
    })
}

/// A value for each start input of the draft, as the person would fill the Test form.
pub(super) fn report_inputs(flow_yaml: &str, data: &Path) -> serde_json::Value {
    let mut inputs = serde_json::Map::new();
    let Ok(summary) = flow::summarize_flow(flow_yaml) else { return json!({}) };
    let all_files: Vec<String> = [
        "template-detail-report.xlsx",
        "monthly-segment-campaign.xlsx",
        "raw-transactions.csv",
        "sku-2026-10.parquet",
        "aurora-mbr-2026-09.pptx",
    ]
    .iter()
    .map(|name| data.join(name).display().to_string())
    .collect();
    let known = filter_values(flow_yaml, data);
    for input in summary.inputs {
        if let Some(value) = known.get(&input.name) {
            inputs.insert(input.name, value.clone());
            continue;
        }
        // The Test form is filled with the agent's own default and the person leaves it as it is (round 27: the agent's
        // `countries` default `id,ph,my,sg,vn` was replaced by the storefronts of the brand column, and the run read no row).
        if let (true, Some(serde_json::Value::String(default))) =
            (matches!(input.input_type.as_str(), "text-input" | "paragraph"), &input.default_value)
        {
            if !default.trim().is_empty() {
                inputs.insert(input.name, json!(default));
                continue;
            }
        }
        let asked_for = format!("{} {}", input.name, input.label).to_lowercase();
        let mentions = |words: &[&str]| words.iter().any(|word| asked_for.contains(word));
        let value = match input.input_type.as_str() {
            "file" => json!(file_for(&asked_for, data).display().to_string()),
            "file-list" | "array[file]" => json!(all_files),
            "number" if mentions(&["year", "tahun"]) => json!(2026),
            "number" if mentions(&["month", "bulan"]) => json!(10),
            "number" => json!(5),
            "checkbox" => json!(true),
            "select" => json!(input.options.first().cloned().unwrap_or_default()),
            // A sheet or tab name is text the person knows, not a file.
            _ if mentions(&["sheet name", "tab name", "nama sheet", "nama tab"]) => json!("summary not welcom"),
            _ if mentions(&["folder", "dir", "lokasi", "location"]) => json!(data.display().to_string()),
            _ if mentions(&[
                "file", "excel", "xlsx", "csv", "sheet", "deck", "ppt", "parquet", "summary", "transa",
            ]) =>
            {
                json!(file_for(&asked_for, data).display().to_string())
            }
            _ if mentions(&["output", "hasil", "save"]) => {
                json!(data.parent().unwrap_or(data).join("out").display().to_string())
            }
            _ if mentions(&["path"]) => json!(data.display().to_string()),
            _ if mentions(&["month", "bulan", "period", "periode"]) => json!("2026-10"),
            _ if mentions(&["brand", "merek"]) => json!("Aurora Run"),
            _ if mentions(&["country", "negara", "storefront", "market"]) => {
                json!("AuroraRun.id, AuroraRun.ph, AuroraRun.my, AuroraRun.sg, AuroraRun.vn")
            }
            "json" => json!({"folder": data.display().to_string(), "month": "2026-10"}),
            _ => json!(format!(
                "Data folder: {}. Report month: October 2026 (2026-10). Brand: Aurora Run, storefronts AuroraRun.id, \
                 AuroraRun.ph, AuroraRun.my, AuroraRun.sg, AuroraRun.vn.",
                data.display()
            )),
        };
        inputs.insert(input.name, value);
    }
    serde_json::Value::Object(inputs)
}

pub(super) async fn plugin_service(
    app_data_dir: &Path,
    credentials: Arc<crate::credentials::CredentialStore>,
) -> Arc<PluginService> {
    let service = PluginService::new(PluginServiceConfig {
        app_data_dir: app_data_dir.to_path_buf(),
        catalog_url: crate::plugins::DEFAULT_CATALOG_URL.to_owned(),
        db: Arc::new(Database::open_in_memory().unwrap()),
        credentials,
        node_runtime: Arc::new(crate::node_runtime::NodeRuntime::new(app_data_dir.to_path_buf())),
        downloader: Arc::new(HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(QuietSink),
    });
    // As the app does at start: the marketplace is searched for the plugins of a job (without it, the search was the
    // local word matcher, which the app only uses offline), and drafts may use catalog plugins that are not installed.
    let service = start_like_the_app(service.with_marketplace(crate::plugins::DEFAULT_MARKETPLACE_URL));
    service.catalog(true).await.expect("the plugin catalog");
    // As the app's build command does before a build (`commands/builder.rs`): the details of the catalog's plugins (their
    // fields and outputs) are fetched and published. Without it the rounds' prompts listed the steps of plugins that are
    // not installed by title only, and the checks had no schema until the background sync finished (item 378's RCA).
    service.refresh_catalog_for_builder().await;
    // The app keeps the details on disk between sessions, so its prompts have them; this harness starts with an empty
    // folder every time, so it waits for the whole sync (the build command's five seconds are for the details left to fetch).
    service.wait_for_detail_sync().await;
    service.publish_known_catalog();
    service
}

/// What the app does with its plugin service when it starts (`lib.rs`): the installed plugins are active, and the service
/// is the one the builder installs from. Round 27's harness left the second out, so the trial run of a build never found
/// a service to install the plugins it lacked, and was skipped in every build of the round.
pub(super) fn start_like_the_app(service: PluginService) -> Arc<PluginService> {
    let service = Arc::new(service);
    service.activate();
    service.publish_search();
    service
}

/// Installs what the draft needs from the catalog, as the person's "Install" click does. With
/// `GRAPHRT_REPORT_PLUGIN_DIRS=1` it also fills the folder settings of local-file plugins.
/// The app data folder of this eval (plugins are installed below it).
pub(super) static APP_DATA: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Local testing only: the catalog's duckdb 0.1.0 ships without its native binding, so with
/// `GRAPHRT_REPORT_DUCKDB_BINDINGS=<unpacked @duckdb/node-bindings-<platform> folder>` the eval
/// copies it into the installed plugin. The app does nothing like this.
fn add_local_native_bindings(plugin: &str) {
    let (Ok(bindings), Some(app_data)) = (std::env::var("GRAPHRT_REPORT_DUCKDB_BINDINGS"), APP_DATA.get()) else {
        return;
    };
    if plugin != "duckdb" {
        return;
    }
    let bindings = PathBuf::from(bindings);
    let Some(folder) = bindings.file_name() else { return };
    let target = app_data.join("plugins/duckdb/node_modules/@duckdb").join(folder);
    copy_dir(&bindings, &target);
}

pub(super) async fn install_needed(
    plugins: &PluginService,
    names: &[String],
    data: &Path,
    out: &Path,
) -> Result<(), String> {
    let catalog = plugins.catalog(false).await.map_err(|error| format!("catalog: {error}"))?;
    for name in names {
        let entry = catalog
            .plugins
            .iter()
            .find(|entry| &entry.name == name)
            .ok_or_else(|| format!("the agent needs `{name}`, which is not in the catalog"))?;
        // A plugin this computer has installed in the app is linked as it is (a cache): the download from GitHub timed out
        // in round 24. Otherwise the download is tried three times.
        let local = PathBuf::from(std::env::var("HOME").unwrap_or_default())
            .join(".local/share/com.graphrt.desktop/plugins")
            .join(name);
        // A plugin the harness answers for is installed in the harness's own folder, never linked from the app's: its code
        // is pointed at the stand-in (`mock_services`).
        let mocked = super::mock_services::enabled() && super::mock_services::mock_token(name).is_some();
        if !mocked && local.join("graphrt-plugin.json").is_file() && plugins.link_project_plugin(&local).await.is_ok() {
            plugins.activate();
            continue;
        }
        let mut attempt = 0;
        let installed = loop {
            attempt += 1;
            match plugins.install(name, &entry.permissions).await {
                Ok(installed) => break installed,
                Err(error) if attempt < 3 => {
                    eprintln!("install {name}: {error}: trying again ({attempt}/3)");
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
                Err(error) => return Err(format!("install {name}: {error}")),
            }
        };
        if let Some(problem) = installed.load_error {
            return Err(format!("{name} does not load: {problem}"));
        }
        add_local_native_bindings(name);
        if let (true, Some(app_data)) = (super::mock_services::enabled(), APP_DATA.get()) {
            super::mock_services::prepare(plugins, app_data, name).await?;
        }
        // The app gives local-file plugins the agent's folder per run; a person sets nothing.
        // `GRAPHRT_REPORT_PLUGIN_DIRS=1` sets the folders globally instead (the 0.9.0 behaviour).
        if std::env::var("GRAPHRT_REPORT_PLUGIN_DIRS").as_deref() != Ok("1") {
            continue;
        }
        for variable in &entry.permissions.env {
            let value = if variable.ends_with("_INPUT_DIRS") || variable.ends_with("_ALLOWED_DIRS") {
                format!("{},{}", data.display(), out.display())
            } else if variable.ends_with("_OUTPUT_DIR") {
                out.display().to_string()
            } else if variable.ends_with("_ALLOW_WRITES") {
                "true".to_owned()
            } else {
                continue;
            };
            plugins.set_config(name, variable, &value).await.map_err(|error| format!("{name} {variable}: {error}"))?;
        }
    }
    plugins.activate();
    Ok(())
}

pub(super) struct Outcome {
    pub(super) status: String,
    pub(super) error: Option<String>,
    pub(super) outputs: serde_json::Value,
    pub(super) questions: Vec<String>,
    pub(super) seconds: u64,
}

pub(super) async fn run_report(
    db: &Arc<Database>,
    runs: &RunManager,
    plugins: &PluginService,
    agent: &Agent,
    inputs: serde_json::Value,
    data: &Path,
    out: &Path,
) -> Result<(String, Outcome), String> {
    run_report_for_case(db, runs, plugins, agent, inputs, data, out, &serde_json::Map::new()).await
}

/// [`run_report`] for a case that has values of its own (`run.values` of the case): the fields of an approval form take
/// them like the inputs do ([`super::case_values`]).
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_report_for_case(
    db: &Arc<Database>,
    runs: &RunManager,
    plugins: &PluginService,
    agent: &Agent,
    inputs: serde_json::Value,
    data: &Path,
    out: &Path,
    case_values: &serde_json::Map<String, serde_json::Value>,
) -> Result<(String, Outcome), String> {
    let run = match runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, inputs.clone()).await {
        Ok(run) => run,
        Err(crate::error::AppError::MissingPlugins(names)) => {
            install_needed(plugins, &names, data, out).await?;
            runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, inputs)
                .await
                .map_err(|error| format!("start: {error}"))?
        }
        Err(error) => return Err(format!("start: {error}")),
    };
    let started = Instant::now();
    let mut questions = Vec::new();
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let current = db.get_run(&run.id).map_err(|error| error.to_string())?;
        let seconds = started.elapsed().as_secs();
        match current.status {
            RunStatus::Running if started.elapsed() > REPORT_RUN_TIMEOUT => {
                let _ = runs.abort_run(&run.id);
                return Ok((
                    run.id,
                    Outcome { status: "timeout".into(), error: None, outputs: json!(null), questions, seconds },
                ));
            }
            RunStatus::Running => {}
            RunStatus::Succeeded => {
                let outputs = current.outputs.unwrap_or_default();
                return Ok((run.id, Outcome { status: "succeeded".into(), error: None, outputs, questions, seconds }));
            }
            RunStatus::Failed | RunStatus::Aborted => {
                let outcome = Outcome {
                    status: format!("{:?}", current.status).to_lowercase(),
                    error: current.error_message,
                    outputs: json!(null),
                    questions,
                    seconds,
                };
                return Ok((run.id, outcome));
            }
            RunStatus::Paused => {
                let review = crate::run_review::get_run_review(db, &run.id).map_err(|error| error.to_string())?;
                let mut answers = serde_json::Map::new();
                for question in &review.pending {
                    questions.push(question.prompt.clone().unwrap_or_default());
                    let answer = match question.tool_call.as_ref() {
                        Some(call) => json!({"approvals": {call.call_id.clone(): true}}),
                        None => {
                            let approving =
                                ["approve", "send", "yes", "confirm", "continue", "proceed", "ok", "lanjut"];
                            let action = question
                                .actions
                                .iter()
                                .find(|action| approving.contains(&action.id.as_str()))
                                .or(question.actions.first())
                                .map(|action| action.id.clone())
                                .unwrap_or_default();
                            // The fields as a person who agrees leaves them: their default, the value of the case, and
                            // for a required field with neither, a made-up one (an empty form stopped uc08 three rounds).
                            let fields: Vec<(String, String, String, bool, serde_json::Value)> = question
                                .fields
                                .iter()
                                .map(|field| {
                                    (
                                        field.name.clone(),
                                        field.label.clone(),
                                        field.field_type.clone(),
                                        field.required,
                                        field.default_value.clone(),
                                    )
                                })
                                .collect();
                            let values = super::case_values::approval_values(&fields, case_values);
                            json!({"action": action, "values": values})
                        }
                    };
                    answers.insert(question.resume_key.clone(), answer);
                }
                if answers.is_empty() {
                    return Err(format!("paused on something else: {:?}", review.other_pause_kinds));
                }
                runs.resume_run(&run.id, serde_json::Value::Object(answers))
                    .await
                    .map_err(|error| format!("resume: {error}"))?;
            }
        }
    }
}

pub(super) fn copy_dir(from: &Path, to: &Path) {
    let Ok(entries) = std::fs::read_dir(from) else { return };
    let _ = std::fs::create_dir_all(to);
    for entry in entries.flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            let _ = std::fs::copy(&path, &target);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs an OpenAI key, the network and the generic report dataset"]
async fn live_eval_report() {
    let _ = log::set_logger(&PrintLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    let model_name = env_or("GRAPHRT_EVAL_MODEL", "gpt-4o-mini");
    let attempts: usize = env_or("GRAPHRT_EVAL_ATTEMPTS", "1").parse().unwrap();
    let with_runs = env_or("GRAPHRT_EVAL_RUN", "1") != "0";
    let chosen: Vec<usize> = match std::env::var("GRAPHRT_EVAL_REQUESTS") {
        Ok(list) => list.split(',').map(|index| index.trim().parse().unwrap()).collect(),
        Err(_) => (0..BRIEFS.len()).collect(),
    };
    let data = data_dir();
    let out_root =
        PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_REPORT_OUT").expect("set GRAPHRT_REPORT_OUT")))
            .join(&model_name);
    let EvalSetup { builder, credentials, azure, bedrock, .. } = eval_setup(&model_name);
    force_path_from_env();
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials.clone()).await;
    for index in chosen {
        for attempt in 1..=attempts {
            let dir = out_root.join(format!("b{index}-a{attempt}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("out")).unwrap();
            let out = dir.join("out");
            std::fs::write(dir.join("brief.txt"), BRIEFS[index]).unwrap();
            let db = Arc::new(Database::open_in_memory().unwrap());
            db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, NO_OLLAMA).unwrap();
            if let Some(settings) = &azure {
                crate::azure_openai::save(&db, settings).unwrap();
            }
            if let Some(settings) = &bedrock {
                crate::bedrock::save(&db, settings).unwrap();
            }
            let started = Instant::now();
            // `GRAPHRT_REPORT_EXAMPLES=1`: the person also attaches the dataset files as examples.
            let example_files = if std::env::var("GRAPHRT_REPORT_EXAMPLES").as_deref() == Ok("1") {
                EXAMPLE_FILES.iter().map(|name| data.join(name).display().to_string()).collect()
            } else {
                Vec::new()
            };
            let request =
                BuildRequest { description: BRIEFS[index].into(), kind: None, example_files, ..Default::default() };
            let built = build_agent_with_model(&db, &builder, request, &|_| {}).await;
            let build_seconds = started.elapsed().as_secs();
            let agent = match built {
                Ok(agent) => agent,
                Err(error) => {
                    std::fs::write(dir.join("build.txt"), format!("BUILD-FAIL {build_seconds}s\n{error}\n")).unwrap();
                    println!(
                        "[{model_name}] b{index} a{attempt} BUILD-FAIL {build_seconds}s {}",
                        first_line(&error.to_string())
                    );
                    continue;
                }
            };
            std::fs::write(dir.join("flow.yaml"), &agent.flow_yaml).unwrap();
            super::config_split::record(&dir, &agent.flow_yaml);
            let history =
                db.list_builder_messages(&agent.id).map(|messages| format!("{messages:#?}")).unwrap_or_default();
            std::fs::write(
                dir.join("build.txt"),
                format!("BUILT {build_seconds}s kind={:?} name={}\n{history}\n", agent.kind, agent.name),
            )
            .unwrap();
            if !with_runs {
                println!("[{model_name}] b{index} a{attempt} BUILT {build_seconds}s");
                continue;
            }
            let fix_rounds: usize = env_or("GRAPHRT_REPORT_FIX_ROUNDS", "0").parse().unwrap_or(0);
            let files_dir = tempfile::tempdir().unwrap();
            let agent_files = Arc::new(AgentFiles::new(files_dir.path()));
            let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(QuietSink))
                .with_agent_files(agent_files.clone());
            let mut agent = agent;
            for round in 0..=fix_rounds {
                // Round 1 and later: the person clicks "Ask the builder to fix this step" with
                // the failed step and its error, the builder revises, and the test runs again.
                let suffix = if round == 0 { String::new() } else { format!("-fix{round}") };
                let inputs = report_inputs(&agent.flow_yaml, &data);
                std::fs::write(
                    dir.join(format!("inputs{suffix}.json")),
                    serde_json::to_string_pretty(&inputs).unwrap(),
                )
                .unwrap();
                let (run_id, outcome) = match run_report(&db, &runs, &plugins, &agent, inputs, &data, &out).await {
                    Ok(result) => result,
                    Err(problem) => {
                        std::fs::write(
                            dir.join("run.json"),
                            json!({"status": "harness", "error": problem, "round": round}).to_string(),
                        )
                        .unwrap();
                        println!("[{model_name}] b{index} a{attempt} r{round} RUN-HARNESS {}", first_line(&problem));
                        break;
                    }
                };
                let events = db.list_run_events(&run_id).unwrap_or_default();
                let lines: Vec<String> = events.iter().map(|record| record.event.to_string()).collect();
                std::fs::write(dir.join(format!("events{suffix}.jsonl")), lines.join("\n")).unwrap();
                // The last round's events are what the judge reads.
                std::fs::write(dir.join("events.jsonl"), lines.join("\n")).unwrap();
                let record = json!({
                    "status": outcome.status,
                    "error": outcome.error,
                    "seconds": outcome.seconds,
                    "questions": outcome.questions,
                    "outputs": outcome.outputs,
                    "round": round,
                });
                let record_text = serde_json::to_string_pretty(&record).unwrap();
                std::fs::write(dir.join(format!("run{suffix}.json")), &record_text).unwrap();
                std::fs::write(dir.join("run.json"), &record_text).unwrap();
                copy_dir(files_dir.path(), &dir.join("workspace"));
                println!(
                    "[{model_name}] b{index} a{attempt} r{round} RUN {} build {build_seconds}s run {}s {}",
                    outcome.status,
                    outcome.seconds,
                    first_line(&outcome.error.clone().unwrap_or_default())
                );
                if outcome.status == "succeeded" || round == fix_rounds {
                    break;
                }
                let failed_step = events
                    .iter()
                    .rev()
                    .find(|record| record.event.get("type").and_then(serde_json::Value::as_str) == Some("node_failed"))
                    .and_then(|record| record.event.get("node_id").and_then(serde_json::Value::as_str))
                    .unwrap_or("?")
                    .to_owned();
                let error: String = outcome.error.unwrap_or_default().chars().take(500).collect();
                let request = format!("The step \"{failed_step}\" failed with: {error}. Please fix this step.");
                match super::revise_like_the_app(&db, &builder, &agent.id, &request, &|_| {}).await {
                    Ok(revision) => {
                        agent = revision.agent;
                        std::fs::write(dir.join(format!("flow-fix{}.yaml", round + 1)), &agent.flow_yaml).unwrap();
                        std::fs::write(dir.join("flow.yaml"), &agent.flow_yaml).unwrap();
                    }
                    Err(error) => {
                        println!(
                            "[{model_name}] b{index} a{attempt} r{} FIX-FAIL {}",
                            round + 1,
                            first_line(&error.to_string())
                        );
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod file_for_tests {
    use std::path::Path;

    use super::file_for;

    #[test]
    fn a_filter_the_person_types_as_a_list_gets_the_agents_default_when_the_data_holds_it() {
        let data = tempfile::tempdir().unwrap();
        std::fs::write(
            data.path().join("raw.csv"),
            "Country,DF,GMV\nID,AuroraRun.id,1\nPH,AuroraRun.ph,2\nVN,Pinewood.vn,3\n",
        )
        .unwrap();
        let flow = |default: &str| {
            format!(
            "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - {{ variable: brands, type: text-input, default: \"{default}\" }}\n    - id: numbers\n      type: duckdb.query\n      params: {{ brands: \"{{{{#start.brands#}}}}\" }}\n      sql: \"SELECT count(*) FROM raw WHERE list_contains(string_split(replace($brands, ' ', ''), ','), replace(DF, ' ', ''))\"\n"
        )
        };
        let with_default = super::filter_values(&flow("AuroraRun.id, AuroraRun.ph"), data.path());
        assert_eq!(
            with_default["brands"], "AuroraRun.id, AuroraRun.ph",
            "the agent's own default, the data holds both"
        );
        let wrong_default = super::filter_values(&flow("Aurora Run"), data.path());
        assert_eq!(
            wrong_default["brands"], "AuroraRun.id,AuroraRun.ph,Pinewood.vn",
            "values the column holds, not the brand's name"
        );
    }

    #[test]
    fn an_input_named_for_the_sku_file_gets_the_parquet_not_the_transactions_csv() {
        let data = Path::new("/data");
        assert!(file_for("sku_transactions", data).ends_with("sku-2026-10.parquet"));
        assert!(file_for("raw_transactions", data).ends_with("raw-transactions.csv"));
    }
}
