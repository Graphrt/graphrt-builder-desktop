//! The builder prompt's dynamic section: the step types of installed plugins
//! and of catalog plugins that are not installed yet (the user is asked to
//! install those after the draft).

use graphrt_core::catalog::NodeDescriptor;
use graphrt_plugin::TriggerDescriptor;

use super::host::PluginState;
use super::models::{CatalogIndex, CatalogNode, CatalogPlugin};
use super::placeholder::catalog_descriptor;

/// Most config fields listed per node kind (the rest are optional extras).
const MAX_FIELDS_PER_NODE: usize = 12;
/// Description excerpt length per node kind.
const MAX_DESCRIPTION_CHARS: usize = 220;
/// Catalog plugins are listed more briefly: there are many of them.
const MAX_CATALOG_FIELDS_PER_NODE: usize = 8;
const MAX_CATALOG_DESCRIPTION_CHARS: usize = 110;
/// Most catalog plugins whose steps are listed for one job. The catalog holds about 150
/// plugins with close to 2,000 steps: all of them is about 130,000 tokens, more than a
/// cloud model reads and 30 times what a local one does.
const MAX_JOB_CATALOG_PLUGINS: usize = 6;
/// Most steps listed per catalog plugin; the job's own words pick them first.
const MAX_CATALOG_NODES_PER_PLUGIN: usize = 30;
/// Most other catalog plugins listed by name; the catalog grows, the prompt must not.
const MAX_OTHER_PLUGIN_NAMES: usize = 300;
/// Words of plugin names that say nothing about the service.
const GENERIC_NAME_WORDS: &[&str] = &["api", "app", "web", "mcp", "the", "and", "for", "with", "tool", "tools", "data"];

/// Catalog plugins a job asks for without naming them: "an Excel summary and a transactions
/// CSV" names neither `duckdb` nor `excel-csv` by its plugin name, and "last month's deck"
/// does not name `pptx-template`. Each entry is job words (English and Indonesian; a plural
/// `s` is matched too) and the plugins they select. Plugins a job names by name rank first.
const CATALOG_ALIASES: &[(&[&str], &[&str])] = &[
    (
        &[
            "excel",
            "xlsx",
            "xls",
            "spreadsheet",
            "sheet",
            "csv",
            "tsv",
            "parquet",
            "transaction",
            "transaksi",
            "duckdb",
            "sql",
        ],
        &["duckdb", "excel-csv"],
    ),
    (&["powerpoint", "pptx", "ppt", "deck", "slide", "presentasi", "presentation"], &["pptx-template"]),
];

/// Two-word phrases that select plugins like [`CATALOG_ALIASES`] ("data export").
const CATALOG_ALIAS_PHRASES: &[(&str, &str, &[&str])] = &[("data", "export", &["duckdb", "excel-csv"])];

/// The catalog plugins the job's words ask for through [`CATALOG_ALIASES`], in table order.
///
/// @example "every month a report from the Excel summary and the transactions CSV" gives
/// `["duckdb", "excel-csv"]`; "fill last month's deck" gives `["pptx-template"]`.
pub(crate) fn plugins_aliased_by(job: &str) -> Vec<&'static str> {
    let job_words = words(job);
    let mut plugins: Vec<&'static str> = Vec::new();
    let mut add = |names: &[&'static str]| {
        for name in names {
            if !plugins.contains(name) {
                plugins.push(name);
            }
        }
    };
    for (alias_words, names) in CATALOG_ALIASES {
        if alias_words.iter().any(|word| has_word(&job_words, word)) {
            add(names);
        }
    }
    for (first, second, names) in CATALOG_ALIAS_PHRASES {
        let holds_phrase = job_words.windows(2).any(|pair| pair[0] == *first && has_word(&pair[1..], second));
        if holds_phrase {
            add(names);
        }
    }
    plugins
}

