//! The quality gate of the plugin search, offline and through the real client and prompt builder.
//!
//! The service is replaced by a fake that ranks the 159 catalog plugins of
//! `fixtures/plugin-search` by cosine similarity of their saved Cohere v3 vectors (recorded once
//! by the maintainers, so this costs nothing and calls no model), signs every answer like the
//! real service does, and answers over the same POST the app uses. The test then reads what the
//! builder's prompt lists for each of the 64 evaluation sentences.
//!
//! Gate (plan, section 2): recall@6 at least 0.85 and hit@6 at least 0.90 on the sentences that
//! need a plugin. The sizes of the plugin section are printed with `--nocapture`.

use std::collections::HashMap;

use base64::Engine;
use serde::Deserialize;

use super::marketplace::{sha_hex, sign_with_comment, MARKET};
use super::*;
use crate::plugins::models::CatalogIndex;
use crate::plugins::plugin_prompt::compose;
use crate::plugins::plugin_search::query::condense;
use crate::plugins::plugin_search::{SearchOutcome, SearchSource};

const SEARCH_URL: &str = "https://market.example.test/v1/search";
/// Fields and their weights, as the service scores a plugin: its best field.
const FIELD_WEIGHTS: [(&str, f64); 3] = [("overview", 1.0), ("steps", 0.9), ("terms", 1.0)];

#[derive(Deserialize)]
struct Texts {
    docs: Vec<DocText>,
    queries: Vec<QueryText>,
}

#[derive(Deserialize)]
struct DocText {
    name: String,
    overview: String,
    steps: String,
}

#[derive(Deserialize)]
struct QueryText {
    id: u32,
}

#[derive(Deserialize)]
struct Vectors {
    docs: HashMap<String, Vec<String>>,
    queries: Vec<String>,
}

#[derive(Deserialize)]
struct Cases {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: u32,
    q: String,
    #[serde(default)]
    expected: Vec<String>,
    #[serde(default)]
    any_of: bool,
}

fn fixture_text(file: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/plugin-search").join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A saved vector: base64 of int8 values, normalized.
fn decode(text: &str) -> Vec<f64> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(text).unwrap();
    let values: Vec<f64> = bytes.iter().map(|&byte| f64::from(i8::from_ne_bytes([byte]))).collect();
    let norm = values.iter().map(|value| value * value).sum::<f64>().sqrt().max(1e-9);
    values.into_iter().map(|value| value / norm).collect()
}

fn cosine(left: &[f64], right: &[f64]) -> f64 {
    left.iter().zip(right).map(|(a, b)| a * b).sum()
}

/// The catalog the fixture describes: one entry per plugin, its steps from the saved step text.
fn catalog_entries(docs: &[DocText]) -> Vec<serde_json::Value> {
    docs.iter()
        .map(|doc| {
            let node_kinds: Vec<serde_json::Value> = doc
                .steps
                .split("; ")
                .filter(|step| !step.trim().is_empty())
                .take(40)
                .enumerate()
                .map(|(index, step)| {
                    let title = step.split(':').next().unwrap_or(step).trim().chars().take(60).collect::<String>();
                    serde_json::json!({"kind": format!("{}.step_{index}", doc.name), "title": title})
                })
                .collect();
            serde_json::json!({
                "name": doc.name, "version": "1.0.0", "description": doc.overview,
                "tarball_url": format!("https://plugins.example.test/{}.tgz", doc.name),
                "sha256": "0".repeat(64), "size_bytes": 1, "node_kinds": node_kinds,
            })
        })
        .collect()
}

struct World {
    catalog: CatalogIndex,
    cases: Vec<Case>,
    service: PluginService,
    _fixture: Fixture,
}

