use super::*;

const STEP: &str = "graph:\n  nodes:\n    - id: write\n      type: llm\n      grounding: { facts: [[numbers, data, value]], check: numbers }\n      prompt_template:\n        - { role: user, text: write }\n    - id: other\n      type: llm\n      prompt_template:\n        - { role: user, text: hi }\n";

fn forbid_of(flow: &str, step: &str) -> Vec<Json> {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    let nodes = document.pointer("/graph/nodes").unwrap().as_array().unwrap().clone();
    let node = nodes.into_iter().find(|node| node["id"] == step).unwrap();
    node.pointer("/revise/checks/forbid").and_then(Json::as_array).cloned().unwrap_or_default()
}

#[test]
fn no_semicolons_becomes_a_forbid_check_of_the_report_step_only() {
    let flow = add_style_checks(STEP.to_owned(), "Write it in English, no semicolons.", Language::English);

    let forbid = forbid_of(&flow, "write");
    assert_eq!(forbid.len(), 1, "{flow}");
    assert_eq!(forbid[0]["text"], ";");
    assert_eq!(forbid[0]["message"], "Use a full stop instead of a semicolon.");
    assert!(forbid_of(&flow, "other").is_empty(), "a step that writes no report text has no check");
    assert!(flow.contains("max_rounds: 2"), "{flow}");
}

#[test]
fn the_rule_is_read_in_indonesian_and_written_in_the_language_of_the_text() {
    let flow = add_style_checks(STEP.to_owned(), "narasinya tanpa titik koma", Language::Indonesian);

    assert_eq!(forbid_of(&flow, "write")[0]["message"], "Pakai titik, bukan titik koma.");
}

#[test]
fn a_second_round_and_an_existing_check_add_nothing() {
    let once = add_style_checks(STEP.to_owned(), "no semicolons", Language::English);
    assert_eq!(add_style_checks(once.clone(), "no semicolons", Language::English), once);
    let own = STEP.replace(
        "      prompt_template:\n        - { role: user, text: write }",
        "      revise: { max_rounds: 3, checks: { forbid: [{ text: \";\", message: own words }] } }\n      prompt_template:\n        - { role: user, text: write }",
    );
    let kept = add_style_checks(own.clone(), "no semicolons", Language::English);
    let forbid = forbid_of(&kept, "write");
    assert_eq!(forbid.len(), 1);
    assert_eq!(forbid[0]["message"], "own words");
    assert!(kept.contains("max_rounds: 3"), "{kept}");
}

#[test]
fn a_request_with_no_ban_leaves_the_document_alone() {
    assert_eq!(
        add_style_checks(STEP.to_owned(), "short and confident, one sentence of advice", Language::English),
        STEP
    );
}

#[test]
fn several_bans_each_get_a_check() {
    let flow =
        add_style_checks(STEP.to_owned(), "no semicolons, no em dashes and no exclamation marks", Language::English);

    let texts: Vec<String> =
        forbid_of(&flow, "write").iter().map(|entry| entry["text"].as_str().unwrap().to_owned()).collect();
    assert_eq!(texts, [";", "\u{2014}", "!"]);
}
