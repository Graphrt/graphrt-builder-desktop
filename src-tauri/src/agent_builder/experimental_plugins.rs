//! The app's own warning when an agent uses an experimental plugin.
//!
//! Experimental plugins may be used (the person decides), and the builder is told to say so in
//! its reply. A model can leave that out, so the app adds one sentence when the reply does not
//! already name the plugin as experimental: which plugins, that they are not fully tested, the
//! terms-of-service risk and which of them only run in the desktop app. The full warning of each
//! plugin is on its install card.

use super::language::Language;
use crate::plugins::models::CatalogIndex;
use crate::plugins::risk::{self, PluginRisk};

/// One experimental plugin a document uses.
struct Used {
    display_name: String,
    risk: PluginRisk,
}

/// The experimental plugins among the node kinds of `flow_yaml`, in the order they first appear.
fn experimental_plugins(flow_yaml: &str, catalog: &CatalogIndex) -> Vec<Used> {
    let Ok(workflow) = graphrt_core::Workflow::parse(flow_yaml) else { return Vec::new() };
    let mut names: Vec<&str> = Vec::new();
    for node in &workflow.graph.nodes {
        if let Some((plugin, _)) = node.kind.split_once('.') {
            if !names.contains(&plugin) {
                names.push(plugin);
            }
        }
    }
    names
        .into_iter()
        .filter_map(|name| catalog.plugins.iter().find(|entry| entry.name == name))
        .map(|entry| Used {
            display_name: entry.display_name.clone().unwrap_or_else(|| entry.name.clone()),
            risk: risk::of_entry(entry, crate::plugins::session::needs_session(&entry.name)),
        })
        .filter(|used| used.risk.experimental)
        .collect()
}

/// "A", "A and B", "A, B and C" (`and` in the language).
fn listed(names: &[&str], language: Language) -> String {
    let and = if language == Language::Indonesian { "dan" } else { "and" };
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} {and} {last}", rest.join(", ")),
    }
}

/// The sentence for `used`, in `language` (English when it is unknown).
fn sentence(used: &[Used], language: Language) -> String {
    let all: Vec<&str> = used.iter().map(|plugin| plugin.display_name.as_str()).collect();
    let risky: Vec<&str> = used
        .iter()
        .filter(|plugin| plugin.risk.tos_risk.is_some())
        .map(|plugin| plugin.display_name.as_str())
        .collect();
    let desktop: Vec<&str> =
        used.iter().filter(|plugin| plugin.risk.desktop_only).map(|plugin| plugin.display_name.as_str()).collect();
    let several = all.len() > 1;
    let mut text = match (language, several) {
        (Language::Indonesian, _) => {
            format!(
                "Perlu diketahui, {} adalah plugin eksperimental, belum teruji penuh dan bisa berhenti berfungsi.",
                listed(&all, language)
            )
        }
        (_, true) => {
            format!(
                "Note: {} are experimental plugins, not fully tested, and they can stop working.",
                listed(&all, language)
            )
        }
        (_, false) => {
            format!(
                "Note: {} is an experimental plugin, not fully tested, and it can stop working.",
                listed(&all, language)
            )
        }
    };
    if !risky.is_empty() {
        text.push_str(&match language {
            Language::Indonesian => format!(
                " Memakai {} bisa melanggar ketentuan layanan, dan akun atau nomor yang Anda pakai bisa diblokir.",
                listed(&risky, language)
            ),
            _ => format!(
                " Using {} can break the terms of the service, and the account or number you use can be blocked or banned.",
                listed(&risky, language)
            ),
        });
    }
    if !desktop.is_empty() {
        text.push_str(&match (language, desktop.len() > 1) {
            (Language::Indonesian, _) => format!(" {} hanya berjalan di aplikasi desktop.", listed(&desktop, language)),
            (_, true) => format!(" {} only run in the desktop app.", listed(&desktop, language)),
            (_, false) => format!(" {} only runs in the desktop app.", listed(&desktop, language)),
        });
    }
    text.push_str(match language {
        Language::Indonesian => " Peringatan lengkapnya ada di kartu plugin, sebelum Anda memasangnya.",
        _ => " The full warning is on the plugin card, before you install it.",
    });
    text
}

/// Whether `reply` already tells the person a plugin is experimental.
fn says_experimental(reply: &str) -> bool {
    let lowered = reply.to_lowercase();
    lowered.contains("experimental") || lowered.contains("eksperimental")
}

/// The warning to add to the builder's `reply` for the document `flow_yaml`, or `None` when it
/// uses no experimental plugin, the reply already says so, or `before` (the document being
/// changed) used the same experimental plugins already.
pub(super) fn warning(
    flow_yaml: &str,
    before: Option<&str>,
    reply: &str,
    catalog: Option<&CatalogIndex>,
    language: Language,
) -> Option<String> {
    let catalog = catalog?;
    let mut used = experimental_plugins(flow_yaml, catalog);
    if let Some(before) = before {
        let known = experimental_plugins(before, catalog);
        used.retain(|plugin| known.iter().all(|earlier| earlier.display_name != plugin.display_name));
    }
    if used.is_empty() || says_experimental(reply) {
        return None;
    }
    Some(sentence(&used, language))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTREACH: &str = include_str!("../../fixtures/flows/maps_whatsapp_outreach.yaml");

    fn catalog() -> CatalogIndex {
        crate::plugins::tests::maps_whatsapp_catalog()
    }

    #[test]
    fn a_reply_that_does_not_say_so_gets_the_warning_in_the_persons_language() {
        let english = warning(
            OUTREACH,
            None,
            "I search Google Maps and ask before every message.",
            Some(&catalog()),
            Language::English,
        )
        .unwrap();
        assert!(
            english.starts_with("Note: Google Maps Scraper and WhatsApp Web are experimental plugins"),
            "{english}"
        );
        assert!(english.contains("can be blocked or banned"), "{english}");
        assert!(english.contains("WhatsApp Web only runs in the desktop app."), "{english}");
        let indonesian =
            warning(OUTREACH, None, "Agen ini mencari bisnis di Google Maps.", Some(&catalog()), Language::Indonesian)
                .unwrap();
        assert!(
            indonesian.starts_with("Perlu diketahui, Google Maps Scraper dan WhatsApp Web adalah plugin eksperimental"),
            "{indonesian}"
        );
        assert!(indonesian.contains("hanya berjalan di aplikasi desktop"), "{indonesian}");
    }

    #[test]
    fn nothing_is_added_when_the_reply_says_it_or_nothing_new_is_experimental() {
        let catalog = catalog();
        let said = "Both plugins are experimental: your number can be banned.";
        assert_eq!(warning(OUTREACH, None, said, Some(&catalog), Language::English), None);
        assert_eq!(warning(OUTREACH, Some(OUTREACH), "Done.", Some(&catalog), Language::English), None);
        assert_eq!(warning(OUTREACH, None, "Done.", None, Language::English), None);
        let plain = "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: end\n      type: end\n  edges:\n    - source: start\n      target: end\n";
        assert_eq!(warning(plain, None, "Done.", Some(&catalog), Language::English), None);
    }
}
