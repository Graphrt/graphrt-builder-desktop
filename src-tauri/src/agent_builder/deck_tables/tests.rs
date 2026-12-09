use super::*;
use crate::agent_builder::file_structure::ExtractSheet;
use crate::agent_builder::language::Language;

const P2: &str = include_str!("../eval7_fixtures/p2-eval7-t4.yaml");

fn aurora() -> DeckFacts {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    super::super::file_structure::deck_facts_of(&path).unwrap()
}

fn files() -> Vec<ExampleFileInfo> {
    vec![
        ExampleFileInfo {
            name: "aurora-mbr-2026-09.pptx".into(),
            deck_facts: Some(aurora()),
            deck_marks: Some(Vec::new()),
            ..ExampleFileInfo::default()
        },
        ExampleFileInfo {
            name: "template-detail-report.xlsx".into(),
            sheets: vec!["summary not welcom".into(), "New Vs Existing".into(), "Uplift".into()],
            extract_sheets: vec![
                ExtractSheet { sheet: "summary not welcom".into(), name_from: "first_value".into() },
                ExtractSheet { sheet: "New Vs Existing".into(), name_from: "first_value".into() },
                ExtractSheet { sheet: "Uplift".into(), name_from: "title".into() },
            ],
            ..ExampleFileInfo::default()
        },
    ]
}

fn mended() -> String {
    let covered = super::super::block_checks::add_block_coverage(P2.to_owned(), Language::English);
    let with_map = super::super::deck_narrative_map::add_narrative_map(covered, &files(), Language::English);
    add_table_fill(with_map, &files())
}

#[test]
fn the_deck_says_its_tables_and_the_block_of_each_country() {
    let family = family_of(&aurora()).unwrap();
    let plan = plan_of(&aurora(), &family).unwrap();

    assert_eq!(plan.tables.len(), 3);
    assert_eq!(plan.tables[0].rows, ["Total", "Email", "WA"]);
    assert_eq!(plan.tables[0].headers[0], "Total Campaign");
    assert_eq!((plan.tables[0].label_column, plan.tables[0].first_column), (2, 3));
    assert_eq!(plan.tables[2].headers, ["Control Group", "Exposed Group", "Uplift"]);
    assert_eq!(plan.countries[0], ("ID".to_owned(), "AuroraRun.id".to_owned()));
    assert_eq!(plan.countries.len(), 5);
}

#[test]
fn the_flow_gets_the_block_steps_the_query_the_values_and_the_table_rule_in_front_of_the_fill() {
    let flow = mended();
    let document: Json = serde_saphyr::from_str(&flow).unwrap();
    let nodes = document["graph"]["nodes"].as_array().unwrap();
    let ids: Vec<&str> = nodes.iter().filter_map(|node| node["id"].as_str()).collect();

    // The summary sheet is read already; the two other block sheets get a step each.
    assert!(
        ids.contains(&"deck_blocks_1") && ids.contains(&"deck_blocks_2") && ids.contains(&"deck_tables"),
        "{ids:?}"
    );
    let query = nodes.iter().find(|node| node["id"] == "deck_tables").unwrap();
    assert_eq!(query["tables"].as_object().unwrap().len(), 3);
    let sql = query["sql"].as_str().unwrap();
    assert!(
        sql.contains("('ID', 'AuroraRun.id')") && sql.contains("list_contains(columns, 'Total Campaign')"),
        "{sql}"
    );
    assert!(sql.contains("label = 'email'") && sql.contains("t3_r6"), "{sql}");

    let fill = nodes.iter().find(|node| node["id"] == "fill_deck").unwrap();
    assert_eq!(fill["values"]["deck_tables"], "{{#deck_tables.data.value.deck_tables#}}");
    // (the rules for the month of the report, when the step has one, come before it)
    let rule = fill["map"]["slides"].as_array().unwrap().iter().find(|rule| rule["for_each"] == "deck_tables").unwrap();
    assert_eq!(rule["for_each"], "deck_tables");
    assert_eq!(rule["match"]["has_table"], true);
    assert_eq!(rule["tables"][0]["rows"]["Email"]["values"], "{{t1.r1}}");
    assert_eq!(rule["tables"][2]["first_column"], 3);

    // The approval still leads to the chain, and the chain to the fill.
    let edges = document["graph"]["edges"].as_array().unwrap();
    let from = |source: &str| -> Vec<String> {
        edges
            .iter()
            .filter(|edge| edge["source"] == source)
            .filter_map(|edge| edge["target"].as_str().map(str::to_owned))
            .collect()
    };
    assert_eq!(from("approve_crm_lead_text"), ["deck_blocks_1"]);
    assert_eq!(from("deck_blocks_1"), ["deck_blocks_2"]);
    assert_eq!(from("deck_blocks_2"), ["deck_tables"]);
    assert_eq!(from("deck_tables"), ["fill_deck"]);
    assert_eq!(edges.iter().find(|edge| edge["source"] == "approve_crm_lead_text").unwrap()["handle"], "send");
}

