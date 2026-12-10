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
    assert_eq!(rule["shapes"][0]["text"], "{{summary_lines}}");
    assert_eq!(rule["shapes"][1]["find"]["starts_with"], "Shift budget to");
    assert!(fill["values"]["summary_lines"].as_str().unwrap().contains("structured_output.summary_lines"));
    let narrative = nodes.iter().find(|node| node["type"] == "llm" && node.get("grounding").is_some()).unwrap();
    assert_eq!(narrative["structured_output"]["schema"]["properties"]["closing_advice"]["type"], "string");
    let prompt = narrative["prompt_template"].to_string();
    assert!(prompt.contains(MARK) && prompt.contains("Aurora Run ID: 486 converted customers"), "{prompt}");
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
