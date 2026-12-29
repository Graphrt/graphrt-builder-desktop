//! The plugin part of the builder's prompts, from one search: the section of the system prompt
//! ([`prompt_guide::plugin_guide`]) and the note placed in the request ([`prompt_guide::plugin_note`]).
//!
//! Only words the person typed may go to the marketplace search on the server
//! ([`PluginQuery::Typed`]). Text the app writes itself (a repair after a test run, the comparison
//! with an example result, the fix after the check against the request, a step written by hand)
//! is matched on this computer ([`PluginQuery::Local`]). When the search cannot answer (offline,
//! slow, switched off) the local word matcher does, with no error to the person. Installed plugins
//! that the answer left out still come in when the document being changed uses them or the local
//! matcher picks them.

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
    }
}

/// What a search for plugins may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PluginQuery<'a> {
    /// Words the person typed: they may go to the marketplace search (shortened by
    /// `plugin_search::query::condense`), when the search is switched on.
    Typed(&'a str),
    /// Text the app wrote itself: matched on this computer only, nothing is sent.
    Local,
}

/// The prompts for a build or a change. `query` is what may be asked of the marketplace (only
/// what the person typed, never file names), `job` is the whole job the local matcher reads, and
/// `used` are the plugins of the document being changed.
pub(crate) async fn for_builder(query: PluginQuery<'_>, job: &str, used: &[String]) -> PluginPrompt {
    let installed = active::current();
    let plugins = installed.as_ref().map(|snapshot| snapshot.plugins.as_slice()).unwrap_or_default();
    let catalog = active::current_catalog();
    let outcome = fitting(query, job, SEARCH_K).await;
    // A plugin the person names in full is listed whatever the ranking says (matched on this computer).
    let named = match query {
        PluginQuery::Typed(typed) => format!("{typed}\n{job}"),
        PluginQuery::Local => job.to_owned(),
    };
    let outcome = with_plugins_named_in_full(outcome, &named, catalog.as_deref());
    // The checks of data a job asks for are counted with `duckdb`: listed whatever the ranking says.
    let outcome =
        SearchOutcome { hits: with_data_check_plugin(outcome.hits, job, catalog.as_deref()), source: outcome.source };
    compose(plugins, catalog.as_deref(), job, &outcome, used)
}

/// The plugins that fit, best first, at most `k`. For [`PluginQuery::Typed`] the marketplace
/// search's answer (an answer is normally kept for a day, so the same text is not sent again),
/// and the local word matcher over `job` when there is no search (offline, a test) or for
/// [`PluginQuery::Local`]. The one retrieval every part of the builder asks: the prompts
/// ([`for_builder`]), the question asked before a build and the check of a step written by hand.
pub(crate) async fn fitting(query: PluginQuery<'_>, job: &str, k: usize) -> SearchOutcome {
    match (query, active::current_search()) {
        (PluginQuery::Typed(typed), Some(service)) => {
            let outcome = service.search_plugins(typed, k).await;
            if outcome.source != SearchSource::Local {
                return outcome;
            }
            // Switched off, offline or skipped: the service matched only the typed words. On this
            // computer the whole job is matched, as for text the app writes.
            local_outcome(job, k)
        }
        _ => local_outcome(job, k),
    }
}

/// The local word matcher over the whole `job`.
fn local_outcome(job: &str, k: usize) -> SearchOutcome {
    let installed = active::current();
    let plugins = installed.as_ref().map(|snapshot| snapshot.plugins.as_slice()).unwrap_or_default();
    let catalog = active::current_catalog();
    SearchOutcome { hits: local_hits(job, plugins, catalog.as_deref(), k), source: SearchSource::Local }
}
