//! The builder prompt's dynamic section: the step types of installed plugins
//! and of catalog plugins that are not installed yet (the user is asked to
//! install those after the draft).

use graphrt_core::catalog::NodeDescriptor;
use graphrt_plugin::TriggerDescriptor;

use super::host::PluginState;
use super::models::{CatalogIndex, CatalogPlugin};
use super::placeholder::catalog_descriptor;
use super::risk::{self, PluginRisk};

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
/// Most steps listed per plugin; the job's own words pick them first.
const MAX_LISTED_STEPS: usize = 8;
/// Most plugins listed: the search asks for this many, and so many not installed ones are
/// listed. The prompt stays this size however many plugins there are.
pub(crate) const MAX_LISTED_PLUGINS: usize = 6;
/// Words of plugin names that say nothing about the service.
const GENERIC_NAME_WORDS: &[&str] = &["api", "app", "web", "mcp", "the", "and", "for", "with", "tool", "tools", "data"];

/// Catalog plugins a job asks for without naming them: "an Excel summary and a transactions
/// CSV" names neither `duckdb` nor `excel-csv` by its plugin name, and "last month's deck"
/// does not name `pptx-template`. Each entry is job words (English and Indonesian; a plural
/// `s` is matched too) and the plugins they select.
///
/// The prompts do not read this table when the marketplace search answers. Two things still do:
/// the offline fallback ([`named_catalog_names`]) and the report-job check (`is_report_job`).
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

/// Words of a job that ask for a check of its data.
const DATA_CHECK_WORDS: &[&str] = &[
    "qc",
    "duplikat",
    "duplikasi",
    "duplicate",
    "duplicates",
    "mismatch",
    "mismatches",
    "rekonsiliasi",
    "reconcile",
    "reconciliation",
    "null",
    "nulls",
];
/// Pairs of words of a job that ask for a check of its data ("quality check", "nilai kosong", "tidak cocok").
const DATA_CHECK_PHRASES: &[(&str, &[&str])] = &[
    ("quality", &["check", "checks", "control"]),
    ("kualitas", &["data"]),
    ("cek", &["kualitas"]),
    ("kontrol", &["kualitas"]),
    ("nilai", &["kosong"]),
    ("data", &["kosong", "validation"]),
    ("kolom", &["kosong"]),
    ("missing", &["value", "values"]),
    ("empty", &["value", "values"]),
    ("tidak", &["cocok"]),
    ("validasi", &["data"]),
];
/// The plugin that counts for the checks of a job that asks for them.
const DATA_CHECK_PLUGIN: &str = "duckdb";

/// Whether the job asks for checks of its data (duplicates, empty values, totals that must match, "QC"): those are
/// counted by `duckdb.query` and decided by `rule-check` (`agent_builder::data_qc`), so `duckdb` is listed for the
/// job whatever the search ranks ([`with_data_check_plugin`]).
///
/// @example "lakukan quality check (duplikat, nilai kosong, total tidak cocok)" is true; "summarize my inbox" is not.
pub(crate) fn asks_for_data_checks(job: &str) -> bool {
    let job_words = words(job);
    job_words.iter().any(|word| DATA_CHECK_WORDS.contains(&word.as_str()))
        || job_words.windows(2).any(|pair| {
            DATA_CHECK_PHRASES.iter().any(|(first, seconds)| pair[0] == *first && seconds.contains(&pair[1].as_str()))
        })
}

/// `hits` with the `duckdb` plugin of `catalog` in it when `job` asks for checks of its data and the search did not
/// rank it: the checks are counted with it, so the builder must see its fields.
pub(crate) fn with_data_check_plugin(
    mut hits: Vec<super::plugin_search::PluginHit>,
    job: &str,
    catalog: Option<&CatalogIndex>,
) -> Vec<super::plugin_search::PluginHit> {
    if !asks_for_data_checks(job) || hits.iter().any(|hit| hit.name == DATA_CHECK_PLUGIN) {
        return hits;
    }
    let Some(entry) = catalog.and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == DATA_CHECK_PLUGIN))
    else {
        return hits;
    };
    hits.insert(
        0,
        super::plugin_search::PluginHit {
            name: entry.name.clone(),
            version: Some(entry.version.clone()),
            score: None,
            reason: None,
            entry: Some(entry.clone()),
        },
    );
    hits
}

