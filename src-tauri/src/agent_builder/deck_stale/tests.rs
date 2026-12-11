use serde_json::json;

use super::*;
use crate::agent_builder::file_structure::deck_facts_of;

fn aurora() -> ExampleFileInfo {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    ExampleFileInfo {
        name: "aurora-mbr-2026-09.pptx".into(),
        deck_marks: Some(Vec::new()),
        deck_facts: deck_facts_of(&path),
        ..ExampleFileInfo::default()
    }
}

fn flow(map: Json) -> String {
    json!({
        "graph": { "nodes": [
            { "id": "start", "type": "start", "variables": [
                { "variable": "deck", "type": "file", "label": "Last month's deck (aurora-mbr-2026-09.pptx)" }
            ]},
            { "id": "fill", "type": FILL, "template": "uploads/{{#start.deck#}}", "map": map, "values": {} }
        ]}
    })
    .to_string()
}

/// A map of the twelfth retest: the headline and the overall paragraph of each country, nothing else.
fn partial_map() -> Json {
    json!({ "version": 1, "slides": [
        { "for_each": "countries", "match": { "title": "Concept Level - Aurora Run {{code}}: CRM Contributions", "has_table": true },
          "shapes": [{ "find": { "starts_with": "CRM converted" }, "text": "{{headline}}" }] },
        { "for_each": "countries", "match": { "title": "Concept Level - Aurora Run {{code}}: CRM Contributions", "has_table": false },
          "shapes": [{ "find": { "contains": "Overall performance:" },
                       "paragraphs": [{ "section": "Overall performance:", "text": "{{overall}}" }] }] }
    ]})
}

/// The same map with the title, and the four labelled sections of each narrative slide.
fn full_map() -> Json {
    let mut map = partial_map();
    let slides = map["slides"].as_array_mut().unwrap();
    slides.push(json!({ "match": { "index": 1 }, "shapes": [{ "find": { "text": "September 2026" }, "text": "{{month_name}}" }] }));
    slides[1]["shapes"] = json!([{ "find": { "contains": "Overall performance:" }, "paragraphs": [
        { "section": "Overall performance:", "text": "{{overall}}" },
        { "section": "Campaign performance:", "text": "{{campaign}}" },
        { "section": "Segment performance:", "text": "{{segment}}" },
        { "section": "SKU performance:", "text": "{{sku}}" }
    ]}]);
    map
}

#[test]
fn texts_the_map_leaves_with_a_period_or_figures_go_back_with_their_slides() {
    let problem = stale_problem(&flow(partial_map()), &[aurora()]).unwrap();

    assert!(problem.contains("slide 1 \"September 2026\""), "{problem}");
    assert!(
        problem.contains("slide 3 \"The most converting campaign was"),
        "figures on a slide the map fills: {problem}"
    );
    assert!(!problem.contains("Sample data"), "a copyright line is not a period: {problem}");
    assert!(!problem.contains("slide 4 "), "a slide the map does not reach is the question's: {problem}");
    assert!(problem.contains("keep last month's text or figures"), "{problem}");
    assert!(problem.contains("(slides: 1, 3,"), "{problem}");
}

#[test]
fn a_map_that_fills_the_title_and_every_section_passes() {
    assert_eq!(stale_problem(&flow(full_map()), &[aurora()]), None);
}

#[test]
fn a_flow_without_a_map_object_or_a_deck_is_left_alone() {
    let text_map = flow(json!("maps/crm.yaml"));

    assert_eq!(stale_problem(&text_map, &[aurora()]), None);
    assert_eq!(stale_problem(&flow(partial_map()), &[]), None);
    assert_eq!(stale_problem("not: [yaml", &[aurora()]), None);
}

#[test]
fn a_period_is_a_month_or_a_year_and_not_a_notice() {
    assert!(names_a_period("September 2026"));
    assert!(names_a_period("Laporan Oktober"));
    assert!(names_a_period("Sep 2026 review"));
    assert!(names_a_period("Full year 2026"));
    assert!(!names_a_period("© 2026 Kestrel Retail Group"));
    assert!(!names_a_period("Conversion counted until D+7 | Public email benchmark"));
    assert!(!names_a_period("20260926_WA_Cloudstep Launch"));
    assert!(!names_a_period("Top 3 campaigns, may drive sales"));
}

#[test]
fn the_slides_a_map_does_not_reach_are_asked_about_with_their_titles() {
    let asked = question(&flow(partial_map()), &[aurora()], Language::English).unwrap();

    // The slides of the best and the worst campaign have a question of their own (`deck_campaigns`). The title slide
    // only names the month, which the agent has: it is not asked about (item 374), the stale text check sends it back.
    assert!(asked.starts_with("Slides 18 "), "{asked}");
    assert!(!pending_slides(&flow(partial_map()), &[aurora()]).contains(&1));
    assert!(stale_problem(&flow(partial_map()), &[aurora()]).is_some_and(|problem| problem.contains("September 2026")));
    assert!(!asked.contains("CRM Campaigns"), "{asked}");
    assert!(asked.contains("keep last month's text and figures"), "{asked}");
    assert!(!asked.contains("Thank You"), "a closing slide has nothing to fill: {asked}");
    let id = question(&flow(partial_map()), &[aurora()], Language::Indonesian).unwrap();
    assert!(id.contains("tidak diisi agen dan tetap berisi teks dan angka bulan lalu"), "{id}");
}

#[test]
fn a_map_that_reaches_every_slide_asks_nothing() {
    let mut map = full_map();
    map["slides"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "shapes": [{ "find": { "contains": "" }, "text": "{{all}}" }] }));

    assert_eq!(question(&flow(map), &[aurora()], Language::English), None);
}
