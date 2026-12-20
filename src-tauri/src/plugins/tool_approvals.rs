//! Plugin tools the owner lets run without asking first.
//!
//! A tool that sends something to people or moves money (its manifest declares
//! `effects: send` / `pay`, see graphrt#205) or that changes something by its name
//! (`crate::plugins::is_sending_operation`) asks before every call: graphrt pauses the
//! agent step (`tool_approval`) and the builder makes an agent step list it under
//! `require_approval`. The plugin page lets the owner turn that off per tool. The choice
//! is kept in the settings table (`plugins.auto_approve`, plugin name to tool names) and
//! published for the whole app, like the MCP servers:
//! - the builder no longer counts such a tool as sending (`flow::sending`);
//! - every run, and every agent file that goes online, gets the tool in each agent step's
//!   `auto_approve` and out of its `require_approval`
//!   ([`crate::agent_graph::auto_approve::with_auto_approved`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, RwLock};

use serde::Serialize;

use super::settings::read_json;
use crate::error::{AppError, AppResult};
use crate::storage::Database;

/// JSON object `plugin name -> [tool name, ...]`.
const SETTING_AUTO_APPROVE: &str = "plugins.auto_approve";

/// Tool names, by plugin name, that run without asking.
pub type AutoApproved = BTreeMap<String, BTreeSet<String>>;

static ACTIVE: RwLock<Option<Arc<AutoApproved>>> = RwLock::new(None);

/// What a tool that asks first does, for the plugin page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolApprovalKind {
    /// It moves money (`effects: pay`).
    Pays,
    /// It sends something to people or the public (`effects: send`).
    Sends,
    /// It changes something without sending: its manifest declares `effects: write`, or its
    /// name says so (create, update, delete, ...).
    Changes,
}

/// One tool of a plugin that asks before it runs, unless the owner lets it run on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginToolApproval {
    /// The tool's name in the manifest.
    pub tool: String,
    /// The manifest's description of the tool.
    pub description: String,
    pub kind: ToolApprovalKind,
    /// True when the owner lets it run without asking.
    pub runs_without_asking: bool,
}

/// The tools of `specs` that ask first, with the owner's choice from `allowed`.
pub(super) fn tool_approvals(
    specs: &[graphrt_core::tool::ToolSpec],
    allowed: Option<&BTreeSet<String>>,
) -> Vec<PluginToolApproval> {
    use graphrt_core::tool::ToolEffect;
    specs
        .iter()
        .filter_map(|spec| {
            let kind = if spec.effects.contains(&ToolEffect::Pay) {
                ToolApprovalKind::Pays
            } else if spec.effects.contains(&ToolEffect::Send) {
                ToolApprovalKind::Sends
            } else if spec.effects.contains(&ToolEffect::Write) || super::is_sending_operation(&spec.name) {
                ToolApprovalKind::Changes
            } else {
                return None;
            };
            Some(PluginToolApproval {
                tool: spec.name.clone(),
                description: spec.description.clone(),
                kind,
                runs_without_asking: allowed.is_some_and(|tools| tools.contains(&spec.name)),
            })
        })
        .collect()
}

/// The stored choices. An unreadable value counts as none (every tool asks: the safe default).
///
/// # Errors
/// `Database` when the settings table cannot be read.
pub(super) fn load(db: &Database) -> AppResult<AutoApproved> {
    Ok(read_json(db, SETTING_AUTO_APPROVE)?.unwrap_or_default())
}

/// Lets `tool` of `plugin` run without asking (`runs_without_asking: true`) or makes it ask
/// again, and returns every stored choice.
///
/// # Errors
/// `InvalidInput` for an empty or wildcard tool name, `Database` when saving fails.
pub(super) fn save(db: &Database, plugin: &str, tool: &str, runs_without_asking: bool) -> AppResult<AutoApproved> {
    let tool = tool.trim();
    if tool.is_empty() || tool.contains('*') || tool.contains('/') {
        return Err(AppError::InvalidInput("name one tool of the plugin".into()));
    }
    let mut choices = load(db)?;
    let tools = choices.entry(plugin.to_owned()).or_default();
    if runs_without_asking {
        tools.insert(tool.to_owned());
    } else {
        tools.remove(tool);
    }
    choices.retain(|_, tools| !tools.is_empty());
    db.set_setting(SETTING_AUTO_APPROVE, &serde_json::to_string(&choices)?)?;
    Ok(choices)
}

/// Removes the choices of a plugin (when it is removed), so a later install asks again.
///
/// # Errors
/// `Database` when saving fails.
pub(super) fn forget_plugin(db: &Database, plugin: &str) -> AppResult<AutoApproved> {
    let mut choices = load(db)?;
    if choices.remove(plugin).is_some() {
        db.set_setting(SETTING_AUTO_APPROVE, &serde_json::to_string(&choices)?)?;
    }
    Ok(choices)
}

/// Replaces the published choices.
pub(super) fn publish(choices: AutoApproved) {
    let published = Some(Arc::new(choices));
    match ACTIVE.write() {
        Ok(mut slot) => *slot = published,
        Err(poisoned) => *poisoned.into_inner() = published,
    }
}

/// The published choices (none before the plugins load).
pub fn current() -> Arc<AutoApproved> {
    let slot = match ACTIVE.read() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    slot.unwrap_or_default()
}

/// Whether the owner lets `tool` of plugin `provider` run without asking.
pub fn runs_without_asking(provider: &str, tool: &str) -> bool {
    current().get(provider.trim()).is_some_and(|tools| tools.contains(tool.trim()))
}

/// Tool names, by plugin name, that change something without sending or paying.
pub type ChangingTools = BTreeMap<String, BTreeSet<String>>;

