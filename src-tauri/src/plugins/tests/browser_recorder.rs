//! The browser recorder of the app (`crate::browser_recorder`) over a stand-in for the
//! `browser-automation` plugin: a real Node process that keeps a recording in its memory, like the
//! real one. What is checked is the app's side: one process for the whole recording, the sites it was
//! given, pause and sensitive marks, the review and the saved agent.

use super::*;
use crate::browser_recorder::{BeginRequest, BrowserRecorder, LoginCheck, Phase, SaveRequest};
use crate::desktop::app_settings::AppSettings;

const NAME: &str = "browser-automation";
const DOMAINS: &str = "BROWSER_AUTOMATION_ALLOWED_DOMAINS";

const SCRIPT: &str = r##"import { createInterface } from "node:readline";
const lines = createInterface({ input: process.stdin });
const reply = (id, result) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
const fail = (id, kind, message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, error: { code: -32000, message, data: { kind } } }) + "\n");
const steps = [
  { n: 1, op: "open", description: "Open the page" },
  { n: 2, op: "type", description: "Type in Cari (length 6: Lap...)" },
  { n: 3, op: "click", description: "Click Selesai" },
  { n: 4, op: "type", description: "Type in Catatan (length 4: abc...)" },
  { n: 5, op: "click", description: "Click Kirim" },
];
const workflow = [
  "# Direkam oleh browser-automation.record_stop pada 2026-12-13.",
  'version: "1"',
  "name: rekaman",
  "graph:",
  "  nodes:",
  "    - id: start",
  "      type: start",
  "      variables:",
  '        - { variable: cari, type: text-input, required: false, label: "Cari", default: "Laporan" }',
  '        - { variable: catatan, type: text-input, required: false, label: "Catatan", default: "abc" }',
  '    - { id: open, type: browser-automation.open, url: "https://tugas.example.com/board" }',
  '    - { id: s2, type: browser-automation.type, session: "{{#open.data.session#}}", target: { label: "Cari" }, text: "{{#start.cari#}}" }',
  '    - { id: s3, type: browser-automation.click, session: "{{#open.data.session#}}", target: { role: button, name: "Selesai" } }',
  '    - { id: s4, type: browser-automation.type, session: "{{#open.data.session#}}", target: { label: "Catatan" }, text: "{{#start.catatan#}}" }',
  '    - { id: s5, type: browser-automation.click, session: "{{#open.data.session#}}", target: { role: button, name: "Kirim" } }',
  '    - { id: close, type: browser-automation.close, session: "{{#open.data.session#}}" }',
  '    - { id: answer, type: answer, answer: "klaar" }',
  "  edges:",
  "    - { source: start, target: open }",
  "    - { source: open, target: s2 }",
  "    - { source: s2, target: s3 }",
  "    - { source: s3, target: s4 }",
  "    - { source: s4, target: s5 }",
  "    - { source: s5, target: close }",
  "    - { source: close, target: answer }",
  "",
].join("\n");
let statusCalls = 0;
let recording = null;
let loginOpen = false;
let loginSaved = false;
let paused = false;
let pauseCalls = [];
lines.on("line", (line) => {
  const message = JSON.parse(line);
  if (message.method === "initialize") return reply(message.id, { protocol_version: 1 });
  if (message.method !== "node.run") return;
  const { kind, config } = message.params;
  const domains = process.env.BROWSER_AUTOMATION_ALLOWED_DOMAINS ?? "";
  if (kind === "browser-automation.record_start") {
    if (!domains.split(",").includes(new URL(config.url).hostname)) return fail(message.id, "permission_denied", "host not allowed");
    recording = { id: "rec-1", name: config.name, profile: config.profile ?? null };
    return reply(message.id, { outputs: { data: { recording: "rec-1", state: "recording", domains } } });
  }
  if (kind === "browser-automation.record_pause" || kind === "browser-automation.record_resume") {
    if (!recording || config.recording !== recording.id) return fail(message.id, "not_found", "unknown recording");
    paused = kind.endsWith("pause");
    pauseCalls.push(kind.split(".")[1]);
    return reply(message.id, { outputs: { data: { recording: "rec-1", state: paused ? "paused" : "recording" } } });
  }
  if (kind === "browser-automation.record_status") {
    if (!recording || config.recording !== recording.id) return fail(message.id, "not_found", "unknown recording");
    statusCalls += 1;
    const shown = steps.slice(0, Math.min(statusCalls, steps.length));
    return reply(message.id, { outputs: { data: { recording: "rec-1", state: paused ? "paused" : "recording", started_at: "x", elapsed_seconds: statusCalls, step_count: shown.length, steps: shown, inputs: [{ name: "cari", label: "Cari", sensitive: false }], warnings: ["rapuh: periksa manual", `display=${process.env.DISPLAY ?? "none"}`] } } });
  }
  if (kind === "browser-automation.record_stop") {
    if (!recording || config.recording !== recording.id) return fail(message.id, "not_found", "unknown recording");
    const sensitive = (config.sensitive_steps ?? []).join(",");
    return reply(message.id, { outputs: { data: { recording: "rec-1", state: "stopped", stop_reason: "stopped by record_stop", step_count: 5, workflow, inputs: [], warnings: [`sensitive_steps=${sensitive}`, `profile=${recording.profile}`, `pause_calls=${pauseCalls.join(",")}`] } } });
  }
  if (kind === "browser-automation.login") {
    loginOpen = true;
    return reply(message.id, { outputs: { data: { status: "waiting_for_login", profile: config.profile } } });
  }
  if (kind === "browser-automation.session_status") {
    return reply(message.id, { outputs: { data: { profile: config.profile, exists: loginSaved, login_in_progress: loginOpen } } });
  }
  return fail(message.id, "invalid_input", `no ${kind}`);
});
process.on("SIGUSR2", () => {});
"##;