/// The catalog plugins the job's words ask for through [`CATALOG_ALIASES`], in table order (the
/// offline fallback and the report-job check; never the marketplace answer).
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
`env` or in the document, and leave fields such as `access_token` out. A plugin step's outputs are the ones its line lists \
(most have `data`, and `next_cursor` when listing; some name theirs, such as `results`): read them by those names, \
e.g. `{{#<node id>.data...#}}`, and never read an output the line does not list. Set only the fields the job needs: \
leave an optional field out (a folder, a file name, a limit) so the plugin's own default applies, unless the \
user asks for a specific value. Plugin steps that send, post, \
create, update or delete follow the approval rule above. The plugins listed are candidates: use one where it fits the job and leave out the ones that do not.";

/// The plugin section as the person's own words and the local matcher see it, without the
/// marketplace search: the offline fallback and what tests use.
pub fn installed_plugins_guide(job: &str) -> String {
    let catalog = super::active::current_catalog();
    let installed = super::active::current();
    let plugins = installed.as_ref().map(|snapshot| snapshot.plugins.as_slice()).unwrap_or_default();
    let hits = super::plugin_search::local_hits(job, plugins, catalog.as_deref(), MAX_LISTED_PLUGINS);
    let outcome = super::plugin_search::SearchOutcome { hits, source: super::plugin_search::SearchSource::Local };
    plugin_guide(plugins, catalog.as_deref(), job, &outcome, &[])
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

/// The plugins that go into the prompt for one job, installed ones first.
#[derive(Debug, Default)]
pub(super) struct Listing<'a> {
    /// Loaded plugins: those the search or the local matcher picked, and those the document
    /// being changed already uses. `true` when picked (not only used by the document).
    pub installed: Vec<(&'a PluginState, bool)>,
    /// Plugins from the catalog or the search that are not installed, best match first, with
    /// their steps.
    pub not_installed: Vec<CatalogPlugin>,
}

/// Which plugins to list for `job`: the search's hits (`outcome`, in its order), the installed
/// plugins `used` by the document, and the installed ones the local word matcher picks.
/// Installed plugins always stay in when they qualify; a plugin that was not picked is not
/// listed, so the section stays the same size however many plugins there are.
pub(super) fn listing<'a>(
    plugins: &'a [PluginState],
    catalog: Option<&CatalogIndex>,
    job: &str,
    outcome: &super::plugin_search::SearchOutcome,
    used: &[String],
) -> Listing<'a> {
    let loaded: Vec<&PluginState> =
        plugins.iter().filter(|plugin| plugin.is_loaded() && !plugin.descriptors.is_empty()).collect();
    let find_loaded = |name: &str| loaded.iter().copied().find(|plugin| plugin.name == name);
    let mut result = Listing::default();
    let mut add_installed = |plugin: &'a PluginState, picked: bool| match result
        .installed
        .iter_mut()
        .find(|(known, _)| known.name == plugin.name)
    {
        Some((_, was_picked)) => *was_picked |= picked,
        None => result.installed.push((plugin, picked)),
    };
    for hit in &outcome.hits {
        if let Some(plugin) = find_loaded(&hit.name) {
            add_installed(plugin, true);
        }
    }
    for name in used {
        if let Some(plugin) = find_loaded(name) {
            add_installed(plugin, false);
        }
    }
    for name in super::job_match::ranked_names(job, plugins, None, MAX_LISTED_PLUGINS) {
        if let Some(plugin) = find_loaded(&name) {
            add_installed(plugin, true);
        }
    }
    // A plugin the document already uses is listed whether or not it is installed or the search
    // found it for this message: a change to "also send the file" needs the plugin's other steps
    // (`whatsapp-web.send_file` next to the `send_message` the document has), and a search for
    // the words of the change alone does not always return the plugin.
    let used_from_catalog = used
        .iter()
        .filter(|name| find_loaded(name).is_none())
        .filter_map(|name| catalog.and_then(|catalog| catalog.plugins.iter().find(|entry| &entry.name == name)))
        .map(|entry| (entry.name.clone(), Some(entry)));
    let from_hits = outcome.hits.iter().map(|hit| {
        let from_catalog = catalog.and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == hit.name));
        (hit.name.clone(), from_catalog.or(hit.entry.as_ref()))
    });
    for (name, entry) in used_from_catalog.chain(from_hits) {
        if result.not_installed.len() >= MAX_LISTED_PLUGINS
            || find_loaded(&name).is_some()
            || result.not_installed.iter().any(|listed| listed.name == name)
        {
            continue;
        }
        let Some(entry) = entry else { continue };
        let mut entry = entry.clone();
        if entry.nodes.is_empty() {
            entry.nodes = entry.node_kinds.iter().map(super::models::CatalogNodeKind::to_node).collect();
        }
        if !entry.nodes.is_empty() && super::runs_on_this_graphrt(&entry) {
            result.not_installed.push(entry);
        }
    }
    result
}