/// A fake marketplace holding every fixture plugin, ranking by the saved vectors.
fn world() -> World {
    let texts: Texts = serde_json::from_str(&fixture_text("texts.json")).unwrap();
    let vectors: Vectors = serde_json::from_str(&fixture_text("vectors-cohere-v3.json")).unwrap();
    let cases: Cases = serde_json::from_str(&fixture_text("eval-cases.json")).unwrap();
    let entries = catalog_entries(&texts.docs);

    let mut pins = serde_json::Map::new();
    let mut signed: HashMap<String, (String, String)> = HashMap::new();
    for entry in &entries {
        let name = entry["name"].as_str().unwrap();
        let text = format!(
            "{}\n",
            serde_json::json!({"schema": "graphrt.release/1", "kind": "plugin", "name": name, "version": "1.0.0",
                               "channel": "stable", "published_at": "2026-12-01T00:00:00Z", "entry": entry})
        );
        let sha = sha_hex(text.as_bytes());
        let signature =
            sign_with_comment(text.as_bytes(), &format!("graphrt release plugin {name}@1.0.0 sha256={sha}"));
        pins.insert(name.to_owned(), serde_json::json!({"stable": "1.0.0", "beta": null,
                                                         "statements": {"1.0.0": sha}, "yanked": {}, "deprecated": null}));
        signed.insert(name.to_owned(), (text, signature));
    }
    let head = format!(
        "{}\n",
        serde_json::json!({"schema": "graphrt.head/1", "seq": 7, "generated_at": "2026-12-01T00:00:00Z",
                           "expires_at": "2099-01-01T00:00:00Z", "plugins": pins, "skills": {}})
    );
    let head_signature =
        sign_with_comment(head.as_bytes(), &format!("graphrt head seq=7 sha256={}", sha_hex(head.as_bytes())));

    let doc_vectors: Vec<Vec<Vec<f64>>> =
        FIELD_WEIGHTS.iter().map(|(field, _)| vectors.docs[*field].iter().map(|text| decode(text)).collect()).collect();
    let query_vectors: HashMap<String, Vec<f64>> = texts
        .queries
        .iter()
        .zip(&vectors.queries)
        .filter_map(|(query, vector)| {
            let case = cases.cases.iter().find(|case| case.id == query.id)?;
            Some((condense(&case.q), decode(vector)))
        })
        .collect();
    let names: Vec<String> = texts.docs.iter().map(|doc| doc.name.clone()).collect();

    let fixture = Fixture::new();
    fixture.downloader.serve_raw(
        &format!("{MARKET}/v1/head"),
        serde_json::to_vec(&serde_json::json!({"head": head, "signature": head_signature})).unwrap(),
    );
    fixture.downloader.respond_to_posts(move |url, body| {
        if url != SEARCH_URL {
            return None;
        }
        let request: serde_json::Value = serde_json::from_slice(body).ok()?;
        let query = query_vectors.get(request["q"].as_str()?)?;
        let k = usize::try_from(request["k"].as_u64()?).ok()?;
        let mut scored: Vec<(f64, &String)> = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let best = FIELD_WEIGHTS
                    .iter()
                    .enumerate()
                    .map(|(field, (_, weight))| weight * cosine(query, &doc_vectors[field][index]))
                    .fold(f64::MIN, f64::max);
                (best, name)
            })
            .collect();
        scored.sort_by(|left, right| right.0.total_cmp(&left.0));
        let items: Vec<serde_json::Value> = scored
            .into_iter()
            .take(k)
            .map(|(score, name)| {
                let (statement, signature) = &signed[name];
                serde_json::json!({"kind": "plugin", "name": name, "version": "1.0.0", "channel": "stable",
                                   "score": score, "reason": null, "statement": statement, "signature": signature})
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({"seq": 7, "mode": "semantic", "items": items})).ok()
    });
    let service = marketplace_service(&fixture);
    let catalog = crate::plugins::catalog::parse_catalog_v2(
        &serde_json::to_vec(&serde_json::json!({"schema": 2, "plugins": entries})).unwrap(),
    )
    .unwrap();
    World { catalog, cases: cases.cases, service, _fixture: fixture }
}

/// The plugins the prompt lists as not installed, in order.
fn listed(guide: &str) -> Vec<String> {
    guide
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Plugin `")?.split_once("` (not installed yet)"))
        .map(|(name, _)| name.to_owned())
        .collect()
}

fn marketplace_service(fixture: &Fixture) -> PluginService {
    super::marketplace::marketplace_service(fixture)
}

