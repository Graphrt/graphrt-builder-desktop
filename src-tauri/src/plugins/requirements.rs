//! What an agent's workflow needs from plugins (screens 03 and 04 show it inline in the
//! build chat). CONTRACT: implemented by the backend owner; the frontend reads it through
//! `list_agent_plugin_requirements`. Mirrors `src/api/pluginRequirementTypes.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::display_name::resolve_display_name;
use super::host::PluginState;
use super::models::{CatalogIndex, InstallRecord, PluginConfigStatus, PluginPermissions, SettingDeclaration};
use super::setting_spec;
use crate::credentials::CredentialStore;
use crate::error::AppResult;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementPermissions {
    pub network: bool,
    pub secrets: bool,
    /// Every setting the plugin reads, secrets included.
    pub env: Vec<String>,
    /// The settings of `env` that hold a key, token or password (see `setting_spec::profile`).
    /// The rest are plain settings (limits, versions, folders, switches) and are shown as such.
    pub secret_env: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRequirement {
    pub name: String,
    /// What people see (see `display_name.rs`): catalog, then install record, then humanized.
    pub display_name: String,
    pub description: String,
    pub used_by_steps: Vec<String>,
    pub permissions: RequirementPermissions,
    pub needs_browser: bool,
    pub warning: Option<String>,
    /// The catalog marks the plugin experimental: not fully tested, may break (see `risk.rs`).
    pub experimental: bool,
    /// `medium` or `high` when using the plugin may break the terms of the service it talks to.
    pub tos_risk: Option<String>,
    /// One or two sentences on the risk, when there is something to warn about.
    pub risk_note: Option<String>,
    /// The plugin only works on the person's own computer (never on a server).
    pub desktop_only: bool,
    /// Why, in one sentence, when the catalog says.
    pub desktop_only_reason: Option<String>,
    pub installed: bool,
    pub trusted: bool,
    pub trust_not_needed: bool,
    pub missing_config: Vec<String>,
    /// The settings of `missing_config` with their label, help and kind, for the form.
    pub missing_settings: Vec<PluginConfigStatus>,
    pub browser_ready: bool,
    /// Runs on Node, so it needs the plugin runtime (true for every catalog plugin).
    pub needs_node_runtime: bool,
    /// The plugin runtime is installed (always true when not needed).
    pub node_runtime_ready: bool,
    /// The plugin only works with a linked account session (WhatsApp Web by QR code).
    pub needs_session: bool,
    /// The session is known to be linked (always true when not needed). A session never
    /// checked counts as not linked.
    pub session_linked: bool,
    pub ready: bool,
}

/// A setting a plugin reads only in some of its node kinds.
struct NodeScopedSetting {
    variable: &'static str,
    /// The node kinds that cannot run without it.
    needed_by_kinds: &'static [&'static str],
}

/// Settings that block "ready" only when the agent uses a node kind that needs them. A
/// setting's declaration (see `setting_spec.rs`) says required or not for the whole plugin,
/// so the known per-node cases are listed here (taken from each plugin's README and operation
/// code). Every setting still shows and stays editable in Connections.
const NODE_SCOPED_SETTINGS: &[NodeScopedSetting] = &[NodeScopedSetting {
    // Sending, media and the business profile use the phone number id; only template
    // management and listing phone numbers address the WhatsApp Business Account.
    variable: "WHATSAPP_BUSINESS_ACCOUNT_ID",
    needed_by_kinds: &[
        "whatsapp-api.list_templates",
        "whatsapp-api.create_template",
        "whatsapp-api.delete_template",
        "whatsapp-api.list_phone_numbers",
    ],
}];

/// Whether `variable` must be set before an agent using `used_kinds` can run: its
/// declaration (else its name) says it is required, and a step that needs it is used.
fn is_required_setting(variable: &str, used_kinds: &[String], declarations: &[SettingDeclaration]) -> bool {
    if !setting_spec::profile(variable, declarations).required {
        return false;
    }
    match NODE_SCOPED_SETTINGS.iter().find(|setting| setting.variable == variable) {
        Some(setting) => used_kinds.iter().any(|kind| setting.needed_by_kinds.contains(&kind.as_str())),
        None => true,
    }
}

/// The steps and node kinds of one plugin that a workflow uses.
struct PluginUsage {
    plugin_name: String,
    step_titles: Vec<String>,
    node_kinds: Vec<String>,
}

