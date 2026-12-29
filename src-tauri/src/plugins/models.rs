//! Types shared with the frontend (`src/api/pluginTypes.ts`) and the catalog
//! wire formats of the graphrt-plugins `catalog` release: v1 `index.json`, v2
//! `index-v2.json` and the per-version v2 details (`plugin-<name>-<version>.json`).

use serde::{Deserialize, Serialize};

pub use super::app_requirement::NewerAppNeeded;
pub use super::setting_spec::{SettingDeclaration, SettingKind};
pub use super::source::PluginSource;

/// What a plugin asks for: network access (informational), plaintext secrets, host environment
/// variables, and what a process plugin declares it needs from this computer (the web sites it
/// reaches, the folders it reads and writes, the programs it starts). Shown before install and
/// when an update asks for more; granted on trust.
///
/// The declarations are what the plugin says it needs. This app shows them and asks before an
/// update widens them; it does not confine the plugin to them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPermissions {
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub secrets: bool,
    #[serde(default)]
    pub env: Vec<String>,
    /// Plaintext only for secrets with these names (a trusted plugin).
    #[serde(default)]
    pub secret_names: Vec<String>,
    /// The hosts it connects to (`api.acme.com`, `db.acme.com:5432`, `*.cdn.acme.com`).
    #[serde(default)]
    pub domains: Vec<String>,
    /// Folders or files it reads.
    #[serde(default)]
    pub read_folders: Vec<String>,
    /// Folders it reads and writes.
    #[serde(default)]
    pub write_folders: Vec<String>,
    /// Programs it starts, by name or path.
    #[serde(default)]
    pub programs: Vec<String>,
    /// It may start any program.
    #[serde(default)]
    pub any_program: bool,
}

impl From<&graphrt_plugin::Permissions> for PluginPermissions {
    fn from(permissions: &graphrt_plugin::Permissions) -> Self {
        let (read_folders, write_folders) = match &permissions.fs {
            Some(fs) => (fs.read.clone(), fs.write.clone()),
            None => (Vec::new(), Vec::new()),
        };
        let (programs, any_program) = match &permissions.exec {
            Some(graphrt_plugin::ExecPermission::Programs(names)) => (names.clone(), false),
            Some(graphrt_plugin::ExecPermission::Any(any)) => (Vec::new(), *any),
            None => (Vec::new(), false),
        };
        Self {
            network: permissions.network,
            secrets: permissions.secrets,
            env: permissions.env.clone(),
            secret_names: permissions.secret_names.clone(),
            domains: permissions.domains.clone(),
            read_folders,
            write_folders,
            programs,
            any_program,
        }
    }
}

/// What an update asks for beyond what is installed, and what it no longer asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionChanges {
    /// Only what is new: the other fields of the permissions are empty or false.
    pub added: PluginPermissions,
    pub removed: PluginPermissions,
}

/// Why an install was refused: the verified package asks for more than was approved, so nothing
/// was installed. It carries everything the package asks for, so the screen can show the full list
/// and ask again: a catalog entry that leaves part of its manifest out never blocks an install the
/// person agreed to, and nothing beyond what they saw is ever installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRefusal {
    pub plugin: String,
    pub version: String,
    /// Everything the package's manifest asks for, not only the part beyond the approval.
    pub requested: PluginPermissions,
    /// What was approved before (the screen's list, or the installed version's permissions).
    pub approved: PluginPermissions,
    pub reason: PermissionRefusalReason,
}

/// Why a [`PermissionRefusal`] happened (only changes its message).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionRefusalReason {
    /// It asks for more than the person approved on screen.
    BeyondApproval,
    /// It asks for more than the installed version (an update nobody approved one by one).
    BeyondInstalled,
    /// Nothing was approved yet: the Versions list only looked at what the package asks for.
    OnlyLooked,
}

