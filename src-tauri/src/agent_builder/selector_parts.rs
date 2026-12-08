//! A selector is a list of texts: an index in it is written as a text.
//!
//! Round 18's p2 sat on one error for six rounds, `node validate_numbers (rule-check): data did not match any
//! variant of untagged enum Repr`, because the model wrote `[compute_numbers, data, results, rows, 0, facts]`: graphrt
//! reads a selector as a list of strings, and the `0` is a number to YAML. The engine reads `"0"` as the first row, so
//! the app writes it that way itself: a list that starts with a step and has numbers after it is a selector.

use serde_json::Value as Json;

/// Whether the list reads like a selector: two or more parts, the first the id of a step (or a namespace), the
/// rest texts or whole numbers.
fn is_selector(items: &[Json], ids: &[String]) -> bool {
    items.len() >= 3
        && items[0]
            .as_str()
            .is_some_and(|first| ids.iter().any(|id| id == first) || matches!(first, "start" | "env" | "sys"))
        && items[1].is_string()
        && items[2..].iter().all(|part| part.is_string() || part.is_u64())
}

fn mend_in(value: &mut Json, ids: &[String]) -> usize {
    match value {
        Json::Array(items) => {
            let mut mended = 0;
            if is_selector(items, ids) {
                for part in items.iter_mut() {
                    if let Some(number) = part.as_u64() {
                        *part = Json::String(number.to_string());
                        mended += 1;
                    }
                }
            } else {
                mended += items.iter_mut().map(|item| mend_in(item, ids)).sum::<usize>();
            }
            mended
        }
        Json::Object(fields) => fields.values_mut().map(|field| mend_in(field, ids)).sum(),
        _ => 0,
    }
}

/// `flow_yaml` with the numbers of its selectors written as texts.
pub(super) fn quote_indexes(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let ids: Vec<String> = nodes.iter().filter_map(|node| node.get("id")?.as_str().map(str::to_owned)).collect();
    let mended: usize = nodes.iter_mut().map(|node| mend_in(node, &ids)).sum();
    if mended == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{mended} number(s) in selectors were written as texts");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after quoting the indexes of selectors: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
