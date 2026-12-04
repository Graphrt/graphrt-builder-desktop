//! The builder's plugin matcher: matches what the person asks for to the plugins that are installed or in the catalog,
//! before the model writes any step.
//!
//! In a long chat the model built a generic `http-request` to an address it made up, then to a
//! public endpoint that needs a key, while a ready "Google Maps Scraper" plugin sat in the
//! list. The plugin section of the prompt is a long reference; this is a short instruction
//! placed in the request itself: which plugins fit this job, installed ones first, to use in
//! place of `http-request`, and to ask instead of guessing an address or a data source.
//!
//! Matching is by words: the job's words (English and the everyday Indonesian ones) against a
//! plugin's name, description and step titles. A word of the plugin's name counts double.

use super::active;
use super::host::PluginState;
use super::models::{CatalogIndex, CatalogPlugin};

/// Most plugins named in the note.
const MAX_MATCHES: usize = 3;
/// Most step kinds named per plugin.
const MAX_STEPS_PER_PLUGIN: usize = 4;
/// Score a plugin needs: one word of its name plus one of its description, or two of its name.
const MIN_SCORE: usize = 3;
/// Words that say nothing about a service.
const GENERIC_WORDS: &[&str] = &[
    "api", "app", "web", "mcp", "the", "and", "for", "with", "tool", "tools", "data", "get", "set", "list", "use",
    "from", "into", "that", "this", "each", "every", "all", "any", "new", "send", "read", "write", "create", "make",
    "buat", "tiap", "setiap", "untuk", "dari", "yang", "dan", "ini", "itu", "lalu", "kasih", "bikin", "agent", "agen",
    "step", "plugin", "service", "free", "text", "item", "items", "file", "files",
];
/// Everyday Indonesian job words and the English words plugin descriptions use for them.
const ALIASES: &[(&str, &str)] = &[
    ("bisnis", "business"),
    ("usaha", "business"),
    ("peta", "map"),
    ("cari", "search"),
    ("carikan", "search"),
    ("surel", "email"),
    ("berita", "news"),
    ("harga", "price"),
    ("kurs", "exchange"),
    ("cuaca", "weather"),
    ("toko", "store"),
    ("pesan", "message"),
    ("ulasan", "review"),
    ("kontak", "contact"),
    ("lokasi", "location"),
    ("tempat", "place"),
    ("kafe", "cafe"),
    ("restoran", "restaurant"),
    ("kalender", "calendar"),
    ("unduh", "download"),
];

/// One plugin as the matcher sees it.
#[derive(Debug, Clone)]
struct Candidate {
    name: String,
    display_name: Option<String>,
    description: String,
    /// `(step kind, step title)`.
    steps: Vec<(String, String)>,
    installed: bool,
}

/// The note for the request: plugins that fit `job`, or `None` when none does. Read from the
/// plugins and catalog the app published.
pub(crate) fn plugin_note_for_job(job: &str) -> Option<String> {
    let snapshot = active::current();
    let installed = snapshot.as_ref().map(|snapshot| snapshot.plugins.as_slice()).unwrap_or_default();
    let catalog = active::current_catalog();
    note_for(job, &candidates(installed, catalog.as_deref()))
}

/// Names of the plugins that fit `job` by words, best match first, at most `limit`: the
/// offline stand-in for the marketplace search (see `plugin_search`). Installed plugins are
/// not put first here; the order is the match.
pub(crate) fn ranked_names(
    job: &str,
    installed: &[PluginState],
    catalog: Option<&CatalogIndex>,
    limit: usize,
) -> Vec<String> {
    ranked_candidates(job, &candidates(installed, catalog), limit)
}

fn ranked_candidates(job: &str, candidates: &[Candidate], limit: usize) -> Vec<String> {
    let job_words = meaningful_words(job);
    let mut scored: Vec<(usize, String)> = candidates
        .iter()
        .map(|candidate| (score(candidate, &job_words), candidate.name.clone()))
        .filter(|(score, _)| *score >= MIN_SCORE)
        .collect();
    scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    scored.into_iter().map(|(_, name)| name).take(limit).collect()
}

fn candidates(installed: &[PluginState], catalog: Option<&CatalogIndex>) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = installed
        .iter()
        .filter(|plugin| plugin.is_loaded() && !plugin.descriptors.is_empty())
        .map(|plugin| Candidate {
            name: plugin.name.clone(),
            display_name: None,
            description: plugin.description.clone(),
            steps: plugin
                .descriptors
                .iter()
                .map(|descriptor| (descriptor.kind.to_string(), descriptor.title.to_string()))
                .collect(),
            installed: true,
        })
        .collect();
    if let Some(catalog) = catalog {
        let from_catalog = |entry: &CatalogPlugin| Candidate {
            name: entry.name.clone(),
            display_name: entry.display_name.clone(),
            description: entry.description.clone(),
            steps: entry.nodes.iter().map(|node| (node.kind.clone(), node.title.clone())).collect(),
            installed: false,
        };
        for entry in catalog.plugins.iter().filter(|entry| !entry.nodes.is_empty()) {
            match found.iter_mut().find(|candidate| candidate.name == entry.name) {
                // The installed plugin knows its steps, the catalog knows its curated name.
                Some(candidate) => candidate.display_name = entry.display_name.clone(),
                None => found.push(from_catalog(entry)),
            }
        }
    }
    found
}