impl PermissionRefusal {
    /// The English message (the screens show their own words from the details).
    pub fn message(&self) -> String {
        let Self { plugin, version, .. } = self;
        let extra = self.requested.requests_beyond(&self.approved).join(", ");
        match self.reason {
            PermissionRefusalReason::BeyondInstalled => format!(
                "plugin {plugin} {version} asks for more permissions than the installed version ({extra}); update it yourself to approve them"
            ),
            PermissionRefusalReason::BeyondApproval => format!(
                "plugin {plugin} {version} asks for more than you approved ({extra}); nothing was installed. Look at what it asks for again and approve it"
            ),
            PermissionRefusalReason::OnlyLooked => format!(
                "plugin {plugin} {version} was checked and not installed; approve what it asks for to install it"
            ),
        }
    }
}

fn missing(wanted: &[String], covered: &[String]) -> Vec<String> {
    wanted.iter().filter(|item| !covered.contains(item)).cloned().collect()
}

impl PluginPermissions {
    /// True when `self` asks for something `previous` did not (more settings, plaintext
    /// secrets, a new host, folder or program). Used to drop trust on update.
    pub fn asks_for_more_than(&self, previous: &PluginPermissions) -> bool {
        !self.requests_beyond(previous).is_empty()
    }

    /// What `self` asks for that `approved` does not grant, as words for an error message
    /// (`"plaintext secrets"`, `"the setting FOO"`, `"the web site api.acme.com"`); empty when it
    /// asks for nothing more. Network access is informational and never counts. A folder that was
    /// approved for writing covers reading it, a secret name is covered by all secrets, and a
    /// program by "any program". Hosts and folders are compared as written: a path under an
    /// approved folder is one more thing to approve.
    pub fn requests_beyond(&self, approved: &PluginPermissions) -> Vec<String> {
        let added = self.added_over(approved);
        let mut words = Vec::new();
        if added.secrets {
            words.push("plaintext secrets".to_owned());
        }
        words.extend(added.env.iter().map(|variable| format!("the setting {variable}")));
        words.extend(added.secret_names.iter().map(|name| format!("the secret {name} in plaintext")));
        words.extend(added.domains.iter().map(|host| format!("the web site {host}")));
        words.extend(added.read_folders.iter().map(|path| format!("reading {path}")));
        words.extend(added.write_folders.iter().map(|path| format!("writing {path}")));
        words.extend(added.programs.iter().map(|program| format!("starting {program}")));
        if added.any_program {
            words.push("starting any program".to_owned());
        }
        words
    }

    /// What `self` asks for beyond `approved`, as a permissions value that holds only the new part.
    pub fn added_over(&self, approved: &PluginPermissions) -> PluginPermissions {
        let all_secrets = approved.secrets;
        PluginPermissions {
            network: false,
            secrets: self.secrets && !approved.secrets,
            env: missing(&self.env, &approved.env),
            secret_names: if all_secrets { Vec::new() } else { missing(&self.secret_names, &approved.secret_names) },
            domains: missing(&self.domains, &approved.domains),
            read_folders: self
                .read_folders
                .iter()
                .filter(|path| !approved.read_folders.contains(path) && !approved.write_folders.contains(path))
                .cloned()
                .collect(),
            write_folders: missing(&self.write_folders, &approved.write_folders),
            programs: if approved.any_program { Vec::new() } else { missing(&self.programs, &approved.programs) },
            any_program: self.any_program && !approved.any_program,
        }
    }

    /// Whether this holds nothing (no network, no secrets, no setting, no host, folder or program).
    pub fn is_empty(&self) -> bool {
        *self == PluginPermissions::default()
    }

    /// The changes from `installed` to `self`: what is new and what was dropped. `None` when the
    /// two ask for the same.
    pub fn changes_from(&self, installed: &PluginPermissions) -> Option<PermissionChanges> {
        let (added, removed) = (self.added_over(installed), installed.added_over(self));
        (!added.is_empty() || !removed.is_empty()).then_some(PermissionChanges { added, removed })
    }
}

