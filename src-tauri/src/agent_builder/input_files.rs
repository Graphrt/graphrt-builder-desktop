//! Which attached example file a `file` start input stands for.
//!
//! A start input is named by the model, not by the person, but it is named after its file
//! (`template_detail_report` or the label "template-detail-report.xlsx" for `template-detail-report.xlsx`),
//! so the file an input stands for can be told when exactly one attached file matches. That tells
//! the draft checks which columns a `duckdb.query` file table has, and lets the app mend a sheet
//! read through the input of a workbook that does not have it (`No sheet "summary"; sheets: ...`
//! stopped runs that otherwise read the right sheet).

use serde_json::{json, Value as Json};

use super::example_inputs::start_input_of;
use super::file_structure::ExampleFileInfo;

/// Words of `text` in lowercase, split at anything that is not a letter or digit and at a capital
/// that follows a lowercase letter (`SKUData` stays one word, `skuData` is two).
fn words(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for character in text.chars() {
        if !character.is_alphanumeric() {
            if !current.is_empty() {
                found.push(std::mem::take(&mut current));
            }
            previous_lower = false;
            continue;
        }
        if character.is_uppercase() && previous_lower && !current.is_empty() {
            found.push(std::mem::take(&mut current));
        }
        previous_lower = character.is_lowercase();
        current.extend(character.to_lowercase());
    }
    if !current.is_empty() {
        found.push(current);
    }
    found
}

/// The `file` start inputs of the draft with the words of their names and labels.
fn file_inputs(nodes: &[Json]) -> Vec<(String, Vec<String>)> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .filter(|variable| variable.get("type").and_then(Json::as_str) == Some("file"))
        .filter_map(|variable| {
            let name = variable.get("variable")?.as_str()?.to_owned();
            let mut found = words(&name);
            if let Some(label) = variable.get("label").and_then(Json::as_str) {
                found.extend(words(label));
            }
            Some((name, found))
        })
        .collect()
}

/// The kinds of file, each with the words that name it.
const KINDS: [&[&str]; 4] = [
    &["csv", "tsv"],
    &["parquet"],
    &["xlsx", "excel", "workbook", "spreadsheet"],
    &["pptx", "powerpoint", "deck", "slides"],
];

/// Words that say what kind a file is, by its extension.
fn kind_words(file: &ExampleFileInfo) -> &'static [&'static str] {
    match file.name.rsplit_once('.').map(|(_, extension)| extension.to_lowercase()).as_deref() {
        Some("csv" | "tsv") => KINDS[0],
        Some("parquet") => KINDS[1],
        Some("xlsx" | "xlsm" | "xls") => KINDS[2],
        Some("pptx") => KINDS[3],
        _ => &[],
    }
}

fn names_any(input_words: &[String], kind: &[&str]) -> bool {
    kind.iter().any(|word| input_words.iter().any(|candidate| candidate == word))
}

/// How well an input called `input_words` fits `file`: two for each word of the file's name, one
/// for a word that names its kind. Zero when the input names exactly one kind and the file is of
/// another: item 373's `template_deck` ("Last month's deck (PowerPoint)") shared the word
/// "template" with `template-detail-report.xlsx` and was taken for it, not for the deck.
fn score(input_words: &[String], file: &ExampleFileInfo) -> usize {
    let stem_words: Vec<String> = words(file.name.rsplit_once('.').map_or(file.name.as_str(), |(stem, _)| stem))
        .into_iter()
        .filter(|word| word.len() > 2 && !word.chars().all(|character| character.is_ascii_digit()))
        .collect();
    let named = stem_words.iter().filter(|word| input_words.contains(word)).count() * 2;
    let of_its_kind = names_any(input_words, kind_words(file));
    let named_kinds = KINDS.iter().filter(|kind| names_any(input_words, kind)).count();
    if named_kinds == 1 && !of_its_kind {
        return 0;
    }
    named + usize::from(of_its_kind)
}

/// The attached file that fits `input_words` best, when one does and no other fits as well.
fn best_file<'a>(input_words: &[String], files: &'a [ExampleFileInfo]) -> Option<&'a ExampleFileInfo> {
    let scores: Vec<usize> = files.iter().map(|file| score(input_words, file)).collect();
    let best = *scores.iter().max()?;
    if best == 0 || scores.iter().filter(|score| **score == best).count() > 1 {
        return None;
    }
    files.get(scores.iter().position(|score| *score == best)?)
}

/// The attached file the start input `input` stands for; `None` when none or several fit.
pub(super) fn file_of_input<'a>(
    nodes: &[Json],
    input: &str,
    files: &'a [ExampleFileInfo],
) -> Option<&'a ExampleFileInfo> {
    let inputs = file_inputs(nodes);
    let (_, input_words) = inputs.iter().find(|(name, _)| name == input)?;
    best_file(input_words, files)
}

