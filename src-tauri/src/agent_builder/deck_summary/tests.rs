use super::*;
use crate::agent_builder::deck_narrative_map::add_narrative_map;

/// The final document of turn 4 of the seventh retest p2: a fill step with no map over the aurora deck.
const P2: &str = include_str!("../eval7_fixtures/p2-eval7-t4.yaml");

fn aurora() -> DeckFacts {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    super::super::file_structure::deck_facts_of(&path).unwrap()
}

fn files() -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "aurora-mbr-2026-09.pptx".into(),
        deck_facts: Some(aurora()),
        deck_marks: Some(Vec::new()),
        ..ExampleFileInfo::default()
    }]
}

#[test]
fn the_slide_with_a_line_for_each_market_is_found() {
    let deck = aurora();
    let family = family_of(&deck).unwrap();
    let slide = summary_slide(&deck, &family).expect("a summary slide");
    assert_eq!(slide.number, 18);
    assert_eq!(slide.lines.len(), 5);
    assert_eq!(slide.start, "Aurora Run ID:");
    assert_eq!(
        slide.closing.as_deref(),
        Some("Shift budget to the campaigns with the best conversion and refresh the least performing one.")
    );
    // The slides of the markets themselves are not it.
    let mut only_markets = deck.clone();
    only_markets.slides.retain(|slide| slide.number != 18);
    assert_eq!(summary_slide(&only_markets, &family), None);
}

/// Round 30: slide 18 kept last month's lines and sentence after the person answered the question about it.
#[test]
fn the_narrative_is_asked_for_the_lines_and_the_map_writes_them_on_the_slide() {
    let with_map = add_narrative_map(P2.to_owned(), &files(), Language::English);
    let made = add_summary_rules(with_map.clone(), &files(), Language::English);
    let document: Json = serde_saphyr::from_str(&made).unwrap();
    let nodes = document["graph"]["nodes"].as_array().unwrap();
    let fill = nodes.iter().find(|node| node["type"] == FILL).unwrap();
    let rule = fill["map"]["slides"]
        .as_array()
        .unwrap()
        .iter()
        .find(|slide| slide["name"] == "summary of the month")
        .expect("the rule of the summary slide");
    assert_eq!(rule["match"]["contains"], "Aurora Run ID:");
    assert_eq!(rule["shapes"][0]["find"]["starts_with"], "Aurora Run ID:");
    assert_eq!(rule["shapes"][0]["text"], "{{deck_summary_lines}}");
    assert_eq!(rule["shapes"][1]["find"]["starts_with"], "Shift budget to");
    assert!(fill["values"]["deck_summary_lines"].as_str().unwrap().contains("structured_output.summary_lines"));
    let narrative = nodes.iter().find(|node| node["type"] == "llm" && node.get("grounding").is_some()).unwrap();
    assert_eq!(narrative["structured_output"]["schema"]["properties"]["closing_advice"]["type"], "string");
    let prompt = narrative["prompt_template"].to_string();
    assert!(
        prompt.contains(MARK) && prompt.contains("Aurora Run ID: N converted customers, USD N CRM sales."),
        "{prompt}"
    );
    assert!(!prompt.contains("486"), "last month's figures are not shown, the model copies them: {prompt}");
    // Once.
    assert_eq!(add_summary_rules(made.clone(), &files(), Language::English), made);
    assert!(add_summary_rules(with_map, &files(), Language::Indonesian).contains(MARK_ID));
}

#[test]
fn a_deck_without_such_a_slide_or_a_map_that_is_not_ours_is_left_alone() {
    assert_eq!(add_summary_rules(P2.to_owned(), &files(), Language::English), P2, "no map object yet");
    let mut deck = files();
    deck[0].deck_facts.as_mut().unwrap().slides.retain(|slide| slide.number != 18);
    let with_map = add_narrative_map(P2.to_owned(), &files(), Language::English);
    assert_eq!(add_summary_rules(with_map.clone(), &deck, Language::English), with_map);
}

/// Round 31 on main: the model's own value `summary_lines` held the list of countries and its own rule wrote the line of
/// each market, so slide 18 came out with that list as JSON.
#[test]
fn the_models_value_and_rule_of_the_same_lines_do_not_reach_the_slide() {
    let with_map = add_narrative_map(P2.to_owned(), &files(), Language::English);
    let mut document: Json = serde_saphyr::from_str(&with_map).unwrap();
    for node in document["graph"]["nodes"].as_array_mut().unwrap() {
        if node["type"] == FILL {
            node["values"]["summary_lines"] = json!("{{#write.structured_output.countries#}}");
            node["map"]["slides"].as_array_mut().unwrap().push(json!({
                "for_each": "summary_lines", "match": { "index": 18 },
                "shapes": [{ "find": { "starts_with": "Aurora Run {{code}}:" }, "text": "Aurora Run {{code}}: {{headline}}" }]
            }));
        }
    }
    let made = add_summary_rules(serde_saphyr::to_string(&document).unwrap(), &files(), Language::English);
    let document: Json = serde_saphyr::from_str(&made).unwrap();
    let fill = document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["type"] == FILL).unwrap();
    let slides = fill["map"]["slides"].to_string();
    assert!(!slides.contains("{{headline}}"), "the model's rule of the lines is gone: {slides}");
    assert!(slides.contains("{{deck_summary_lines}}"));
    assert!(fill["values"]["deck_summary_lines"].as_str().unwrap().ends_with(".structured_output.summary_lines#}}"));
    assert_eq!(add_summary_rules(made.clone(), &files(), Language::English), made, "once");
}

/// The box of the lines is replaced whole, so none of them is last month's for the check of stale texts.
#[test]
fn every_line_of_the_box_counts_as_written_for_the_stale_check() {
    let made =
        add_summary_rules(add_narrative_map(P2.to_owned(), &files(), Language::English), &files(), Language::English);
    let problem = crate::agent_builder::deck_stale::stale_problem(&made, &files()).unwrap_or_default();
    assert!(!problem.contains("slide 18"), "{problem}");
}

/// Round 33: the narrative copied the figures of the example (`Aurora Run SG: 89 converted customers`, September's) onto
/// the Summary slide. A paragraph an earlier build wrote is mended to the lines without figures.
#[test]
fn a_paragraph_that_showed_last_months_figures_is_mended() {
    let with_map = add_narrative_map(P2.to_owned(), &files(), Language::English);
    let made = add_summary_rules(with_map, &files(), Language::English);
    let old = made.replace(
        "`Aurora Run ID: N converted customers, USD N CRM sales.` and `Aurora Run PH: N converted customers, USD N CRM sales.`",
        "`Aurora Run ID: 486 converted customers, USD 53,088 CRM sales.` and `Aurora Run PH: 149 converted customers, USD 15,629 CRM sales.`",
    );
    assert_ne!(old, made, "the test rewrote the paragraph as an earlier build did");
    let mended = add_summary_rules(old, &files(), Language::English);
    assert!(!mended.contains("486 converted"), "{mended}");
    assert!(mended.contains("Aurora Run ID: N converted customers"), "{mended}");
    assert!(mended.contains("this month's facts"), "the note on N comes with it: {mended}");
}

#[test]
fn figures_become_n() {
    assert_eq!(
        without_figures("Aurora Run ID: 486 converted customers, USD 53,088.16 CRM sales."),
        "Aurora Run ID: N converted customers, USD N CRM sales."
    );
}