/// The tools of the loaded plugins that change something without sending or paying
/// ([`ToolApprovalKind::Changes`]) and that the owner has not let run without asking. graphrt pauses
/// before a `send` or `pay` tool by itself; these ask only when an agent step lists them under
/// `require_approval` (`crate::agent_graph::change_approvals`).
pub fn changing_tools() -> ChangingTools {
    let Some(snapshot) = super::active::current() else { return ChangingTools::new() };
    let allowed = current();
    let plugins = snapshot
        .plugins
        .iter()
        .filter(|plugin| plugin.is_loaded())
        .map(|plugin| (plugin.name.as_str(), changing_of(&plugin.tool_specs, allowed.get(&plugin.name))));
    plugins.filter(|(_, tools)| !tools.is_empty()).map(|(name, tools)| (name.to_owned(), tools)).collect()
}

/// Whether the loaded plugin `provider`'s manifest declares that `tool` writes (`effects: write`),
/// whatever its name says (`check_in_guest`).
pub fn declares_write(provider: &str, tool: &str) -> bool {
    use graphrt_core::tool::ToolEffect;
    let Some(snapshot) = super::active::current() else { return false };
    snapshot.plugins.iter().filter(|plugin| plugin.is_loaded() && plugin.name == provider.trim()).any(|plugin| {
        plugin.tool_specs.iter().any(|spec| spec.name == tool.trim() && spec.effects.contains(&ToolEffect::Write))
    })
}

/// The [`ToolApprovalKind::Changes`] tools of `specs` that `allowed` does not let run without asking.
fn changing_of(specs: &[graphrt_core::tool::ToolSpec], allowed: Option<&BTreeSet<String>>) -> BTreeSet<String> {
    tool_approvals(specs, allowed)
        .into_iter()
        .filter(|approval| approval.kind == ToolApprovalKind::Changes && !approval.runs_without_asking)
        .map(|approval| approval.tool)
        .collect()
}

#[cfg(test)]
mod tests {
    use graphrt_core::tool::{ToolEffect, ToolSpec};
    use serde_json::json;

    use super::*;

    fn spec(name: &str, effects: &[ToolEffect]) -> ToolSpec {
        ToolSpec::new(name, format!("{name} tool"), json!({"type": "object"})).with_effects(effects.to_vec())
    }

    #[test]
    fn tools_that_pay_send_or_change_ask_and_readers_are_left_out() {
        let specs = [
            spec("create_invoice", &[ToolEffect::Write, ToolEffect::Pay]),
            spec("send_message", &[ToolEffect::Send]),
            spec("update_order", &[]),
            spec("get_balance", &[ToolEffect::Read]),
            // A manifest's effects win over a name that reads.
            spec("get_and_notify", &[ToolEffect::Send]),
        ];
        let allowed = BTreeSet::from(["send_message".to_owned()]);
        let approvals = tool_approvals(&specs, Some(&allowed));
        let summary: Vec<(&str, ToolApprovalKind, bool)> = approvals
            .iter()
            .map(|approval| (approval.tool.as_str(), approval.kind, approval.runs_without_asking))
            .collect();
        assert_eq!(
            summary,
            [
                ("create_invoice", ToolApprovalKind::Pays, false),
                ("send_message", ToolApprovalKind::Sends, true),
                ("update_order", ToolApprovalKind::Changes, false),
                ("get_and_notify", ToolApprovalKind::Sends, false),
            ]
        );
    }

    #[test]
    fn a_tool_that_declares_write_changes_whatever_its_name() {
        let specs = [
            spec("check_in_guest", &[ToolEffect::Write]),
            spec("get_rooms", &[ToolEffect::Read]),
            spec("delete_booking", &[]),
            spec("send_invoice", &[ToolEffect::Write, ToolEffect::Send]),
        ];
        let approvals = tool_approvals(&specs, None);
        assert_eq!(approvals[0].kind, ToolApprovalKind::Changes);
        // Only the ones graphrt does not stop for by itself, and not those the owner lets run.
        let allowed = BTreeSet::from(["delete_booking".to_owned()]);
        assert_eq!(
            changing_of(&specs, None),
            BTreeSet::from(["check_in_guest".to_owned(), "delete_booking".to_owned()])
        );
        assert_eq!(changing_of(&specs, Some(&allowed)), BTreeSet::from(["check_in_guest".to_owned()]));
    }

    #[test]
    fn choices_are_saved_per_tool_and_forgotten_with_the_plugin() {
        let db = Database::open_in_memory().unwrap();
        assert!(load(&db).unwrap().is_empty());
        save(&db, "telegram-bot", " send_message ", true).unwrap();
        save(&db, "telegram-bot", "send_photo", true).unwrap();
        let choices = save(&db, "telegram-bot", "send_photo", false).unwrap();
        assert_eq!(choices["telegram-bot"], BTreeSet::from(["send_message".to_owned()]));
        assert_eq!(load(&db).unwrap(), choices);

        for bad in ["", "  ", "*", "send_*", "telegram-bot/send_message"] {
            assert!(matches!(save(&db, "telegram-bot", bad, true), Err(AppError::InvalidInput(_))), "{bad:?}");
        }

        assert!(forget_plugin(&db, "telegram-bot").unwrap().is_empty());
        assert!(load(&db).unwrap().is_empty());
        // The last tool that asks again leaves no empty entry behind.
        save(&db, "stripe", "create_payment_link", true).unwrap();
        assert!(save(&db, "stripe", "create_payment_link", false).unwrap().is_empty());
    }

    #[test]
    fn an_unreadable_setting_lets_nothing_run_without_asking() {
        let db = Database::open_in_memory().unwrap();
        db.set_setting(SETTING_AUTO_APPROVE, "not json").unwrap();
        assert!(load(&db).unwrap().is_empty());
    }
}
