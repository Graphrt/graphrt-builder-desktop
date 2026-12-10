use super::*;
use crate::agent_builder::deck_map;
use crate::agent_builder::deck_places;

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

fn step_of(flow: &str, id: &str) -> Json {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone()
}

#[test]
fn the_slides_that_repeat_per_country_are_found_by_the_code_in_their_title() {
    let family = family_of(&aurora()).unwrap();

    // `CRM` is in every title too, but it is the same in all of them: only the country code varies.
    assert_eq!(family.title, "Concept Level - Aurora Run {{code}}: CRM Contributions");
    assert_eq!(family.codes, ["ID", "PH", "MY", "SG", "VN"]);
    assert_eq!(family.label, "Overall performance:");
}

#[test]
fn a_deck_that_does_not_repeat_a_slide_has_no_family() {
    let mut deck = aurora();
    deck.slides.retain(|slide| slide.title.as_deref().is_some_and(|title| title.contains("ID:")));
    assert_eq!(family_of(&deck), None);
}

#[test]
fn the_narrative_of_each_country_gets_a_map_the_deck_has_every_place_of() {
    let mended = add_narrative_map(P2.to_owned(), &files(), Language::English);

    let fill = step_of(&mended, "fill_deck");
    assert_eq!(fill["map"]["slides"][0]["for_each"], "items");
    assert_eq!(fill["map"]["slides"][0]["shapes"][0]["paragraphs"][0]["text"], "{{status}}");
    // The map is the kind the check of a model's map accepts, and it reaches the deck.
    assert_eq!(deck_map::map_problem(&mended, &files()), None);
    let reading = deck_map::read_map(&fill["map"], &aurora());
    assert_eq!(reading.unmatched, Vec::<String>::new());
    assert!(reading.touched >= 1);
    // The entries carry the deck's code, and the narrative step is told once.
    let narrative = step_of(&mended, "write_report");
    assert_eq!(
        narrative["structured_output"]["schema"]["properties"]["items"]["items"]["properties"]["code"]["type"],
        "string"
    );
    assert!(narrative["structured_output"]["schema"]["properties"]["items"]["items"]["required"]
        .as_array()
        .unwrap()
        .contains(&json!("code")));
    let text = narrative["prompt_template"][1]["text"].as_str().unwrap();
    assert!(text.contains("the deck's code for it (ID, PH, MY, SG, VN)"), "{text}");
    assert_eq!(add_narrative_map(mended.clone(), &files(), Language::English), mended);
}

#[test]
fn the_deck_is_no_longer_a_gap_to_ask_about_as_a_whole_only_the_tables_are() {
    let before = deck_places::questions(P2, &files(), Language::English);
    assert!(before[0].contains("Which number goes in which part of the deck?"), "{before:?}");

    let mended = add_narrative_map(P2.to_owned(), &files(), Language::English);
    let asked = deck_places::questions(&mended, &files(), Language::English);

    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("overall performance paragraph of each country"), "{asked:?}");
    assert!(asked[0].contains("a table with the header No | Concept | Total Campaign"), "{asked:?}");
    assert!(asked[0].ends_with("Which number goes in which table?"), "{asked:?}");
    // Indonesian reads as Indonesian.
    let asked = deck_places::questions(&mended, &files(), Language::Indonesian);
    assert!(asked[0].contains("tabelnya belum punya angka"), "{asked:?}");
}

#[test]
fn a_step_with_its_own_map_or_a_deck_with_marks_is_left_alone() {
    let mended = add_narrative_map(P2.to_owned(), &files(), Language::English);
    assert_eq!(add_narrative_map(mended.clone(), &files(), Language::English), mended);
    let with_marks = vec![ExampleFileInfo { deck_marks: Some(vec!["{{month}}".into()]), ..files().remove(0) }];
    assert_eq!(add_narrative_map(P2.to_owned(), &with_marks, Language::English), P2);
    assert_eq!(add_narrative_map(P2.to_owned(), &[], Language::English), P2);
}

#[test]
fn a_revision_that_drops_the_codes_from_the_prompt_is_told_them_again_and_the_map_stays() {
    let mended = add_narrative_map(P2.to_owned(), &files(), Language::English);
    let revised = mended.replace("(ID, PH, MY, SG, VN)", "").replace("the deck's code", "a code for the deck");
    assert!(!revised.contains("ID, PH, MY, SG, VN"));

    let again = add_narrative_map(revised.clone(), &files(), Language::English);

    let text = step_of(&again, "write_report")["prompt_template"][1]["text"].as_str().unwrap().to_owned();
    assert!(text.contains("the deck's code for it (ID, PH, MY, SG, VN)"), "{text}");
    assert!(text.contains("gets an empty `code`"), "{text}");
    assert_eq!(step_of(&again, "fill_deck")["map"], step_of(&mended, "fill_deck")["map"]);
    // Told once: a second pass changes nothing.
    assert_eq!(add_narrative_map(again.clone(), &files(), Language::English), again);
}