/// The section for the plugins in `listing`, or an empty string when there are none: installed
/// plugins with their steps, then the catalog ones that are not installed, with the steps the
/// job's words ask for first (at most [`MAX_LISTED_STEPS`] each; every step of a plugin the
/// document already `used`).
pub(crate) fn plugin_guide(
    plugins: &[PluginState],
    catalog: Option<&CatalogIndex>,
    job: &str,
    outcome: &super::plugin_search::SearchOutcome,
    used: &[String],
) -> String {
    let listing = listing(plugins, catalog, job, outcome, used);
    if listing.installed.is_empty() && listing.not_installed.is_empty() {
        return String::new();
    }
    let job_words = words(job);
    let mut section = SECTION_HEADER.to_owned();
    for (plugin, _) in &listing.installed {
        section.push_str(&format!(
            "\n  Plugin `{}`{}: {}",
            plugin.name,
            risk_of(catalog, &plugin.name).as_ref().and_then(risk::prompt_marker).map(bracketed).unwrap_or_default(),
            one_line(&plugin.description, MAX_DESCRIPTION_CHARS)
        ));
        let every_step = used.contains(&plugin.name);
        let chosen =
            steps_for_job(&plugin.descriptors, |d| (d.kind.to_string(), d.title.to_string()), &job_words, every_step);
        for descriptor in &chosen {
            section.push_str(&format!(
                "\n  - `{}`",
                describe_node(descriptor, &plugin.permissions.env, INSTALLED_DETAIL, &job_words)
            ));
        }
        if plugin.descriptors.len() > chosen.len() {
            section
                .push_str(&format!("\n  - and {} more steps of this plugin", plugin.descriptors.len() - chosen.len()));
        }
        section.push_str(&trigger_lines(&plugin.name, &plugin.triggers));
    }
    for entry in &listing.not_installed {
        section.push_str(&format!(
            "\n  Plugin `{}` (not installed yet){}: {}",
            entry.name,
            risk::prompt_marker(&entry_risk(entry)).map(bracketed).unwrap_or_default(),
            one_line(&entry.description, MAX_DESCRIPTION_CHARS)
        ));
        // Every step of a plugin the document already uses, as for an installed one.
        let every_step = used.contains(&entry.name);
        let nodes = steps_for_job(&entry.nodes, |n| (n.kind.clone(), n.title.clone()), &job_words, every_step);
        for node in &nodes {
            let descriptor = catalog_descriptor(node, &entry.name);
            section.push_str(&format!(
                "\n  - `{}`",
                describe_node(&descriptor, &entry.permissions.env, CATALOG_DETAIL, &job_words)
            ));
        }
        if entry.nodes.len() > nodes.len() {
            section.push_str(&format!("\n  - and {} more steps of this plugin", entry.nodes.len() - nodes.len()));
        }
    }
    section
}

