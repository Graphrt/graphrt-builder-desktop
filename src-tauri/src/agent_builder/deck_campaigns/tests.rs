use super::*;

fn aurora() -> DeckFacts {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    super::super::file_structure::deck_facts_of(&path).unwrap()
}

fn lines() -> Vec<String> {
    ["Topic", "Open rate", "CTR", "Conversion"].map(String::from).to_vec()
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
            sheet_columns: vec![crate::agent_builder::file_structure::SheetColumns {
                sheet: "campaign_detail".into(),
                columns: ["Name", "Send Date", "Total Recipients", "Open Rate", "CTR", "Subject", "Preview Text"]
                    .map(String::from)
                    .to_vec(),
            }],
            ..ExampleFileInfo::default()
        },
    ]
}

#[test]
fn the_slides_of_the_best_and_the_worst_campaign_are_found_by_their_labels() {
    let slides = slides_of(&aurora()).unwrap();
    assert_eq!(slides.title, "Concept Level - Aurora Run {{code}}: CRM Campaigns");
    assert_eq!(slides.numbers[..2], [4, 7]);
    assert_eq!(slides.best_label, "MOST PERFORMING CAMPAIGN");
    assert_eq!(slides.worst_label, "LEAST PERFORMING CAMPAIGN");
    assert_eq!(slides.heading, "Campaign Information:");
    assert_eq!(slides.lines, ["Topic", "Open rate", "CTR", "Conversion"]);
    assert_eq!(slides.name_pattern, "^\\d{8}");
    assert_eq!(key_of("Open rate"), "open_rate");
}

#[test]
fn the_person_is_asked_which_figure_orders_the_campaigns_and_which_column_is_the_topic() {
    let asked = question("graph: { nodes: [] }", &files(), Language::English).unwrap();
    assert!(asked.contains("Slides 4, 7") && asked.contains("best and the worst campaign"), "{asked}");
    assert!(asked.contains("`Open Rate`") && asked.contains("`Subject`") && !asked.contains("`Name`"), "{asked}");
    assert!(asked.contains("keep last month's text") && asked.contains("not fill them with a guess"), "{asked}");
    let indonesian = question("graph: { nodes: [] }", &files(), Language::Indonesian).unwrap();
    assert!(indonesian.contains("kampanye terbaik dan terburuk") && indonesian.contains("`Subject`"), "{indonesian}");
}

#[test]
fn no_question_for_a_deck_without_such_slides_or_when_the_draft_has_the_step() {
    let no_deck = vec![ExampleFileInfo { name: "x.xlsx".into(), ..ExampleFileInfo::default() }];
    assert_eq!(question("graph: { nodes: [] }", &no_deck, Language::English), None);
    let answered = "graph:\n  nodes:\n    - { id: campaign_slides, type: duckdb.query }\n";
    assert_eq!(question(answered, &files(), Language::English), None);
    assert!(slide_numbers(&files()).contains(&4));
}

#[test]
fn once_the_step_is_there_the_map_fills_the_boxes_from_its_lists() {
    let flow = "graph:\n  nodes:\n    - { id: campaign_slides, type: duckdb.query }\n    - id: fill\n      type: pptx-template.fill\n      values: {}\n      map: { version: 1, slides: [] }\n";
    let done = add_campaign_rule(flow.to_owned(), &files());
    let document: Json = serde_saphyr::from_str(&done).unwrap();
    let step = document["graph"]["nodes"][1].clone();
    let rule = &step["map"]["slides"][0];
    assert_eq!(rule["for_each"], "campaign_slides");
    assert_eq!(rule["match"]["title"], "Concept Level - Aurora Run {{code}}: CRM Campaigns");
    let shapes = rule["shapes"].as_array().unwrap();
    assert_eq!(shapes.len(), 4);
    assert_eq!(shapes[0]["text"], "{{best.name}}");
    assert_eq!(shapes[0]["find"]["near"]["starts_with"], "MOST PERFORMING CAMPAIGN");
    assert_eq!(
        shapes[1]["paragraphs"][1],
        json!({ "after": "Open rate:", "text": "{{best.open_rate}}", "optional": true })
    );
    assert_eq!(shapes[3]["paragraphs"][3]["text"], "{{worst.conversion}}");
    assert_eq!(step["values"]["campaign_slides"], "{{#campaign_slides.data.value.campaign_slides#}}");
    // Once is enough.
    assert_eq!(add_campaign_rule(done.clone(), &files()), done);
    // Without the step the map is left as it is.
    assert_eq!(add_campaign_rule("graph: { nodes: [] }".into(), &files()), "graph: { nodes: [] }");
}

