//! A ratio in the facts is the percent the text writes.
//!
//! The facts of a report hold `perubahan_persen: 0.0924` (a ratio, as the query makes it) and the text says "9,24%".
//! graphrt's number check compares them only when the step says `ratios_as_percent: true`; without it the right
//! percent of every text is "not in the facts". Item 375's uc03 sent "16,85%" flagged twice, and item 378's rerun
//! failed the check's trial run on "9,24%", which is 0.0924 of the facts: the sales rose 9.24% by the data. The
//! drafts never wrote the setting, so the app adds it to every grounding that checks numbers and has no `numbers`.

use serde_json::{json, Value as Json};

/// `flow_yaml` with `numbers: { tolerance: rounding, ratios_as_percent: true }` on each model step whose `grounding`
/// checks numbers and has no `numbers` of its own.
pub(super) fn read_ratios_as_percent(flow_yaml: String) -> String {
    let Ok(mut document) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.pointer_mut("/graph/nodes").and_then(Json::as_array_mut) else { return flow_yaml };
    let mut changed = false;
    for node in nodes {
        if node.get("type").and_then(Json::as_str) != Some("llm") {
            continue;
        }
        let Some(grounding) = node.get_mut("grounding").and_then(Json::as_object_mut) else { continue };
        let checks_numbers = grounding.get("check").and_then(Json::as_str).is_none_or(|check| check == "numbers");
        if checks_numbers && !grounding.contains_key("numbers") {
            grounding.insert("numbers".to_owned(), json!({ "tolerance": "rounding", "ratios_as_percent": true }));
            changed = true;
        }
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&document).unwrap_or(flow_yaml)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The agent of item 378's rerun of uc03, as the check saw it: its text said 9,24% for a fact of 0.0924.
    const UC03: &str = include_str!("brief_check/fixtures/item378-uc03-flow.yaml");

    #[test]
    fn a_grounded_step_reads_a_ratio_as_the_percent_and_keeps_its_own_setting() {
        assert!(!UC03.contains("ratios_as_percent"));
        let mended = read_ratios_as_percent(UC03.to_owned());
        assert!(mended.contains("ratios_as_percent: true"), "{mended}");
        assert_eq!(read_ratios_as_percent(mended.clone()), mended, "once");
        let mut own: Json = serde_saphyr::from_str(UC03).unwrap();
        for node in own.pointer_mut("/graph/nodes").and_then(Json::as_array_mut).unwrap() {
            if let Some(grounding) = node.get_mut("grounding").and_then(Json::as_object_mut) {
                grounding.insert("numbers".into(), json!({ "tolerance": "exact" }));
            }
        }
        let own = serde_saphyr::to_string(&own).unwrap();
        assert!(!read_ratios_as_percent(own).contains("ratios_as_percent"));
    }

    /// The check graphrt makes itself: the fact 0.0924 supports "9,24%" only with `ratios_as_percent`.
    #[test]
    fn graphrt_places_the_percent_of_a_ratio_only_with_the_setting() {
        use graphrt_core::grounding::figures::{Figures, NumberRules};
        let mut facts = Figures::new();
        facts.add_json(&json!({ "perubahan_persen": 0.0924, "total_omzet": 4091000 }));
        let text = "Omzet kemarin Rp 4.091.000, naik 9,24% dari hari sebelumnya.";
        let without = facts.unsupported(text, NumberRules::default());
        assert!(without.iter().any(|number| number.number.contains("9,24")), "{without:?}");
        let rules = NumberRules { ratios_as_percent: true, ..NumberRules::default() };
        assert!(facts.unsupported(text, rules).is_empty());
        // A percent that is not in the facts still is refused: the gate is right about those.
        assert!(!facts.unsupported("naik 12,5%", rules).is_empty());
    }
}
