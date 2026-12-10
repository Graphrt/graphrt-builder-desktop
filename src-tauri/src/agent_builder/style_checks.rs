//! Writing rules the person gave ("no semicolons") as a check of the machine.
//!
//! A rule of style written only as a sentence of the prompt is followed when the model feels like it:
//! in the seventh retest the narrative had no semicolon by chance and the document had no check for
//! it, where an earlier build had `revise.checks.forbid`. The `llm` step that writes the report gets
//! a `forbid` entry for each character the request bans, so a text that has one is asked again.

use serde_json::{json, Value as Json};

use super::language::Language;

/// A character the request can ban, the words that ban it and the message to the model.
struct Ban {
    name: &'static str,
    text: &'static str,
    /// Lowercase phrases of a request that ban it, in both languages.
    phrases: &'static [&'static str],
    english: &'static str,
    indonesian: &'static str,
}

const BANS: &[Ban] = &[
    Ban {
        name: "semicolon",
        text: ";",
        phrases: &[
            "no semicolon",
            "without semicolon",
            "avoid semicolon",
            "never use semicolon",
            "don't use semicolon",
            "do not use semicolon",
            "no semi-colon",
            "tanpa titik koma",
            "jangan pakai titik koma",
            "jangan gunakan titik koma",
            "tidak pakai titik koma",
            "tanpa tanda titik koma",
        ],
        english: "Use a full stop instead of a semicolon.",
        indonesian: "Pakai titik, bukan titik koma.",
    },
    Ban {
        name: "em_dash",
        text: "\u{2014}",
        phrases: &[
            "no em dash",
            "no em-dash",
            "without em dash",
            "avoid em dash",
            "tanpa em dash",
            "tanpa tanda pisah panjang",
        ],
        english: "Use a comma or a full stop instead of a long dash.",
        indonesian: "Pakai koma atau titik, bukan tanda pisah panjang.",
    },
    Ban {
        name: "exclamation",
        text: "!",
        phrases: &["no exclamation", "without exclamation", "tanpa tanda seru", "jangan pakai tanda seru"],
        english: "Use a full stop instead of an exclamation mark.",
        indonesian: "Pakai titik, bukan tanda seru.",
    },
];

/// The bans `request` states, in the order of [`BANS`].
fn bans_in(request: &str) -> Vec<&'static Ban> {
    let lowered = request.to_lowercase();
    BANS.iter().filter(|ban| ban.phrases.iter().any(|phrase| lowered.contains(phrase))).collect()
}

/// Whether the step writes the text of a report: a model step with a grounded answer, or titled `items`.
pub(super) fn writes_report_text(step: &Json) -> bool {
    step.get("grounding").is_some_and(|grounding| !grounding.is_null())
        || step.pointer("/structured_output/schema/properties").and_then(Json::as_object).is_some_and(|properties| {
            properties.values().any(|field| field.pointer("/items/properties/title").is_some())
        })
}

/// `flow_yaml` with a `revise.checks.forbid` entry on each report-writing `llm` step for each
/// character `request` bans, unless the step already forbids it. The message is in `language` (the
/// language of the text the model writes is the person's choice; the message is only read by the model).
pub(super) fn add_style_checks(flow_yaml: String, request: &str, language: Language) -> String {
    let bans = bans_in(request);
    if bans.is_empty() {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut added = 0;
    for step in nodes
        .iter_mut()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("llm"))
        .filter(|node| writes_report_text(node))
    {
        let Some(fields) = step.as_object_mut() else { continue };
        let revise = fields.entry("revise").or_insert_with(|| json!({}));
        let Some(revise) = revise.as_object_mut() else { continue };
        revise.entry("max_rounds").or_insert_with(|| json!(2));
        let checks = revise.entry("checks").or_insert_with(|| json!({}));
        let Some(checks) = checks.as_object_mut() else { continue };
        let forbid = checks.entry("forbid").or_insert_with(|| json!([]));
        let Some(forbid) = forbid.as_array_mut() else { continue };
        for ban in &bans {
            if forbid.iter().any(|entry| entry.get("text").and_then(Json::as_str) == Some(ban.text)) {
                continue;
            }
            let message = if language == Language::Indonesian { ban.indonesian } else { ban.english };
            forbid.push(json!({ "name": ban.name, "text": ban.text, "message": message }));
            added += 1;
        }
    }
    if added == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} writing rule(s) are now checked by the report step");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the style checks: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
