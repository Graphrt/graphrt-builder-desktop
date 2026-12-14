//! The sentences the model writes about the agent are backed by steps of the document (item 378's root cause B: "the claims
//! of the model are not matched with the document").
//!
//! Rerun 6's uc07 said "fetches the latest price for each competitor product" and the document had a SQL step and a model step:
//! nothing fetched a page. The saved run failed with `no_entries` and the check against the request found nothing to test.
//! The claims worth checking, and the steps that back each, are in `claims.yaml`; a claim with no step goes back to the model
//! once ([`super::waivers::CLAIM`]).

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value as Json;

use super::language::Language;

#[derive(Debug, Deserialize)]
struct Claim {
    id: String,
    says: Vec<String>,
    does: Vec<String>,
    about: Vec<String>,
    except: Vec<String>,
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    plugin_words: Vec<String>,
    says_en: String,
    says_id: String,
    needs_en: String,
}

#[derive(Debug, Deserialize)]
struct ChannelClaim {
    note_en: String,
    note_id: String,
}

#[derive(Debug, Deserialize)]
struct Claims {
    claims: Vec<Claim>,
    channel_claim: ChannelClaim,
}

fn parsed() -> &'static Claims {
    static PARSED: OnceLock<Claims> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Claims>(include_str!("claims.yaml")).unwrap_or_else(|error| {
            log::error!("claims.yaml is not valid: {error}");
            Claims {
                claims: Vec::new(),
                channel_claim: ChannelClaim { note_en: String::new(), note_id: String::new() },
            }
        })
    })
}

fn claims() -> &'static [Claim] {
    &parsed().claims
}

/// The true sentence for a reply that says the agent sends through channels no step sends through: `titles` are the names
/// of the channels. Empty when `claims.yaml` could not be read.
pub(super) fn channel_claim_note(titles: &[String], language: Language) -> String {
    let claim = &parsed().channel_claim;
    let template = if language == Language::Indonesian { &claim.note_id } else { &claim.note_en };
    let joined = match titles {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => {
            format!("{} {} {last}", init.join(", "), if language == Language::Indonesian { "atau" } else { "or" })
        }
    };
    template.replace("{channels}", &joined)
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The clauses of `opening` that make the claim, as their words.
fn claimed_clauses(claim: &Claim, opening: &str) -> Vec<Vec<String>> {
    opening
        .split(['.', '!', '?', ':', ';', ',', '\n'])
        .map(words_of)
        .filter(|words| {
            let has = |list: &[String]| list.iter().any(|word| words.contains(word));
            (has(&claim.says) || (has(&claim.does) && has(&claim.about))) && !has(&claim.except)
        })
        .collect()
}

/// Whether the clause names a plugin the document uses ("fetches the issues from your GitHub repository" and a
/// `github.list_issues` step): the plugin's own steps are what does it.
fn names_a_plugin_of_the_document(words: &[String], nodes: &[Json]) -> bool {
    nodes.iter().filter_map(|node| node.get("type").and_then(Json::as_str)).filter_map(|kind| kind.split_once('.')).any(
        |(plugin, _)| {
            let named = words_of(&plugin.replace('-', " "));
            !named.is_empty() && named.iter().all(|word| words.contains(word))
        },
    )
}

/// Whether a plugin says by its name or its title that it does what the claim is about (`web-browser`, "Web scraper"). Its
/// description is not read: the description of a chat plugin says "web API" and would back any claim about the web.
fn plugin_does(claim: &Claim, plugin: &str) -> bool {
    if claim.plugin_words.is_empty() {
        return false;
    }
    let mut said = words_of(&plugin.replace('-', " "));
    if let Some(entry) = crate::plugins::active::current_catalog()
        .and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == plugin).cloned())
    {
        said.extend(words_of(entry.display_name.as_deref().unwrap_or_default()));
    }
    claim.plugin_words.iter().any(|word| said.contains(word))
}

fn backs(claim: &Claim, nodes: &[Json]) -> bool {
    nodes.iter().filter_map(|node| node.get("type").and_then(Json::as_str)).any(|kind| {
        claim.kinds.iter().any(|known| known == kind)
            || kind.split_once('.').is_some_and(|(plugin, step)| {
                plugin_does(claim, plugin)
                    || claim.plugin_words.iter().any(|word| step.to_lowercase().split('_').any(|part| part == word))
            })
    })
}