/// The cautions of a catalog entry (see `risk.rs`).
fn entry_risk(entry: &CatalogPlugin) -> PluginRisk {
    risk::of_entry(entry)
}

/// The cautions the catalog has for the plugin `name`, when it lists it.
fn risk_of(catalog: Option<&CatalogIndex>, name: &str) -> Option<PluginRisk> {
    catalog.and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == name)).map(entry_risk)
}

/// " [marker]", as it follows a plugin's name in the section.
fn bracketed(marker: String) -> String {
    format!(" [{marker}]")
}

/// ", EXPERIMENTAL" for the note's line of an experimental plugin, else nothing.
fn note_tag(risk: Option<&PluginRisk>) -> &'static str {
    if risk.is_some_and(|risk| risk.experimental) {
        ", EXPERIMENTAL"
    } else {
        ""
    }
}

/// Longest help of one field, for the steps the job's words ask for.
const MAX_FIELD_HELP_CHARS: usize = 110;

/// Longest description of one output in a step's line.
const MAX_OUTPUT_DESCRIPTION_CHARS: usize = 120;

/// Descriptions every generated plugin step carries, which say nothing about the data.
fn is_generic_output(description: &str) -> bool {
    description == "API result" || description.starts_with("Cursor for the next page")
}

/// Most step kinds named per plugin in the note.
const MAX_NOTE_STEPS: usize = 4;

/// The note placed in the request itself: the plugins that may fit the job, installed ones
/// first, or `None` when there are none.
///
/// They are candidates, not orders: the service ranks by meaning and a plugin that has nothing to
/// do with the job can still rank in the first few (scores of 0.44 to 0.61 for unrelated
/// plugins were seen), so the model is told to use one only where it fits. A local match says
/// so too, because a match by words alone is looser.
pub(crate) fn plugin_note(
    plugins: &[PluginState],
    catalog: Option<&CatalogIndex>,
    job: &str,
    outcome: &super::plugin_search::SearchOutcome,
) -> Option<String> {
    let listing = listing(plugins, catalog, job, outcome, &[]);
    let job_words = words(job);
    let display_name = |name: &str| {
        catalog
            .and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == name))
            .and_then(|entry| entry.display_name.clone())
            .map(|display| format!(" ({display})"))
            .unwrap_or_default()
    };
    let mut lines: Vec<String> = Vec::new();
    let mut lists_experimental = false;
    for (plugin, picked) in &listing.installed {
        if *picked {
            let plugin_risk = risk_of(catalog, &plugin.name);
            lists_experimental |= plugin_risk.as_ref().is_some_and(|risk| risk.experimental);
            let steps =
                steps_for_job(&plugin.descriptors, |d| (d.kind.to_string(), d.title.to_string()), &job_words, false);
            let kinds = steps.iter().take(MAX_NOTE_STEPS).map(|d| format!("`{}` ({})", d.kind, d.title));
            lines.push(format!(
                "- `{}`{}, installed{}: steps {}",
                plugin.name,
                display_name(&plugin.name),
                note_tag(plugin_risk.as_ref()),
                kinds.collect::<Vec<_>>().join(", ")
            ));
        }
    }
    for entry in &listing.not_installed {
        let steps = steps_for_job(&entry.nodes, |n| (n.kind.clone(), n.title.clone()), &job_words, false);
        let kinds = steps.iter().take(MAX_NOTE_STEPS).map(|n| format!("`{}` ({})", n.kind, n.title));
        let title = entry.display_name.as_deref().map(|display| format!(" ({display})")).unwrap_or_default();
        let plugin_risk = entry_risk(entry);
        lists_experimental |= plugin_risk.experimental;
        lines.push(format!(
            "- `{}`{title}, not installed yet{}: steps {}",
            entry.name,
            note_tag(Some(&plugin_risk)),
            kinds.collect::<Vec<_>>().join(", ")
        ));
    }
    if lines.is_empty() {
        return None;
    }
    let opening = match outcome.source {
        super::plugin_search::SearchSource::Local => {
            "Plugins whose words match this job (matched by words only, so a match can be loose). Use one only where it \
             really fits the job:"
        }
        _ => {
            "Plugins from the Graphrt marketplace that may fit this job, best match first. They are candidates: the \
             first ones usually fit, but some may have nothing to do with the job, so use one only where it really \
             fits and ignore the rest:"
        }
    };
    // Said only when an experimental plugin is listed, so every other job's request is unchanged.
    let experimental_rule = if lists_experimental { format!(" {}", risk::PROMPT_RULE) } else { String::new() };
    Some(format!(
        "{opening}\n{}\nWhere a plugin fits a part of the job, use its steps (the kind as the node `type`) in place of \
         an `http-request`: a plugin step needs no address and no key written into the document. A plugin marked \
         \"not installed yet\" is still the right choice: the app asks the person to install it, and your opening \
         sentence says so. If none of them fits, use none and do not force one. Never write a host, IP number or \
         URL the person did not give you or a plugin does not own; if no plugin covers a part, read the address \
         from an `env` value and ask under Questions. If the data could come from more than one place (a plugin, \
         an API, a file, WhatsApp, email), ask which under Questions instead of assuming.{experimental_rule}",
        lines.join("\n")
    ))
}

