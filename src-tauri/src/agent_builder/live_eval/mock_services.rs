//! A local stand-in for GitHub and Slack, and a fake credential, for the rounds of the harness.
//!
//! Item 378's rerun 8 (uc05): the rig had no `GITHUB_TOKEN`, so the saved agent stopped at its first step in four rounds out
//! of four, and everything after that step was never tried (`SLACK_BOT_TOKEN` did the same to uc10 in rerun 7). The harness
//! now serves the few routes these agents call on a port of this computer, gives the plugins a made-up token, and points the
//! installed plugin at the server: the plugin's entry file imports a small module that sends the requests of
//! `https://api.github.com` and `https://slack.com/api` to it. Nothing is sent to GitHub or Slack, and no real token is used.
//! The token reaches a plugin only when it is trusted (`plugins::host::prepare_for_host`); a plugin linked from a folder is not
//! until someone trusts it, so `prepare` does what the person's click does. Off by default (`GRAPHRT_MOCK_SERVICES=1`).
//! The plugin code is the catalog's, apart from that one import, added to a copy the harness links from its own folder.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value as Json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// The token a plugin is given: it is accepted by the stand-in and by nothing else.
pub(super) const MOCK_TOKENS: &[(&str, &str, &str)] = &[
    ("github", "GITHUB_TOKEN", "ghp_mock0000000000000000000000000000000000"),
    ("slack", "SLACK_BOT_TOKEN", "xoxb-mock-0000000000-0000000000-mockmockmockmock"),
    // Its server is a mail server of its own (`mock_email`), not these routes.
    ("email", "EMAIL_PASSWORD", super::mock_email::MOCK_PASSWORD),
];

/// The file the redirect is in, next to the plugin's entry file.
const REDIRECT_FILE: &str = "graphrt-mock-redirect.mjs";
/// The line that makes the plugin's entry file load it first.
const IMPORT_LINE: &str = "import \"./graphrt-mock-redirect.mjs\";";