/// The problem to send back when `opening` (the sentences the model opened its reply with) claims what no step of
/// `flow_yaml` does; `None` when every claim is backed, there is no claim or the document cannot be read.
pub(super) fn unbacked_claim(opening: &str, flow_yaml: &str, language: Language) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let missing: Vec<&Claim> = claims()
        .iter()
        .filter(|claim| {
            claimed_clauses(claim, opening).iter().any(|words| !names_a_plugin_of_the_document(words, nodes))
        })
        .filter(|claim| !backs(claim, nodes))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let said: Vec<String> = missing
        .iter()
        .map(|claim| {
            format!("{} ({})", if language == Language::Indonesian { &claim.says_id } else { &claim.says_en }, claim.id)
        })
        .collect();
    let needs: Vec<&str> = missing.iter().map(|claim| claim.needs_en.as_str()).collect();
    Some(format!(
        "The reply says the agent {}, and no step of the document does it. Add {}, or say in the opening sentences what the agent really does with the data it \
         is given (a file, an input) instead of what it does not do",
        said.join(", "),
        needs.join(" and ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WITH_SQL_ONLY: &str = "graph:\n  nodes:\n    - { id: start, type: start }\n    - { id: prices, type: duckdb.query, sql: SELECT 1 }\n    - { id: write, type: llm }\n  edges: []\n";

    #[test]
    fn a_reply_that_says_it_fetches_pages_with_no_step_that_does_is_sent_back() {
        let problem = unbacked_claim(
            "The agent fetches the latest price from each competitor page every day.",
            WITH_SQL_ONLY,
            Language::English,
        )
        .expect("nothing fetches a page");
        assert!(
            problem.starts_with("The reply says the agent fetches the pages of the web (reads_web_pages)"),
            "{problem}"
        );
        assert!(problem.contains("`http-request`"), "{problem}");
        assert!(unbacked_claim("Agen mengambil harga dari situs tiap pesaing.", WITH_SQL_ONLY, Language::Indonesian)
            .is_some());
    }

    #[test]
    fn a_claim_that_is_given_up_is_said_to_the_person_in_their_language() {
        let problem =
            unbacked_claim("The agent fetches each competitor product price.", WITH_SQL_ONLY, Language::English)
                .unwrap();
        assert!(
            crate::agent_builder::waivers::waivable_in(&problem, &[]).contains(&crate::agent_builder::waivers::CLAIM)
        );
        let note =
            crate::agent_builder::waivers::note(crate::agent_builder::waivers::CLAIM, &problem, Language::Indonesian);
        assert!(note.starts_with("Kalimat pembuka saya menyebut") && note.contains("tanpa bagian itu"), "{note}");
        let note =
            crate::agent_builder::waivers::note(crate::agent_builder::waivers::CLAIM, &problem, Language::English);
        assert!(note.starts_with("My opening sentences say") && note.contains("without that part"), "{note}");
    }

    #[test]
    fn a_claim_about_a_file_or_a_step_that_fetches_is_not_a_problem() {
        // Reading a file is not reading a page, and a sentence with only one of the two words is no claim.
        assert_eq!(
            unbacked_claim("The agent reads the prices from your Excel file.", WITH_SQL_ONLY, Language::English),
            None
        );
        assert_eq!(unbacked_claim("The agent opens a clear page of numbers.", WITH_SQL_ONLY, Language::English), None);
        assert_eq!(
            unbacked_claim("It fetches the rows of the sheet you attached.", WITH_SQL_ONLY, Language::English),
            None
        );
        assert_eq!(unbacked_claim("It writes the summary every morning.", WITH_SQL_ONLY, Language::English), None);
        let with_request = WITH_SQL_ONLY.replace(
            "type: duckdb.query, sql: SELECT 1",
            "type: http-request, method: get, url: \"https://shop.example.test/p\"",
        );
        assert_eq!(unbacked_claim("The agent fetches each competitor page.", &with_request, Language::English), None);
        assert_eq!(unbacked_claim("", "not: [a workflow", Language::English), None);
        // "Fetches the issues from your GitHub repository" is the work of the `github` step of the document.
        let github = WITH_SQL_ONLY.replace("type: duckdb.query, sql: SELECT 1", "type: github.list_issues");
        assert_eq!(
            unbacked_claim("It fetches the issues from your GitHub repository.", &github, Language::English),
            None
        );
        assert!(unbacked_claim("It fetches the issues from your GitHub repository.", WITH_SQL_ONLY, Language::English)
            .is_some());
    }
}