/// Names of the catalog plugins `job` names or asks for through an alias, best match first:
/// the offline plugin search's second matcher, used only when the marketplace search is not.
pub(crate) fn named_catalog_names(catalog: &CatalogIndex, job: &str) -> Vec<String> {
    let entries: Vec<&CatalogPlugin> = catalog
        .plugins
        .iter()
        .filter(|entry| !entry.nodes.is_empty())
        .filter(|entry| super::runs_on_this_graphrt(entry))
        .collect();
    named_by_job(entries, &words(job), &plugins_aliased_by(job)).into_iter().map(|entry| entry.name.clone()).collect()
}

/// The catalog plugins whose name the job uses, then those its words ask for (`aliased`,
/// see [`plugins_aliased_by`]); best match first, at most [`MAX_JOB_CATALOG_PLUGINS`].
///
/// @example a job "summarize a Wikipedia page" names `wikipedia`
fn named_by_job<'a>(plugins: Vec<&'a CatalogPlugin>, job_words: &[String], aliased: &[&str]) -> Vec<&'a CatalogPlugin> {
    let mut scored: Vec<(usize, bool, usize, &CatalogPlugin)> = Vec::new();
    for (position, entry) in plugins.into_iter().enumerate() {
        let name_words = words(&format!("{} {}", entry.name, entry.display_name.as_deref().unwrap_or_default()));
        let matches = name_words
            .iter()
            .filter(|word| word.chars().count() >= 3 && !GENERIC_NAME_WORDS.contains(&word.as_str()))
            .filter(|word| has_word(job_words, word))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let is_aliased = aliased.contains(&entry.name.as_str());
        if matches > 0 || is_aliased {
            scored.push((matches, is_aliased, position, entry));
        }
    }
    // Named plugins first (most words first), then the aliased ones, then catalog order.
    scored.sort_by_key(|(matches, is_aliased, position, _)| {
        (std::cmp::Reverse(*matches), std::cmp::Reverse(*is_aliased), *position)
    });
    scored.into_iter().take(MAX_JOB_CATALOG_PLUGINS).map(|(_, _, _, entry)| entry).collect()
}

