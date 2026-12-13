use super::workflow::{apply, review, Edits};

const BOARD: &str = include_str!("../../fixtures/browser-recorder/board.yaml");

fn ids(yaml: &str) -> Vec<String> {
    let document: serde_json::Value = serde_saphyr::from_str(yaml).unwrap();
    document["graph"]["nodes"].as_array().unwrap().iter().map(|node| node["id"].as_str().unwrap().to_owned()).collect()
}

fn edges(yaml: &str) -> Vec<(String, String)> {
    let document: serde_json::Value = serde_saphyr::from_str(yaml).unwrap();
    document["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
        .collect()
}

#[test]
fn the_review_lists_the_recorded_steps_with_what_they_act_on() {
    let review = review(BOARD).unwrap();

    let steps: Vec<(&str, &str, Option<&str>)> =
        review.steps.iter().map(|step| (step.id.as_str(), step.op.as_str(), step.target.as_deref())).collect();
    assert_eq!(
        steps,
        vec![
            ("s2", "type", Some("Cari tugas")),
            ("s3", "click", Some("Selesai")),
            ("s4", "select", Some("Status")),
            ("s5", "select", Some("Kirim notifikasi")),
        ]
    );
    assert_eq!(review.steps[0].input.as_deref(), Some("cari_tugas"));
    assert_eq!(review.steps[2].detail.as_deref(), Some("Selesai"));
    assert_eq!(review.hosts, vec!["tugas.example.com".to_owned()]);
    assert_eq!(review.inputs.len(), 1);
    assert_eq!(review.inputs[0].default.as_deref(), Some("Laporan Q4"));
    assert!(!review.inputs[0].secret);
}

#[test]
fn a_target_found_only_by_a_css_path_is_called_fragile() {
    let yaml = "version: \"1\"\nname: x\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - { id: open, type: browser-automation.open, url: \"https://a.example.com\" }\n    - { id: s2, type: browser-automation.click, session: \"{{#open.data.session#}}\", target: { css: \"main > div:nth-child(2) button\" } }\n  edges:\n    - { source: start, target: open }\n    - { source: open, target: s2 }\n";

    let step = &review(yaml).unwrap().steps[0];

    assert!(step.fragile);
    assert_eq!(step.target.as_deref(), Some("main > div:nth-child(2) button"));
}

#[test]
fn dropping_a_step_joins_its_neighbours_and_keeps_the_header() {
    let edits = Edits { remove_steps: vec!["s4".into(), "s5".into()], ..Edits::default() };

    let edited = apply(BOARD, &edits).unwrap();

    assert_eq!(ids(&edited), ["start", "open", "s2", "s3", "close", "answer"]);
    assert_eq!(
        edges(&edited),
        [("start", "open"), ("open", "s2"), ("s2", "s3"), ("s3", "close"), ("close", "answer")]
            .map(|(source, target)| (source.to_owned(), target.to_owned()))
    );
    assert!(edited.starts_with("# Direkam oleh browser-automation.record_stop"), "{edited}");
}

#[test]
fn an_input_no_step_reads_any_more_goes_with_the_step() {
    let edits = Edits { remove_steps: vec!["s2".into(), "s3".into()], ..Edits::default() };

    let edited = apply(BOARD, &edits).unwrap();

    assert!(!edited.contains("cari_tugas"), "{edited}");
    assert!(review(&edited).unwrap().inputs.is_empty());
}

#[test]
fn a_secret_input_loses_the_typed_text_and_is_asked_at_every_run() {
    let edits = Edits { secret_inputs: vec!["cari_tugas".into()], ..Edits::default() };

    let edited = apply(BOARD, &edits).unwrap();

    let input = &review(&edited).unwrap().inputs[0];
    assert!(input.secret);
    assert_eq!(input.default, None);
    assert!(!edited.contains("Laporan Q4: "), "the typed text is gone");
    assert!(
        !edited
            .lines()
            .filter(|line| line.contains("variable: cari_tugas") || line.trim() == "default: Laporan Q4")
            .any(|line| line.contains("Laporan Q4")),
        "{edited}"
    );
}

#[test]
fn only_recorded_steps_can_be_dropped() {
    for id in ["start", "open", "close", "answer", "s9"] {
        let edits = Edits { remove_steps: vec![id.into()], ..Edits::default() };
        assert!(apply(BOARD, &edits).is_err(), "{id} must be refused");
    }
    let unknown_input = Edits { secret_inputs: vec!["nope".into()], ..Edits::default() };
    assert!(apply(BOARD, &unknown_input).is_err());
}

#[test]
fn renaming_sets_the_workflow_name() {
    let edits = Edits { name: Some("  Tandai tugas  ".into()), ..Edits::default() };

    let edited = apply(BOARD, &edits).unwrap();

    let document: serde_json::Value = serde_saphyr::from_str(&edited).unwrap();
    assert_eq!(document["name"], "Tandai tugas");
}

#[test]
fn a_workflow_with_a_branch_is_not_rewired_by_guess() {
    let branched = BOARD.replace("{ source: s2, target: s3 }", "{ source: s2, target: s3, handle: yes }");
    let edits = Edits { remove_steps: vec!["s4".into()], ..Edits::default() };

    let error = apply(&branched, &edits).unwrap_err().to_string();

    assert!(error.contains("straight line"), "{error}");
}

#[test]
fn garbage_is_not_a_recording() {
    assert!(review("just text").is_err());
    assert!(review("version: \"1\"\n").is_err());
}

#[test]
fn a_value_marked_as_sensitive_is_not_left_on_the_live_panel() {
    use super::hide_typed_value;

    assert_eq!(
        hide_typed_value("Type into textbox \"Catatan\" (3 characters: \"abc\") and press Enter"),
        "Type into textbox \"Catatan\" (value hidden) and press Enter"
    );
    assert_eq!(hide_typed_value("Type (1 character: \"x\")"), "Type (value hidden)");
    assert_eq!(hide_typed_value("Click button \"Selesai\""), "Click button \"Selesai\"");
}
