//! A step written by hand for something a plugin of the catalog does goes back to the model, with the plugin named.
//!
//! Asked to "watch the dollar rate every day and email me when it is above 16,500", the builder wrote an
//! `http-request` to a free rates API, although the `currency-rates` plugin was in the list it was given. A plugin
//! step is connected once in the agent's Needs, has fields that are checked before the run and is kept working by
//! its author; an address written by hand is none of those.
//!
//! Which plugin a step stands in for is found by retrieval, not by a table of words kept here: the words of the
//! step (its title and the service its address names) are matched by the local word matcher on this computer
//! ([`crate::plugins::plugin_prompt::fitting`] with [`PluginQuery::Local`]), and a plugin counts only when both the
//! job's answer and the step's hold it. The job's answer says the plugin belongs to this job (the model was shown
//! it), the step's answer says it is what this step does. The step's words are never sent to the marketplace
//! search: the model wrote the title, and the address can name a host inside a company.
//!
//! The check is new and can be wrong (a plugin that lacks the one operation the step needs), so it is waivable and
//! soft ([`super::waivers::HANDMADE`]): sent back once, then given up with a sentence to the person.

use serde_json::Value as Json;

use crate::plugins::plugin_prompt::{fitting, PluginPrompt, PluginQuery};

/// How many plugins of a step's answer count as "what this step does".
const STEP_HITS: usize = 3;
/// A score of the search below this is not a match (a hit of the local matcher carries no score and counts).
const MIN_SCORE: f64 = 0.3;
/// Most step kinds of the plugin named in the message.
const LISTED_KINDS: usize = 6;
/// Labels of a host that name no service.
const PLAIN_LABELS: &[&str] = &["www", "api", "apis", "app", "v1", "v2", "rest", "data", "open", "public"];

/// The host of a literal `https://` address; `None` for an address read from a value (`{{#env.URL#}}`).
fn literal_host(url: &str) -> Option<&str> {
    let rest = url.trim().strip_prefix("https://").or_else(|| url.trim().strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#', ':']).next()?;
    (!host.is_empty() && !host.contains('{') && host.contains('.')).then_some(host)
}

/// The words of a host that name its service: `api.frankfurter.app` gives `frankfurter`.
fn service_words(host: &str) -> Vec<&str> {
    let labels: Vec<&str> = host.split('.').collect();
    // The last label is the top-level domain.
    labels[..labels.len().saturating_sub(1)].iter().copied().filter(|label| !PLAIN_LABELS.contains(label)).collect()
}

struct HandStep {
    id: String,
    title: String,
    host: String,
    url: String,
}

fn http_steps(flow_yaml: &str) -> Vec<HandStep> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    document
        .pointer("/graph/nodes")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("http-request"))
        .filter_map(|node| {
            let url = node.get("url").and_then(Json::as_str)?;
            let host = literal_host(url)?;
            let id = node.get("id").and_then(Json::as_str)?;
            Some(HandStep {
                id: id.to_owned(),
                title: node.get("title").and_then(Json::as_str).unwrap_or(id).to_owned(),
                host: host.to_owned(),
                url: url.to_owned(),
            })
        })
        .collect()
}

