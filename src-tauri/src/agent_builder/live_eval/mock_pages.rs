//! Example pages for the rounds of the harness: the competitor shops of item 378's uc07.
//!
//! Rerun 9, uc07: the agent fetches the pages named in the example CSV (`https://tokotekno.example.test/audio`), a host that
//! does not exist (`dns error ... Name or service not known`), so the steps after the fetch were never tried. The harness
//! serves the saved page of each shop (the case's own `kompetitor-<shop>.html`) from the stand-in server of
//! `mock_services` and, in the copy of the CSV it gives the run, names that server instead of the example host. The product's
//! network rules are not touched: a release build still refuses this computer, and a test build lets a run reach it only
//! after the harness turned that on here. Off by default (`GRAPHRT_MOCK_SERVICES=1`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use regex::Regex;

/// Hosts of the example data: `<shop>.example.test`.
fn host_pattern() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"https?://([a-z0-9-]+(?:\.[a-z0-9-]+)*\.example\.test)").ok()).as_ref()
}

fn pages() -> &'static Mutex<HashMap<String, String>> {
    static PAGES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    PAGES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The page the stand-in serves for `host`, if one was given.
pub(super) fn page_of(host: &str) -> Option<String> {
    pages().lock().ok()?.get(host).cloned()
}

/// The example hosts a text names, in order of appearance, each once.
pub(super) fn example_hosts(text: &str) -> Vec<String> {
    let Some(pattern) = host_pattern() else { return Vec::new() };
    let mut found: Vec<String> = Vec::new();
    for captures in pattern.captures_iter(text) {
        if let Some(host) = captures.get(1).map(|host| host.as_str().to_owned()) {
            if !found.contains(&host) {
                found.push(host);
            }
        }
    }
    found
}

/// The saved page of the shop `host` names: the HTML file whose name ends with the shop's first label
/// (`kompetitor-tokotekno.html` for `tokotekno.example.test`).
pub(super) fn page_file_for<'a>(host: &str, html_files: &'a [PathBuf]) -> Option<&'a PathBuf> {
    let shop = host.split('.').next()?;
    html_files.iter().find(|file| {
        file.file_stem().and_then(|stem| stem.to_str()).is_some_and(|stem| {
            stem == shop || stem.ends_with(&format!("-{shop}")) || stem.ends_with(&format!("_{shop}"))
        })
    })
}

/// `text` with each example host in `hosts` replaced by the stand-in (`http://127.0.0.1:<port>/pages/<host>`).
pub(super) fn point_at_standin(text: &str, hosts: &[String], port: u16) -> String {
    let Some(pattern) = host_pattern() else { return text.to_owned() };
    pattern
        .replace_all(text, |captures: &regex::Captures<'_>| {
            let whole = captures.get(0).map_or("", |whole| whole.as_str());
            let host = captures.get(1).map_or("", |host| host.as_str());
            if hosts.iter().any(|known| known == host) {
                format!("http://127.0.0.1:{port}/pages/{host}")
            } else {
                whole.to_owned()
            }
        })
        .into_owned()
}

/// What the run files of a case become when the stand-in is on: the saved pages are served, and each CSV that names an
/// example host with a saved page is copied (into `into`) with the stand-in's address in its place. Other files as they are.
pub(super) async fn prepare_run_files(files: &[String], into: &Path, port: u16) -> Vec<String> {
    let html: Vec<PathBuf> =
        files.iter().map(PathBuf::from).filter(|file| file.extension().is_some_and(|ext| ext == "html")).collect();
    let mut served = false;
    let mut result = Vec::new();
    for file in files {
        let path = PathBuf::from(file);
        let text = match path.extension().and_then(|ext| ext.to_str()) {
            Some("csv") => std::fs::read_to_string(&path).ok(),
            _ => None,
        };
        let Some(text) = text else {
            result.push(file.clone());
            continue;
        };
        let hosts: Vec<String> = example_hosts(&text)
            .into_iter()
            .filter(|host| page_file_for(host, &html).is_some_and(|page| register(host, page)))
            .collect();
        if hosts.is_empty() {
            result.push(file.clone());
            continue;
        }
        served = true;
        let target = into.join(path.file_name().unwrap_or_default());
        match std::fs::write(&target, point_at_standin(&text, &hosts, port)) {
            Ok(()) => result.push(target.display().to_string()),
            Err(error) => {
                log::warn!("could not write the copy of {file} for the page stand-in: {error}");
                result.push(file.clone());
            }
        }
    }
    if served {
        // A test build only: the run may reach this computer (see `engine::harness_loopback`).
        crate::engine::harness_loopback::allow();
    }
    result
}