/// Up to [`MAX_LISTED_STEPS`] of `steps` (all of them when `every_step`): those sharing a word
/// with the job first, then in the plugin's own order, which groups related steps.
/// `kind_and_title` reads a step's kind and title.
fn steps_for_job<'a, T>(
    steps: &'a [T],
    kind_and_title: impl Fn(&T) -> (String, String),
    job_words: &[String],
    every_step: bool,
) -> Vec<&'a T> {
    let shares_a_word = |step: &T| {
        let (kind, title) = kind_and_title(step);
        step_shares_a_word(&kind, &title, job_words)
    };
    let (mut chosen, rest): (Vec<usize>, Vec<usize>) =
        (0..steps.len()).partition(|&index| shares_a_word(&steps[index]));
    chosen.extend(rest);
    if !every_step {
        chosen.truncate(MAX_LISTED_STEPS);
    }
    chosen.sort_unstable();
    chosen.into_iter().map(|index| &steps[index]).collect()
}

/// Whether a step's operation or title shares a word of three letters or more with the job.
fn step_shares_a_word(kind: &str, title: &str, job_words: &[String]) -> bool {
    let operation = kind.split_once('.').map_or(kind, |(_, operation)| operation);
    words(&format!("{operation} {title}")).iter().any(|word| word.chars().count() >= 3 && has_word(job_words, word))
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
fn describe_node(
    descriptor: &NodeDescriptor,
    configured_env: &[String],
    detail: Detail,
    job_words: &[String],
) -> String {
    let mut line = format!("{}` ({})", descriptor.kind, descriptor.title);
    let description = one_line(&descriptor.description, detail.max_description_chars);
    if !description.is_empty() {
        line.push_str(&format!(": {description}"));
    }
    // A step the job's own words ask for says what each field wants ("a phone number with its
    // country code"): the draft fills those fields, and a form it cannot see is a failed run.
    let with_help = step_shares_a_word(&descriptor.kind, &descriptor.title, job_words);
    let fields = config_fields(&descriptor.config_schema, configured_env, detail.max_fields, with_help);
    if !fields.is_empty() {
        line.push_str(&format!(" Fields (* required): {}.", fields.join(", ")));
    }
    // An output's description says what its items hold ("Places: {name, phone, address, rating}"):
    // without it the step after cannot know which fields to read, and used the name alone.
    let outputs: Vec<String> = descriptor
        .outputs
        .iter()
        .map(|output| {
            let about = one_line(&output.description, MAX_OUTPUT_DESCRIPTION_CHARS);
            if about.is_empty() || is_generic_output(&about) {
                output.name.clone()
            } else {
                format!("{} ({about})", output.name)
            }
        })
        .collect();
    if !outputs.is_empty() {
        line.push_str(&format!(" Outputs: {}.", outputs.join(", ")));
    }
    line
}

/// `name*` / `name (type)` per schema property (required ones first), leaving out fields the app
/// configures (a property named like the end of a requested env variable,
/// e.g. `phone_number_id` for `WHATSAPP_PHONE_NUMBER_ID`, and `access_token`).
fn config_fields(
    schema: &serde_json::Value,
    configured_env: &[String],
    max_fields: usize,
    with_help: bool,
) -> Vec<String> {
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
            // A number's bounds are part of its type: "integer 1 to 100".
            let bounds = match (property.get("minimum"), property.get("maximum")) {
                (Some(minimum), Some(maximum)) if minimum.is_number() && maximum.is_number() => {
                    format!(" {minimum} to {maximum}")
                }
                _ => String::new(),
            };
            let help = property
                .get("description")
                .and_then(serde_json::Value::as_str)
                .filter(|_| with_help)
                .map(|description| one_line(description, MAX_FIELD_HELP_CHARS))
                .filter(|description| !description.is_empty())
                .map(|description| format!(": {description}"))
                .unwrap_or_default();
            format!("{name}{marker} ({type_name}{bounds}{help})")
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
    use crate::plugins::models::CatalogNode;

    /// The guide for `job` from the local matcher alone (no marketplace search).
    fn local_guide(catalog: &CatalogIndex, job: &str) -> String {
        let hits = crate::plugins::plugin_search::local_hits(job, &[], Some(catalog), MAX_LISTED_PLUGINS);
        let outcome = crate::plugins::plugin_search::SearchOutcome {
            hits,
            source: crate::plugins::plugin_search::SearchSource::Local,
        };
        plugin_guide(&[], Some(catalog), job, &outcome, &[])
    }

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

    /// A change to an agent whose plugins are not installed yet: the search for the words of the
    /// change found nothing, and the plugin the document uses is listed all the same.
    #[test]
    fn a_plugin_the_document_uses_is_listed_for_a_change_although_not_installed_and_not_found() {
        let catalog = crate::plugins::tests::maps_whatsapp_catalog();
        let nothing_found = crate::plugins::plugin_search::SearchOutcome {
            hits: Vec::new(),
            source: crate::plugins::plugin_search::SearchSource::Service,
        };
        let used = vec!["whatsapp-web".to_owned()];
        let guide = plugin_guide(&[], Some(&catalog), "saya mau kirim file juga", &nothing_found, &used);
        assert!(guide.contains("Plugin `whatsapp-web` (not installed yet)"), "{guide}");
        assert!(
            guide.contains("`whatsapp-web.send_message`") && guide.contains("`whatsapp-web.get_status`"),
            "{guide}"
        );
        assert!(!guide.contains("google-maps-scraper"), "only what the document uses: {guide}");
        assert_eq!(plugin_guide(&[], Some(&catalog), "saya mau kirim file juga", &nothing_found, &[]), "");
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

        let guide = local_guide(&catalog, "Look up the Wikipedia page summary for Jakarta");

        assert!(guide.contains("Plugin `wikipedia` (not installed yet)"), "{guide}");
        assert!(guide.contains("`wikipedia.get_summary` (Get page summary)"), "{guide}");
        assert!(!guide.contains("service7-api.list_items_0"), "{guide}");
        assert!(!guide.contains("Other plugins in the catalog"), "no list of the whole catalog: {guide}");
        // 150 plugins stay far below what a model reads (all steps were ~130,000 tokens).
        assert!(guide.len() < 3_000, "{} bytes", guide.len());
    }

    #[test]
    fn a_catalog_plugin_that_needs_a_newer_graphrt_is_never_offered() {
        let mut catalog = large_catalog(0);
        catalog.plugins[0].min_graphrt_version = Some("99.0.0".into());
        let job = "Look up the Wikipedia page summary for Jakarta";

        let guide = local_guide(&catalog, job);
        let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
        let mut registry = graphrt_core::Registry::with_builtins();
        crate::plugins::placeholder::register_placeholders(&mut registry, &catalog);

        assert!(!guide.contains("wikipedia"), "{guide}");
        assert!(operations.iter().all(|operation| !operation.kind.starts_with("wikipedia.")));
        assert!(!registry.contains("wikipedia.get_summary"), "a draft using it does not compile");

        catalog.plugins[0].min_graphrt_version = Some(crate::plugins::catalog::GRAPHRT_RUNTIME_VERSION.into());
        assert!(local_guide(&catalog, job).contains("Plugin `wikipedia` (not installed yet)"));
    }

    #[test]
    fn a_job_that_names_no_plugin_lists_none_of_the_catalog() {
        let catalog = large_catalog(3);

        let guide = local_guide(&catalog, "Write a polite reply to a complaint");

        assert_eq!(guide, "", "no plugin is listed for a job no plugin fits");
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

        let guide = local_guide(&catalog, "Show me a random Wikipedia article");

        assert!(guide.contains("`wikipedia.op_37` (Random article)"), "{guide}");
        assert!(guide.contains("and 32 more steps of this plugin"), "{guide}");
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

        let guide = local_guide(&catalog, "Add a row to my Google Sheets spreadsheet");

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
            let guide = local_guide(&catalog, job);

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

        let guide = local_guide(&catalog, "Add a row to my Google Sheets spreadsheet");

        assert!(guide.contains("Plugin `google-sheets` (not installed yet)"), "{guide}");
        assert!(!guide.contains("Plugin `duckdb` (not installed yet)"), "the six named plugins fill the list: {guide}");
        assert_eq!(guide.matches("(not installed yet)").count(), MAX_JOB_CATALOG_PLUGINS, "{guide}");
    }
}
