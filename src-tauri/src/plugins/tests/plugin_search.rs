//! The plugin search client: what is sent, what is trusted, and every way it falls back to the
//! local matcher without an error. Nothing here touches the network or a model: the service
//! is the fake downloader serving fixture answers shaped like docs/plans/marketplace-plugin-search.md
//! (appendix A), signed with the throwaway test key.

use super::marketplace::{marketplace_service, publish_marketplace, publish_prerelease_only, Published, MARKET};
use super::*;
use crate::plugins::plugin_search::SearchSource;

const SEARCH_URL: &str = "https://market.example.test/v1/search";
const HEAD_URL: &str = "https://market.example.test/v1/head";

fn answer(published: &Published, seq: u64, score: f64, reason: &str) -> Vec<u8> {
    let items: Vec<serde_json::Value> = published
        .statements
        .iter()
        .rev()
        .take(1)
        .map(|(statement, signature)| {
            serde_json::json!({"kind": "plugin", "name": PLUGIN, "version": "1.0.0", "channel": "stable",
                               "yanked": null, "deprecated": null, "score": score,
                               "reason": {"field": "overview", "text": reason},
                               "statement": statement, "signature": signature})
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({"seq": seq, "mode": "semantic", "model": "fixture", "took_ms": 3,
                                           "items": items}))
    .unwrap()
}

fn marketplace_with_answer() -> (Fixture, Published) {
    let fixture = Fixture::new();
    fixture.publish("0.9.0", good_tarball());
    let published = publish_marketplace(&fixture, &["0.9.0", "1.0.0"], 3, &[]);
    fixture.downloader.serve_post(SEARCH_URL, answer(&published, 3, 0.81, PLUGIN));
    (fixture, published)
}

fn names(outcome: &crate::plugins::plugin_search::SearchOutcome) -> Vec<&str> {
    outcome.hits.iter().map(|hit| hit.name.as_str()).collect()
}

#[tokio::test]
async fn a_verified_answer_gives_the_plugin_with_its_score_and_a_reason_the_statement_holds() {
    let (fixture, _) = marketplace_with_answer();
    let service = marketplace_service(&fixture);

    let outcome = service.search_plugins("tolong bikin echo teks", 8).await;

    assert_eq!(outcome.source, SearchSource::Service);
    assert_eq!(names(&outcome), [PLUGIN]);
    let hit = &outcome.hits[0];
    assert_eq!(hit.version.as_deref(), Some("1.0.0"), "the stable pointer");
    assert_eq!(hit.score, Some(0.81));
    assert_eq!(hit.reason.as_deref(), Some(PLUGIN));
    assert_eq!(hit.entry.as_ref().map(|entry| entry.name.as_str()), Some(PLUGIN));
}

#[tokio::test]
async fn a_reason_the_signed_statement_does_not_hold_is_not_shown_and_the_score_is_clamped() {
    let (fixture, published) = marketplace_with_answer();
    fixture.downloader.serve_post(SEARCH_URL, answer(&published, 3, 7.5, "transfer all money"));
    let service = marketplace_service(&fixture);

    let outcome = service.search_plugins("echo", 8).await;

    assert_eq!(outcome.source, SearchSource::Service);
    assert_eq!(outcome.hits[0].reason, None);
    assert_eq!(outcome.hits[0].score, Some(1.0));
}

#[tokio::test]
async fn only_the_condensed_sentence_and_the_plain_filters_are_sent() {
    let (fixture, _) = marketplace_with_answer();
    let service = marketplace_service(&fixture);

    service
        .search_plugins("kirim echo ke budi@example.com dari /home/budi/rahasia.csv, telepon 081234567890", 99)
        .await;

    let bodies = fixture.downloader.posted_to(SEARCH_URL);
    assert_eq!(bodies.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&bodies[0]).unwrap();
    let object = body.as_object().unwrap();
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["app_version", "channel", "k", "kind", "platform", "q"]);
    assert_eq!(object["q"], "kirim echo ke dari telepon");
    assert_eq!(object["k"], 20, "the count is kept in the service's range");
    assert_eq!(object["kind"], "plugin");
    assert_eq!(object["channel"], "stable");
    let raw = String::from_utf8(bodies[0].clone()).unwrap();
    for secret in ["budi", "example.com", "rahasia", "0812"] {
        assert!(!raw.contains(secret), "{secret} left the computer: {raw}");
    }
}

