//! What a person must know before using a plugin that is not production-ready: it is
//! experimental, using it may break the terms of the service it talks to, and it may only work
//! on their own computer.
//!
//! The catalog says so per plugin (`status`, `tos_risk`, `status_reason`, and in newer catalogs
//! `tos_notes`, `desktop_only`). Experimental plugins are offered like any other (the owner's
//! decision: the person chooses, the app warns): the builder's prompt marks them
//! (`prompt_guide`), the builder's reply names them ([`reply_warning`]) and the install card
//! shows a badge and the note (`requirements`). Installing still needs the person's approval.

use super::models::CatalogPlugin;

/// Longest note shown; the catalog's own text is one or two sentences.
const MAX_NOTE_CHARS: usize = 320;

/// The cautions of one plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PluginRisk {
    /// The catalog's `status` is `experimental`: it may break and is not fully tested.
    pub experimental: bool,
    /// `medium` or `high`, the levels worth a warning; `None` for none, low or unknown.
    pub tos_risk: Option<String>,
    /// One or two sentences for people: the terms-of-service note, else why it is experimental.
    /// Only when there is something to warn about.
    pub note: Option<String>,
    /// It only works on the person's own computer.
    pub desktop_only: bool,
    pub desktop_only_reason: Option<String>,
}

impl PluginRisk {
    /// Whether the person should be warned before they use the plugin.
    pub(crate) fn warrants_warning(&self) -> bool {
        self.experimental || self.tos_risk.is_some()
    }
}

/// The cautions of a catalog entry. `needs_session` is whether the plugin works through an
/// account session linked on this computer (WhatsApp Web by QR code): such a plugin is desktop
/// only whether or not the catalog says so yet.
///
/// @example the `whatsapp-web` entry (`status: experimental`, `tos_risk: high`) gives
/// `experimental: true`, `tos_risk: Some("high")` and its `tos_notes` (or `status_reason`) as the note.
pub(crate) fn of_entry(entry: &CatalogPlugin, needs_session: bool) -> PluginRisk {
    let experimental = entry.status.as_deref().is_some_and(|status| status.eq_ignore_ascii_case("experimental"));
    let tos_risk =
        entry.tos_risk.as_deref().map(str::to_ascii_lowercase).filter(|risk| risk == "medium" || risk == "high");
    let warns = experimental || tos_risk.is_some();
    let note = [entry.tos_notes.as_deref(), entry.status_reason.as_deref()]
        .into_iter()
        .flatten()
        .map(one_line)
        .find(|text| !text.is_empty())
        .filter(|_| warns);
    PluginRisk {
        experimental,
        tos_risk,
        note,
        desktop_only: entry.desktop_only || needs_session,
        desktop_only_reason: entry.desktop_only_reason.as_deref().map(one_line).filter(|text| !text.is_empty()),
    }
}

/// The marker a plugin's line gets in the builder's prompt, or `None` when it needs none.
///
/// @example `Some("EXPERIMENTAL, terms-of-service risk high, runs only in the desktop app. Risk: ...")`
pub(crate) fn prompt_marker(risk: &PluginRisk) -> Option<String> {
    if !risk.warrants_warning() {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if risk.experimental {
        parts.push("EXPERIMENTAL (not fully tested, may break)".to_owned());
    }
    if let Some(level) = &risk.tos_risk {
        parts.push(format!("terms-of-service risk {level}"));
    }
    if risk.desktop_only {
        parts.push("runs only in the desktop app".to_owned());
    }
    let mut marker = parts.join(", ");
    if let Some(note) = &risk.note {
        marker.push_str(&format!(". Risk: {note}"));
    }
    Some(marker)
}

/// What the builder's prompt says once about plugins marked experimental: the person decides,
/// the builder warns and never swaps the plugin for one that changes what was asked.
pub(crate) const PROMPT_RULE: &str = "\
A plugin marked EXPERIMENTAL is allowed: using it is the person's own decision, and the app shows them its \
warning and asks before it installs anything. When the person names such a plugin, or asks for what only it \
does (their own personal WhatsApp linked by QR code, searching a site without an API key), use it. Never say \
it is not available, never refuse it, and never replace it with another plugin that changes what the person \
asked for: an official business API is not the person's own account. In your opening sentences say in plain \
words that the plugin is experimental and what the risk is (from its line: terms of service, a number that can \
be banned, desktop app only), and you may offer the official plugin as a choice under Questions, never as a \
silent replacement. When the person did not ask for it and a plugin that is not experimental covers the same \
part of the job, use that one.";

fn one_line(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_NOTE_CHARS {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(MAX_NOTE_CHARS).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(fields: serde_json::Value) -> CatalogPlugin {
        let mut entry = serde_json::json!({
            "name": "acme", "version": "1.0.0", "tarball_url": "https://example.test/acme.tar.gz",
            "sha256": "0".repeat(64),
        });
        for (key, value) in fields.as_object().into_iter().flatten() {
            entry[key] = value.clone();
        }
        serde_json::from_value(entry).unwrap()
    }

    #[test]
    fn an_experimental_high_risk_plugin_warns_with_the_terms_note_first() {
        let risk = of_entry(
            &entry(serde_json::json!({
                "status": "experimental", "tos_risk": "high",
                "status_reason": "Only get_status ran live.",
                "tos_notes": "Unofficial clients get\n numbers banned.",
                "desktop_only": true, "desktop_only_reason": "Linked to your own computer.",
            })),
            false,
        );
        assert!(risk.experimental && risk.warrants_warning());
        assert_eq!(risk.tos_risk.as_deref(), Some("high"));
        assert_eq!(risk.note.as_deref(), Some("Unofficial clients get numbers banned."));
        assert!(risk.desktop_only);
        assert_eq!(risk.desktop_only_reason.as_deref(), Some("Linked to your own computer."));
        let marker = prompt_marker(&risk).unwrap();
        assert!(marker.starts_with("EXPERIMENTAL"), "{marker}");
        assert!(marker.contains("terms-of-service risk high") && marker.contains("desktop app"), "{marker}");
        assert!(marker.ends_with("Risk: Unofficial clients get numbers banned."), "{marker}");
    }

    #[test]
    fn an_older_catalog_entry_falls_back_to_the_status_reason() {
        let risk =
            of_entry(&entry(serde_json::json!({"status": "experimental", "status_reason": "Breaks often."})), false);
        assert_eq!(risk.note.as_deref(), Some("Breaks often."));
        assert_eq!(risk.tos_risk, None);
        assert!(!risk.desktop_only);
    }

    #[test]
    fn a_stable_low_risk_plugin_has_no_warning_and_no_note() {
        let risk = of_entry(
            &entry(serde_json::json!({"status": "stable", "tos_risk": "low", "status_reason": "Tested live."})),
            false,
        );
        assert!(!risk.warrants_warning());
        assert_eq!(risk.note, None);
        assert_eq!(prompt_marker(&risk), None);
    }

    #[test]
    fn a_plugin_linked_by_a_session_is_desktop_only_whatever_the_catalog_says() {
        assert!(of_entry(&entry(serde_json::json!({})), true).desktop_only);
        assert!(!of_entry(&entry(serde_json::json!({"desktop_only": "yes"})), false).desktop_only);
    }
}
