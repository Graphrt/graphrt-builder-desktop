//! The browser recorder against the REAL `browser-automation` plugin (graphrt-plugins), not the
//! stand-in of `browser_recorder.rs`. They need a checkout of the plugin, so they run only when
//! `BROWSER_AUTOMATION_PLUGIN_DIR` names its folder (the one with `graphrt-plugin.json`) and skip
//! silently otherwise:
//!
//! - the recorded workflow of the plugin's own end-to-end test (`board.yaml`) compiles with the real
//!   node descriptors and saves as an agent, with steps dropped and a secret input;
//! - `a_real_window_is_recorded_and_saved` (ignored: it needs a screen, a person or a script using
//!   the window, and `npm ci` in the plugin folder) drives a real Chromium window, see its comment.

use super::*;
use crate::browser_recorder::{BeginRequest, BrowserRecorder, Phase, SaveRequest};
use crate::desktop::app_settings::AppSettings;

const DOMAINS: &str = "BROWSER_AUTOMATION_ALLOWED_DOMAINS";
const BOARD: &str = include_str!("../../../fixtures/browser-recorder/board.yaml");

fn plugin_dir() -> Option<PathBuf> {
    std::env::var_os("BROWSER_AUTOMATION_PLUGIN_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.join("graphrt-plugin.json").is_file())
}

/// Copies the plugin folder (without tests and git data, and `node_modules` only when asked) to `to`.
fn copy_plugin(from: &Path, to: &Path, with_modules: bool) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let name = entry.file_name();
        if matches!(name.to_str(), Some("test" | ".git")) || (!with_modules && name == "node_modules") {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type().unwrap().is_dir() {
            copy_plugin(&entry.path(), &target, with_modules);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Writes `checksums` of every file of the folder (except `node_modules`) into its manifest, like
/// the catalog build does: the app installs only plugins that pin their files.
fn pin_files(folder: &Path) {
    fn walk(root: &Path, dir: &Path, found: &mut serde_json::Map<String, serde_json::Value>) {
        for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if entry.file_name() == "node_modules" {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                walk(root, &path, found);
            } else if path.file_name().is_some_and(|name| name != "graphrt-plugin.json") {
                let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                found.insert(relative, super::super::archive::sha256_hex(&std::fs::read(&path).unwrap()).into());
            }
        }
    }
    let mut checksums = serde_json::Map::new();
    walk(folder, folder, &mut checksums);
    let manifest_path = folder.join("graphrt-plugin.json");
    let mut manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    manifest["checksums"] = checksums.into();
    std::fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
}

async fn real_recorder(from: &Path) -> (BrowserRecorder, Arc<PluginService>, tempfile::TempDir) {
    let fixture = Fixture::new();
    AppSettings { developer_mode: true, ..AppSettings::default() }.save(&fixture.db).unwrap();
    let picked = tempfile::tempdir().unwrap();
    let folder = picked.path().join("browser-automation");
    copy_plugin(from, &folder, false);
    pin_files(&folder);
    fixture.service.install_local(folder.to_str().unwrap(), false).await.unwrap();
    let db = fixture.db.clone();
    let Fixture { service, app_data, .. } = fixture;
    let service = Arc::new(service);
    trust(&service, "browser-automation").await.unwrap();
    crate::plugins::active::publish(Some(service.snapshot()));
    // Keep the temp folders alive with the recorder.
    std::mem::forget(app_data);
    (BrowserRecorder::new(service.clone(), db), service, picked)
}

#[tokio::test]
async fn a_recorded_workflow_compiles_with_the_real_plugin_and_saves() {
    let Some(dir) = plugin_dir() else {
        eprintln!("skipping: BROWSER_AUTOMATION_PLUGIN_DIR is not set");
        return;
    };
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (recorder, service, _picked) = real_recorder(&dir).await;

    let agent = recorder
        .save(SaveRequest {
            yaml: BOARD.to_owned(),
            name: "Tandai tugas selesai".into(),
            remove_steps: vec!["s4".into(), "s5".into()],
            secret_inputs: vec!["cari_tugas".into()],
            allow_domains: vec!["tugas.example.com".into()],
        })
        .await
        .unwrap();

    assert!(agent.flow_yaml.contains("browser-automation.click"), "{}", agent.flow_yaml);
    assert!(!agent.flow_yaml.contains("Laporan Q4"), "the typed text is not kept for a secret");
    let allowed = service
        .installed("browser-automation")
        .unwrap()
        .config
        .into_iter()
        .find(|setting| setting.name == DOMAINS)
        .and_then(|setting| setting.value);
    assert_eq!(allowed.as_deref(), Some("tugas.example.com"));
    crate::plugins::active::publish(None);
}

/// A real Chromium window, recorded by the real plugin and saved. Needs `npm ci` in the plugin folder,
/// a screen (`DISPLAY`, for example Xvfb) and something that uses the window like a person (the rig
/// clicks and types with XTest). The fixture page is served at `RECORD_FIXTURE_URL` on 127.0.0.1, which
/// the plugin only visits because this test starts it with `plugin-e2e.mjs`, an entry that allows that
/// one test host (the real entry refuses every private address).
///
/// The test prints `RECORDING-READY` once the window is open, then waits until `RECORD_MIN_STEPS` steps
/// were seen (at most 180 seconds), marks the last typing step as sensitive, pauses and resumes once,
/// stops, saves, and writes what it saw to `RECORD_OUT`.
#[tokio::test]
#[ignore = "needs a screen, a person or script using the window, and a plugin checkout with node_modules"]
async fn a_real_window_is_recorded_and_saved() {
    let Some(dir) = plugin_dir() else { panic!("set BROWSER_AUTOMATION_PLUGIN_DIR") };
    let url = std::env::var("RECORD_FIXTURE_URL").unwrap();
    let out = PathBuf::from(std::env::var("RECORD_OUT").unwrap());
    let min_steps: usize = std::env::var("RECORD_MIN_STEPS").ok().and_then(|value| value.parse().ok()).unwrap_or(3);
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let fixture = Fixture::new();
    AppSettings { developer_mode: true, ..AppSettings::default() }.save(&fixture.db).unwrap();
    let picked = tempfile::tempdir().unwrap();
    let folder = picked.path().join("browser-automation");
    // The same code (and its Playwright), started with the one test host allowed.
    copy_plugin(&dir, &folder, true);
    std::fs::write(
        folder.join("plugin-e2e.mjs"),
        "import { startPlugin } from \"./lib/shared/operations.mjs\";\n\
         import { installShutdownHandlers } from \"./lib/shutdown.mjs\";\n\
         import { createPluginDefinition } from \"./definition.mjs\";\n\
         const definition = createPluginDefinition({ allowedTestHosts: [\"127.0.0.1\"] });\n\
         const shutdown = installShutdownHandlers({ closeAllClients: definition.closeAllClients, waitForRunningOperations: definition.waitForRunningOperations });\n\
         await startPlugin(definition);\n\
         await shutdown(\"host closed the connection\", { letRunningFinish: true });\n",
    )
    .unwrap();
    let manifest_path = folder.join("graphrt-plugin.json");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap().replace("\"plugin.mjs\"", "\"plugin-e2e.mjs\"");
    std::fs::write(&manifest_path, manifest).unwrap();
    pin_files(&folder);
    fixture.service.install_local(folder.to_str().unwrap(), false).await.unwrap();
    let db = fixture.db.clone();
    let Fixture { service, .. } = fixture;
    let service = Arc::new(service);
    trust(&service, "browser-automation").await.unwrap();
    crate::plugins::active::publish(Some(service.snapshot()));
    let recorder = BrowserRecorder::new(service.clone(), db);

    let started = recorder
        .begin(BeginRequest {
            name: "Tandai tugas".into(),
            url: url.clone(),
            domains: vec![],
            profile: None,
            log_in_first: false,
        })
        .await
        .unwrap();
    assert_eq!(started.phase, Phase::Recording);
    eprintln!("RECORDING-READY");
    let mut seen = Vec::new();
    for _ in 0..180 {
        let view = recorder.status().await.unwrap();
        seen.push(format!("{:?} {} steps", view.phase, view.steps.len()));
        if view.steps.len() >= min_steps {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let before = recorder.status().await.unwrap();
    let typing = before.steps.iter().rev().find(|step| step.op == "type").map(|step| step.n);
    if let Some(n) = typing {
        recorder.mark_sensitive(n, true).await.unwrap();
    }
    // The plugin's own pause: its status says `paused`, and the polling view follows.
    assert_eq!(recorder.pause().await.unwrap().phase, Phase::Paused);
    assert_eq!(recorder.status().await.unwrap().phase, Phase::Paused);
    assert_eq!(recorder.resume().await.unwrap().phase, Phase::Recording);
    let draft = recorder.stop().await.unwrap();
    let agent = recorder
        .save(SaveRequest {
            yaml: draft.yaml.clone(),
            name: "Tandai tugas".into(),
            remove_steps: vec![],
            secret_inputs: vec![],
            allow_domains: vec![],
        })
        .await
        .unwrap();
    std::fs::write(
        &out,
        serde_json::to_string_pretty(&serde_json::json!({
            "polls": seen,
            "liveSteps": before.steps,
            "markedSensitive": typing,
            "review": draft.review,
            "warnings": draft.warnings,
            "yaml": draft.yaml,
            "agentFlow": agent.flow_yaml,
        }))
        .unwrap(),
    )
    .unwrap();
    crate::plugins::active::publish(None);
}

/// A page with a field and a button, served on 127.0.0.1 for the test below. Returns its address.
fn serve_fixture_page() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        const PAGE: &str = "<!doctype html><title>Tugas</title><label>Cari tugas <input name=q id=q></label>\
            <button onclick=\"document.title='selesai'\">Selesai</button>";
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                PAGE.len()
            );
        }
    });
    format!("http://{address}/")
}