const SECTION_HEADER: &str = "\
- Plugins add the step types listed below. Use a plugin step (its kind as the node `type`, its \
fields directly on the node) instead of a raw `http-request` whenever a listed plugin covers the service, \
installed or not: the app asks the user to install the plugins a draft uses. Their tokens and account settings are configured in the app (Connections > Plugins): never put them in \
`env` or in the document, and leave fields such as `access_token` out. Plugin steps output `data` (and \
`next_cursor` when listing); read results as `{{#<node id>.data...#}}`. Set only the fields the job needs: \
leave an optional field out (a folder, a file name, a limit) so the plugin's own default applies, unless the \
user asks for a specific value. Plugin steps that send, post, \
create, update or delete follow the approval rule above.";

/// The section for the published plugins and catalog, or an empty string when there are
/// none. `job` is what the agent should do (and for a change, also the change and the
/// plugins its document uses): catalog plugins it names are listed with their steps, the
/// others by name only.
pub fn installed_plugins_guide(job: &str) -> String {
    let catalog = super::active::current_catalog();
    match super::active::current() {
        Some(snapshot) => plugin_guide(&snapshot.plugins, catalog.as_deref(), job),
        None => plugin_guide(&[], catalog.as_deref(), job),
    }
}

/// How much of each node is listed.
#[derive(Clone, Copy)]
struct Detail {
    max_fields: usize,
    max_description_chars: usize,
}

const INSTALLED_DETAIL: Detail =
    Detail { max_fields: MAX_FIELDS_PER_NODE, max_description_chars: MAX_DESCRIPTION_CHARS };
const CATALOG_DETAIL: Detail =
    Detail { max_fields: MAX_CATALOG_FIELDS_PER_NODE, max_description_chars: MAX_CATALOG_DESCRIPTION_CHARS };

/// The section for `plugins` (only loaded ones are listed) and the `catalog`
/// plugins that are not among them: those `job` names with their steps, the rest by name.
pub(crate) fn plugin_guide(plugins: &[PluginState], catalog: Option<&CatalogIndex>, job: &str) -> String {
    let loaded: Vec<&PluginState> =
        plugins.iter().filter(|plugin| plugin.is_loaded() && !plugin.descriptors.is_empty()).collect();
    let not_installed: Vec<&CatalogPlugin> = catalog
        .map(|catalog| {
            catalog
                .plugins
                .iter()
                .filter(|entry| !entry.nodes.is_empty())
                .filter(|entry| super::runs_on_this_graphrt(entry))
                .filter(|entry| !loaded.iter().any(|plugin| plugin.name == entry.name))
                .collect()
        })
        .unwrap_or_default();
    if loaded.is_empty() && not_installed.is_empty() {
        return String::new();
    }
    let mut section = SECTION_HEADER.to_owned();
    for plugin in loaded {
        section.push_str(&format!(
            "\n  Plugin `{}`: {}",
            plugin.name,
            one_line(&plugin.description, MAX_DESCRIPTION_CHARS)
        ));
        for descriptor in &plugin.descriptors {
            section
                .push_str(&format!("\n  - `{}`", describe_node(descriptor, &plugin.permissions.env, INSTALLED_DETAIL)));
        }
        section.push_str(&trigger_lines(&plugin.name, &plugin.triggers));
    }
    let job_words = words(job);
    let (named, others) = named_by_job(not_installed, &job_words, &plugins_aliased_by(job));
    for entry in named {
        section.push_str(&format!(
            "\n  Plugin `{}` (not installed yet): {}",
            entry.name,
            one_line(&entry.description, MAX_DESCRIPTION_CHARS)
        ));
        let nodes = nodes_for_job(entry, &job_words);
        for node in &nodes {
            let descriptor = catalog_descriptor(node, &entry.name);
            section
                .push_str(&format!("\n  - `{}`", describe_node(&descriptor, &entry.permissions.env, CATALOG_DETAIL)));
        }
        if entry.nodes.len() > nodes.len() {
            section.push_str(&format!("\n  - and {} more steps of this plugin", entry.nodes.len() - nodes.len()));
        }
    }
    if !others.is_empty() {
        let names: Vec<&str> = others.iter().take(MAX_OTHER_PLUGIN_NAMES).map(|entry| entry.name.as_str()).collect();
        let more = match others.len().saturating_sub(MAX_OTHER_PLUGIN_NAMES) {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        section.push_str(&format!(
            "\n  Other plugins in the catalog, not installed (their steps are not listed here, so do not use them): {}{more}.",
            names.join(", ")
        ));
    }
    section
}

/// The catalog plugins whose name the job uses, then those its words ask for (`aliased`,
/// see [`plugins_aliased_by`]); best match first, at most [`MAX_JOB_CATALOG_PLUGINS`]. And
/// the others.
///
/// @example a job "summarize a Wikipedia page" names `wikipedia`
fn named_by_job<'a>(
    plugins: Vec<&'a CatalogPlugin>,
    job_words: &[String],
    aliased: &[&str],
) -> (Vec<&'a CatalogPlugin>, Vec<&'a CatalogPlugin>) {
    let mut scored: Vec<(usize, bool, usize, &CatalogPlugin)> = Vec::new();
    let mut others = Vec::new();
    for (position, entry) in plugins.into_iter().enumerate() {
        let name_words = words(&format!("{} {}", entry.name, entry.display_name.as_deref().unwrap_or_default()));
        let matches = name_words
            .iter()
            .filter(|word| word.chars().count() >= 3 && !GENERIC_NAME_WORDS.contains(&word.as_str()))
            .filter(|word| has_word(job_words, word))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let is_aliased = aliased.contains(&entry.name.as_str());
        if matches == 0 && !is_aliased {
            others.push(entry);
        } else {
            scored.push((matches, is_aliased, position, entry));
        }
    }
    // Named plugins first (most words first), then the aliased ones, then catalog order.
    scored.sort_by_key(|(matches, is_aliased, position, _)| {
        (std::cmp::Reverse(*matches), std::cmp::Reverse(*is_aliased), *position)
    });
    let mut named = Vec::new();
    for (index, (_, _, _, entry)) in scored.into_iter().enumerate() {
        if index < MAX_JOB_CATALOG_PLUGINS {
            named.push(entry);
        } else {
            others.push(entry);
        }
    }
    others.sort_by(|left, right| left.name.cmp(&right.name));
    (named, others)
}