/// The example file of each file input, by name and kind ([`best_file`]), in the order of `inputs`: an input no file fits
/// alone gets the files left over, in the order they were attached. Item 374's round 2: the trial of the check against
/// the request gave its files to the inputs in the order they were attached (`template-detail-report.xlsx` first), the
/// agent's inputs were in another order (transactions, SKU, segments, detail report, deck), and `detail_file` got the
/// Parquet file: the run failed on a fault the person's run never has.
pub(super) fn paths_for_inputs(flow_yaml: &str, inputs: &[String], paths: &[String]) -> Vec<(String, String)> {
    let nodes: Vec<Json> = serde_saphyr::from_str::<Json>(flow_yaml)
        .ok()
        .and_then(|document| document.pointer("/graph/nodes").and_then(Json::as_array).cloned())
        .unwrap_or_default();
    let file_name = |path: &String| {
        std::path::Path::new(path.trim())
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let files: Vec<ExampleFileInfo> =
        paths.iter().map(|path| ExampleFileInfo { name: file_name(path), ..ExampleFileInfo::default() }).collect();
    let mut taken = vec![false; paths.len()];
    let mut given: Vec<Option<usize>> = inputs
        .iter()
        .map(|input| {
            let file = file_of_input(&nodes, input, &files)?;
            let at = files.iter().position(|candidate| candidate.name == file.name)?;
            (!taken[at]).then(|| {
                taken[at] = true;
                at
            })
        })
        .collect();
    let mut left = (0..paths.len()).filter(|at| !taken[*at]);
    for slot in given.iter_mut().filter(|slot| slot.is_none()) {
        *slot = left.next();
    }
    inputs.iter().zip(given).filter_map(|(input, at)| Some((input.clone(), paths.get(at?)?.clone()))).collect()
}

/// The start input that stands for `file`; `None` when none or several do.
fn input_of_file(nodes: &[Json], files: &[ExampleFileInfo], file: &ExampleFileInfo) -> Option<String> {
    let mut matching = file_inputs(nodes)
        .into_iter()
        .filter(|(_, input_words)| best_file(input_words, files).is_some_and(|best| best.name == file.name));
    let first = matching.next()?;
    matching.next().is_none().then_some(first.0)
}

/// `flow_yaml` with the `input` of each `excel-csv.read` and `excel-csv.extract_blocks`
/// step that names a sheet only one attached workbook has set to the
/// input of that workbook, when the step reads it through the input of another attached file.
/// Returned as it is when nothing is certain: a sheet two workbooks have, an input no file matches.
pub(super) fn mend_sheet_inputs(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    if files.iter().filter(|file| !file.sheets.is_empty()).count() < 2 {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array).cloned()
    else {
        return flow_yaml;
    };
    let Some(nodes_mut) =
        document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut mended = 0;
    for node in nodes_mut.iter_mut().filter(|node| {
        matches!(node.get("type").and_then(Json::as_str), Some("excel-csv.read" | "excel-csv.extract_blocks"))
    }) {
        let Some(sheet) = node.get("sheet").and_then(Json::as_str).map(|sheet| sheet.trim().to_owned()) else {
            continue;
        };
        let Some(input) = node.get("input").and_then(Json::as_str).and_then(start_input_of).map(str::to_owned) else {
            continue;
        };
        let mut owners = files.iter().filter(|file| file.sheets.contains(&sheet));
        let (Some(owner), None) = (owners.next(), owners.next()) else { continue };
        // Only when the input is known to stand for another file, so an input no file matches is left alone.
        let Some(current) = file_of_input(&nodes, &input, files) else { continue };
        if current.name == owner.name {
            continue;
        }
        let Some(right) = input_of_file(&nodes, files, owner) else { continue };
        node["input"] = json!(format!("uploads/{{{{#start.{right}#}}}}"));
        mended += 1;
    }
    if mended == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{mended} sheet step(s) now read through the input of the workbook that has the sheet");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after mending sheet inputs: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Item 374's round 2 (economy): the agent's file inputs and the files in the order the person attached them.
    #[test]
    fn each_file_input_gets_its_own_file_whatever_the_order_they_were_attached_in() {
        let flow = include_str!("brief_check/fixtures/item374-r2-economy-flow-t1.yaml");
        let attached: Vec<String> = [
            "template-detail-report.xlsx",
            "monthly-segment-campaign.xlsx",
            "raw-transactions.csv",
            "sku-2026-10.parquet",
            "aurora-mbr-2026-09.pptx",
        ]
        .iter()
        .map(|name| format!("/data/{name}"))
        .collect();
        let inputs: Vec<String> = ["transactions_file", "sku_file", "segment_file", "detail_file", "last_deck"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let given = paths_for_inputs(flow, &inputs, &attached);
        let of = |input: &str| given.iter().find(|(name, _)| name == input).map(|(_, path)| path.as_str()).unwrap();
        assert_eq!(of("transactions_file"), "/data/raw-transactions.csv");
        assert_eq!(of("sku_file"), "/data/sku-2026-10.parquet");
        assert_eq!(of("segment_file"), "/data/monthly-segment-campaign.xlsx");
        assert_eq!(of("detail_file"), "/data/template-detail-report.xlsx");
        assert_eq!(of("last_deck"), "/data/aurora-mbr-2026-09.pptx");
        // An input no file fits alone gets the file left over, as before.
        let unknown = vec!["upload".to_owned()];
        assert_eq!(
            paths_for_inputs("graph: {}", &unknown, &attached[..1]),
            [("upload".to_owned(), attached[0].clone())]
        );
    }

    fn book(name: &str, sheets: &[&str]) -> ExampleFileInfo {
        ExampleFileInfo {
            name: name.into(),
            sheets: sheets.iter().map(|sheet| (*sheet).to_owned()).collect(),
            ..ExampleFileInfo::default()
        }
    }

    fn files() -> Vec<ExampleFileInfo> {
        vec![
            book("template-detail-report.xlsx", &["summary", "Uplift"]),
            book("monthly-segment-campaign.xlsx", &["Segments", "Uplift"]),
            ExampleFileInfo { name: "raw-transactions.csv".into(), ..ExampleFileInfo::default() },
        ]
    }

    fn flow(input: &str, sheet: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - {{ variable: template_detail_report, type: file, label: \"Detail report\" }}\n        - {{ variable: seg, type: file, label: \"monthly-segment-campaign.xlsx\" }}\n    - {{ id: read, type: excel-csv.read, input: \"uploads/{{{{#start.{input}#}}}}\", sheet: {sheet} }}\n"
        )
    }

    #[test]
    fn inputs_are_matched_to_files_by_their_names_and_labels() {
        let flow = flow("seg", "summary");
        let document: Json = serde_saphyr::from_str(&flow).unwrap();
        let nodes = document.pointer("/graph/nodes").unwrap().as_array().unwrap();
        let files = files();
        assert_eq!(
            file_of_input(nodes, "template_detail_report", &files).map(|file| file.name.as_str()),
            Some("template-detail-report.xlsx")
        );
        assert_eq!(
            file_of_input(nodes, "seg", &files).map(|file| file.name.as_str()),
            Some("monthly-segment-campaign.xlsx")
        );
        assert!(file_of_input(nodes, "missing", &files).is_none());
    }

    /// Item 373's A-p2 draft (Gemini 3.8 Flash) named the deck input `template_deck`, "Last month's deck
    /// (PowerPoint)". By words alone it fit `template-detail-report.xlsx` best ("template", two points) and the
    /// deck only by its kind (one point): the check's run gave the workbook to `pptx-template.fill`, and the builder
    /// spent 14 rounds mending what was right. An input that names one kind stands only for files of that kind.
    #[test]
    fn an_input_that_names_a_kind_is_matched_to_a_file_of_that_kind() {
        let flow = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: template_deck, type: file, label: \"Last month's deck (PowerPoint)\" }\n        - { variable: detail_report, type: file, label: \"Detail report workbook (Excel)\" }\n        - { variable: transactions, type: file, label: \"Raw transactions (CSV)\" }\n        - { variable: template, type: file, label: \"Template\" }\n";
        let document: Json = serde_saphyr::from_str(flow).unwrap();
        let nodes = document.pointer("/graph/nodes").unwrap().as_array().unwrap();
        let files = vec![
            book("template-detail-report.xlsx", &["summary not welcom", "Uplift"]),
            book("monthly-segment-campaign.xlsx", &["Segments"]),
            ExampleFileInfo { name: "aurora-mbr-2026-09.pptx".into(), ..ExampleFileInfo::default() },
            ExampleFileInfo { name: "raw-transactions.csv".into(), ..ExampleFileInfo::default() },
        ];
        let file = |input: &str| file_of_input(nodes, input, &files).map(|file| file.name.as_str());
        assert_eq!(file("template_deck"), Some("aurora-mbr-2026-09.pptx"));
        assert_eq!(file("detail_report"), Some("template-detail-report.xlsx"));
        assert_eq!(file("transactions"), Some("raw-transactions.csv"));
        // An input that names no kind is matched by its words, as before.
        assert_eq!(file("template"), Some("template-detail-report.xlsx"));
    }

    #[test]
    fn a_sheet_read_through_another_workbooks_input_is_mended_when_it_is_certain() {
        let wrong = flow("seg", "summary");
        let mended = mend_sheet_inputs(wrong.clone(), &files());
        assert!(mended.contains("uploads/{{#start.template_detail_report#}}"), "{mended}");
        // Already right, a sheet both workbooks have, an unknown sheet: untouched.
        for same in [flow("template_detail_report", "summary"), flow("seg", "Uplift"), flow("seg", "Nowhere")] {
            assert_eq!(mend_sheet_inputs(same.clone(), &files()), same);
        }
    }
}
