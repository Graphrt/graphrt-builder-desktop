//! The plugin part of the builder's prompts, from one search: the section of the system prompt
//! ([`prompt_guide::plugin_guide`]) and the note placed in the request ([`prompt_guide::plugin_note`]).
//!
//! The builder asks once per build or change ([`for_builder`]); the marketplace search answers,
//! and when it cannot (offline, slow, switched off) the local word matcher does, with no error
//! to the person. Installed plugins that the answer left out still come in when the document
//! being changed uses them or the local matcher picks them.

use super::active;
use super::host::PluginState;
use super::models::CatalogIndex;
use super::plugin_search::{local_hits, with_plugins_named_in_full, SearchOutcome, SearchSource};
use super::prompt_guide::{plugin_guide, plugin_note, with_data_check_plugin, MAX_LISTED_PLUGINS};

/// How many plugins the search is asked for; the prompt lists fewer.
const SEARCH_K: usize = MAX_LISTED_PLUGINS + 2;

/// What the prompts say about plugins for one job.
#[derive(Debug, Clone, Default)]
pub(crate) struct PluginPrompt {
    /// The system prompt section; empty when no plugin is listed.
    pub guide: String,
    /// The note for the request, when some plugin may fit.
    pub note: Option<String>,
    /// The names of the plugins the search found for the job, best first: what the builder was shown.
    pub found: Vec<String>,
    /// Whether the local word matcher answered, not the marketplace search.
    pub by_words: bool,
}

/// The prompts for `outcome` (the search's or the local matcher's hits) over the given installed
/// plugins and catalog. `job` orders the steps, `used` are the installed plugins the document
/// being changed already uses.
pub(crate) fn compose(
    plugins: &[PluginState],
    catalog: Option<&CatalogIndex>,
    job: &str,
    outcome: &SearchOutcome,
    used: &[String],
) -> PluginPrompt {
    PluginPrompt {
        guide: plugin_guide(plugins, catalog, job, outcome, used),
        note: plugin_note(plugins, catalog, job, outcome),
        found: outcome.hits.iter().map(|hit| hit.name.clone()).collect(),
        by_words: outcome.source == SearchSource::Local,
    }
}

/// The prompts for a build or a change. `search_text` is what is asked of the marketplace (the
/// request, never file names; for a change, the change first), `job` is the whole job the local
/// matcher reads, and `used` are the plugins of the document being changed.
pub(crate) async fn for_builder(search_text: &str, job: &str, used: &[String]) -> PluginPrompt {
    let installed = active::current();
    let plugins = installed.as_ref().map(|snapshot| snapshot.plugins.as_slice()).unwrap_or_default();
    let catalog = active::current_catalog();
    let outcome = fitting(search_text, job, SEARCH_K).await;
    // A plugin the person names in full is listed whatever the ranking says.
    let outcome = with_plugins_named_in_full(outcome, &format!("{search_text}\n{job}"), catalog.as_deref());
    // The checks of data a job asks for are counted with `duckdb`: listed whatever the ranking says.
    let outcome =
        SearchOutcome { hits: with_data_check_plugin(outcome.hits, job, catalog.as_deref()), source: outcome.source };
    compose(plugins, catalog.as_deref(), job, &outcome, used)
}

/// The plugins that fit `search_text`, best first, at most `k`: the marketplace search's answer, and the local word
/// matcher over `job` when there is no search (offline, switched off, a test). The one retrieval every part of the
/// builder asks: the prompts ([`for_builder`]), the question asked before a build and the check of a step written by
/// hand. An answer is cached for a day, so asking the same text again sends nothing.
pub(crate) async fn fitting(search_text: &str, job: &str, k: usize) -> SearchOutcome {
    match active::current_search() {
        Some(service) => service.search_plugins(search_text, k).await,
        None => {
            let installed = active::current();
            let plugins = installed.as_ref().map(|snapshot| snapshot.plugins.as_slice()).unwrap_or_default();
            let catalog = active::current_catalog();
            SearchOutcome { hits: local_hits(job, plugins, catalog.as_deref(), k), source: SearchSource::Local }
        }
    }
}