/// Where [`plugin_requirements`] reads plugin state from.
pub(crate) struct RequirementSources<'a> {
    /// Installed plugin folders (loaded or not).
    pub installed: &'a [PluginState],
    pub install_records: &'a BTreeMap<String, InstallRecord>,
    /// The catalog, when fetched or saved; describes plugins that are not installed.
    pub catalog: Option<&'a CatalogIndex>,
    pub credentials: &'a CredentialStore,
    /// Whether Chromium is ready for the named plugin.
    pub browser_ready: &'a dyn Fn(&str) -> bool,
    /// Whether the plugin runtime (Node) is installed.
    pub node_runtime_ready: bool,
    /// For plugins that need a linked account session (see `session.rs`): whether it is
    /// known to be linked. `None` for plugins without a session.
    pub session_linked: &'a dyn Fn(&str) -> Option<bool>,
    /// Settings the runs get without the keychain (an imported project's `plugin_env`, see
    /// `run_env`): they count as set.
    pub run_values: &'a super::run_env::PluginEnv,
}

/// One requirement per plugin whose node kinds `flow_yaml` uses, in the order
/// the plugins first appear. A node kind belongs to a plugin when an installed
/// plugin or a catalog entry declares it, or by its `<plugin>.` prefix.
/// An unreadable document needs nothing (its problems are reported elsewhere).
///
/// # Errors
/// `Credentials` when the keychain cannot be read.
pub(crate) fn plugin_requirements(
    flow_yaml: &str,
    sources: &RequirementSources<'_>,
) -> AppResult<Vec<PluginRequirement>> {
    let Ok(workflow) = graphrt_core::Workflow::parse(flow_yaml) else { return Ok(Vec::new()) };
    let mut usages: Vec<PluginUsage> = Vec::new();
    for node in &workflow.graph.nodes {
        let Some(plugin_name) = plugin_of_kind(&node.kind, sources) else { continue };
        let step_title = node.title.as_deref().map(str::trim).filter(|title| !title.is_empty()).unwrap_or(&node.id);
        let usage_index = match usages.iter().position(|usage| usage.plugin_name == plugin_name) {
            Some(index) => index,
            None => {
                usages.push(PluginUsage { plugin_name, step_titles: Vec::new(), node_kinds: Vec::new() });
                usages.len() - 1
            }
        };
        let usage = &mut usages[usage_index];
        usage.step_titles.push(step_title.to_owned());
        if !usage.node_kinds.contains(&node.kind) {
            usage.node_kinds.push(node.kind.clone());
        }
    }
    usages.into_iter().map(|usage| requirement(usage, sources)).collect()
}

/// The plugin a node kind belongs to; `None` for the app's own kinds.
fn plugin_of_kind(kind: &str, sources: &RequirementSources<'_>) -> Option<String> {
    if let Some(plugin) = sources.installed.iter().find(|plugin| plugin.declares_kind(kind)) {
        return Some(plugin.name.clone());
    }
    let in_catalog = sources
        .catalog
        .and_then(|catalog| catalog.plugins.iter().find(|entry| entry.nodes.iter().any(|node| node.kind == kind)));
    if let Some(entry) = in_catalog {
        return Some(entry.name.clone());
    }
    let (prefix, _) = kind.split_once('.')?;
    graphrt_plugin::is_valid_name(prefix).then(|| prefix.to_owned())
}