#[derive(Debug)]
struct QuietSink;

impl crate::engine::RunEventSink for QuietSink {
    fn send(&self, _payload: crate::engine::RunEventPayload) {}
}

/// The test run the person watches, on the REAL plugin and a real Chromium window: the agent is saved with a
/// hidden `open`, a watched run shows a window and frames each action (the plugin's action log says
/// `headed` and `highlight`), and a normal run of the same agent stays hidden. Needs `npm ci` in the plugin
/// folder, a screen (`xvfb-run -a`) and plugin `0.1.0-experimental.4` or newer; the fixture page is on
/// 127.0.0.1, which only `plugin-e2e.mjs` allows (see `a_real_window_is_recorded_and_saved`).
#[tokio::test]
#[ignore = "needs a screen (xvfb-run) and a plugin checkout with node_modules"]
async fn a_real_watched_run_shows_a_window_and_a_normal_run_does_not() {
    let Some(dir) = plugin_dir() else { panic!("set BROWSER_AUTOMATION_PLUGIN_DIR") };
    let url = serve_fixture_page();
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let fixture = Fixture::new();
    AppSettings { developer_mode: true, ..AppSettings::default() }.save(&fixture.db).unwrap();
    let picked = tempfile::tempdir().unwrap();
    let folder = picked.path().join("browser-automation");
    copy_plugin(&dir, &folder, true);
    std::fs::write(
        folder.join("plugin-e2e.mjs"),
        "import { startPlugin } from \"./lib/shared/operations.mjs\";\n\
         import { installShutdownHandlers } from \"./lib/shutdown.mjs\";\n\
         import { createPluginDefinition } from \"./definition.mjs\";\n\
         const definition = createPluginDefinition({ allowedTestHosts: [\"127.0.0.1\"] });\n\
         const shutdown = installShutdownHandlers({ closeAllClients: definition.closeAllClients, waitForRunningOperations: definition.waitForRunningOperations });\n\
         await startPlugin(definition);\n\
         await shutdown(\"host closed the connection\", { letRunningFinish: true });\n",
    )
    .unwrap();
    let manifest_path = folder.join("graphrt-plugin.json");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap().replace("\"plugin.mjs\"", "\"plugin-e2e.mjs\"");
    std::fs::write(&manifest_path, manifest).unwrap();
    pin_files(&folder);
    fixture.service.install_local(folder.to_str().unwrap(), false).await.unwrap();
    let db = fixture.db.clone();
    let Fixture { service, .. } = fixture;
    trust(&service, "browser-automation").await.unwrap();
    let audit = picked.path().join("audit.jsonl");
    service.set_config("browser-automation", DOMAINS, "127.0.0.1").await.unwrap();
    service.set_config("browser-automation", "BROWSER_AUTOMATION_AUDIT_FILE", &audit.to_string_lossy()).await.unwrap();
    let service = Arc::new(service);
    crate::plugins::active::publish(Some(service.snapshot()));

    let flow = format!(
        r#"version: "1"
name: tandai
graph:
  nodes:
    - {{ id: start, type: start }}
    - {{ id: open, type: browser-automation.open, url: "{url}" }}
    - {{ id: s2, type: browser-automation.type, session: "{{{{#open.data.session#}}}}", target: {{ label: "Cari tugas" }}, text: "laporan" }}
    - {{ id: s3, type: browser-automation.click, session: "{{{{#open.data.session#}}}}", target: {{ role: button, name: "Selesai" }} }}
    - {{ id: close, type: browser-automation.close, session: "{{{{#open.data.session#}}}}" }}
    - {{ id: end, type: end, outputs: [{{ variable: ok, value_selector: [s3, data] }}] }}
  edges:
    - {{ source: start, target: open }}
    - {{ source: open, target: s2 }}
    - {{ source: s2, target: s3 }}
    - {{ source: s3, target: close }}
    - {{ source: close, target: end }}
"#
    );
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "Tandai".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: "test".into(),
            flow_yaml: flow,
        })
        .unwrap();
    let credentials = Arc::new(crate::credentials::CredentialStore::in_memory());
    let runs = crate::engine::RunManager::new(db.clone(), credentials, Arc::new(QuietSink));

    let finish = |run_id: String| {
        let db = db.clone();
        async move {
            for _ in 0..120 {
                let run = db.get_run(&run_id).unwrap();
                if !matches!(run.status, crate::storage::models::RunStatus::Running) {
                    return run;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            panic!("the run did not end");
        }
    };
    let watched = runs
        .start_run_watched(&agent.id, crate::storage::models::RunTrigger::Test, serde_json::json!({}))
        .await
        .unwrap();
    let watched = finish(watched.id).await;
    assert_eq!(watched.status, crate::storage::models::RunStatus::Succeeded, "{:?}", watched.error_message);
    let after_watched = std::fs::read_to_string(&audit).unwrap();
    let normal = runs
        .start_run_with_chosen_files(&agent.id, crate::storage::models::RunTrigger::Test, serde_json::json!({}))
        .await
        .unwrap();
    let normal = finish(normal.id).await;
    assert_eq!(normal.status, crate::storage::models::RunStatus::Succeeded, "{:?}", normal.error_message);
    let all = std::fs::read_to_string(&audit).unwrap();
    let normal_lines = &all[after_watched.len()..];

    eprintln!("WATCHED AUDIT:\n{after_watched}\nNORMAL AUDIT:\n{normal_lines}");
    assert!(
        after_watched.contains("\"headed\":true") && after_watched.contains("\"highlight\":true"),
        "{after_watched}"
    );
    assert!(
        !normal_lines.is_empty() && !normal_lines.contains("headed") && !normal_lines.contains("highlight"),
        "{normal_lines}"
    );
    assert!(!db.get_agent(&agent.id).unwrap().flow_yaml.contains("headed"), "the saved agent stays hidden");
    crate::plugins::active::publish(None);
}

/// The one-click install of the recorder's plugin, the part that downloads its Chromium, on the REAL release
/// tarball of `browser-automation` (the one the catalog's `tarball_url` points at; `BROWSER_AUTOMATION_TARBALL`
/// names a local copy of it) and the real Playwright: nothing but this test's own `HOME` is touched.
///
/// Ignored: it downloads about 150 MB. Run it with a private `HOME` (Playwright keeps its browsers in
/// `$HOME/.cache/ms-playwright`, and the app's browser check reads the same folder) so the cache starts empty:
/// `HOME=$(mktemp -d) BROWSER_AUTOMATION_TARBALL=/path/browser-automation-0.1.0-experimental.4.tar.gz \
///  cargo test --lib a_real_catalog_plugin_downloads_its_own_chromium -- --ignored --nocapture`
#[tokio::test]
#[ignore = "downloads Chromium (about 150 MB) into $HOME/.cache/ms-playwright; needs the release tarball and a Node"]
async fn a_real_catalog_plugin_downloads_its_own_chromium() {
    use crate::node_runtime::BrowserRuntimeStatus;
    let tarball = std::env::var("BROWSER_AUTOMATION_TARBALL").expect("set BROWSER_AUTOMATION_TARBALL");
    let _guard = ACTIVE_SNAPSHOT_LOCK.lock().await;
    let fixture = Fixture::new();
    AppSettings { developer_mode: true, ..AppSettings::default() }.save(&fixture.db).unwrap();

    // Before: not installed, so nothing to ask about and nothing to download.
    assert!(matches!(fixture.service.browser_status_for_plugin("browser-automation"), Err(AppError::NotFound(_))));
    fixture.service.install_local(&tarball, false).await.unwrap();

    assert_eq!(
        fixture.service.browser_status_for_plugin("browser-automation").unwrap(),
        BrowserRuntimeStatus::NotInstalled,
        "run with a HOME that has no ms-playwright folder"
    );
    fixture.service.install_browser_for_plugin("browser-automation").await.unwrap();
    assert_eq!(
        fixture.service.browser_status_for_plugin("browser-automation").unwrap(),
        BrowserRuntimeStatus::Installed
    );
    // A second call finds it and does nothing.
    fixture.service.install_browser_for_plugin("browser-automation").await.unwrap();
}