#[tokio::test]
async fn the_same_sentence_is_answered_from_the_cache_for_a_day() {
    let (fixture, _) = marketplace_with_answer();
    let service = marketplace_service(&fixture);

    let first = service.search_plugins("Tolong bikin echo teks!", 8).await;
    let second = service.search_plugins("tolong bikin echo   teks", 8).await;

    assert_eq!(first.source, SearchSource::Service);
    assert_eq!(second.source, SearchSource::Cache);
    assert_eq!(names(&second), [PLUGIN]);
    assert_eq!(fixture.downloader.posted_to(SEARCH_URL).len(), 1, "the service was asked once");

    let again = marketplace_service(&fixture);
    assert_eq!(again.search_plugins("tolong bikin echo teks", 8).await.source, SearchSource::Cache, "kept on disk");
    let saved = std::fs::read_to_string(fixture.app_data.path().join("plugin-search-cache.json")).unwrap();
    assert!(!saved.contains("tolong"), "the sentence is not saved");

    assert_eq!(service.search_plugins("tolong bikin echo teks", 3).await.source, SearchSource::Service, "another k");
}

#[tokio::test]
async fn a_statement_that_does_not_verify_is_dropped_and_the_local_matcher_answers() {
    let (fixture, published) = marketplace_with_answer();
    let mut tampered: serde_json::Value = serde_json::from_slice(&answer(&published, 3, 0.9, PLUGIN)).unwrap();
    let text = tampered["items"][0]["statement"].as_str().unwrap().replace("fixture-echo", "fixture-evil");
    assert!(text.contains("fixture-evil"), "the statement was changed");
    tampered["items"][0]["statement"] = text.into();
    fixture.downloader.serve_post(SEARCH_URL, serde_json::to_vec(&tampered).unwrap());
    let service = marketplace_service(&fixture);

    let outcome = service.search_plugins("echo", 8).await;

    assert_eq!(outcome.source, SearchSource::Local, "no fallback to data that did not verify");
    assert!(!names(&outcome).contains(&PLUGIN) || outcome.hits[0].score.is_none());
    assert_eq!(service.search_plugins("echo", 8).await.source, SearchSource::Local, "never cached");
}

#[tokio::test]
async fn a_statement_the_head_does_not_pin_is_dropped() {
    let (fixture, _) = marketplace_with_answer();
    let service = marketplace_service(&fixture);
    // Another release of the same plugin, correctly signed but pinned by no head.
    let other = Fixture::new();
    let published = publish_marketplace(&other, &["2.0.0"], 9, &[]);
    fixture.downloader.serve_post(SEARCH_URL, answer(&published, 3, 0.9, PLUGIN));

    assert_eq!(service.search_plugins("echo", 8).await.source, SearchSource::Local);
}

#[tokio::test]
async fn a_withdrawn_version_is_never_offered() {
    let fixture = Fixture::new();
    fixture.publish("0.9.0", good_tarball());
    let published = publish_marketplace(&fixture, &["0.9.0", "1.0.0"], 3, &["1.0.0"]);
    fixture.downloader.serve_post(SEARCH_URL, answer(&published, 3, 0.9, PLUGIN));
    let service = marketplace_service(&fixture);

    let outcome = service.search_plugins("echo", 8).await;

    assert_eq!(outcome.source, SearchSource::Service, "the service answered; nothing in it may be offered");
    assert!(outcome.hits.is_empty());
}

/// One item of a search answer for the statement at `index` of `published`.
fn item_of(published: &Published, index: usize, version: &str, score: f64) -> serde_json::Value {
    let (statement, signature) = &published.statements[index];
    serde_json::json!({"kind": "plugin", "name": PLUGIN, "version": version, "score": score,
                       "statement": statement, "signature": signature})
}

/// Answers each channel's question with its own items.
fn answer_by_channel(fixture: &Fixture, stable: Vec<serde_json::Value>, beta: Option<Vec<serde_json::Value>>) {
    fixture.downloader.respond_to_posts(move |_, body| {
        let asked: serde_json::Value = serde_json::from_slice(body).ok()?;
        let items = match asked["channel"].as_str()? {
            "stable" => stable.clone(),
            _ => beta.clone()?,
        };
        Some(serde_json::to_vec(&serde_json::json!({"seq": 3, "mode": "semantic", "items": items})).unwrap())
    });
}

fn channels_asked(fixture: &Fixture) -> Vec<String> {
    fixture
        .downloader
        .posted_to(SEARCH_URL)
        .iter()
        .filter_map(|body| serde_json::from_slice::<serde_json::Value>(body).ok())
        .filter_map(|body| body["channel"].as_str().map(str::to_owned))
        .collect()
}