/// The stand-in server: its port and the requests it answered.
pub(super) struct MockServices {
    pub port: u16,
    pub requests: Arc<Mutex<Vec<(String, String)>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockServices {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn issue(number: u64, title: &str) -> Json {
    json!({
        "number": number, "title": title, "state": "open", "html_url": format!("https://example.test/issues/{number}"),
        "user": { "login": "mock-reporter" }, "labels": [ { "name": "bug" } ], "comments": 2,
        "created_at": "2026-12-05T10:00:00Z", "updated_at": "2026-12-08T09:30:00Z", "body": "A made-up issue for the harness."
    })
}

/// What the stand-in answers to `method path`: the status and the JSON body. A route it does not know gets an empty answer
/// that the plugin accepts (`{}` for GitHub, `{"ok": true}` for Slack), never an error: the harness measures the agent.
pub(super) fn answer(method: &str, path: &str) -> (u16, Json) {
    let path = path.split('?').next().unwrap_or(path);
    if let Some(rest) = path.strip_prefix("/github") {
        let parts: Vec<&str> = rest.trim_matches('/').split('/').filter(|part| !part.is_empty()).collect();
        return match (method, parts.as_slice()) {
            ("GET", ["user"]) => (200, json!({ "login": "mock-user", "id": 1 })),
            ("GET", ["repos", owner, repo]) => (
                200,
                json!({ "full_name": format!("{owner}/{repo}"), "name": repo, "stargazers_count": 1, "default_branch": "main", "private": false }),
            ),
            ("GET", ["repos", _, _, "issues"]) => (
                200,
                json!([
                    issue(1, "Login fails on Safari"),
                    issue(2, "Export is slow for large files"),
                    issue(3, "Typo on the pricing page")
                ]),
            ),
            ("GET", ["repos", _, _, "pulls"]) => (200, json!([])),
            ("GET", _) => (200, json!({})),
            _ => (201, json!({ "id": 1, "number": 1, "html_url": "https://example.test/mock" })),
        };
    }
    if let Some(rest) = path.strip_prefix("/slack/api/") {
        return (
            200,
            match rest.trim_matches('/') {
                "auth.test" => {
                    json!({ "ok": true, "user": "mockbot", "team": "Mock Team", "user_id": "U0MOCK", "team_id": "T0MOCK", "url": "https://mock.slack.com/" })
                }
                "conversations.list" => json!({
                    "ok": true,
                    "channels": [ { "id": "C0MOCK", "name": "general", "is_channel": true }, { "id": "C1MOCK", "name": "test", "is_channel": true } ],
                    "response_metadata": { "next_cursor": "" }
                }),
                "chat.postMessage" => {
                    json!({ "ok": true, "channel": "C0MOCK", "ts": "1733000000.000100", "message": { "text": "ok" } })
                }
                _ => json!({ "ok": true }),
            },
        );
    }
    (404, json!({ "message": "not a route of the stand-in" }))
}

/// A saved example page (`GET /pages/<host>/...`, `mock_pages`): its status and HTML; `None` for any other route.
pub(super) fn page_for(method: &str, path: &str) -> Option<(u16, String)> {
    let rest = path.strip_prefix("/pages/")?;
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    Some(match (method, super::mock_pages::page_of(host)) {
        ("GET" | "HEAD", Some(html)) => (200, html),
        _ => (404, "not a page of the stand-in".to_owned()),
    })
}

async fn serve(listener: TcpListener, requests: Arc<Mutex<Vec<(String, String)>>>) {
    loop {
        let Ok((mut stream, _)) = listener.accept().await else { return };
        let requests = requests.clone();
        tokio::spawn(async move {
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            // Read until the head and the whole body (by `content-length`) are in.
            let head_end = loop {
                let Ok(read) = stream.read(&mut chunk).await else { return };
                if read == 0 {
                    return;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if let Some(at) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                    break at + 4;
                }
            };
            let head = String::from_utf8_lossy(&buffer[..head_end]).to_string();
            let length: usize = head
                .lines()
                .find_map(|line| {
                    line.to_lowercase().strip_prefix("content-length:").map(|value| value.trim().parse().unwrap_or(0))
                })
                .unwrap_or(0);
            while buffer.len() < head_end + length {
                let Ok(read) = stream.read(&mut chunk).await else { return };
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            let mut first = head.lines().next().unwrap_or_default().split_whitespace();
            let (method, path) =
                (first.next().unwrap_or_default().to_owned(), first.next().unwrap_or_default().to_owned());
            if let Ok(mut seen) = requests.lock() {
                seen.push((method.clone(), path.clone()));
            }
            let (status, kind, body) = match page_for(&method, &path) {
                Some((status, html)) => (status, "text/html; charset=utf-8", html),
                None => {
                    let (status, body) = answer(&method, &path);
                    (status, "application/json", body.to_string())
                }
            };
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
        });
    }
}

impl MockServices {
    /// Serves on a free port of this computer.
    pub(super) async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let task = tokio::spawn(serve(listener, requests.clone()));
        Ok(Self { port, requests, task })
    }
}

/// The module that sends the requests of the two APIs to `port`: it wraps `fetch` and changes nothing else.
pub(super) fn redirect_module(port: u16) -> String {
    format!(
        r#"// Written by the harness of the rounds: GitHub and Slack are answered on this computer.
const routes = [
  ["https://api.github.com", "http://127.0.0.1:{port}/github"],
  ["https://slack.com/api", "http://127.0.0.1:{port}/slack/api"],
];
const realFetch = globalThis.fetch;
globalThis.fetch = (input, init) => {{
  const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
  for (const [from, to] of routes) {{
    if (url.startsWith(from)) {{
      const target = to + url.slice(from.length);
      return realFetch(typeof input === "string" || input instanceof URL ? target : new Request(target, input), init);
    }}
  }}
  return realFetch(input, init);
}};
"#
    )
}

/// Points the plugin installed in `plugin_dir` at the stand-in on `port`: writes the redirect next to its entry file and makes
/// the entry file import it first (once). The copy in the harness's own folder is changed, never the catalog's.
pub(super) fn point_plugin_at_mock(plugin_dir: &Path, port: u16) -> std::io::Result<()> {
    point_plugin_with(plugin_dir, &redirect_module(port))
}

/// [`point_plugin_at_mock`] with the module `module` as what the entry file imports first.
fn point_plugin_with(plugin_dir: &Path, module: &str) -> std::io::Result<()> {
    std::fs::write(plugin_dir.join(REDIRECT_FILE), module)?;
    let entry = plugin_dir.join("plugin.mjs");
    let text = std::fs::read_to_string(&entry)?;
    if !text.contains(IMPORT_LINE) {
        std::fs::write(&entry, format!("{IMPORT_LINE}\n{text}"))?;
    }
    Ok(())
}

/// Whether the harness answers GitHub and Slack itself (`GRAPHRT_MOCK_SERVICES=1`).
pub(super) fn enabled() -> bool {
    std::env::var("GRAPHRT_MOCK_SERVICES").as_deref() == Ok("1")
}

static SERVICES: tokio::sync::OnceCell<MockServices> = tokio::sync::OnceCell::const_new();

/// The stand-in of this process, started on the first call.
pub(super) async fn services() -> std::io::Result<&'static MockServices> {
    SERVICES.get_or_try_init(MockServices::start).await
}

static EMAIL: tokio::sync::OnceCell<super::mock_email::MockEmail> = tokio::sync::OnceCell::const_new();

/// The stand-in mail server of this process, started on the first call.
pub(super) async fn email_server() -> Result<&'static super::mock_email::MockEmail, String> {
    EMAIL.get_or_try_init(super::mock_email::MockEmail::start).await
}