fn register(host: &str, page: &Path) -> bool {
    let Ok(html) = std::fs::read_to_string(page) else { return false };
    pages().lock().map(|mut pages| pages.insert(host.to_owned(), html)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "Produk,URL TokoTekno,URL Gadget Barat\nNova,https://tokotekno.example.test/audio,https://gadgetbarat.example.test/harga\nPulse,https://tokotekno.example.test/audio,https://gadgetbarat.example.test/harga\n";

    #[test]
    fn the_example_hosts_of_a_table_are_found_once_each() {
        assert_eq!(example_hosts(CSV), ["tokotekno.example.test", "gadgetbarat.example.test"]);
        assert!(example_hosts("https://www.example.com/x").is_empty(), "a real host is not an example host");
    }

    #[test]
    fn a_saved_page_belongs_to_the_shop_named_by_its_host() {
        let files = vec![
            PathBuf::from("/d/uc07/kompetitor-tokotekno.html"),
            PathBuf::from("/d/uc07/kompetitor-elektromart.html"),
        ];
        assert_eq!(page_file_for("tokotekno.example.test", &files), Some(&files[0]));
        assert_eq!(page_file_for("elektromart.example.test", &files), Some(&files[1]));
        assert_eq!(page_file_for("gadgetbarat.example.test", &files), None);
    }

    #[test]
    fn only_the_hosts_with_a_page_are_pointed_at_the_standin() {
        let text = point_at_standin(CSV, &["tokotekno.example.test".to_owned()], 4000);
        assert!(text.contains("http://127.0.0.1:4000/pages/tokotekno.example.test/audio"), "{text}");
        assert!(text.contains("https://gadgetbarat.example.test/harga"), "the other shop stays as it was: {text}");
    }

    #[tokio::test]
    async fn the_run_files_of_a_case_get_a_copy_of_the_table_and_a_served_page() {
        let data = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        std::fs::write(data.path().join("harga.csv"), CSV).unwrap();
        std::fs::write(data.path().join("kompetitor-tokotekno.html"), "<html>Nova X2 Rp 649.000</html>").unwrap();
        let files: Vec<String> = ["harga.csv", "kompetitor-tokotekno.html"]
            .iter()
            .map(|name| data.path().join(name).display().to_string())
            .collect();
        let made = prepare_run_files(&files, out.path(), 4001).await;
        assert_eq!(made[1], files[1], "the page itself is given as it is");
        let copy = std::fs::read_to_string(&made[0]).unwrap();
        assert!(copy.contains("http://127.0.0.1:4001/pages/tokotekno.example.test/audio"), "{copy}");
        assert!(
            std::fs::read_to_string(&files[0]).unwrap().contains("https://tokotekno.example.test"),
            "the original is not changed"
        );
        assert_eq!(page_of("tokotekno.example.test").as_deref(), Some("<html>Nova X2 Rp 649.000</html>"));
        assert_eq!(page_of("gadgetbarat.example.test"), None);
    }
}

/// The example shops' pages, fetched by a real run of an agent: the run of a flow with the `http-request` step of uc07's
/// agent, on the table the harness gives it. Before, the example host does not exist; now the page comes from the stand-in.
/// No model. `GRAPHRT_MOCK_SERVICES=1 GRAPHRT_UC_DATA=<folder> cargo test --lib agent_builder::live_eval::mock_pages::the_example_shop
/// -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the use-case example files (GRAPHRT_UC_DATA); no model, no network"]
async fn the_example_shop_pages_are_fetched_by_a_real_run_from_the_standin() {
    use std::sync::Arc;

    use crate::credentials::CredentialStore;
    use crate::engine::RunManager;
    use crate::storage::models::{AgentKind, NewAgent};
    std::env::set_var("GRAPHRT_MOCK_SERVICES", "1");
    let root =
        PathBuf::from(super::report::shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    let files: Vec<String> = [
        "uc07/harga-kami-dan-minggu-lalu.csv",
        "uc07/kompetitor-tokotekno.html",
        "uc07/kompetitor-gadgetbarat.html",
        "uc07/kompetitor-elektromart.html",
    ]
    .iter()
    .map(|name| root.join(name).display().to_string())
    .collect();
    let port = super::mock_services::services().await.unwrap().port;
    let folder = tempfile::tempdir().unwrap();
    let made = prepare_run_files(&files, folder.path(), port).await;
    let table = std::fs::read_to_string(&made[0]).unwrap();
    let url_of =
        |shop: &str| table.split([',', '\n']).find(|cell| cell.contains(shop)).map(str::to_owned).unwrap_or_default();
    let db = Arc::new(crate::storage::Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    let runs = RunManager::new(db.clone(), credentials.clone(), Arc::new(super::QuietSink));
    let app_data = tempfile::tempdir().unwrap();
    let _ = super::report::APP_DATA.set(app_data.path().to_path_buf());
    let plugins = super::report::plugin_service(app_data.path(), credentials).await;
    for shop in ["tokotekno", "gadgetbarat", "elektromart"] {
        let url = url_of(shop);
        let flow = format!(
            "version: \"1\"\nname: shop\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - {{ id: fetch, type: http-request, method: get, url: \"{url}\" }}\n    - {{ id: answer, type: answer, answer: \"{{{{#fetch.text#}}}}\" }}\n  edges:\n    - {{ source: start, target: fetch }}\n    - {{ source: fetch, target: answer }}\n"
        );
        let agent = db
            .create_agent(NewAgent {
                name: shop.into(),
                kind: AgentKind::Task,
                description: "t".into(),
                flow_yaml: flow,
            })
            .unwrap();
        let (out, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (_, outcome) =
            super::report::run_report(&db, &runs, &plugins, &agent, serde_json::json!({}), data.path(), out.path())
                .await
                .unwrap();
        assert_eq!(outcome.status, "succeeded", "{shop} {url}: {:?}", outcome.error);
        let answer = outcome.outputs.to_string();
        // The page's own text came back (each shop lays it out its own way: a name, a price list, structured data).
        assert!(answer.len() > 40, "{shop}: {answer}");
    }
}