#[test]
fn a_map_of_the_model_whose_slide_rule_has_no_match_is_replaced_by_the_apps() {
    let own = add_narrative_map(P2.to_owned(), &files(), Language::English);
    let broken = own.replace("match:", "matches:");
    assert_ne!(broken, own);
    let mended = add_narrative_map(broken, &files(), Language::English);
    assert_eq!(
        step_of(&mended, "fill_deck")["map"]["slides"][0]["match"]["title"],
        "Concept Level - Aurora Run {{code}}: CRM Contributions"
    );
}

#[test]
fn a_model_that_rewrote_the_narrative_rule_in_its_own_words_gets_the_apps_and_the_codes() {
    let own = add_narrative_map(P2.to_owned(), &files(), Language::English);
    let reworded = own
        .replace("name: overall performance of each country", "name: country overview")
        .replace("required: false", "required: true");
    let mended = add_narrative_map(reworded, &files(), Language::English);
    assert_eq!(step_of(&mended, "fill_deck")["map"]["slides"][0]["name"], "overall performance of each country");
    assert_eq!(step_of(&mended, "fill_deck")["map"]["slides"][0]["required"], false);
}

#[test]
fn the_sentence_of_each_countrys_table_slide_is_filled_from_its_entry() {
    // Round 24: `CRM converted 486 customers (...) and drove USD 53,088 in sales.` stayed last month's on every country.
    let aurora = aurora();
    let family = family_of(&aurora).unwrap();
    let rule = insight_rule(&aurora, &family, "items").unwrap();
    assert_eq!(rule["for_each"], "items");
    assert_eq!(rule["match"]["has_table"], true);
    assert_eq!(rule["shapes"][0]["find"]["starts_with"], "CRM converted");
    assert_eq!(rule["shapes"][0]["text"], "{{status}}");
}

/// Round 30: the app's rule and the model's wrote the `Overall performance:` paragraph of every country, and the plugin
/// flagged 62 `shape_missing` and `paragraph_missing`.
#[test]
fn a_paragraph_the_rule_of_the_app_writes_is_not_written_again_by_the_model() {
    let app = map_of(&family_of(&aurora()).unwrap(), "narrative");
    let model = json!({
        "version": 1,
        "slides": [{
            "name": "narrative of each country",
            "for_each": "narrative",
            "match": { "title": "Concept Level - Aurora Run {{code}}: CRM Contributions" },
            "shapes": [{
                "find": { "contains": "Overall performance:" },
                "paragraphs": [
                    { "section": "Overall performance:", "text": "{{overall}}" },
                    { "section": "Campaign performance:", "text": "{{campaign}}" },
                    { "section": "Segment performance:", "text": "{{segment}}" }
                ]
            }]
        }]
    });
    let merged = merge_maps(&app, &model);
    let slides = merged["slides"].as_array().unwrap();
    let sections: Vec<String> = slides
        .iter()
        .flat_map(|slide| slide["shapes"].as_array().cloned().unwrap_or_default())
        .flat_map(|shape| shape["paragraphs"].as_array().cloned().unwrap_or_default())
        .map(|paragraph| paragraph["section"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(sections.iter().filter(|section| *section == "Overall performance:").count(), 1, "{sections:?}");
    assert!(
        sections.contains(&"Campaign performance:".to_owned()) && sections.contains(&"Segment performance:".to_owned())
    );
    // The app's is the one that stays.
    assert_eq!(merged["slides"][0]["shapes"][0]["paragraphs"][0]["text"], "{{status}}");
    // A model rule that only repeated the app's goes.
    let only_repeat = json!({ "version": 1, "slides": [{
        "for_each": "narrative", "match": { "title": "Concept Level - Aurora Run {{code}}: CRM Contributions" },
        "shapes": [{ "find": { "contains": "Overall performance:" }, "paragraphs": [{ "section": "Overall performance:", "text": "{{overall}}" }] }]
    }]});
    assert_eq!(merge_maps(&app, &only_repeat)["slides"].as_array().unwrap().len(), 1);
}