fn note_for(job: &str, candidates: &[Candidate]) -> Option<String> {
    let job_words = meaningful_words(job);
    let mut scored: Vec<(usize, &Candidate)> = candidates
        .iter()
        .map(|candidate| (score(candidate, &job_words), candidate))
        .filter(|(score, _)| *score >= MIN_SCORE)
        .collect();
    // An installed plugin is ready now, so it comes first; then the better match.
    scored.sort_by_key(|(score, candidate)| (!candidate.installed, std::cmp::Reverse(*score)));
    scored.truncate(MAX_MATCHES);
    if scored.is_empty() {
        return None;
    }
    let lines: Vec<String> = scored.iter().map(|(_, candidate)| describe(candidate, &job_words)).collect();
    Some(format!(
        "Plugins that fit this job:\n{}\nUse their steps (the kind as the node `type`) in place of an `http-request`: a plugin \
         step needs no address and no key written into the document. A plugin marked \"not installed yet\" is still the \
         right choice: the app asks the person to install it, and your opening sentence says so. Never write a host, \
         IP number or URL the person did not give you or a plugin does not own; if no plugin covers a part, read the \
         address from an `env` value and ask under Questions. If the data could come from more than one place (a \
         plugin, an API, a file, WhatsApp, email), ask which under Questions instead of assuming.",
        lines.join("\n")
    ))
}

fn describe(candidate: &Candidate, job_words: &[String]) -> String {
    let title = candidate.display_name.as_deref().map(|name| format!(" ({name})")).unwrap_or_default();
    let state = if candidate.installed { "installed" } else { "not installed yet" };
    let mut steps: Vec<&(String, String)> = candidate.steps.iter().collect();
    // Steps that share a word with the job first.
    steps.sort_by_key(|(kind, step_title)| {
        let words = meaningful_words(&format!("{kind} {step_title}"));
        !words.iter().any(|word| job_words.iter().any(|job_word| same_word(word, job_word)))
    });
    let kinds: Vec<String> =
        steps.iter().take(MAX_STEPS_PER_PLUGIN).map(|(kind, step_title)| format!("`{kind}` ({step_title})")).collect();
    format!("- `{}`{title}, {state}: steps {}", candidate.name, kinds.join(", "))
}

fn score(candidate: &Candidate, job_words: &[String]) -> usize {
    let name_words =
        meaningful_words(&format!("{} {}", candidate.name, candidate.display_name.as_deref().unwrap_or("")));
    let detail_text = format!(
        "{} {}",
        candidate.description,
        candidate.steps.iter().map(|(_, title)| title.as_str()).collect::<Vec<_>>().join(" ")
    );
    let detail_words = meaningful_words(&detail_text);
    let matches = |words: &[String]| {
        let mut distinct: Vec<&String> =
            job_words.iter().filter(|job_word| words.iter().any(|word| same_word(word, job_word))).collect();
        distinct.dedup();
        distinct.len()
    };
    let in_name = matches(&name_words);
    // A word of the name is not counted again as a word of the description.
    let detail_only: Vec<String> =
        detail_words.into_iter().filter(|word| !name_words.iter().any(|name| same_word(name, word))).collect();
    in_name * 2 + matches(&detail_only)
}

/// Lowercase words of `text` of three letters or more, without generic ones, Indonesian
/// words turned into the English one plugin descriptions use. Each word once.
fn meaningful_words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.to_lowercase().split(|character: char| !character.is_alphanumeric()) {
        if word.chars().count() < 3 || GENERIC_WORDS.contains(&word) {
            continue;
        }
        let word = ALIASES.iter().find(|(from, _)| *from == word).map_or(word, |(_, to)| *to).to_owned();
        if !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// The same word in another form: "scrape", "scraper" and "scraping"; "map" and "maps".
fn same_word(left: &str, right: &str) -> bool {
    let (left, right) = (left.trim_end_matches('s'), right.trim_end_matches('s'));
    if left == right {
        return true;
    }
    let shared = left.chars().zip(right.chars()).take_while(|(a, b)| a == b).count();
    shared >= 5 && shared + 3 >= left.chars().count().min(right.chars().count())
}

#[cfg(test)]
mod tests;