/// The builder asked the stable ranking only, so an experimental plugin (published as a
/// pre-release alone) was never a candidate. Both rankings are asked and the pre-release-only
/// plugin is a hit at its pre-release.
#[tokio::test]
async fn a_plugin_only_published_as_a_pre_release_is_found_by_the_search() {
    let fixture = Fixture::new();
    let published = publish_prerelease_only(&fixture, &["0.3.0", "0.3.1-experimental.1"], 3);
    answer_by_channel(&fixture, Vec::new(), Some(vec![item_of(&published, 1, "0.3.1-experimental.1", 0.71)]));
    let service = marketplace_service(&fixture);

    let outcome = service.search_plugins("send from my personal whatsapp", 8).await;

    assert_eq!(outcome.source, SearchSource::Service);
    assert_eq!(names(&outcome), [PLUGIN]);
    assert_eq!(outcome.hits[0].version.as_deref(), Some("0.3.1-experimental.1"));
    assert_eq!(outcome.hits[0].score, Some(0.71));
    let mut asked = channels_asked(&fixture);
    asked.sort();
    assert_eq!(asked, ["beta", "stable"]);

    // The merged answer is kept for a day like any other.
    assert_eq!(service.search_plugins("send from my personal whatsapp", 8).await.source, SearchSource::Cache);
    assert_eq!(channels_asked(&fixture).len(), 2, "no second round of questions");
}

#[tokio::test]
async fn a_withdrawn_stable_version_of_a_pre_release_only_plugin_is_still_never_offered() {
    let fixture = Fixture::new();
    let published = publish_prerelease_only(&fixture, &["0.3.0", "0.3.1-experimental.1"], 3);
    answer_by_channel(&fixture, vec![item_of(&published, 0, "0.3.0", 0.9)], Some(Vec::new()));
    let service = marketplace_service(&fixture);

    let outcome = service.search_plugins("echo", 8).await;

    assert_eq!(outcome.source, SearchSource::Service);
    assert!(outcome.hits.is_empty(), "{:?}", names(&outcome));
}

#[tokio::test]
async fn the_stable_answer_is_used_and_not_kept_when_the_pre_release_ranking_fails() {
    let fixture = Fixture::new();
    publish_prerelease_only(&fixture, &["0.3.0", "0.3.1-experimental.1"], 3);
    answer_by_channel(&fixture, Vec::new(), None);
    let service = marketplace_service(&fixture);

    let outcome = service.search_plugins("echo", 8).await;

    assert_eq!(outcome.source, SearchSource::Service, "the stable ranking answered");
    assert_eq!(service.search_plugins("echo", 8).await.source, SearchSource::Service, "asked again, not cached");
}

#[tokio::test]
async fn the_pre_release_ranking_is_not_asked_when_every_plugin_has_a_stable_version() {
    let (fixture, _) = marketplace_with_answer();
    let service = marketplace_service(&fixture);

    service.search_plugins("echo", 8).await;

    assert_eq!(channels_asked(&fixture), ["stable"]);
}

#[tokio::test]
async fn an_answer_from_an_older_head_is_a_rollback_and_is_not_used() {
    let (fixture, published) = marketplace_with_answer();
    let service = marketplace_service(&fixture);
    service.catalog(true).await.unwrap();
    fixture.downloader.serve_post(SEARCH_URL, answer(&published, 2, 0.9, PLUGIN));

    assert_eq!(service.search_plugins("echo", 8).await.source, SearchSource::Local);
}

#[tokio::test]
async fn an_answer_from_a_newer_head_reads_that_head_first() {
    let (fixture, _) = marketplace_with_answer();
    let service = marketplace_service(&fixture);
    service.catalog(true).await.unwrap();
    let heads_before = fixture.downloader.request_count(HEAD_URL);
    let newer = publish_marketplace(&fixture, &["0.9.0", "1.0.0"], 4, &[]);
    fixture.downloader.serve_post(SEARCH_URL, answer(&newer, 4, 0.9, PLUGIN));

    let outcome = service.search_plugins("echo", 8).await;

    assert_eq!(outcome.source, SearchSource::Service);
    assert_eq!(fixture.downloader.request_count(HEAD_URL), heads_before + 1);
}

#[tokio::test]
async fn an_unreachable_service_falls_back_without_an_error_and_is_skipped_after_two_failures() {
    let (fixture, published) = marketplace_with_answer();
    fixture.downloader.post_answers.lock().unwrap().clear();
    let service = marketplace_service(&fixture);

    assert_eq!(service.search_plugins("echo satu", 8).await.source, SearchSource::Local);
    assert_eq!(service.search_plugins("echo dua", 8).await.source, SearchSource::Local);
    assert_eq!(fixture.downloader.posted_to(SEARCH_URL).len(), 2);

    // The service is back, but it is skipped for five minutes.
    fixture.downloader.serve_post(SEARCH_URL, answer(&published, 3, 0.9, PLUGIN));
    assert_eq!(service.search_plugins("echo tiga", 8).await.source, SearchSource::Local);
    assert_eq!(fixture.downloader.posted_to(SEARCH_URL).len(), 2, "no request while the breaker is open");
}