/// Round 30: the question named the sheet `summary not welcom` of the CRM workbook (a `Total Campaign` column counts
/// campaigns) and listed its columns, not the sheet of the campaigns of the other workbook.
#[test]
fn the_sheet_of_the_campaigns_is_not_a_summary_sheet_that_counts_them() {
    let mut files = files();
    files.insert(
        1,
        ExampleFileInfo {
            name: "template-detail-report.xlsx".into(),
            sheet_columns: vec![crate::agent_builder::file_structure::SheetColumns {
                sheet: "summary not welcom".into(),
                columns: ["DF / Type", "Total Campaign", "Unique Recipient", "Open Rate", "CTR", "Total Converted"]
                    .map(String::from)
                    .to_vec(),
            }],
            ..ExampleFileInfo::default()
        },
    );
    let (file, sheet, columns) = campaign_sheet(&files, &lines()).unwrap();
    assert_eq!((file, sheet), ("template-detail-report.xlsx", "campaign_detail"));
    assert!(columns.contains(&"Total Recipients") && !columns.contains(&"Name"));
    let asked = question("graph:\n  nodes: []\n", &files, Language::English).unwrap();
    assert!(asked.contains("the sheet `campaign_detail`") && !asked.contains("summary not welcom"), "{asked}");
    // A workbook with only the summary sheet is not a sheet of campaigns: `Total Campaign` names nothing.
    files.remove(2);
    assert!(campaign_sheet(&files, &lines()).is_none(), "{:?}", campaign_sheet(&files, &lines()));
}

/// Round 30: the campaigns of Indonesia have no code in their name and the query left the market out.
#[test]
fn a_market_of_the_deck_with_no_campaign_entry_is_sent_back_by_the_trial() {
    let outputs = |codes: &[&str]| {
        let entries: Vec<Json> = codes.iter().map(|code| serde_json::json!({ "code": code })).collect();
        std::collections::HashMap::from([(
            "campaign_slides".to_owned(),
            serde_json::json!({ "data": { "value": { "campaign_slides": entries } } }),
        )])
    };
    let files = files();
    let problem = coverage_problem(&outputs(&["PH", "MY", "sg", "VN"]), &files).unwrap();
    assert!(problem.contains("no entry for ID") && problem.contains("campaign and a country column"), "{problem}");
    assert_eq!(coverage_problem(&outputs(&["ID", "PH", "MY", "SG", "VN"]), &files), None);
    assert_eq!(coverage_problem(&outputs(&[]), &files), None, "an empty report is said by its own checks");
    assert_eq!(coverage_problem(&std::collections::HashMap::new(), &files), None);
}

/// Round 33: the question offered `Segment Summary Collab` of the campaign workbook (a `Campaign` column and seven columns
/// of opens, clicks and transactions) and not `campaign_detail`, whose `Open Rate` and `CTR` are lines of the slides. The
/// person's answer then named columns of neither, and the builder left the campaign slides as last month's.
#[test]
fn the_sheet_with_the_lines_of_the_slides_is_offered_before_one_with_more_figures() {
    let mut files = files();
    files.push(ExampleFileInfo {
        name: "monthly-segment-campaign.xlsx".into(),
        sheet_columns: vec![crate::agent_builder::file_structure::SheetColumns {
            sheet: "Segment Summary Collab".into(),
            columns: [
                "Campaign",
                "DF Segment",
                "Segment",
                "Unique Recipient",
                "Unique Open",
                "Unique Click",
                "TRX Delivery",
                "TRX Delivery Only",
                "TRX Open Only",
                "TRX Click Only",
                "New Customers",
                "Existing Customers",
            ]
            .map(String::from)
            .to_vec(),
        }],
        ..ExampleFileInfo::default()
    });
    let (_, sheet, _) = campaign_sheet(&files, &lines()).unwrap();
    assert_eq!(sheet, "campaign_detail");
    // Without lines to go by, the sheet with the most figures of a campaign is still the one.
    let (_, sheet, _) = campaign_sheet(&files, &[]).unwrap();
    assert_eq!(sheet, "Segment Summary Collab");
}

/// Item 374's round 2: the economy agent's turn 2 answered the campaign question, put the ranking by CTR into its query
/// of figures and wrote no step `campaign_slides`; the deck kept September's campaigns. A change that answers it is
/// told the step to write; the good agent, which wrote the step, and the turns about other things get no note.
#[test]
fn a_change_that_answers_the_campaign_question_is_told_the_step_to_write() {
    let economy = include_str!("../brief_check/fixtures/item374-r2-economy-flow-t1.yaml");
    let answer = include_str!("../brief_check/fixtures/item374-economy-turn2-instruction.txt");
    let note = answer_note(economy, &files(), answer).expect("a note");
    assert!(note.contains("`campaign_slides`") && note.contains("(4, 7, 10, 13, 16)"), "{note}");
    assert_eq!(answer_note(economy, &files(), "Add Vietnam to the countries and move the schedule to 9."), None);
    let good_after = include_str!("../brief_check/fixtures/item374-r2-good-flow-t2.yaml");
    assert_eq!(answer_note(good_after, &files(), answer), None, "the step is there");
}