/// One node kind a plugin adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginNodeInfo {
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
}

/// One plugin as published in the catalog (`index.json` or `index-v2.json`, snake_case on the wire).
///
/// v1 entries carry every node in `nodes` (with `config_schema` / `outputs`). v2 entries
/// list only `node_kinds` (kind and title) and point at an immutable detail file
/// (`detail_url`, `detail_sha256`, `detail_size_bytes`) holding the full nodes; the
/// service fills `nodes` from that detail, or from `node_kinds` until it is cached
/// (see `details::resolve_catalog`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct CatalogPlugin {
    pub name: String,
    /// Curated name people see, e.g. "WhatsApp Cloud API" (newer catalogs only). Checked
    /// when the catalog is parsed: an invalid one is dropped, the entry stays.
    #[serde(default, deserialize_with = "string_or_none")]
    pub display_name: Option<String>,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub tarball_url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub permissions: CatalogPermissions,
    #[serde(default)]
    pub needs_browser: bool,
    /// Oldest graphrt runtime the plugin loads on (`min_graphrt_version`); `None` for any.
    #[serde(default, deserialize_with = "string_or_none")]
    pub min_graphrt_version: Option<String>,
    /// Node.js version range the plugin needs, e.g. `>=20`.
    #[serde(default)]
    pub node: Option<String>,
    #[serde(default)]
    pub nodes: Vec<CatalogNode>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub readme_url: Option<String>,
    /// HTTPS link to the plugin's SVG icon (a `catalog` release asset; newer catalogs only).
    #[serde(default)]
    pub icon_url: Option<String>,
    /// An MCP preset plugin's server (newer catalogs only; an unreadable value is dropped).
    #[serde(default, deserialize_with = "lenient_mcp_server")]
    pub mcp_server: Option<McpServerSummary>,
    /// Terms-of-service / ban warning from the plugin's README (e.g. whatsapp-web).
    #[serde(default)]
    pub warning: Option<String>,
    /// Maturity label: `stable`, `beta` or `experimental` (newer catalogs only).
    #[serde(default)]
    pub status: Option<String>,
    /// Terms-of-service risk of using the plugin: `none`, `low`, `medium` or `high` (newer catalogs only).
    #[serde(default)]
    pub tos_risk: Option<String>,
    /// One sentence on why the plugin has its `status` ("only get_status ran live, no real send").
    #[serde(default, deserialize_with = "string_or_none")]
    pub status_reason: Option<String>,
    /// One or two sentences on the terms-of-service risk, written for people (newer catalogs
    /// only; `risk::of_entry` falls back to `status_reason`).
    #[serde(default, deserialize_with = "string_or_none")]
    pub tos_notes: Option<String>,
    /// How many operations (node kinds) the plugin offers.
    #[serde(default)]
    pub operations_count: Option<u32>,
    /// v2: kind and title of each node; the full nodes are in the detail file.
    #[serde(default, deserialize_with = "lenient_node_kinds")]
    pub node_kinds: Vec<CatalogNodeKind>,
    /// v2: HTTPS link to this version's detail file (checked when parsed; dropped when invalid).
    #[serde(default, deserialize_with = "string_or_none")]
    pub detail_url: Option<String>,
    /// v2: sha256 (64 hex) of the detail file's bytes.
    #[serde(default, deserialize_with = "string_or_none")]
    pub detail_sha256: Option<String>,
    /// v2: size of the detail file in bytes.
    #[serde(default, deserialize_with = "u64_or_none")]
    pub detail_size_bytes: Option<u64>,
    /// `official` (missing means official) or `community`; normalized when the catalog is
    /// parsed (see `source::clean_source_fields`), read with `source::catalog_entry_source`.
    #[serde(default, deserialize_with = "string_or_none")]
    pub source: Option<String>,
    /// Who maintains the plugin, e.g. "graphrt" or "Acme Inc." (at most 60 characters).
    #[serde(default, deserialize_with = "string_or_none")]
    pub publisher: Option<String>,
    /// The publisher's slug in the marketplace (`acme`), for its publisher page; only on
    /// plugins a publisher submitted through the marketplace (official ones are `graphrt`).
    #[serde(default, deserialize_with = "string_or_none")]
    pub publisher_slug: Option<String>,
    /// HTTPS link to the plugin's source repository (dropped when not https).
    #[serde(default, deserialize_with = "string_or_none")]
    pub repository_url: Option<String>,
    /// The oldest app version that can use the plugin, e.g. `0.2.0` (newer catalogs only;
    /// missing means every version). Kept as written: `app_requirement::newer_app_needed`
    /// reads it, and a value it cannot read counts as "needs a newer app".
    #[serde(default, deserialize_with = "text_of_any_value")]
    pub min_app_version: Option<String>,
    /// The plugin needs this computer (its files, microphone, a linked browser...), so it
    /// cannot run in Graphrt Studio (newer catalogs only; see `desktop_only.rs`). Only a
    /// literal `true` counts: any other value reads as "runs everywhere".
    #[serde(default, deserialize_with = "true_only")]
    pub desktop_only: bool,
    /// One plain sentence that says why, for people (newer catalogs only).
    #[serde(default, deserialize_with = "string_or_none")]
    pub desktop_only_reason: Option<String>,
    /// What the plugin says about its settings: required, default, label, help and kind
    /// (newer catalogs only; see `setting_spec.rs`). Unreadable items are dropped.
    #[serde(default, deserialize_with = "super::setting_spec::lenient_declarations")]
    pub settings: Vec<SettingDeclaration>,
    /// One build per platform (Node style keys such as `linux-x64`) for a plugin with
    /// native npm dependencies (newer catalogs only). When present, only the running
    /// platform's build is installed and the top-level tarball is never used (see
    /// `platforms::install_artifact`).
    #[serde(default, deserialize_with = "super::platforms::lenient_platforms")]
    pub platforms: Option<std::collections::BTreeMap<String, CatalogPlatformBuild>>,
}