fn requirement(usage: PluginUsage, sources: &RequirementSources<'_>) -> AppResult<PluginRequirement> {
    let PluginUsage { plugin_name, step_titles: used_by_steps, node_kinds } = usage;
    let name = plugin_name.as_str();
    let state = sources.installed.iter().find(|plugin| plugin.name == name && plugin.is_loaded());
    // A sideloaded plugin is not the catalog plugin of the same name: ignore that entry.
    let is_local = sources.install_records.get(name).is_some_and(InstallRecord::is_local);
    let entry = sources
        .catalog
        .filter(|_| !is_local)
        .and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == name));
    let permissions = match (state, entry) {
        (Some(state), _) => state.permissions.clone(),
        (None, Some(entry)) => PluginPermissions::from(&entry.permissions),
        (None, None) => PluginPermissions::default(),
    };
    let description = state
        .map(|state| state.description.clone())
        .filter(|description| !description.trim().is_empty())
        .or_else(|| entry.map(|entry| entry.description.clone()))
        .unwrap_or_default();
    let recorded_browser = sources.install_records.get(name).is_some_and(|record| record.needs_browser);
    let needs_browser = recorded_browser || entry.is_some_and(|entry| entry.needs_browser);
    // The installed plugin's own file first, then the catalog's entry for what it leaves out.
    let declarations = setting_spec::merged(
        state.map(|state| state.settings.as_slice()).unwrap_or_default(),
        entry.map(|entry| entry.settings.as_slice()).unwrap_or_default(),
    );
    let given = sources.run_values.get(name);
    let missing_settings = missing_settings(name, &permissions.env, &node_kinds, &declarations, sources.credentials)?
        .into_iter()
        .filter(|setting| !given.is_some_and(|values| values.contains_key(&setting.name)))
        .collect::<Vec<_>>();
    let missing_config: Vec<String> = missing_settings.iter().map(|setting| setting.name.clone()).collect();
    let installed = state.is_some();
    let trusted = state.is_some_and(|state| state.trusted);
    // Settings and plaintext secrets only reach trusted plugins (see `host.rs`).
    let trust_not_needed = !permissions.secrets && permissions.env.is_empty();
    let browser_ready = !needs_browser || (sources.browser_ready)(name);
    // Installed plugins say whether they run on Node; every catalog plugin does.
    let needs_node_runtime =
        sources.installed.iter().find(|plugin| plugin.name == name).is_none_or(|plugin| plugin.needs_node);
    let node_runtime_ready = !needs_node_runtime || sources.node_runtime_ready;
    let session_state = (sources.session_linked)(name);
    let needs_session = session_state.is_some();
    let session_linked = session_state.unwrap_or(true);
    let ready = installed
        && (trusted || trust_not_needed)
        && missing_config.is_empty()
        && browser_ready
        && node_runtime_ready
        && session_linked;
    let display_name = resolve_display_name(
        name,
        [
            entry.and_then(|entry| entry.display_name.as_deref()),
            sources.install_records.get(name).and_then(|record| record.display_name.as_deref()),
        ],
    );
    let secret_env: Vec<String> = permissions
        .env
        .iter()
        .filter(|variable| setting_spec::profile(variable, &declarations).is_secret())
        .cloned()
        .collect();
    let risk = entry
        .map(|entry| super::risk::of_entry(entry, needs_session))
        .unwrap_or_else(|| super::risk::PluginRisk { desktop_only: needs_session, ..Default::default() });
    Ok(PluginRequirement {
        name: name.to_owned(),
        display_name,
        description,
        used_by_steps,
        permissions: RequirementPermissions {
            network: permissions.network,
            secrets: permissions.secrets,
            env: permissions.env,
            secret_env,
        },
        needs_browser,
        warning: entry.and_then(|entry| entry.warning.clone()).filter(|warning| !warning.trim().is_empty()),
        experimental: risk.experimental,
        tos_risk: risk.tos_risk,
        risk_note: risk.note,
        desktop_only: risk.desktop_only,
        desktop_only_reason: risk.desktop_only_reason,
        installed,
        trusted,
        trust_not_needed,
        missing_config,
        missing_settings,
        browser_ready,
        needs_node_runtime,
        node_runtime_ready,
        needs_session,
        session_linked,
        ready,
    })
}