/// The problem to send back when an `http-request` of `flow_yaml` calls by hand a service that a plugin found for
/// `job` covers; `None` otherwise. A step the document had before this change (`unchanged`, same id and address)
/// is the person's and is left alone, and so is an address the person wrote in the job themselves.
pub(super) async fn problem(
    flow_yaml: &str,
    job: &str,
    unchanged: Option<&str>,
    shown: Option<&PluginPrompt>,
) -> Option<String> {
    let shown = shown?;
    let kept = unchanged.map(http_steps).unwrap_or_default();
    let lowered_job = job.to_lowercase();
    let steps: Vec<HandStep> = http_steps(flow_yaml)
        .into_iter()
        .filter(|step| !kept.iter().any(|old| old.id == step.id && old.url == step.url))
        .filter(|step| !service_words(&step.host).iter().any(|word| lowered_job.contains(&word.to_lowercase())))
        .collect();
    if steps.is_empty() {
        return None;
    }
    let used = super::prompt::plugin_names_in(flow_yaml);
    // Only a plugin the prompt listed counts: the message says the model was shown it, and a plugin of a catalog the
    // builder never saw for this job is not one it could have used.
    let shown_for_the_job = |name: &str| shown.found.iter().any(|found| found == name);
    let mut problems = Vec::new();
    for step in &steps {
        let words = format!("{} {}", step.title, service_words(&step.host).join(" "));
        let for_the_step = fitting(PluginQuery::Local, &words, STEP_HITS).await;
        let covering = for_the_step
            .hits
            .iter()
            .filter(|hit| hit.score.is_none_or(|score| score >= MIN_SCORE))
            .filter(|hit| !used.contains(&hit.name))
            .filter(|hit| shown_for_the_job(&hit.name))
            .find_map(|hit| hit.entry.as_ref().filter(|entry| !entry.nodes.is_empty()));
        let Some(plugin) = covering else { continue };
        let kinds: Vec<String> =
            plugin.nodes.iter().take(LISTED_KINDS).map(|node| format!("`{}`", node.kind)).collect();
        problems.push(format!(
            "step `{}` ({}) calls {} with an `http-request` that is written by hand, and the listed plugin `{}` does \
             this ({}). Use a step of that plugin instead, so the person connects it once in the agent's Needs and \
             no address is written by hand. Keep the `http-request` only when no step of that plugin does what this \
             step does, and say so in your opening sentences",
            step.id,
            step.title,
            step.host,
            plugin.name,
            kinds.join(", ")
        ));
    }
    (!problems.is_empty()).then(|| problems.join(". Also: "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE_JOB: &str = "Pantau harga kurs USD ke IDR setiap hari jam 9 dan kirim email ke saya kalau kursnya di \
                            atas 16.500.";

    fn flow(step: &str) -> String {
        format!(
            "version: \"1\"\nname: kurs\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables: []\n\
             {step}\n    - id: end\n      type: end\n      outputs: []\n  edges:\n    - {{ source: start, target: \
             rate }}\n    - {{ source: rate, target: end }}\n"
        )
    }

    const BY_HAND: &str =
        "    - id: rate\n      type: http-request\n      title: Get the USD to IDR exchange rate\n      \
                           method: get\n      url: \"https://api.frankfurter.app/latest?from=USD&to=IDR\"";
    const BY_PLUGIN: &str =
        "    - id: rate\n      type: currency-rates.get_latest_rates\n      title: Get the exchange rate\n      \
                             base: USD\n      quotes: [IDR]";

    /// What the marketplace search lists for the rate job (its answer for the Indonesian sentence, best first).
    const LISTED: &[&str] = &["email", "currency-rates"];

    /// [`problem`] against the catalog of the tests, with a prompt that listed `listed` (one test at a time holds the
    /// catalog). The step itself is asked of the local word matcher, as without the search.
    async fn checked_listing(flow_yaml: &str, job: &str, unchanged: Option<&str>, listed: &[&str]) -> Option<String> {
        let _guard = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::rates_catalog())));
        let shown = crate::plugins::plugin_prompt::for_builder(
            crate::plugins::plugin_prompt::PluginQuery::Typed(job),
            job,
            &[],
        )
        .await;
        let shown = PluginPrompt { found: listed.iter().map(|name| (*name).to_owned()).collect(), ..shown };
        let found = problem(flow_yaml, job, unchanged, Some(&shown)).await;
        crate::plugins::active::publish_catalog(None);
        found
    }

    async fn checked(flow_yaml: &str, job: &str, unchanged: Option<&str>) -> Option<String> {
        checked_listing(flow_yaml, job, unchanged, LISTED).await
    }

    #[tokio::test]
    async fn a_plugin_the_prompt_did_not_list_is_never_named() {
        assert_eq!(checked_listing(&flow(BY_HAND), RATE_JOB, None, &["email"]).await, None);
    }

    #[test]
    fn the_service_of_an_address_is_read_from_its_host() {
        assert_eq!(literal_host("https://api.frankfurter.app/latest?from=USD"), Some("api.frankfurter.app"));
        assert_eq!(literal_host("{{#env.RATES_URL#}}/latest"), None);
        assert_eq!(literal_host("https://{{#env.HOST#}}/latest"), None);
        assert_eq!(service_words("api.frankfurter.app"), ["frankfurter"]);
        assert_eq!(service_words("maps.googleapis.com"), ["maps", "googleapis"]);
    }

    #[tokio::test]
    async fn a_rate_fetched_by_hand_is_sent_back_with_the_plugin_that_does_it() {
        let found = checked(&flow(BY_HAND), RATE_JOB, None).await.expect("a problem");
        assert!(found.contains("step `rate` (Get the USD to IDR exchange rate) calls api.frankfurter.app"), "{found}");
        assert!(
            found.contains("the listed plugin `currency-rates` does this (`currency-rates.get_latest_rates`"),
            "{found}"
        );
        assert_eq!(super::super::waivers::waivable_in(&found, &[]), [super::super::waivers::HANDMADE]);
    }

    #[tokio::test]
    async fn the_plugin_step_an_address_the_person_gave_and_a_step_of_before_are_left_alone() {
        let by_plugin = checked(&flow(BY_PLUGIN), RATE_JOB, None).await;
        let named_by_the_person =
            checked(&flow(BY_HAND), "Ambil kurs USD ke IDR dari Frankfurter tiap pagi", None).await;
        let kept = checked(&flow(BY_HAND), RATE_JOB, Some(&flow(BY_HAND))).await;
        assert_eq!((by_plugin, named_by_the_person, kept), (None, None, None));
    }

    #[tokio::test]
    async fn an_address_no_plugin_of_the_job_covers_is_left_alone() {
        let other = BY_HAND
            .replace("api.frankfurter.app/latest?from=USD&to=IDR", "intranet.acme.test/orders")
            .replace("Get the USD to IDR exchange rate", "Read the orders of the warehouse");
        assert_eq!(checked(&flow(&other), RATE_JOB, None).await, None);
        // A draft whose prompt came from no search (a plan): nothing says what the builder was shown.
        assert_eq!(problem(&flow(BY_HAND), RATE_JOB, None, None).await, None);
    }
}