/// One platform's build of a catalog plugin: checked like the top-level tarball.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct CatalogPlatformBuild {
    pub tarball_url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
}

/// Reads an optional field as text whatever JSON value it holds: `null` is `None`, a string
/// is itself and anything else is its JSON text, so the reader can tell "not there" from
/// "there, in a form this app does not know".
fn text_of_any_value<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => Some(text),
        other => Some(other.to_string()),
    })
}

/// Reads a flag that only counts when it is the JSON value `true`: anything else is `false`
/// instead of failing the whole catalog over one odd field.
fn true_only<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(matches!(serde_json::Value::deserialize(deserializer)?, serde_json::Value::Bool(true)))
}

/// A v2 index's short form of a node: enough for lists and "which plugin owns this kind".
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct CatalogNodeKind {
    pub kind: String,
    #[serde(default)]
    pub title: String,
}

impl CatalogNodeKind {
    /// The node as v1 would list it without description, schema or outputs.
    pub fn to_node(&self) -> CatalogNode {
        CatalogNode {
            kind: self.kind.clone(),
            title: self.title.clone(),
            description: String::new(),
            config_schema: None,
            outputs: None,
        }
    }
}

/// Reads `node_kinds` leniently: a non-array becomes empty and entries without a
/// usable `kind` are dropped, so one odd field never fails the whole catalog.
fn lenient_node_kinds<'de, D>(deserializer: D) -> Result<Vec<CatalogNodeKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let serde_json::Value::Array(items) = serde_json::Value::deserialize(deserializer)? else { return Ok(Vec::new()) };
    Ok(items
        .into_iter()
        .filter_map(|item| serde_json::from_value::<CatalogNodeKind>(item).ok())
        .filter(|node_kind| !node_kind.kind.trim().is_empty())
        .collect())
}

