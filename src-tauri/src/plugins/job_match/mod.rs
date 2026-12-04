//! The builder's offline plugin matcher: matches what the person asks for to the plugins that are
//! installed or in the catalog, by words, with no service.
//!
//! It is the fallback of the marketplace search (`plugin_search`) and the way installed
//! plugins stay in the prompt when the search did not rank them. Matching is by words: the
//! job's words (English and the everyday Indonesian ones) against a plugin's name, description
//! and step titles. A word of the plugin's name counts double.

use super::host::PluginState;
use super::models::{CatalogIndex, CatalogPlugin};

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
        })
        .collect();
    if let Some(catalog) = catalog {
        let from_catalog = |entry: &CatalogPlugin| Candidate {
            name: entry.name.clone(),
            display_name: entry.display_name.clone(),
            description: entry.description.clone(),
            steps: entry.nodes.iter().map(|node| (node.kind.clone(), node.title.clone())).collect(),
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
