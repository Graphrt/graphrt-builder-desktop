use super::*;
use crate::agent_builder::file_structure::ExtractSheet;

fn files() -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "detail.xlsx".into(),
        sheets: vec!["Totals".into(), "Mix".into(), "Lift".into(), "Notes".into()],
        extract_sheets: vec![
            ExtractSheet { sheet: "Totals".into(), name_from: "first_value".into() },
            ExtractSheet { sheet: "Mix".into(), name_from: "first_value".into() },
            ExtractSheet { sheet: "Lift".into(), name_from: "title".into() },
        ],
        ..ExampleFileInfo::default()
    }]
}

/// The narrative reads the totals tab only; the Mix tab is read for the deck, the segments tab for the SQL.
const FLOW: &str = r#"
graph:
  nodes:
    - { id: start, type: start }
    - { id: totals, type: excel-csv.extract_blocks, input: "uploads/{{#start.detail#}}", sheet: Totals, name_from: first_value, digest: true }
    - { id: mix, type: excel-csv.extract_blocks, input: "uploads/{{#start.detail#}}", sheet: Mix, name_from: first_value }
    - { id: read_segments, type: excel-csv.read, input: "uploads/{{#start.segments#}}", sheet: Segments }
    - { id: numbers, type: duckdb.query, sql: "SELECT 1 AS value" }
    - id: write
      type: llm
      prompt_template:
        - { role: user, text: "Month: 2026-10\nTotals:\n{{#totals.data.digest#}}" }
      grounding:
        facts: [[numbers, data, value], [totals, data, facts]]
        check: numbers
    - { id: end, type: end }
  edges:
    - { source: start, target: totals }
    - { source: totals, target: numbers }
    - { source: numbers, target: write }
    - { source: write, target: mix }
    - { source: mix, target: end }
"#;

fn with_workbooks() -> Vec<ExampleFileInfo> {
    let mut files = files();
    files.push(ExampleFileInfo {
        name: "segments.xlsx".into(),
        sheets: vec!["Segments".into()],
        ..ExampleFileInfo::default()
    });
    files
}

#[test]
fn the_tabs_the_narrative_does_not_read_are_added_to_its_prompt_and_its_number_check() {
    let (flow, added) = add(FLOW.to_owned(), &with_workbooks(), false);
    assert_eq!(added.tabs, ["Mix", "Lift", "Segments"], "{added:?}");
    let document: Json = serde_saphyr::from_str(&flow).unwrap();
    let nodes = document["graph"]["nodes"].as_array().unwrap();
    let write = nodes.iter().find(|node| node["id"] == "write").unwrap();
    let prompt = write["prompt_template"][0]["text"].as_str().unwrap();
    assert!(prompt.contains("Totals:\n{{#totals.data.digest#}}"), "{prompt}");
    assert!(prompt.contains("Mix tab:\n{{#digest_1.data.digest#}}"), "{prompt}");
    assert!(
        prompt.contains("Lift tab:\n{{#digest_2.data.digest#}}"),
        "a tab no step reads gets a step of its own: {prompt}"
    );
    assert!(prompt.contains("Segments tab:\n{{#read_segments.data.rows#}}"), "{prompt}");
    let facts = write["grounding"]["facts"].to_string();
    assert!(
        facts.contains("[\"digest_1\",\"data\",\"facts\"]") && facts.contains("[\"read_segments\",\"data\",\"rows\"]"),
        "{facts}"
    );
    let digest = nodes.iter().find(|node| node["id"] == "digest_2").unwrap();
    assert_eq!(digest["sheet"], "Lift");
    assert_eq!(digest["digest"], true);
    assert_eq!(digest["input"], "uploads/{{#start.detail#}}", "the input the draft reads that workbook through");
    let edges = document["graph"]["edges"].to_string();
    assert!(
        edges.contains("\"source\":\"digest_2\",\"target\":\"write\"")
            && edges.contains("\"source\":\"read_segments\",\"target\":\"write\""),
        "{edges}"
    );
}

#[test]
fn a_step_that_runs_after_the_narrative_is_not_read_by_it() {
    // `mix` comes after `write` in FLOW: reading it would make a cycle, so the tab gets a step of its own.
    let (flow, added) = add(FLOW.to_owned(), &with_workbooks(), false);
    assert!(added.tabs.contains(&"Mix".to_owned()));
    let document: Json = serde_saphyr::from_str(&flow).unwrap();
    let write =
        document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == "write").unwrap().clone();
    let prompt = write["prompt_template"][0]["text"].as_str().unwrap();
    assert!(!prompt.contains("{{#mix."), "{prompt}");
    assert!(prompt.contains("Mix tab:\n{{#digest_"), "{prompt}");
    let edges = document["graph"]["edges"].to_string();
    assert!(!edges.contains("\"source\":\"mix\",\"target\":\"write\""), "no cycle: {edges}");
}

#[test]
fn nothing_is_added_twice_and_a_draft_without_a_narrative_is_left_alone() {
    let (once, _) = add(FLOW.to_owned(), &with_workbooks(), false);
    let (twice, added) = add(once.clone(), &with_workbooks(), false);
    assert_eq!(twice, once);
    assert!(added.tabs.is_empty());
    let (same, none) =
        add("graph:\n  nodes:\n    - { id: start, type: start }\n  edges: []\n".to_owned(), &with_workbooks(), false);
    assert!(none.tabs.is_empty() && same.contains("start"));
}

#[test]
fn the_reply_says_which_tabs_and_that_missing_figures_are_not_made_up() {
    let added = Added { tabs: vec!["Mix".into(), "Lift".into()] };
    let said = note(&added, Language::English).unwrap();
    assert!(said.contains("`Mix`, `Lift`") && said.contains("leaves it out"), "{said}");
    assert!(note(&added, Language::Indonesian).unwrap().contains("tab `Mix`, `Lift`"));
    assert_eq!(note(&Added::default(), Language::English), None);
}

/// Item 378: the rows of a tab hold the notes of customers; the narrative gets them only when nothing keeps them away.
#[test]
fn the_rows_of_a_tab_are_not_given_to_the_narrative_when_personal_data_stays_away_from_the_model() {
    let (flow, added) = add(FLOW.to_owned(), &with_workbooks(), true);
    assert!(!added.tabs.contains(&"Segments".to_owned()), "{added:?}");
    assert!(!flow.contains("read_segments.data.rows"), "{flow}");
    // The figures of the blocks tabs (one line per value) still are.
    assert!(added.tabs.contains(&"Mix".to_owned()), "{added:?}");
}