#[test]
fn a_second_pass_changes_nothing_and_a_deck_without_tables_or_workbook_is_left_alone() {
    let once = mended();
    assert_eq!(add_table_fill(once.clone(), &files()), once);
    let with_map = super::super::deck_narrative_map::add_narrative_map(P2.to_owned(), &files(), Language::English);
    let deck_only = vec![files().remove(0)];
    assert_eq!(add_table_fill(with_map.clone(), &deck_only), with_map);
    assert_eq!(add_table_fill(P2.to_owned(), &files()), P2);
}

#[test]
fn the_map_reaches_the_tables_and_the_draft_with_it_has_nothing_left_to_ask() {
    let flow = mended();
    assert_eq!(crate::agent_builder::deck_map::map_problem(&flow, &files()), None);
    let asked = crate::agent_builder::deck_places::questions(&flow, &files(), Language::English);
    assert!(asked.is_empty(), "{asked:?}");
}

#[test]
fn the_narrative_is_told_the_names_of_the_deck_not_every_block_of_the_sheet() {
    let flow = mended();
    let document: Json = serde_saphyr::from_str(&flow).unwrap();
    let nodes = document["graph"]["nodes"].as_array().unwrap();
    let write = nodes.iter().find(|node| node["id"] == "write_report").unwrap();
    let text = write["prompt_template"].to_string();
    assert!(!text.contains(".data.names#"), "{text}");
    assert!(
        text.contains("AuroraRun.id, AuroraRun.ph, AuroraRun.my, AuroraRun.sg, AuroraRun.vn [deck blocks]"),
        "{text}"
    );
    assert!(!text.contains("Pinewood"), "{text}");
    // The check that the model is told the names of the blocks it reads accepts the names written out.
    assert_eq!(crate::agent_builder::block_checks::block_facts_not_in_the_narrative(&flow), None);
}

#[test]
fn a_revision_keeps_the_table_rule_and_the_narrative_map_does_not_overwrite_it() {
    let flow = mended();
    let again = super::super::deck_narrative_map::add_narrative_map(flow.clone(), &files(), Language::English);
    assert_eq!(again, flow);
}

/// Round 22: the sheet `Uplift` has a header whose first word is `No` (read as a yes or no), so no header was found and
/// the app never read its blocks; and the deck's `New vs Existing` table names the block in its first column, so its
/// row names were taken from the wrong column. Needs the synthetic dataset of the measures.
#[tokio::test]
async fn the_sheets_and_tables_of_new_vs_existing_and_uplift_are_found() {
    let Ok(dir) = std::env::var("GRAPHRT_REPORT_DATA") else { return };
    let paths: Vec<String> =
        ["template-detail-report.xlsx", "aurora-mbr-2026-09.pptx"].iter().map(|name| format!("{dir}/{name}")).collect();
    let attached = super::super::file_structure::attached_files_note(&paths).await.unwrap().unwrap();
    let workbook = &attached.files[0];
    let sheets: Vec<&str> = workbook.extract_sheets.iter().map(|sheet| sheet.sheet.as_str()).collect();
    assert_eq!(sheets, ["summary not welcom", "New Vs Existing", "Uplift"], "{:?}", workbook.extract_sheets);
    let deck = attached.files[1].deck_facts.as_ref().unwrap();
    let slide = deck.slides.iter().find(|slide| slide.tables.len() == 3).unwrap();
    assert_eq!(slide.tables[1].row_labels(), ["Total Customer", "New Purchases", "Existing Purchases"]);
    assert_eq!(slide.tables[2].row_labels().len(), 7);
}