/// Up to [`MAX_CATALOG_NODES_PER_PLUGIN`] steps of `entry`: those sharing a word with the
/// job first, then in the plugin's own order.
fn nodes_for_job<'a>(entry: &'a CatalogPlugin, job_words: &[String]) -> Vec<&'a CatalogNode> {
    let shares_a_word = |node: &CatalogNode| {
        let operation = node.kind.split_once('.').map_or(node.kind.as_str(), |(_, operation)| operation);
        words(&format!("{operation} {}", node.title))
            .iter()
            .any(|word| word.chars().count() >= 3 && has_word(job_words, word))
    };
    let (mut chosen, rest): (Vec<&CatalogNode>, Vec<&CatalogNode>) =
        entry.nodes.iter().partition(|node| shares_a_word(node));
    chosen.extend(rest);
    chosen.truncate(MAX_CATALOG_NODES_PER_PLUGIN);
    // Listed in the plugin's own order, which groups related steps.
    chosen.sort_by_key(|node| entry.nodes.iter().position(|other| other.kind == node.kind));
    chosen
}

/// Whether `words` holds `word`, also as a plural ("emails" names "email").
fn has_word(words: &[String], word: &str) -> bool {
    words.iter().any(|candidate| candidate == word || candidate.strip_suffix('s') == Some(word))
}

/// Lowercase words of a job or of a name such as `google-sheets` or `send_email`.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// One line per event the plugin can start agents on: `<plugin>.<id>`, what it is, and the exact
/// field names of its events. The person picks the trigger on the Schedule screen; the agent's
/// `start` inputs must carry these names, or the run it starts fails with a missing input.
fn trigger_lines(plugin: &str, triggers: &[TriggerDescriptor]) -> String {
    triggers
        .iter()
        .map(|trigger| {
            let fields: Vec<&str> = trigger.outputs.iter().map(|output| output.name.as_str()).collect();
            let description = one_line(&trigger.description, MAX_DESCRIPTION_CHARS);
            format!(
                "\n  - Trigger `{plugin}.{}` ({}): {description} Each event starts one run whose start inputs are named exactly: {}.",
                trigger.id,
                trigger.title,
                fields.join(", ")
            )
        })
        .collect()
}