/// Reads an optional unsigned number that may hold any JSON value (anything else is `None`).
fn u64_or_none<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(serde_json::Value::deserialize(deserializer)?.as_u64())
}

/// A v2 detail file (`plugin-<name>-<version>.json`): the full nodes and tools of one
/// released plugin version. Immutable once published.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PluginDetail {
    pub schema: u32,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub nodes: Vec<CatalogNode>,
    #[serde(default)]
    pub tools: Vec<CatalogTool>,
}

/// One tool a plugin adds, as listed in its detail file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct CatalogTool {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// Reads an optional string field that may hold any JSON value: a non-string becomes
/// `None` instead of failing the whole catalog over one odd field.
fn string_or_none<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(text) => Ok(Some(text)),
        _ => Ok(None),
    }
}

/// One node kind as published in the catalog (snake_case on the wire).
/// `config_schema` and `outputs` are optional: older catalogs only list
/// kind, title and description.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct CatalogNode {
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// JSON Schema of the node's config object, when published.
    #[serde(default)]
    pub config_schema: Option<serde_json::Value>,
    /// Declared outputs: `[{ "name": "data", ... }]` or `["data"]`.
    #[serde(default)]
    pub outputs: Option<serde_json::Value>,
}

impl CatalogNode {
    /// The kind, title and description shown on the Plugins screen.
    pub fn info(&self) -> PluginNodeInfo {
        PluginNodeInfo { kind: self.kind.clone(), title: self.title.clone(), description: self.description.clone() }
    }

    /// Output names, from either published form of `outputs`.
    pub fn output_names(&self) -> Vec<String> {
        let Some(serde_json::Value::Array(outputs)) = &self.outputs else { return Vec::new() };
        outputs
            .iter()
            .filter_map(|output| match output {
                serde_json::Value::String(name) => Some(name.clone()),
                other => other.get("name").and_then(serde_json::Value::as_str).map(str::to_owned),
            })
            .collect()
    }
}

/// Catalog permissions (snake_case wire form of [`PluginPermissions`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct CatalogPermissions {
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub secrets: bool,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub secret_names: Vec<String>,
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default)]
    pub fs: Option<CatalogFolders>,
    /// `true` any program, `false` none, or a list of programs.
    #[serde(default)]
    pub exec: Option<CatalogPrograms>,
}

/// `permissions.fs` of a catalog entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct CatalogFolders {
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub write: Vec<String>,
}

/// `permissions.exec` of a catalog entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum CatalogPrograms {
    Any(bool),
    Named(Vec<String>),
}

impl From<&CatalogPermissions> for PluginPermissions {
    fn from(permissions: &CatalogPermissions) -> Self {
        let (read_folders, write_folders) = match &permissions.fs {
            Some(fs) => (fs.read.clone(), fs.write.clone()),
            None => (Vec::new(), Vec::new()),
        };
        let (programs, any_program) = match &permissions.exec {
            Some(CatalogPrograms::Named(names)) => (names.clone(), false),
            Some(CatalogPrograms::Any(any)) => (Vec::new(), *any),
            None => (Vec::new(), false),
        };
        Self {
            network: permissions.network,
            secrets: permissions.secrets,
            env: permissions.env.clone(),
            secret_names: permissions.secret_names.clone(),
            domains: permissions.domains.clone(),
            read_folders,
            write_folders,
            programs,
            any_program,
        }
    }
}

/// The catalog document (v1 `index.json` or v2 `index-v2.json`; `schema` says which).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct CatalogIndex {
    pub schema: u32,
    #[serde(default)]
    pub generated_at: Option<String>,
    #[serde(default)]
    pub plugins: Vec<CatalogPlugin>,
    /// Agent skills the catalog offers (newer catalogs only). Part of the signed index, so a
    /// skill is covered by the same signature as a plugin; an unreadable entry is dropped.
    #[serde(default, deserialize_with = "lenient_skills")]
    pub skills: Vec<CatalogSkill>,
}

