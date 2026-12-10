use super::*;

/// The final document of turn 4 of the seventh retest p2: a fill step with no map over the aurora deck.
const P2: &str = include_str!("../eval7_fixtures/p2-eval7-t4.yaml");

fn files() -> Vec<ExampleFileInfo> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    vec![ExampleFileInfo {
        name: "aurora-mbr-2026-09.pptx".into(),
        deck_facts: Some(super::super::file_structure::deck_facts_of(&path).unwrap()),
        deck_marks: Some(Vec::new()),
        ..ExampleFileInfo::default()
    }]
}

fn step(flow: &str, id: &str) -> Json {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone()
}

fn narrative_id(flow: &str) -> String {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["type"] == "llm" && node.get("grounding").is_some())
        .and_then(|node| node["id"].as_str())
        .unwrap()
        .to_owned()
}

#[test]
fn the_phrases_are_in_the_file_in_both_languages() {
    let phrases = phrases();
    assert!(phrases.contains(&"facts list".to_owned()) && phrases.contains(&"daftar fakta".to_owned()), "{phrases:?}");
}

/// Round 29: "CRM sales were not provided in USD in the facts list" went into the deck.
#[test]
fn a_report_step_may_not_talk_about_its_own_input() {
    let mended = add_report_text_rules(P2.to_owned(), &files(), Language::English);
    let write = step(&mended, &narrative_id(P2));
    let forbidden: Vec<String> = write["revise"]["checks"]["forbid"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["name"] == "meta_text")
        .map(|entry| entry["text"].as_str().unwrap().to_owned())
        .collect();
    assert!(forbidden.contains(&"facts list".to_owned()) && forbidden.contains(&"was not provided".to_owned()));
    assert!(write["revise"]["max_rounds"].as_u64().unwrap() >= 1);
    assert!(write["timeout_ms"].as_u64().unwrap() >= 240_000, "the time of the rounds: {write}");
    // Once: the same document goes through again unchanged.
    assert_eq!(add_report_text_rules(mended.clone(), &files(), Language::English), mended);
}

/// Round 29: a sentence of 226 characters for a box that held 82.
#[test]
fn the_sentence_under_a_table_has_the_length_of_the_box_of_the_deck() {
    let mended = add_report_text_rules(P2.to_owned(), &files(), Language::English);
    let id = narrative_id(P2);
    let write = step(&mended, &id);
    let length = write["revise"]["checks"]["forbid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "status_length")
        .expect("the length of `status` is checked");
    assert_eq!(length["fields"], serde_json::json!(["items[*].status"]));
    let pattern = regex::Regex::new(length["pattern"].as_str().unwrap()).unwrap();
    let words_limit = length["message"].as_str().unwrap();
    assert!(words_limit.contains("at most"), "{words_limit}");
    let short = "CRM converted 461 customers (17.73% of all customers) and drove USD 45,043 in sales.";
    let long = "Indonesia delivered 461 CRM customers with 314 Email customers and 147 WA customers. CRM sales were not provided in USD. CRM customer share is 17.73% and CRM sales share is 17.05%. CRM sales changed down by 15.15% from last month.";
    assert!(!pattern.is_match(short), "a sentence like last month's fits");
    assert!(pattern.is_match(long), "226 characters do not");
    let system = write["prompt_template"][0]["text"].as_str().unwrap();
    assert!(system.contains(STATUS_MARK) && system.contains("one sentence of at most"), "{system}");
    let indonesian = add_report_text_rules(P2.to_owned(), &files(), Language::Indonesian);
    assert!(indonesian.contains("paling banyak") && indonesian.contains("Jangan menyebut fakta"), "{indonesian}");
}

#[test]
fn a_narrative_with_entities_is_told_to_write_every_market_first() {
    let with_entities = P2.replacen(
        "grounding:",
        "grounding:\n      attribution: { entities: [{ from: [numbers, data, value, countries], label: country }] }",
        1,
    );
    assert!(with_entities.contains("attribution"), "the document has entities now");
    let mended = add_report_text_rules(with_entities, &files(), Language::English);
    assert!(mended.contains("Write the entry of every market of the facts first"), "{mended}");
}

#[test]
fn a_document_with_no_report_step_is_left_alone() {
    let plain = "graph:\n  nodes:\n    - { id: a, type: start }\n    - id: b\n      type: llm\n      prompt_template: [{ role: user, text: hi }]\n";
    assert_eq!(add_report_text_rules(plain.to_owned(), &files(), Language::English), plain);
}

/// Round 30: "CRM sales of USD 0" in the slide of a market whose rate was not filled in.
#[test]
fn a_sales_figure_of_zero_is_asked_again_and_the_instruction_says_an_empty_figure_is_left_out() {
    let mended = add_report_text_rules(P2.to_owned(), &files(), Language::English);
    let write = step(&mended, &narrative_id(P2));
    let rule = write["revise"]["checks"]["forbid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "zero_money")
        .expect("zero money is checked");
    let pattern = regex::Regex::new(rule["pattern"].as_str().unwrap()).unwrap();
    for zero in [
        "Indonesia achieved 461 CRM customers with CRM sales of USD 0 and a share of 17.73%.",
        "sales of USD 0.",
        "sales were Rp 0, down",
        "sales of $0.00 this month",
        "USD0",
    ] {
        assert!(pattern.is_match(zero), "{zero}");
    }
    for fine in ["sales of USD 45,043", "sales of USD 0.5 million", "USD 10", "USD 1,0", "a 0 USD plan", "ROAS 0.95x"] {
        assert!(!pattern.is_match(fine), "{fine}");
    }
    let system = write["prompt_template"][0]["text"].as_str().unwrap();
    assert!(system.contains("EMPTY FIGURES") && system.contains("never written as 0"), "{system}");
    assert!(add_report_text_rules(P2.to_owned(), &files(), Language::Indonesian).contains("ANGKA KOSONG"));
}