/// Gives the plugin `name`, installed below `app_data` by the harness, what it needs to talk to the stand-in: its code is
/// pointed at it and it gets the made-up token. Nothing for a plugin that has no stand-in.
pub(super) async fn prepare(
    plugins: &crate::plugins::PluginService,
    app_data: &Path,
    name: &str,
) -> Result<(), String> {
    let Some((setting, token)) = mock_token(name) else { return Ok(()) };
    // The email plugin talks SMTP and IMAP: its stand-in is a mail server, and the plugin is told where it is and to trust
    // its certificate. The other two talk HTTPS to their API, which the redirect sends to the routes above.
    let (module, settings) = if name == "email" {
        let email = email_server().await?;
        (super::mock_email::trust_module(), email.settings())
    } else {
        let services = services().await.map_err(|error| format!("the stand-in for {name} did not start: {error}"))?;
        (redirect_module(services.port), Vec::new())
    };
    // The installed copy is checked against the catalog's checksums, so it is left alone: a copy next to it is changed and
    // linked as the plugin of a project (what a developer's own plugin is), in the harness's folder.
    let copy = app_data.join("mock-plugins").join(name);
    let _ = std::fs::remove_dir_all(&copy);
    super::report::copy_dir(&app_data.join("plugins").join(name), &copy);
    point_plugin_with(&copy, &module).map_err(|error| format!("could not point {name} at the stand-in: {error}"))?;
    // The catalog copy goes (a plugin of one name is installed once); the changed copy takes its place.
    plugins.remove(name).await.map_err(|error| format!("could not take the installed {name} out: {error}"))?;
    plugins.link_project_plugin(&copy).await.map_err(|error| format!("could not link the copy of {name}: {error}"))?;
    plugins.set_config(name, setting, token).await.map_err(|error| format!("{name} {setting}: {error}"))?;
    for (variable, value) in settings {
        plugins.set_config(name, variable, &value).await.map_err(|error| format!("{name} {variable}: {error}"))?;
    }
    // A plugin gets its stored settings only when it is trusted, with the permissions its manifest asks for approved: the
    // click of the person that the harness stands in for. The product's rule is not changed.
    let permissions = plugins.installed(name).map_err(|error| format!("{name}: {error}"))?.permissions;
    plugins
        .set_trusted(name, true, Some(&permissions))
        .await
        .map(|_| ())
        .map_err(|error| format!("could not trust {name}: {error}"))
}