/// One agent skill of the catalog: a `SKILL.md` package in a `.tar.gz` whose single
/// top-level folder is the skill's name (snake_case on the wire).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct CatalogSkill {
    pub name: String,
    /// Curated name people see, e.g. "Refund policy"; checked like a plugin's.
    #[serde(default, deserialize_with = "string_or_none")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub tarball_url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    /// Who maintains the skill, e.g. "graphrt" (at most 60 characters).
    #[serde(default, deserialize_with = "string_or_none")]
    pub publisher: Option<String>,
}

/// The `skills` list of an index; anything that is not a list of readable entries is left
/// out (logged), so a malformed skills section never hides the plugins.
fn lenient_skills<'de, D>(deserializer: D) -> Result<Vec<CatalogSkill>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let serde_json::Value::Array(entries) = serde_json::Value::deserialize(deserializer)? else {
        return Ok(Vec::new());
    };
    Ok(entries
        .into_iter()
        .filter_map(|entry| match serde_json::from_value::<CatalogSkill>(entry) {
            Ok(skill) => Some(skill),
            Err(error) => {
                log::warn!("skipping a catalog skill that cannot be read: {error}");
                None
            }
        })
        .collect())
}

/// A catalog plugin with its install state, for the Plugins screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalogEntry {
    pub name: String,
    /// What people see: the catalog's curated name, else the humanized `name`.
    pub display_name: String,
    pub version: String,
    pub description: String,
    pub permissions: PluginPermissions,
    pub needs_browser: bool,
    pub nodes: Vec<PluginNodeInfo>,
    pub tools: Vec<String>,
    pub readme_url: Option<String>,
    /// HTTPS link to the plugin's SVG icon, when the catalog has one. The UI shows it
    /// through `get_plugin_icon` (a cached data URL), never by loading this link.
    pub icon_url: Option<String>,
    /// Terms-of-service / ban warning from the plugin's README, when it has one.
    pub warning: Option<String>,
    /// Maturity label (`stable`, `beta`, `experimental`), when the catalog says.
    pub status: Option<String>,
    /// Terms-of-service risk (`none`, `low`, `medium`, `high`), when the catalog says.
    pub tos_risk: Option<String>,
    pub size_bytes: u64,
    /// `official` or `community` (never `local`: sideloaded plugins are not in the catalog).
    pub source: PluginSource,
    /// Who maintains it, when the catalog says.
    pub publisher: Option<String>,
    /// The publisher's page (`/plugins/publisher/<slug>`): the marketplace slug, `graphrt` for
    /// official plugins, `None` for a community plugin listed from a GitHub release.
    pub publisher_slug: Option<String>,
    /// HTTPS link to its source repository, when the catalog has one.
    pub repository_url: Option<String>,
    pub installed_version: Option<String>,
    pub update_available: bool,
    /// The update asks for more than the installed version (more settings or plaintext
    /// secrets): it is never installed automatically and drops trust when the user installs it.
    pub update_needs_approval: bool,
    /// What the available update asks for beyond the installed version, and what it drops; shown
    /// before the person approves it. `None` without an update or when nothing changes.
    pub permission_changes: Option<PermissionChanges>,
    /// For an MCP preset plugin: the server it adds to Connections > MCP servers.
    pub mcp_server: Option<McpServerSummary>,
    /// This app is too old for the catalog's version of the plugin: it cannot be installed
    /// (or updated to that version) until the app is updated. `None` when the app is new enough.
    pub needs_newer_app: Option<NewerAppNeeded>,
    /// The plugin runs only in the desktop app, with the reason in one sentence. Sent on
    /// every host: the screen of Graphrt Studio marks the plugin and offers no install, the
    /// desktop app ignores it. `None` for a plugin that runs everywhere.
    pub desktop_only: Option<String>,
    /// Why the marketplace deprecated the plugin, when it did.
    pub deprecated: Option<String>,
    /// Why the marketplace withdrew (yanked) the installed version, when it did.
    pub installed_version_yanked: Option<String>,
    /// The marketplace has more versions than this one (earlier or beta): the plugin page lists them.
    pub other_versions: bool,
    /// How often the plugin was downloaded, from the marketplace's statistics (display only).
    pub downloads: Option<super::marketplace::DownloadCounts>,
}