#[tokio::test]
async fn the_prompt_lists_the_plugins_the_evaluation_sentences_need() {
    let world = world();
    let (mut recall, mut hit, mut needing) = (0.0_f64, 0.0_f64, 0_u32);
    let mut misses = Vec::new();
    let mut sizes = Vec::new();
    for case in &world.cases {
        let outcome = world.service.search_plugins(&case.q, 8).await;
        assert_eq!(outcome.source, SearchSource::Service, "case {}: the service answered", case.id);
        let prompt = compose(&[], Some(&world.catalog), &case.q, &outcome, &[]);
        sizes.push((prompt.guide.len() + prompt.note.as_deref().map_or(0, str::len)) / 4);
        if case.expected.is_empty() {
            continue;
        }
        let shown = listed(&prompt.guide);
        let found = case.expected.iter().filter(|name| shown.contains(name)).count();
        needing += 1;
        let (case_recall, case_hit) = if case.any_of {
            let any = f64::from(u8::from(found > 0));
            (any, any)
        } else {
            (found as f64 / case.expected.len() as f64, f64::from(u8::from(found > 0)))
        };
        recall += case_recall;
        hit += case_hit;
        if case_recall < 1.0 {
            misses.push(format!("{} ({}): wanted {:?}, listed {shown:?}", case.id, case.q, case.expected));
        }
    }
    let (recall, hit) = (recall / f64::from(needing), hit / f64::from(needing));
    let largest = sizes.iter().max().copied().unwrap_or(0);
    let average = sizes.iter().sum::<usize>() / sizes.len();
    println!(
        "plugin search gate over {needing} sentences: recall@6 {recall:.2}, hit@6 {hit:.2}; the plugin part of the \
         prompt is about {average} tokens on average and {largest} at most (chars / 4)\n{}",
        misses.join("\n")
    );
    assert!(recall >= 0.85, "recall@6 {recall:.2} is under 0.85:\n{}", misses.join("\n"));
    assert!(hit >= 0.90, "hit@6 {hit:.2} is under 0.90:\n{}", misses.join("\n"));
}

#[tokio::test]
async fn the_request_never_carries_more_than_the_sentence_and_the_service_is_asked_once_each() {
    let world = world();
    let case = world.cases.iter().find(|case| case.id == 1).unwrap();

    let first = world.service.search_plugins(&case.q, 8).await;
    let again = world.service.search_plugins(&case.q, 8).await;

    assert_eq!(first.source, SearchSource::Service);
    assert_eq!(again.source, SearchSource::Cache);
    assert_eq!(
        first.hits.iter().map(|hit| hit.name.clone()).collect::<Vec<_>>(),
        again.hits.iter().map(|hit| hit.name.clone()).collect::<Vec<_>>()
    );
    assert!(first.hits.len() <= 8 && first.hits.iter().all(|hit| hit.entry.is_some()));
    let _ = SearchOutcome { hits: Vec::new(), source: SearchSource::Local };
}

/// Prints the size of the plugin part of the prompt for the real catalog
/// (`GRAPHRT_REAL_CATALOG`: a v1-shaped catalog of the 159 plugins with their full steps), with the
/// plugins the saved vectors rank. Run: `cargo test measure_the_plugin_part -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "measurement: needs GRAPHRT_REAL_CATALOG"]
async fn measure_the_plugin_part_of_the_prompt() {
    let path = std::env::var("GRAPHRT_REAL_CATALOG").expect("GRAPHRT_REAL_CATALOG");
    let catalog = crate::plugins::catalog::parse_catalog(&std::fs::read(path).unwrap()).unwrap();
    let world = world();
    let (mut total, mut largest, mut count) = (0_usize, 0_usize, 0_usize);
    let (mut guide_total, mut note_total) = (0_usize, 0_usize);
    for case in &world.cases {
        let outcome = world.service.search_plugins(&case.q, 8).await;
        let prompt = compose(&[], Some(&catalog), &case.q, &outcome, &[]);
        let guide = prompt.guide.len() / 4;
        let note = prompt.note.as_deref().map_or(0, str::len) / 4;
        guide_total += guide;
        note_total += note;
        total += guide + note;
        largest = largest.max(guide + note);
        count += 1;
    }
    println!(
        "AFTER over {count} sentences: average {} tokens (section {} + note {}), largest {largest}",
        total / count,
        guide_total / count,
        note_total / count
    );
}