/// The made-up token of the plugin `name`, with the name of the setting it goes in.
pub(super) fn mock_token(name: &str) -> Option<(&'static str, &'static str)> {
    MOCK_TOKENS.iter().find(|(plugin, _, _)| *plugin == name).map(|(_, setting, token)| (*setting, *token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standin_answers_the_routes_the_use_cases_call() {
        assert_eq!(answer("GET", "/github/user").1["login"], "mock-user");
        let issues = answer("GET", "/github/repos/acme/web/issues?state=open&per_page=5").1;
        assert_eq!(issues.as_array().map(Vec::len), Some(3));
        assert_eq!(answer("GET", "/github/repos/acme/web").1["full_name"], "acme/web");
        assert_eq!(answer("POST", "/github/repos/acme/web/issues").0, 201);
        assert_eq!(answer("POST", "/slack/api/auth.test").1["ok"], true);
        assert_eq!(answer("POST", "/slack/api/chat.postMessage").1["channel"], "C0MOCK");
        assert_eq!(answer("POST", "/slack/api/something.else").1, json!({ "ok": true }));
        assert_eq!(answer("GET", "/elsewhere").0, 404);
    }

    #[tokio::test]
    async fn the_server_answers_over_a_socket_and_remembers_what_was_asked() {
        let services = MockServices::start().await.unwrap();
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", services.port)).await.unwrap();
        stream
            .write_all(b"POST /slack/api/auth.test HTTP/1.1\r\nhost: x\r\ncontent-length: 2\r\n\r\n{}")
            .await
            .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        assert!(reply.starts_with("HTTP/1.1 200") && reply.contains("\"user\":\"mockbot\""), "{reply}");
        assert_eq!(
            services.requests.lock().unwrap().as_slice(),
            [("POST".to_owned(), "/slack/api/auth.test".to_owned())]
        );
    }

    #[test]
    fn a_plugin_is_pointed_at_the_standin_once_and_keeps_its_own_code() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("plugin.mjs"), "startPlugin(pluginDefinition);\n").unwrap();
        point_plugin_at_mock(folder.path(), 4321).unwrap();
        point_plugin_at_mock(folder.path(), 4321).unwrap();
        let entry = std::fs::read_to_string(folder.path().join("plugin.mjs")).unwrap();
        assert_eq!(entry.matches(IMPORT_LINE).count(), 1, "{entry}");
        assert!(entry.ends_with("startPlugin(pluginDefinition);\n"));
        let module = std::fs::read_to_string(folder.path().join(REDIRECT_FILE)).unwrap();
        assert!(module.contains("http://127.0.0.1:4321/github") && module.contains("http://127.0.0.1:4321/slack/api"));
    }

    #[test]
    fn only_the_three_plugins_get_a_made_up_token() {
        assert_eq!(mock_token("github").map(|(setting, _)| setting), Some("GITHUB_TOKEN"));
        assert_eq!(mock_token("slack").map(|(setting, _)| setting), Some("SLACK_BOT_TOKEN"));
        assert_eq!(mock_token("email").map(|(setting, _)| setting), Some("EMAIL_PASSWORD"));
        assert_eq!(mock_token("duckdb"), None);
        assert!(MOCK_TOKENS.iter().all(|(_, _, token)| token.contains("mock")));
    }
}

/// The `github` and `slack` plugins of the catalog, run for real on the stand-in with the made-up token: installed in a folder
/// of the harness, pointed at the stand-in, trusted, and the steps of their own examples run. Needs the network to the plugin
/// catalog and node; no model.
/// `GRAPHRT_MOCK_SERVICES=1 cargo test --lib agent_builder::live_eval::mock_services -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the network to the plugin catalog and node; no model"]
async fn the_github_and_slack_plugins_run_on_the_standin_with_a_made_up_token() {
    use crate::credentials::CredentialStore;
    use crate::engine::RunManager;
    use crate::storage::models::{AgentKind, NewAgent};
    std::env::set_var("GRAPHRT_MOCK_SERVICES", "1");
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = super::report::APP_DATA.set(app_data.path().to_path_buf());
    let plugins = super::report::plugin_service(app_data.path(), credentials.clone()).await;
    let db = Arc::new(crate::storage::Database::open_in_memory().unwrap());
    let flow = r#"version: "1"
name: standin
graph:
  nodes:
    - { id: start, type: start }
    - { id: repo, type: github.get_repo, owner: acme, repo: web }
    - { id: issues, type: github.list_issues, owner: acme, repo: web, limit: 5 }
    - { id: whoami, type: slack.auth_test }
    - { id: channels, type: slack.list_conversations, limit: 5 }
    - { id: answer, type: answer, answer: "{{#repo.data.full_name#}} {{#whoami.data.user#}}" }
  edges:
    - { source: start, target: repo }
    - { source: repo, target: issues }
    - { source: issues, target: whoami }
    - { source: whoami, target: channels }
    - { source: channels, target: answer }
"#;
    let agent = db
        .create_agent(NewAgent {
            name: "standin".into(),
            kind: AgentKind::Task,
            description: "t".into(),
            flow_yaml: flow.into(),
        })
        .unwrap();
    let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(super::QuietSink));
    let (out, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    super::report::install_needed(&plugins, &["github".to_owned(), "slack".to_owned()], data.path(), out.path())
        .await
        .unwrap();
    let (_, outcome) =
        super::report::run_report(&db, &runs, &plugins, &agent, json!({}), data.path(), out.path()).await.unwrap();
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    let seen = services().await.unwrap().requests.lock().unwrap().clone();
    assert!(seen.iter().any(|(_, path)| path.starts_with("/github/repos/acme/web")), "{seen:?}");
    assert!(seen.iter().any(|(_, path)| path.starts_with("/slack/api/auth.test")), "{seen:?}");
}