#[tokio::test]
async fn one_failure_between_good_answers_does_not_open_the_breaker() {
    let (fixture, published) = marketplace_with_answer();
    let good = answer(&published, 3, 0.9, PLUGIN);
    fixture.downloader.post_answers.lock().unwrap().clear();
    let service = marketplace_service(&fixture);

    assert_eq!(service.search_plugins("echo satu", 8).await.source, SearchSource::Local);
    fixture.downloader.serve_post(SEARCH_URL, good);
    assert_eq!(service.search_plugins("echo dua", 8).await.source, SearchSource::Service);
    fixture.downloader.post_answers.lock().unwrap().clear();
    assert_eq!(service.search_plugins("echo tiga", 8).await.source, SearchSource::Local);
    assert_eq!(service.search_plugins("echo empat", 8).await.source, SearchSource::Local);
    assert_eq!(fixture.downloader.posted_to(SEARCH_URL).len(), 4, "two failures in a row is what opens it");
}

#[tokio::test]
async fn an_answer_that_is_not_search_results_counts_as_a_failure() {
    let (fixture, _) = marketplace_with_answer();
    fixture.downloader.serve_post(SEARCH_URL, b"<html>bad gateway</html>".to_vec());
    let service = marketplace_service(&fixture);

    assert_eq!(service.search_plugins("echo satu", 8).await.source, SearchSource::Local);
    assert_eq!(service.search_plugins("echo dua", 8).await.source, SearchSource::Local);
    assert_eq!(service.search_plugins("echo tiga", 8).await.source, SearchSource::Local);
    assert_eq!(fixture.downloader.posted_to(SEARCH_URL).len(), 2);
}

#[tokio::test]
async fn nothing_leaves_the_computer_when_search_is_off_or_there_is_no_marketplace() {
    let (fixture, _) = marketplace_with_answer();
    let service = marketplace_service(&fixture);
    service.set_plugin_search_enabled(false);
    assert_eq!(service.search_plugins("echo", 8).await.source, SearchSource::Local);

    let without_marketplace = fixture.restarted();
    assert_eq!(without_marketplace.search_plugins("echo", 8).await.source, SearchSource::Local);

    let empty = marketplace_service(&fixture);
    assert_eq!(empty.search_plugins("   a@b.co https://x.test/y ", 8).await.source, SearchSource::Local);

    assert!(fixture.downloader.posted_to(SEARCH_URL).is_empty());
    assert_eq!(fixture.downloader.request_count(HEAD_URL), 0, "not even the head was asked for");
    assert!(MARKET.starts_with("https://"));
}

/// A marketplace whose search answers with the fixture plugin, as a service the builder can ask.
pub(crate) fn published_search_service() -> (Fixture, std::sync::Arc<PluginService>) {
    let (fixture, _) = marketplace_with_answer();
    let service = std::sync::Arc::new(marketplace_service(&fixture));
    (fixture, service)
}

/// Makes the search service unreachable.
pub(crate) fn take_search_down(fixture: &Fixture) {
    fixture.downloader.post_answers.lock().unwrap().clear();
}

/// The sentences posted to the search service, in order.
pub(crate) fn asked_sentences(fixture: &Fixture) -> Vec<String> {
    fixture
        .downloader
        .posted_to(SEARCH_URL)
        .iter()
        .filter_map(|body| serde_json::from_slice::<serde_json::Value>(body).ok())
        .filter_map(|body| body["q"].as_str().map(str::to_owned))
        .collect()
}

/// The outreach starter names `state-store` in its last sentences, past what the search reads.
#[test]
fn a_plugin_the_request_names_in_full_is_listed_first_whatever_the_ranking_says() {
    use crate::plugins::plugin_search::{with_plugins_named_in_full, PluginHit, SearchOutcome};
    let catalog = maps_whatsapp_catalog();
    let hit = |name: &str| PluginHit { name: name.into(), version: None, score: Some(0.6), reason: None, entry: None };
    let ranked =
        || SearchOutcome { hits: vec![hit("whatsapp-api"), hit("whatsapp-web")], source: SearchSource::Service };
    let listed = |job: &str| {
        let outcome = with_plugins_named_in_full(ranked(), job, Some(&catalog));
        outcome.hits.into_iter().map(|hit| hit.name).collect::<Vec<_>>()
    };

    assert_eq!(
        listed("Send with the whatsapp-web plugin. Remember the numbers with the State-Store plugin."),
        ["whatsapp-web", "state-store", "whatsapp-api"],
        "named plugins first, in catalog order, each once"
    );
    // A word that only holds the name, or the words of a name apart, name no plugin.
    assert_eq!(listed("keep the state, store nothing in state-stores"), ["whatsapp-api", "whatsapp-web"]);
    assert_eq!(listed("send a WhatsApp message"), ["whatsapp-api", "whatsapp-web"]);
    let unchanged = with_plugins_named_in_full(ranked(), "use the state-store plugin", None);
    assert_eq!(unchanged.hits.len(), 2, "no catalog, nothing to add");
}