/// "kind` (Title): description. Fields: a*, b. Outputs: data" (the caller adds the opening backtick).
fn describe_node(descriptor: &NodeDescriptor, configured_env: &[String], detail: Detail) -> String {
    let mut line = format!("{}` ({})", descriptor.kind, descriptor.title);
    let description = one_line(&descriptor.description, detail.max_description_chars);
    if !description.is_empty() {
        line.push_str(&format!(": {description}"));
    }
    let fields = config_fields(&descriptor.config_schema, configured_env, detail.max_fields);
    if !fields.is_empty() {
        line.push_str(&format!(" Fields (* required): {}.", fields.join(", ")));
    }
    let outputs: Vec<&str> = descriptor.outputs.iter().map(|output| output.name.as_str()).collect();
    if !outputs.is_empty() {
        line.push_str(&format!(" Outputs: {}.", outputs.join(", ")));
    }
    line
}

/// `name*` / `name (type)` per schema property (required ones first), leaving out fields the app
/// configures (a property named like the end of a requested env variable,
/// e.g. `phone_number_id` for `WHATSAPP_PHONE_NUMBER_ID`, and `access_token`).
fn config_fields(schema: &serde_json::Value, configured_env: &[String], max_fields: usize) -> Vec<String> {
    let Some(properties) = schema.get("properties").and_then(serde_json::Value::as_object) else {
        return Vec::new();
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(serde_json::Value::as_array)
        .map(|names| names.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let mut offered: Vec<(&String, &serde_json::Value)> =
        properties.iter().filter(|(name, _)| !is_configured_by_app(name, configured_env)).collect();
    // Required fields first, so the cap never hides one.
    offered.sort_by_key(|(name, _)| !required.contains(&name.as_str()));
    offered
        .into_iter()
        .take(max_fields)
        .map(|(name, property)| {
            let type_name = property.get("type").and_then(serde_json::Value::as_str).unwrap_or("any");
            let marker = if required.contains(&name.as_str()) { "*" } else { "" };
            format!("{name}{marker} ({type_name})")
        })
        .collect()
}

fn is_configured_by_app(field: &str, configured_env: &[String]) -> bool {
    let upper = field.to_ascii_uppercase();
    upper == "ACCESS_TOKEN" || configured_env.iter().any(|variable| variable.ends_with(&format!("_{upper}")))
}

fn one_line(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(max_chars).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_trigger() -> TriggerDescriptor {
        TriggerDescriptor {
            id: "release_published".into(),
            title: "When a new release is published".into(),
            description: "Starts a run for each new release of the watched repositories.".into(),
            watch: "github.wait_for_release".into(),
            config: serde_json::json!({}),
            outputs: ["repo", "tag", "name", "notes"]
                .into_iter()
                .map(|name| graphrt_core::catalog::OutputDescriptor::new(name, graphrt_core::value::ValueType::String))
                .collect(),
        }
    }

    #[test]
    fn a_plugin_trigger_is_listed_with_the_exact_names_of_its_event_fields() {
        let lines = trigger_lines("github", &[release_trigger()]);
        assert!(lines.contains("`github.release_published`"), "{lines}");
        assert!(lines.contains("When a new release is published"), "{lines}");
        assert!(lines.contains("named exactly: repo, tag, name, notes."), "{lines}");
    }

    #[test]
    fn a_plugin_without_triggers_adds_nothing() {
        assert_eq!(trigger_lines("github", &[]), "");
    }

    /// A catalog the size of the real one: `count` plugins of 12 steps each, plus `wikipedia`.
    fn large_catalog(count: usize) -> CatalogIndex {
        let mut plugins: Vec<serde_json::Value> = (0..count)
            .map(|index| {
                let name = format!("service{index}-api");
                let nodes: Vec<serde_json::Value> = (0..12)
                    .map(|step| serde_json::json!({ "kind": format!("{name}.list_items_{step}"), "title": format!("List items {step}") }))
                    .collect();
                serde_json::json!({
                    "name": name, "version": "1.0.0", "description": "A service with many steps.",
                    "tarball_url": format!("https://plugins.example.test/{name}.tgz"), "sha256": "0".repeat(64),
                    "size_bytes": 1, "nodes": nodes,
                })
            })
            .collect();
        plugins.push(serde_json::json!({
            "name": "wikipedia", "display_name": "Wikipedia", "version": "1.0.0",
            "description": "Read Wikipedia articles.", "tarball_url": "https://plugins.example.test/wikipedia.tgz",
            "sha256": "0".repeat(64), "size_bytes": 1,
            "nodes": [
                { "kind": "wikipedia.get_summary", "title": "Get page summary" },
                { "kind": "wikipedia.search", "title": "Search articles" },
            ],
        }));
        let index = serde_json::json!({ "schema": 1, "plugins": plugins });
        crate::plugins::catalog::parse_catalog(&serde_json::to_vec(&index).unwrap()).unwrap()
    }

    #[test]
    fn only_the_catalog_plugins_a_job_names_are_listed_with_their_steps() {
        let catalog = large_catalog(150);

        let guide = plugin_guide(&[], Some(&catalog), "Look up the Wikipedia page summary for Jakarta");

        assert!(guide.contains("Plugin `wikipedia` (not installed yet)"), "{guide}");
        assert!(guide.contains("`wikipedia.get_summary` (Get page summary)"), "{guide}");
        assert!(!guide.contains("service7-api.list_items_0"), "{guide}");
        assert!(guide.contains("Other plugins in the catalog") && guide.contains("service7-api"), "{guide}");
        // 150 plugins by name stay far below what a model reads (all steps were ~130,000 tokens).
        assert!(guide.len() < 6_000, "{} bytes", guide.len());
    }

    #[test]
    fn a_catalog_plugin_that_needs_a_newer_graphrt_is_never_offered() {
        let mut catalog = large_catalog(0);
        catalog.plugins[0].min_graphrt_version = Some("99.0.0".into());
        let job = "Look up the Wikipedia page summary for Jakarta";

        let guide = plugin_guide(&[], Some(&catalog), job);
        let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
        let mut registry = graphrt_core::Registry::with_builtins();
        crate::plugins::placeholder::register_placeholders(&mut registry, &catalog);

        assert!(!guide.contains("wikipedia"), "{guide}");
        assert!(operations.iter().all(|operation| !operation.kind.starts_with("wikipedia.")));
        assert!(!registry.contains("wikipedia.get_summary"), "a draft using it does not compile");

        catalog.plugins[0].min_graphrt_version = Some(crate::plugins::catalog::GRAPHRT_RUNTIME_VERSION.into());
        assert!(plugin_guide(&[], Some(&catalog), job).contains("Plugin `wikipedia` (not installed yet)"));
    }

    #[test]
    fn a_job_that_names_no_plugin_lists_the_catalog_by_name_only() {
        let catalog = large_catalog(3);

        let guide = plugin_guide(&[], Some(&catalog), "Write a polite reply to a complaint");

        assert!(!guide.contains("(not installed yet)"), "{guide}");
        assert!(guide.contains("service0-api, service1-api, service2-api, wikipedia."), "{guide}");
    }

    #[test]
    fn a_plugin_with_many_steps_lists_the_ones_the_job_names_first() {
        let mut catalog = large_catalog(0);
        let wikipedia = &mut catalog.plugins[0];
        let template = wikipedia.nodes[0].clone();
        wikipedia.nodes = (0..40)
            .map(|step| CatalogNode {
                kind: format!("wikipedia.op_{step}"),
                title: if step == 37 { "Random article".into() } else { format!("Step {step}") },
                ..template.clone()
            })
            .collect();

        let guide = plugin_guide(&[], Some(&catalog), "Show me a random Wikipedia article");

        assert!(guide.contains("`wikipedia.op_37` (Random article)"), "{guide}");
        assert!(guide.contains("and 10 more steps of this plugin"), "{guide}");
    }

    #[test]
    fn more_named_plugins_than_the_cap_are_ranked_by_how_many_words_match() {
        let names = ["google-sheets", "google-drive", "google-calendar", "google-docs", "google-forms", "google-maps"];
        let mut plugins: Vec<serde_json::Value> = names
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name, "version": "1.0.0", "description": "Google.",
                    "tarball_url": format!("https://plugins.example.test/{name}.tgz"), "sha256": "0".repeat(64),
                    "size_bytes": 1, "nodes": [{ "kind": format!("{name}.op"), "title": "Op" }],
                })
            })
            .collect();
        plugins.push(serde_json::json!({
            "name": "google-slides", "version": "1.0.0", "description": "Google.",
            "tarball_url": "https://plugins.example.test/s.tgz", "sha256": "0".repeat(64), "size_bytes": 1,
            "nodes": [{ "kind": "google-slides.op", "title": "Op" }],
        }));
        let index = serde_json::json!({ "schema": 1, "plugins": plugins });
        let catalog = crate::plugins::catalog::parse_catalog(&serde_json::to_vec(&index).unwrap()).unwrap();

        let guide = plugin_guide(&[], Some(&catalog), "Add a row to my Google Sheets spreadsheet");

        assert!(guide.contains("Plugin `google-sheets` (not installed yet)"), "{guide}");
        assert_eq!(guide.matches("(not installed yet)").count(), MAX_JOB_CATALOG_PLUGINS, "{guide}");
    }

    /// The real catalog entries of `duckdb`, `excel-csv` and `pptx-template`, among others.
    fn report_catalog_with(names: &[&str]) -> CatalogIndex {
        let mut catalog = crate::plugins::tests::report_catalog();
        let wikipedia = large_catalog(0).plugins.remove(0);
        catalog
            .plugins
            .extend(names.iter().map(|name| CatalogPlugin { name: (*name).to_owned(), ..wikipedia.clone() }));
        catalog.plugins.push(wikipedia);
        catalog
    }

    #[test]
    fn data_file_and_deck_words_list_the_report_plugins_in_english_and_indonesian() {
        let catalog = report_catalog_with(&[]);
        for job in [
            "Every month I make a report per brand from an Excel summary and a transactions CSV, then update \
             last month's PowerPoint deck",
            "Tiap bulan saya buat laporan per brand dari file xlsx dan data transaksi, lalu isi slide bulan lalu",
        ] {
            let guide = plugin_guide(&[], Some(&catalog), job);

            for plugin in ["duckdb", "excel-csv", "pptx-template"] {
                assert!(guide.contains(&format!("Plugin `{plugin}` (not installed yet)")), "{plugin}: {guide}");
            }
            assert!(guide.contains("`duckdb.query` (Query files with SQL)"), "{guide}");
            assert!(guide.contains("`pptx-template.fill`"), "{guide}");
        }
    }

    #[test]
    fn aliases_select_plugins_only_for_their_words() {
        assert_eq!(plugins_aliased_by("Summarize the transactions export"), ["duckdb", "excel-csv"]);
        assert_eq!(
            plugins_aliased_by("Turn the data export into a few slides"),
            ["pptx-template", "duckdb", "excel-csv"]
        );
        assert_eq!(plugins_aliased_by("Buat presentasi dari data"), ["pptx-template"]);
        assert!(plugins_aliased_by("Write a polite reply to a complaint").is_empty());
        assert!(plugins_aliased_by("Check the data every morning").is_empty());
    }

    #[test]
    fn plugins_a_job_names_rank_before_the_ones_its_words_ask_for() {
        let names = ["google-sheets", "google-drive", "google-calendar", "google-docs", "google-forms", "google-maps"];
        let catalog = report_catalog_with(&names);

        let guide = plugin_guide(&[], Some(&catalog), "Add a row to my Google Sheets spreadsheet");

        assert!(guide.contains("Plugin `google-sheets` (not installed yet)"), "{guide}");
        assert!(!guide.contains("Plugin `duckdb` (not installed yet)"), "the six named plugins fill the list: {guide}");
        assert_eq!(guide.matches("(not installed yet)").count(), MAX_JOB_CATALOG_PLUGINS, "{guide}");
    }
}