/// The `email` plugin of the catalog, run for real on the mail stand-in with the made-up account: installed in a folder of the
/// harness, pointed at the stand-in, trusted, and its steps run: the connection checked, the mailbox read (list, read, mark
/// seen) and a message sent, which the stand-in's SMTP server keeps. No model.
/// `GRAPHRT_MOCK_SERVICES=1 cargo test --lib agent_builder::live_eval::mock_services::the_email -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the network to the plugin catalog, node and openssl; no model"]
async fn the_email_plugin_reads_and_sends_on_the_mail_standin_with_a_made_up_account() {
    use crate::credentials::CredentialStore;
    use crate::engine::RunManager;
    use crate::storage::models::{AgentKind, NewAgent};
    std::env::set_var("GRAPHRT_MOCK_SERVICES", "1");
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = super::report::APP_DATA.set(app_data.path().to_path_buf());
    let plugins = super::report::plugin_service(app_data.path(), credentials.clone()).await;
    let db = Arc::new(crate::storage::Database::open_in_memory().unwrap());
    let flow = r#"version: "1"
name: mail-standin
graph:
  nodes:
    - { id: start, type: start }
    - { id: check, type: email.verify_connection, protocol: both }
    - { id: inbox, type: email.list_messages, mailbox: INBOX, unseen_only: true }
    - { id: first, type: email.read_message, mailbox: INBOX, uid: "{{#inbox.data.messages.0.uid#}}" }
    - { id: seen, type: email.mark_seen, mailbox: INBOX, uids: "{{#inbox.data.messages.0.uid#}}" }
    - { id: send, type: email.send_email, to: "tim@example.test", subject: "Rekap harian", text: "Ada {{#inbox.data.total_matching#}} email baru: {{#first.data.subject#}}" }
    - { id: answer, type: answer, answer: "{{#first.data.subject#}}" }
  edges:
    - { source: start, target: check }
    - { source: check, target: inbox }
    - { source: inbox, target: first }
    - { source: first, target: seen }
    - { source: seen, target: send }
    - { source: send, target: answer }
"#;
    let agent = db
        .create_agent(NewAgent {
            name: "mail".into(),
            kind: AgentKind::Task,
            description: "t".into(),
            flow_yaml: flow.into(),
        })
        .unwrap();
    let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(super::QuietSink));
    let (out, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    super::report::install_needed(&plugins, &["email".to_owned()], data.path(), out.path()).await.unwrap();
    let (_, outcome) =
        super::report::run_report(&db, &runs, &plugins, &agent, json!({}), data.path(), out.path()).await.unwrap();
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    let email = email_server().await.unwrap();
    let sent = email.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].to, ["tim@example.test"]);
    assert_eq!(sent[0].subject, "Rekap harian");
    assert!(sent[0].body.contains("Ada 3 email baru"), "{:?}", sent[0]);
    let commands = email.commands();
    for wanted in ["SMTP AUTH", "SMTP DATA", "IMAP AUTHENTICATE", "IMAP UID SEARCH", "IMAP UID FETCH", "IMAP UID STORE"]
    {
        assert!(commands.iter().any(|command| command == wanted), "{wanted} in {commands:?}");
    }
}