fn manifest(version: &str) -> serde_json::Value {
    let node = |kind: &str| {
        serde_json::json!({ "kind": format!("browser-automation.{kind}"), "title": kind, "category": "integration",
            "config_schema": { "type": "object" }, "outputs": [{ "name": "data", "type": "any" }] })
    };
    let nodes = [
        "open",
        "close",
        "click",
        "type",
        "record_start",
        "record_status",
        "record_pause",
        "record_resume",
        "record_stop",
        "login",
        "session_status",
    ]
    .map(node);
    serde_json::json!({
        "name": NAME,
        "version": version,
        "description": "Stand-in for the browser-automation plugin (test fixture)",
        "runtime": "process",
        "command": "node",
        "args": ["plugin.mjs"],
        "checksums": { "plugin.mjs": super::super::archive::sha256_hex(SCRIPT.as_bytes()) },
        "permissions": { "network": true, "secrets": false, "env": [DOMAINS] },
        "nodes": nodes,
    })
}

fn settings() -> serde_json::Value {
    serde_json::json!({ "settings": [{ "name": DOMAINS, "label": "Sites", "kind": "text", "multiple": true, "required": true }] })
}

async fn recorder() -> (BrowserRecorder, Arc<PluginService>, Arc<Database>, tempfile::TempDir) {
    recorder_of("0.1.0-experimental.4").await
}

/// The recorder over a stand-in plugin that says it is `version`.
async fn recorder_of(version: &str) -> (BrowserRecorder, Arc<PluginService>, Arc<Database>, tempfile::TempDir) {
    let fixture = Fixture::new();
    AppSettings { developer_mode: true, ..AppSettings::default() }.save(&fixture.db).unwrap();
    let picked = tempfile::tempdir().unwrap();
    let folder = picked.path().join(NAME);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("graphrt-plugin.json"), serde_json::to_vec_pretty(&manifest(version)).unwrap()).unwrap();
    std::fs::write(folder.join("graphrt-settings.json"), serde_json::to_vec_pretty(&settings()).unwrap()).unwrap();
    std::fs::write(folder.join("plugin.mjs"), SCRIPT).unwrap();
    fixture.service.install_local(folder.to_str().unwrap(), false).await.unwrap();
    let db = fixture.db.clone();
    let Fixture { service, app_data, .. } = fixture;
    let service = Arc::new(service);
    trust(&service, NAME).await.unwrap();
    // Saving compiles the workflow, which reads the published snapshot (callers hold ACTIVE_SNAPSHOT_LOCK).
    crate::plugins::active::publish(Some(service.snapshot()));
    (BrowserRecorder::new(service.clone(), db.clone()), service, db, app_data)
}

fn request(url: &str, domains: &[&str]) -> BeginRequest {
    BeginRequest {
        name: "Tandai tugas".into(),
        url: url.into(),
        domains: domains.iter().map(|domain| (*domain).to_owned()).collect(),
        profile: None,
        log_in_first: false,
    }
}