/// Required variables (see [`is_required_setting`]) with no value in the keychain.
fn missing_settings(
    plugin: &str,
    requested: &[String],
    used_kinds: &[String],
    declarations: &[SettingDeclaration],
    credentials: &CredentialStore,
) -> AppResult<Vec<PluginConfigStatus>> {
    let mut missing = Vec::new();
    for variable in requested.iter().filter(|variable| is_required_setting(variable, used_kinds, declarations)) {
        if !credentials.has_plugin_config(plugin, variable)? {
            missing.push(setting_spec::profile(variable, declarations).status(variable, None));
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod optional_setting_tests {
    use super::{is_required_setting, setting_spec};

    fn kinds(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn whatsapp_business_account_id_is_required_only_by_template_and_account_nodes() {
        let sending = kinds(&["whatsapp-api.send_text", "whatsapp-api.send_template", "whatsapp-api.send_media"]);
        assert!(!is_required_setting("WHATSAPP_BUSINESS_ACCOUNT_ID", &sending, &[]));
        assert!(is_required_setting("WHATSAPP_ACCESS_TOKEN", &sending, &[]));
        assert!(is_required_setting("WHATSAPP_PHONE_NUMBER_ID", &sending, &[]));
        assert!(!is_required_setting("WHATSAPP_GRAPH_VERSION", &sending, &[]));

        for management in
            ["whatsapp-api.list_templates", "whatsapp-api.create_template", "whatsapp-api.list_phone_numbers"]
        {
            let used = kinds(&["whatsapp-api.send_text", management]);
            assert!(is_required_setting("WHATSAPP_BUSINESS_ACCOUNT_ID", &used, &[]), "{management}");
        }
    }

    #[test]
    fn unlisted_settings_stay_required_whatever_nodes_are_used() {
        assert!(is_required_setting("META_PAGE_ID", &[], &[]));
        assert!(is_required_setting("X_CLIENT_SECRET", &kinds(&["x-api.create_post"]), &[]));
        assert!(!is_required_setting("META_GRAPH_VERSION", &[], &[]));
    }

    /// The report that started this: six limits with defaults blocked the test run while the
    /// one folder the plugin cannot work without was folded away as optional.
    #[test]
    fn a_declaration_decides_over_the_name() {
        let declarations = setting_spec::parse_declarations(&serde_json::json!([
            { "name": "DOCUMENT_TEMPLATES_OUTPUT_DIR", "kind": "folder", "required": true },
            { "name": "DOCUMENT_TEMPLATES_MAX_PAGES", "kind": "number", "required": true, "default": 200 },
            { "name": "DOCUMENT_TEMPLATES_NEW_THING", "kind": "text" },
        ]));
        let used = kinds(&["document-templates.render_pdf"]);
        // By its name a folder is optional; the plugin says it is needed.
        assert!(!is_required_setting("DOCUMENT_TEMPLATES_OUTPUT_DIR", &used, &[]));
        assert!(is_required_setting("DOCUMENT_TEMPLATES_OUTPUT_DIR", &used, &declarations));
        // A default wins over `required: true`.
        assert!(!is_required_setting("DOCUMENT_TEMPLATES_MAX_PAGES", &used, &declarations));
        // Declared without `required`: not asked for, although the name alone would be.
        assert!(is_required_setting("DOCUMENT_TEMPLATES_NEW_THING", &used, &[]));
        assert!(!is_required_setting("DOCUMENT_TEMPLATES_NEW_THING", &used, &declarations));
    }
}

#[cfg(test)]
mod card_tests {
    use std::collections::BTreeMap;

    use super::{plugin_requirements, PluginRequirement, RequirementSources};
    use crate::credentials::CredentialStore;
    use crate::plugins::models::CatalogIndex;

    /// The two experimental plugins as the marketplace publishes them, and the two official
    /// ones with the settings their catalog entries list.
    fn catalog() -> CatalogIndex {
        let mut catalog = crate::plugins::tests::maps_whatsapp_catalog();
        let official = serde_json::json!({ "schema": 1, "plugins": [
            { "name": "google-maps-platform", "version": "0.1.0", "status": "beta", "tos_risk": "none",
              "status_reason": "Official API, unit-tested.",
              "tarball_url": "https://plugins.example.test/google-maps-platform-0.1.0.tar.gz", "sha256": "a".repeat(64),
              "permissions": { "network": true, "secrets": true, "env": [
                  "GOOGLE_MAPS_API_KEY", "GOOGLE_MAPS_TOOL_MAX_MATRIX_ELEMENTS", "GOOGLE_MAPS_TOOL_ALLOW_EXPENSIVE_FIELDS"] },
              "nodes": [{ "kind": "google-maps-platform.search_text", "title": "Search places" }] },
            { "name": "whatsapp-api", "version": "0.5.0", "status": "stable", "tos_risk": "low",
              "tarball_url": "https://plugins.example.test/whatsapp-api-0.5.0.tar.gz", "sha256": "b".repeat(64),
              "permissions": { "network": true, "secrets": true, "env": [
                  "WHATSAPP_ACCESS_TOKEN", "WHATSAPP_GRAPH_VERSION", "WHATSAPP_TOOL_SEND_RATE_LIMIT",
                  "WHATSAPP_TOOL_ALLOW_SEND", "WHATSAPP_TOOL_RECIPIENT_ALLOWLIST"] },
              "nodes": [{ "kind": "whatsapp-api.send_text", "title": "Send text" }] },
        ]});
        let official = crate::plugins::catalog::parse_catalog(&serde_json::to_vec(&official).unwrap()).unwrap();
        catalog.plugins.extend(official.plugins);
        catalog
    }

    const FLOW: &str = "\
graph:
  nodes:
    - { id: start, type: start }
    - { id: scrape, type: google-maps-scraper.search, title: Search Google Maps }
    - { id: places, type: google-maps-platform.search_text, title: Search places }
    - { id: personal, type: whatsapp-web.send_message, title: Send from my WhatsApp }
    - { id: business, type: whatsapp-api.send_text, title: Send from the business number }
    - { id: end, type: end }
  edges:
    - { source: start, target: scrape }
    - { source: scrape, target: places }
    - { source: places, target: personal }
    - { source: personal, target: business }
    - { source: business, target: end }
";

    fn requirements() -> Vec<PluginRequirement> {
        let catalog = catalog();
        let credentials = CredentialStore::in_memory();
        let records = BTreeMap::new();
        let run_values = BTreeMap::new();
        let sources = RequirementSources {
            installed: &[],
            install_records: &records,
            catalog: Some(&catalog),
            credentials: &credentials,
            browser_ready: &|_| false,
            node_runtime_ready: true,
            session_linked: &|plugin| crate::plugins::session::needs_session(plugin).then_some(false),
            run_values: &run_values,
        };
        plugin_requirements(FLOW, &sources).unwrap()
    }

    fn named<'a>(requirements: &'a [PluginRequirement], name: &str) -> &'a PluginRequirement {
        requirements.iter().find(|requirement| requirement.name == name).unwrap_or_else(|| panic!("no {name}"))
    }

    /// The report that started this: `GOOGLE_MAPS_TOOL_MAX_MATRIX_ELEMENTS` and `WHATSAPP_GRAPH_VERSION`
    /// were listed under "Asks for secrets or tokens".
    #[test]
    fn only_keys_and_tokens_are_secrets_and_limits_versions_and_switches_are_settings() {
        let requirements = requirements();
        let maps = &named(&requirements, "google-maps-platform").permissions;
        assert_eq!(maps.secret_env, ["GOOGLE_MAPS_API_KEY"]);
        assert_eq!(maps.env.len(), 3, "every setting is still listed");
        let whatsapp = &named(&requirements, "whatsapp-api").permissions;
        assert_eq!(whatsapp.secret_env, ["WHATSAPP_ACCESS_TOKEN"]);
        // It may read secrets, but each setting it names is a folder, a number or a list of folders.
        let web = &named(&requirements, "whatsapp-web").permissions;
        assert!(web.secrets && web.secret_env.is_empty(), "{:?}", web.secret_env);
    }

    #[test]
    fn an_experimental_plugin_is_offered_with_its_risk_and_desktop_only_mark() {
        let requirements = requirements();
        let web = named(&requirements, "whatsapp-web");
        assert!(!web.installed, "an experimental plugin is a requirement like any other, to install from the card");
        assert!(web.experimental && web.desktop_only);
        assert_eq!(web.tos_risk.as_deref(), Some("high"));
        assert!(web.risk_note.as_deref().is_some_and(|note| note.contains("numbers banned")), "{:?}", web.risk_note);
        assert!(web.desktop_only_reason.as_deref().is_some_and(|reason| reason.contains("own computer")));
        assert!(web.warning.as_deref().is_some_and(|warning| warning.contains("Terms of Service")));

        let scraper = named(&requirements, "google-maps-scraper");
        assert!(scraper.experimental && !scraper.desktop_only);
        // An entry without `tos_notes` (catalogs before it existed) says why it is experimental.
        assert!(scraper.risk_note.as_deref().is_some_and(|note| note.contains("against Google's terms")));

        for official in ["google-maps-platform", "whatsapp-api"] {
            let requirement = named(&requirements, official);
            assert!(!requirement.experimental && !requirement.desktop_only, "{official}");
            assert_eq!((requirement.tos_risk.as_deref(), requirement.risk_note.as_deref()), (None, None), "{official}");
        }
    }
}
