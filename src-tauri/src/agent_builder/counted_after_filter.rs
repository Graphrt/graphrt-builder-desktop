//! A count named for everything the step looked at that counts only what a filter kept.
//!
//! Item 378's rerun 11 (uc07): the loop went through the five products and every one was packaged, then a `code` step kept
//! the products whose price changed and returned `products_checked: significantItems.length`, which said 3. The person,
//! the next steps and the replay of the round read "3 products checked, 2 lost"; nothing was lost, two products had not
//! changed. The step is sent back once ([`super::waivers::COUNTED_AFTER_FILTER`]): count the list the step was given and
//! name the count of the filtered one by what it is.
//!
//! The words of a name that say "all of them" are in `counted_all_words.yaml`, not in code.

use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value as Json;

#[derive(Debug, Deserialize)]
struct Words {
    counted_all_words: Vec<String>,
}

fn all_words() -> &'static [String] {
    static PARSED: OnceLock<Words> = OnceLock::new();
    &PARSED
        .get_or_init(|| {
            serde_saphyr::from_str::<Words>(include_str!("counted_after_filter.yaml")).unwrap_or_else(|error| {
                log::error!("counted_after_filter.yaml is not valid: {error}");
                Words { counted_all_words: Vec::new() }
            })
        })
        .counted_all_words
}

fn says_all_of_them(name: &str) -> bool {
    name.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| !word.is_empty() && all_words().iter().any(|known| known == word))
}

/// The values of the code `code` returns whose name says "all of them" and whose value is the length of a list the code
/// cut with `.filter(`: `(name, list)`.
fn counts_of_a_filtered_list(code: &str) -> Vec<(String, String)> {
    static FILTERED: OnceLock<Option<Regex>> = OnceLock::new();
    static COUNT: OnceLock<Option<Regex>> = OnceLock::new();
    let (Some(filtered), Some(count)) = (
        FILTERED
            .get_or_init(|| Regex::new(r"(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=[^;]*?\.filter\s*\(").ok())
            .as_ref(),
        COUNT.get_or_init(|| Regex::new(r"([A-Za-z_$][\w$]*)\s*:\s*([A-Za-z_$][\w$]*)\.length\b").ok()).as_ref(),
    ) else {
        return Vec::new();
    };
    // `.filter(Boolean)` only drops the empty entries of a list (a step that returned nothing): it selects nothing.
    let lists: Vec<&str> = filtered
        .captures_iter(code)
        .filter(|found| {
            let after = found.get(0).map_or("", |whole| &code[whole.end()..]);
            !after.trim_start().starts_with("Boolean")
        })
        .filter_map(|found| found.get(1).map(|name| name.as_str()))
        .collect();
    count
        .captures_iter(code)
        .filter_map(|found| Some((found.get(1)?.as_str(), found.get(2)?.as_str())))
        .filter(|(name, list)| lists.contains(list) && says_all_of_them(name))
        .map(|(name, list)| (name.to_owned(), list.to_owned()))
        .collect()
}

/// The problem to send back when a `code` step returns a count named for everything it looked at that is the length of a
/// list it filtered; `None` for the others.
pub(super) fn problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("code")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let Some(code) = node.get("code").and_then(Json::as_str) else { continue };
        for (name, list) in counts_of_a_filtered_list(&super::code_checks::without_text(code)) {
            problems.push(format!(
                "step `{id}` counts the list left by `.filter(` (`{list}`) as `{name}`, a name that says how many things \
                 it looked at: the number is only those the filter kept, so the person reads that others were not looked \
                 at. Count the list the step was given for `{name}` (its `.length`), and name the filtered count by what it \
                 is (`changed_count`, `significant_count`)"
            ));
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UC07_R11: &str = include_str!("brief_check/fixtures/item378-rerun11-uc07-flow.yaml");

    /// Item 378's rerun 11, uc07: `products_checked: significantItems.length`.
    #[test]
    fn the_count_of_the_changed_products_named_checked_is_found_in_uc07_of_rerun_11() {
        let problem = problem(UC07_R11).expect("products_checked counts the filtered list");
        assert!(problem.contains("step `count_results`") && problem.contains("`products_checked`"), "{problem}");
        assert!(problem.contains("`significantItems`"), "{problem}");
        assert!(
            super::super::waivers::waivable_in(&problem, &[]).contains(&super::super::waivers::COUNTED_AFTER_FILTER)
        );
    }

    /// Rerun 7's uc07 counts what a `.filter(Boolean)` left, the entries that are not empty: that selects nothing.
    #[test]
    fn a_filter_that_only_drops_the_empty_entries_selects_nothing() {
        let code = "const valid = (items || []).filter(Boolean); return { products_checked: valid.length };";
        assert_eq!(counts_of_a_filtered_list(code), Vec::<(String, String)>::new());
        let cut = "const kept = rows.filter((r) => r.changed); return { rows_checked: kept.length };";
        assert_eq!(counts_of_a_filtered_list(cut), [("rows_checked".to_owned(), "kept".to_owned())]);
    }

    #[test]
    fn a_count_of_the_list_given_or_named_for_what_it_counts_is_fine() {
        let whole = UC07_R11.replace("products_checked: significantItems.length", "products_checked: items.length");
        assert_eq!(problem(&whole), None);
        let named =
            UC07_R11.replace("products_checked: significantItems.length", "changed_count: significantItems.length");
        assert_eq!(problem(&named), None);
        assert_eq!(problem("not: [a workflow"), None);
        // A filtered list counted under a name that says "checked" in a comment or a text only.
        let text = UC07_R11
            .replace("products_checked: significantItems.length", "note: 'products_checked: significantItems.length'");
        assert_eq!(problem(&text), None);
    }

    /// Item 378's reruns 4 to 11 measured with no model: the last document of each recorded session.
    ///
    /// `GRAPHRT_RCA_ROUNDS=~/.cache/graphrt-rounds cargo test --lib agent_builder::counted_after_filter -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the recorded rounds of item 378 (reruns 4 to 11); no model, no network"]
    fn counts_after_a_filter_replay() {
        let rounds = std::env::var("GRAPHRT_RCA_ROUNDS").map_or_else(
            |_| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/graphrt-rounds"),
            std::path::PathBuf::from,
        );
        let (mut sessions, mut flagged) = (0, 0);
        for round in 4..=11 {
            let Ok(cases) = std::fs::read_dir(rounds.join(format!("round-item378-rerun{round}")).join("raw")) else {
                continue;
            };
            for case in cases.filter_map(Result::ok) {
                let name = case.file_name().to_string_lossy().into_owned();
                let dir = case.path().join("graphrt-auto").join(format!("{name}-a1"));
                let Ok(flow) = std::fs::read_to_string(dir.join("flow.yaml")) else { continue };
                sessions += 1;
                if let Some(found) = problem(&flow) {
                    flagged += 1;
                    println!("COUNTED rerun{round} {name}: {}", found.chars().take(160).collect::<String>());
                }
            }
        }
        println!("COUNTED sessions {sessions}: flagged {flagged}");
    }
}