#[tokio::test]
async fn a_recording_runs_on_one_process_with_the_sites_the_person_confirmed() {
    if !node_is_available() {
        eprintln!("skipping: node is not on PATH");
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, service, _db, _app) = recorder().await;
    // A site the plugin's own stored settings do not list: only this recording may act on it.
    assert!(service.installed(NAME).unwrap().config.iter().all(|setting| setting.value.is_none()));

    let started = recorder.begin(request("https://tugas.example.com/board", &[])).await.unwrap();
    assert_eq!(started.phase, Phase::Recording);
    assert_eq!(started.domains, ["tugas.example.com"]);

    // The same process answers the next calls: it knows the recording that `begin` started.
    let first = recorder.status().await.unwrap();
    assert_eq!(first.phase, Phase::Recording);
    assert_eq!(first.steps.len(), 1);
    // The window opens on the person's screen: the plugin got the app's own display.
    let display = std::env::var("DISPLAY").unwrap_or_else(|_| "none".into());
    assert_eq!(first.warnings, ["rapuh: periksa manual".to_owned(), format!("display={display}")]);
    assert!(
        service.installed(NAME).unwrap().config.iter().all(|setting| setting.value.is_none()),
        "the stored settings are not changed"
    );
}

#[tokio::test]
async fn a_site_outside_the_confirmed_list_never_reaches_the_plugin() {
    if !node_is_available() {
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, _service, _db, _app) = recorder().await;

    let wrong_site =
        recorder.begin(request("https://tugas.example.com/", &["other.example.com"])).await.unwrap_err().to_string();
    let not_a_site = recorder
        .begin(request("https://tugas.example.com/", &["a.example.com,b.example.com"]))
        .await
        .unwrap_err()
        .to_string();

    assert!(wrong_site.contains("tugas.example.com"), "{wrong_site}");
    assert!(not_a_site.contains("not a site name"), "{not_a_site}");
    assert_eq!(recorder.status().await.unwrap().phase, Phase::Idle, "nothing was started");
}

#[tokio::test]
async fn pause_and_resume_are_the_plugins_and_a_sensitive_mark_reaches_the_stop() {
    if !node_is_available() {
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, _service, _db, _app) = recorder().await;
    recorder.begin(request("https://tugas.example.com/board", &[])).await.unwrap();
    recorder.status().await.unwrap();

    // The state comes from the plugin's own `record_status`, not from anything the app noted.
    let paused = recorder.pause().await.unwrap();
    assert_eq!(paused.phase, Phase::Paused);
    assert_eq!(recorder.status().await.unwrap().phase, Phase::Paused, "polling shows it too");
    let paused_again = recorder.pause().await.unwrap();
    assert_eq!(paused_again.phase, Phase::Paused, "a second pause changes nothing");
    let resumed = recorder.resume().await.unwrap();
    assert_eq!(resumed.phase, Phase::Recording);

    let marked = recorder.mark_sensitive(2, true).await.unwrap();
    assert!(marked.steps.iter().any(|step| step.n == 2 && step.sensitive));
    assert!(recorder.mark_sensitive(1, true).await.is_err(), "only a typing step can be sensitive");

    let draft = recorder.stop().await.unwrap();

    assert!(
        draft.warnings.contains(&"pause_calls=record_pause,record_pause,record_resume".to_owned()),
        "{:?}",
        draft.warnings
    );
    assert!(draft.warnings.contains(&"sensitive_steps=2".to_owned()), "{:?}", draft.warnings);
    // Nothing is marked as done while paused: the plugin never made those steps.
    assert_eq!(draft.review.steps.len(), 4);
    assert_eq!(draft.domains, ["tugas.example.com"]);
    assert_eq!(recorder.status().await.unwrap().phase, Phase::Idle, "the recording is over");
    assert!(recorder.stop().await.is_err());
    assert!(recorder.pause().await.is_err(), "no recording any more");
}

#[tokio::test]
async fn a_plugin_without_a_real_pause_is_asked_to_update_before_anything_starts() {
    if !node_is_available() {
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, _service, _db, _app) = recorder_of("0.1.0-experimental.3").await;

    let error = recorder.begin(request("https://tugas.example.com/board", &[])).await.unwrap_err().to_string();

    assert!(error.contains("0.1.0-experimental.4") && error.contains("0.1.0-experimental.3"), "{error}");
    assert_eq!(recorder.status().await.unwrap().phase, Phase::Idle, "no window was opened");
}