/// The server of an MCP preset plugin, as the Plugins screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerSummary {
    pub url: String,
    /// `none`, `bearer` or `oauth`.
    pub auth: String,
}

fn lenient_mcp_server<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<McpServerSummary>, D::Error> {
    #[derive(Deserialize)]
    struct Wire {
        url: String,
        #[serde(default)]
        auth: Option<String>,
    }
    let value = serde_json::Value::deserialize(deserializer)?;
    let summary = serde_json::from_value::<Wire>(value).ok().and_then(|wire| {
        let auth = wire.auth.unwrap_or_else(|| "none".to_owned());
        let known_auth = matches!(auth.as_str(), "none" | "bearer" | "oauth");
        (wire.url.starts_with("https://") && known_auth).then_some(McpServerSummary { url: wire.url, auth })
    });
    Ok(summary)
}

/// What `list_plugin_catalog` returns.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalog {
    pub plugins: Vec<PluginCatalogEntry>,
    pub generated_at: Option<String>,
    /// The catalog could not be fetched; this is the last saved copy.
    pub from_cache: bool,
    /// When this session last fetched the catalog (RFC 3339), or `None` for a saved copy.
    pub fetched_at: Option<String>,
    /// For a saved copy: why the online catalog could not be used (offline, or an index
    /// whose signature is missing or invalid).
    pub fetch_error: Option<String>,
}

/// One setting a plugin requests: what it is (see `setting_spec.rs`) and whether it has a
/// value in the keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginConfigStatus {
    pub name: String,
    pub configured: bool,
    /// The plugin works without it (it has a default, or it is only tuning), so it never
    /// blocks running; same rule as plugin readiness.
    pub optional: bool,
    /// What people see instead of the variable name, when the plugin gives one.
    pub label: Option<String>,
    /// One or two sentences on what the setting is for, when the plugin gives them.
    pub help: Option<String>,
    pub kind: SettingKind,
    /// What the plugin uses when the setting has no value, as text.
    pub default_value: Option<String>,
    /// The value is a comma-separated list (several folders or files).
    pub multiple: bool,
    /// The saved value, for settings that are not secrets. Always `None` for a secret.
    pub value: Option<String>,
}

/// An installed plugin, loaded or not.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPlugin {
    pub name: String,
    /// What people see: the curated name from the catalog (saved at install time, so it
    /// shows offline), else the humanized `name`.
    pub display_name: String,
    pub version: String,
    pub description: String,
    /// Requested permissions, from the manifest.
    pub permissions: PluginPermissions,
    pub trusted: bool,
    pub needs_browser: bool,
    /// Runs on Node, so it needs the plugin runtime (downloaded on demand).
    pub needs_node_runtime: bool,
    pub nodes: Vec<PluginNodeInfo>,
    pub tools: Vec<String>,
    /// The tools that ask before they run (they send, pay or change something), with whether
    /// the owner lets each run without asking.
    pub tool_approvals: Vec<super::tool_approvals::PluginToolApproval>,
    pub config: Vec<PluginConfigStatus>,
    pub load_error: Option<String>,
    /// The marketplace found harmful software in this version: the app turned it off.
    pub turned_off_for_safety: bool,
    pub warnings: Vec<String>,
    pub readme_url: Option<String>,
    /// The catalog's icon link at install time (see [`PluginCatalogEntry::icon_url`]).
    pub icon_url: Option<String>,
    /// Where it was installed from: the catalog's `official` / `community`, or `local`.
    pub source: PluginSource,
    /// Who maintains it (from the catalog at install time), when known.
    pub publisher: Option<String>,
    /// HTTPS link to its source repository (from the catalog at install time), when known.
    pub repository_url: Option<String>,
    /// For a `local` plugin: the folder or archive it was installed from, for display only.
    pub local_path: Option<String>,
    /// For an MCP preset plugin: the server it added to Connections > MCP servers.
    pub mcp_server: Option<McpServerSummary>,
}

