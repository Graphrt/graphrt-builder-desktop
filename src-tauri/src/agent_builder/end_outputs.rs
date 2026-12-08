//! The result of a report is the narrative of its tabs, not a second model step's summary.
//!
//! The ninth retest asked for "a file with the summary of the checks" and the model wrote a second
//! model step, `findings_report`, and put its summary in the `end` outputs next to the report's own.
//! The block checks send back an `end` output that comes from a model step that reads none of the
//! workbook's tabs, and the model kept the output four times in a row. When the `end` outputs have the
//! narrative of the tabs already, the app takes the other outputs out of `end` itself and says so.
//! The step stays: what reads it (an approval text, say) still gets its summary.

use serde_json::Value as Json;

use super::language::Language;
use super::sql_checks::read_paths;

const BLOCKS_STEP: &str = "excel-csv.extract_blocks";

/// An `end` output the app took out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Dropped {
    pub variable: String,
    pub step: String,
}

fn type_of(node: &Json) -> Option<&str> {
    node.get("type").and_then(Json::as_str)
}

/// `flow_yaml` without the `end` outputs that come from a model step that reads none of the block
/// steps, and what was taken out. Nothing is changed when no `end` output comes from a model step
/// that does read them (then the model has to write the narrative step first), or when the draft has
/// no block step.
pub(super) fn drop_outputs_of_other_steps(flow_yaml: &str) -> Option<(String, Vec<Dropped>)> {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(flow_yaml) else { return None };
    let nodes = document.get_mut("graph")?.get_mut("nodes")?.as_array_mut()?;
    let blocks: Vec<String> = nodes
        .iter()
        .filter(|node| type_of(node) == Some(BLOCKS_STEP))
        .filter_map(|node| node.get("id")?.as_str().map(str::to_owned))
        .collect();
    if blocks.is_empty() {
        return None;
    }
    let reads_blocks = |nodes: &[Json], id: &str| -> Option<bool> {
        let model = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(id))?;
        if type_of(model) != Some("llm") {
            return None;
        }
        let mut told = model.clone();
        if let Some(object) = told.as_object_mut() {
            object.remove("grounding");
        }
        Some(blocks.iter().any(|block| !read_paths(&told, block).is_empty()))
    };
    let mut dropped = Vec::new();
    let mut narrative_kept = false;
    let mut decisions: Vec<(usize, usize)> = Vec::new();
    for (end_at, end) in nodes.iter().enumerate().filter(|(_, node)| type_of(node) == Some("end")) {
        let Some(outputs) = end.get("outputs").and_then(Json::as_array) else { continue };
        for (output_at, output) in outputs.iter().enumerate() {
            let Some(id) = output.pointer("/value_selector/0").and_then(Json::as_str) else { continue };
            match reads_blocks(nodes, id) {
                Some(true) => narrative_kept = true,
                Some(false) => decisions.push((end_at, output_at)),
                None => {}
            }
        }
    }
    if !narrative_kept || decisions.is_empty() {
        return None;
    }
    // Take the later outputs out first so the earlier positions stay right.
    decisions.sort_unstable_by_key(|(end_at, output_at)| std::cmp::Reverse((*end_at, *output_at)));
    for (end_at, output_at) in decisions {
        let Some(outputs) = nodes[end_at].get_mut("outputs").and_then(Json::as_array_mut) else { continue };
        let output = outputs.remove(output_at);
        dropped.push(Dropped {
            variable: output.get("variable").and_then(Json::as_str).unwrap_or("?").to_owned(),
            step: output.pointer("/value_selector/0").and_then(Json::as_str).unwrap_or("?").to_owned(),
        });
    }
    dropped.reverse();
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => Some((yaml, dropped)),
        Err(error) => {
            log::warn!("could not write the document back after taking outputs out of `end`: {error}");
            None
        }
    }
}

/// One sentence for every output the app took out of the result: the fifteenth measure's first reply had five of
/// [`note`] in a row, one per step, each saying the same thing.
pub(super) fn combined_note(dropped: &[Dropped], language: Language) -> Option<String> {
    match dropped {
        [] => None,
        [one] => Some(note(one, language)),
        many => {
            let variables = many.iter().map(|output| format!("\"{}\"", output.variable)).collect::<Vec<_>>().join(", ");
            let mut steps: Vec<String> = Vec::new();
            for output in many {
                let step = format!("`{}`", output.step);
                if !steps.contains(&step) {
                    steps.push(step);
                }
            }
            let steps = steps.join(", ");
            Some(match language {
                Language::Indonesian => format!(
                    "Keluaran {variables} tidak saya pasang di hasil akhir: hasil akhir harus berasal dari langkah narasi \
                     yang membaca data utama, bukan dari langkah {steps} yang tidak membacanya. Kalau Anda mau isi itu \
                     sebagai berkas terpisah, bilang saja."
                ),
                _ => format!(
                    "I left the outputs {variables} out of the final result: the result must come from the narrative step \
                     that reads the main data, not from steps {steps}, which do not read it. If you want any of that as a \
                     separate file, tell me."
                ),
            })
        }
    }
}

/// What the person is told about an output the app took out of the result.
pub(super) fn note(dropped: &Dropped, language: Language) -> String {
    match language {
        Language::Indonesian => format!(
            "Keluaran \"{}\" tidak saya pasang di hasil akhir: hasil akhir harus berasal dari langkah narasi yang \
             membaca data utama, bukan dari langkah `{}` yang tidak membacanya. Kalau Anda mau isi itu sebagai \
             berkas terpisah, bilang saja.",
            dropped.variable, dropped.step
        ),
        _ => format!(
            "I left the output \"{}\" out of the final result: the result must come from the narrative step that \
             reads the main data, not from step `{}`, which does not read it. If you want that content as a \
             separate file, tell me.",
            dropped.variable, dropped.step
        ),
    }
}

#[cfg(test)]
mod combined_tests {
    use super::*;

    fn dropped(variable: &str, step: &str) -> Dropped {
        Dropped { variable: variable.into(), step: step.into() }
    }

    #[test]
    fn several_outputs_taken_out_make_one_sentence() {
        let many = [
            dropped("channel_contribution", "write_a"),
            dropped("campaign_performance", "write_b"),
            dropped("channel_insights", "write_a"),
        ];
        let text = combined_note(&many, Language::English).unwrap();
        assert_eq!(text.matches("I left").count(), 1, "{text}");
        assert!(text.contains("\"channel_contribution\", \"campaign_performance\", \"channel_insights\""), "{text}");
        assert!(text.contains("steps `write_a`, `write_b`"), "{text}");
        assert_eq!(combined_note(&many[..1], Language::English), Some(note(&many[0], Language::English)));
        assert_eq!(combined_note(&[], Language::English), None);
    }
}