#[tokio::test]
async fn watching_a_test_needs_a_trusted_plugin_that_is_new_enough() {
    if !node_is_available() {
        return;
    }
    use crate::browser_recorder::WatchSupport;
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (current, _service, _db, _app) = recorder().await;
    let (old, _old_service, _old_db, _old_app) = recorder_of("0.1.0-experimental.3").await;

    assert_eq!(current.watch_support(), WatchSupport::Ready);
    assert_eq!(old.watch_support(), WatchSupport::NeedsUpdate);
}

#[tokio::test]
async fn only_one_recording_at_a_time_and_cancel_frees_the_place() {
    if !node_is_available() {
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, _service, _db, _app) = recorder().await;
    recorder.begin(request("https://tugas.example.com/board", &[])).await.unwrap();

    let error = recorder.begin(request("https://tugas.example.com/board", &[])).await.unwrap_err().to_string();
    assert!(error.contains("already going on"), "{error}");
    recorder.cancel().await;

    assert_eq!(recorder.status().await.unwrap().phase, Phase::Idle);
    recorder.begin(request("https://tugas.example.com/board", &[])).await.unwrap();
}

#[tokio::test]
async fn the_plugins_refusal_is_the_error_the_person_sees() {
    if !node_is_available() {
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, _service, _db, _app) = recorder().await;

    // The list covers the address, but the fake plugin refuses a host it was not given: here a
    // wildcard it does not understand, standing for any site the real plugin would refuse.
    let error = recorder.begin(request("https://tugas.example.com/board", &["*.example.com"])).await.unwrap_err();

    assert!(matches!(&error, AppError::PluginStepFailed { kind, .. } if kind == "permission_denied"), "{error:?}");
    assert_eq!(recorder.status().await.unwrap().phase, Phase::Idle, "a failed start leaves no recording");
}

#[tokio::test]
async fn a_login_is_made_first_when_asked_and_then_the_recording_starts() {
    if !node_is_available() {
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, _service, _db, _app) = recorder().await;
    let mut login = request("https://tugas.example.com/masuk", &[]);
    login.profile = Some("dashboard-tugas".into());
    login.log_in_first = true;

    let started = recorder.begin(login).await.unwrap();
    assert_eq!(started.phase, Phase::LoggingIn);
    // The stand-in keeps the window open until the person says so and never saves: the checks differ.
    assert_eq!(recorder.finish_login().await.unwrap(), LoginCheck::WindowOpen);
    assert!(recorder.stop().await.is_err(), "nothing is recorded while logging in");
    recorder.cancel().await;

    let mut nameless = request("https://tugas.example.com/masuk", &[]);
    nameless.log_in_first = true;
    assert!(recorder.begin(nameless).await.is_err(), "a login needs a name");
}

#[tokio::test]
async fn saving_makes_an_agent_with_the_edits_and_allows_the_sites() {
    if !node_is_available() {
        return;
    }
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, service, db, _app) = recorder().await;
    recorder.begin(request("https://tugas.example.com/board", &[])).await.unwrap();
    let draft = recorder.stop().await.unwrap();

    let agent = recorder
        .save(SaveRequest {
            yaml: draft.yaml.clone(),
            name: "Tandai tugas selesai".into(),
            remove_steps: vec!["s3".to_owned()],
            secret_inputs: vec!["catatan".into()],
            allow_domains: vec!["tugas.example.com".into()],
        })
        .await
        .unwrap();

    assert_eq!(agent.name, "Tandai tugas selesai");
    let saved = db.get_agent(&agent.id).unwrap();
    assert!(!saved.flow_yaml.contains("Selesai"), "the dropped click is gone");
    assert!(!saved.flow_yaml.contains("abc"), "the secret has no typed text");
    assert!(saved.flow_yaml.contains("secret"));
    let allowed = service
        .installed(NAME)
        .unwrap()
        .config
        .into_iter()
        .find(|setting| setting.name == DOMAINS)
        .and_then(|setting| setting.value);
    assert_eq!(allowed.as_deref(), Some("tugas.example.com"));

    // Saving again adds nothing twice and keeps what was there.
    recorder
        .save(SaveRequest {
            yaml: draft.yaml,
            name: "Again".into(),
            remove_steps: vec![],
            secret_inputs: vec![],
            allow_domains: vec!["tugas.example.com".into(), "b.example.com".into()],
        })
        .await
        .unwrap();
    let allowed = service
        .installed(NAME)
        .unwrap()
        .config
        .into_iter()
        .find(|setting| setting.name == DOMAINS)
        .and_then(|setting| setting.value);
    assert_eq!(allowed.as_deref(), Some("tugas.example.com,b.example.com"));
}