/// The outputs of a one-off plugin action.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginActionResult {
    pub outputs: serde_json::Map<String, serde_json::Value>,
}

/// Install steps reported through `plugin-event`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginInstallStage {
    Downloading,
    Verifying,
    Extracting,
    Loading,
    Done,
    Failed,
}

/// Payload of the Tauri event `plugin-event`. Never carries setting values.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PluginEvent {
    #[serde(rename_all = "camelCase")]
    InstallProgress {
        name: String,
        stage: PluginInstallStage,
        received_bytes: Option<u64>,
        total_bytes: Option<u64>,
        message: Option<String>,
    },
    LoadError {
        name: String,
        message: String,
    },
    PluginsChanged,
    /// The marketplace found harmful software in an installed plugin or skill; the app turned it off.
    #[serde(rename_all = "camelCase")]
    TurnedOffForSafety {
        name: String,
        display_name: String,
    },
    /// The marketplace took that back; it is on again.
    #[serde(rename_all = "camelCase")]
    TurnedOnAgain {
        name: String,
        display_name: String,
    },
}

/// What the app remembers about an installed plugin beyond its manifest
/// (stored in the settings table, see `settings.rs`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallRecord {
    pub version: String,
    #[serde(default)]
    pub needs_browser: bool,
    #[serde(default)]
    pub readme_url: Option<String>,
    /// The catalog's icon link at install time, so the icon shows when the catalog does not.
    #[serde(default)]
    pub icon_url: Option<String>,
    /// The catalog's curated display name at install time, so it shows offline.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Where it was installed from. Missing (older records) or unknown means official.
    /// A `local` plugin is never auto-updated or matched against catalog updates.
    #[serde(default, deserialize_with = "super::source::lenient_record_source")]
    pub source: PluginSource,
    /// The catalog's publisher at install time.
    #[serde(default)]
    pub publisher: Option<String>,
    /// The catalog's repository link at install time.
    #[serde(default)]
    pub repository_url: Option<String>,
    /// For a `local` plugin: the folder or archive it was installed from (display only).
    #[serde(default)]
    pub local_path: Option<String>,
}

impl InstallRecord {
    /// Whether the plugin was sideloaded (Settings › Developer mode), not installed from the catalog.
    pub fn is_local(&self) -> bool {
        self.source == PluginSource::Local
    }
}

/// A starter from an installed plugin (New agent screen): a prompt, or a ready-made agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginTemplateInfo {
    pub plugin: String,
    pub plugin_display_name: String,
    pub id: String,
    pub title: String,
    pub description: String,
    /// The text for the "describe the job" box; empty for a ready-made agent.
    pub prompt: String,
    /// The plugin ships the finished workflow (`graphrt-agents.json`): picking it makes the
    /// agent at once, without a model (see `ready_agents.rs`).
    pub ready_to_use: bool,
    /// The language a ready-made agent is written in (`en`, `id`), when the plugin says so.
    pub language: Option<String>,
    /// Plugins a ready-made agent also uses (`uses_plugins`) that are not installed yet; the
    /// agent cannot be made until they are. Empty for everything else.
    pub missing_plugins: Vec<MissingPlugin>,
}

/// A plugin a ready-made agent needs that is not installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingPlugin {
    pub name: String,
    pub display_name: String,
}
