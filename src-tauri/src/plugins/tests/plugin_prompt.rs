//! What the builder's prompts say about plugins: the candidates from the search (or the local
//! matcher), the installed plugins that always stay, and a size that does not grow with the catalog.

use super::*;
use crate::plugins::models::CatalogIndex;
use crate::plugins::plugin_prompt::compose;
use crate::plugins::plugin_search::{PluginHit, SearchOutcome, SearchSource};

fn hit(name: &str) -> PluginHit {
    PluginHit { name: name.to_owned(), version: None, score: Some(0.5), reason: None, entry: None }
}

fn outcome(names: &[&str], source: SearchSource) -> SearchOutcome {
    SearchOutcome { hits: names.iter().map(|name| hit(name)).collect(), source }
}

fn mail_catalog() -> CatalogIndex {
    super::not_installed_catalog()
}

#[test]
fn service_hits_are_candidates_the_model_may_ignore() {
    let hits = outcome(&["fixture-mail"], SearchSource::Service);

    let prompt = compose(&[], Some(&mail_catalog()), "send an offer by mail", &hits, &[]);
    let note = prompt.note.expect("a note");

    assert!(note.contains("may fit this job"), "{note}");
    assert!(note.contains("use one only where it really fits"), "{note}");
    assert!(note.contains("If none of them fits, use none"), "{note}");
    assert!(note.contains("`fixture-mail`") && note.contains("not installed yet"), "{note}");
    // The rules of the earlier matcher stay.
    assert!(note.contains("Never write a host, IP number or URL the person did not give you"), "{note}");
    assert!(note.contains("ask which under Questions"), "{note}");
    assert!(note.contains("in place of an `http-request`"), "{note}");
    assert!(note.contains("the app asks the person to install it"), "{note}");
    assert!(prompt.guide.contains("Plugin `fixture-mail` (not installed yet)"), "{}", prompt.guide);
    assert!(prompt.guide.contains("The plugins listed are candidates"), "{}", prompt.guide);
}

#[test]
fn a_match_by_words_says_so() {
    let hits = outcome(&["fixture-mail"], SearchSource::Local);

    let note = compose(&[], Some(&mail_catalog()), "send an offer by mail", &hits, &[]).note.unwrap();

    assert!(note.contains("matched by words only"), "{note}");
    assert!(!note.contains("from the Graphrt marketplace"), "{note}");
}

#[test]
fn a_job_with_no_hits_and_nothing_installed_adds_nothing() {
    let none = outcome(&[], SearchSource::Service);

    let prompt = compose(&[], Some(&mail_catalog()), "write a polite reply to a complaint", &none, &[]);

    assert_eq!(prompt.guide, "");
    assert_eq!(prompt.note, None);
}

#[test]
fn a_hit_the_catalog_does_not_know_or_that_needs_a_newer_graphrt_is_left_out() {
    let mut catalog = mail_catalog();
    let hits = outcome(&["no-such-plugin", "fixture-mail"], SearchSource::Service);
    catalog.plugins.iter_mut().find(|entry| entry.name == "fixture-mail").unwrap().min_graphrt_version =
        Some("99.0.0".into());

    let prompt = compose(&[], Some(&catalog), "mail", &hits, &[]);

    assert_eq!(prompt.guide, "");
    assert_eq!(prompt.note, None);
}

#[tokio::test]
async fn installed_plugins_stay_when_the_search_ranked_them_the_document_uses_them_or_words_match() {
    let fixture = installed_fixture().await;
    let snapshot = fixture.service.snapshot();
    let plugins = &snapshot.plugins;
    let nothing = outcome(&[], SearchSource::Service);

    let unrelated = compose(plugins, None, "write a polite reply to a complaint", &nothing, &[]);
    assert!(!unrelated.guide.contains("fixture-echo"), "an installed plugin that fits nothing is not listed");

    let ranked = compose(plugins, None, "anything", &outcome(&[PLUGIN], SearchSource::Service), &[]);
    assert!(ranked.guide.contains("fixture-echo.echo"), "{}", ranked.guide);
    assert!(ranked.note.unwrap().contains("`fixture-echo`"));

    let used = compose(plugins, None, "change the greeting", &nothing, &[PLUGIN.to_owned()]);
    assert!(
        used.guide.contains("fixture-echo.echo") && used.guide.contains("fixture-echo.send_text"),
        "{}",
        used.guide
    );
    assert_eq!(used.note, None, "a plugin only the document uses is not suggested");

    let by_words = compose(plugins, None, "fixture echo something", &nothing, &[]);
    assert!(by_words.guide.contains("fixture-echo.echo"), "{}", by_words.guide);
    assert!(by_words.note.unwrap().contains("installed"));
}

#[test]
fn the_plugin_part_does_not_grow_with_the_catalog() {
    let names: Vec<String> = (0..8).map(|index| format!("service{index}-api")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let hits = outcome(&refs, SearchSource::Service);
    let small = super::large_catalog(20, 13);
    let large = super::large_catalog(1_500, 13);

    let in_small = compose(&[], Some(&small), "list the items", &hits, &[]);
    let in_large = compose(&[], Some(&large), "list the items", &hits, &[]);

    assert_eq!(in_small.guide, in_large.guide, "a bigger catalog changes nothing");
    assert_eq!(in_small.guide.matches("(not installed yet)").count(), 6, "at most six plugins");
    assert!(in_small.guide.matches("\n  - `service0-api.").count() <= 8, "at most eight steps of a plugin");
    assert!(in_small.guide.contains("and 5 more steps of this plugin"), "{}", in_small.guide);
    assert!(in_large.guide.len() / 4 < 4_000, "about {} tokens", in_large.guide.len() / 4);
}
