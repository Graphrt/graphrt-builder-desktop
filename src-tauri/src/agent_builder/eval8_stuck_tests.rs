//! The p1 and p2 drafts of the eighth retest (gpt-5.4-mini as the builder), replayed through what
//! the app does for what they got wrong. No model is called: each reply is a document the builder
//! wrote, or the same one again.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use serde_json::{json, Value as Json};

use super::file_structure::ExampleFileInfo;
use super::language::Language;
use super::project_tests::PublishedCatalog;
use super::*;

/// p1 after the app's repair rounds: `source_mismatch` compares two totals of the transactions.
const P1: &str = include_str!("eval8_fixtures/p1-eval8.yaml");
/// p2 as it was run: three values of the model's own over a deck that has no marks.
const P2: &str = include_str!("eval8_fixtures/p2-eval8.yaml");

const P1_REQUEST: &str =
    "Tiap tanggal 3 jam 9 pagi saya perlu report CRM bulanan buat brand Aurora Run di lima negara. \
     Sebelum narasi dibuat, angka dari tiga sumber itu harus dicek dulu: total Email + WA harus sama dengan total CRM.";

fn builder_replaying(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

fn step_of(flow: &str, id: &str) -> Json {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_the_rule_the_model_kept_is_left_out_by_the_app_and_the_person_is_told() {
    let _catalog = PublishedCatalog::publish().await;
    let db = Database::open_in_memory().unwrap();
    // The model writes the same document every time, as it did seven times in the retest.
    // The draft also crosses its queries with `ON 1 = 1` (the SQL checks send that back on their own);
    // here only the rule is in question, so the joins are on a key.
    let p1 = P1.replace("s ON 1 = 1", "s ON s.segment = r.country").replace("u ON 1 = 1", "u ON u.type = r.country");
    assert_ne!(p1, P1);
    let reply = format!("Saya buat alurnya.\nAgent name: Laporan CRM\n```yaml\n{p1}```\n");
    let (mock, builder) = builder_replaying(vec![reply.clone(), reply.clone(), reply.clone(), reply]);
    let request = BuildRequest { description: P1_REQUEST.into(), kind: Some(AgentKind::Task), ..Default::default() };

    let result = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    let agent = match result {
        Ok(agent) => agent,
        Err(error) => panic!("the build must not fail on this rule: {error:?}"),
    };

    // The model was told once, then the app made the change: two calls, not eight.
    assert!(mock.requests().len() <= 3, "{} calls", mock.requests().len());
    assert!(!agent.flow_yaml.contains("source_mismatch"), "{}", agent.flow_yaml);
    assert!(agent.flow_yaml.contains("missing_country"), "the other rules stay");
    let reply = db.list_builder_messages(&agent.id).unwrap().into_iter().find_map(|message| message.explanation);
    let reply = reply.unwrap_or_default();
    assert!(reply.contains("Cek \"Total Email + WA tidak sama dengan total CRM\" tidak saya pasang"), "{reply}");
    // The person is asked for a sheet or a column, not for a file they attached.
    assert!(reply.contains("sheet atau kolom di file yang sudah Anda lampirkan"), "{reply}");
}

#[test]
fn a_a_problem_the_app_cannot_mend_leaves_the_document_alone() {
    let (same, notes) =
        stuck_fixes::mend_stuck(P1.to_owned(), Some("column `x` is not in the tables"), Language::English);
    assert_eq!(same, P1);
    assert!(notes.is_empty());
    let (same, notes) = stuck_fixes::mend_stuck(P1.to_owned(), None, Language::English);
    assert_eq!(same, P1);
    assert!(notes.is_empty());
}

#[test]
fn a_the_note_is_in_the_language_asked_for() {
    let problem = cross_source::rule_compares_one_source(P1).unwrap();
    let (_, notes) = stuck_fixes::mend_stuck(P1.to_owned(), Some(&problem), Language::English);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].starts_with("I left out the check \"Total Email + WA tidak sama dengan total CRM\""), "{notes:?}");
    assert!(notes[0].contains("sheet or column of the files you attached"), "{notes:?}");
}

#[test]
fn a_the_failure_text_does_not_ask_for_a_file_that_is_attached() {
    let request = prompt::failure_explanation_request(
        P1_REQUEST,
        "rule `source_mismatch` compares ...",
        Language::Indonesian,
        &["template-detail-report.xlsx".to_owned(), "raw-transactions.csv".to_owned()],
    );
    assert!(
        request.contains("already attached these files: template-detail-report.xlsx, raw-transactions.csv"),
        "{request}"
    );
    assert!(request.contains("Never ask for a file, a file name or an upload"), "{request}");
    let none = prompt::failure_explanation_request(P1_REQUEST, "p", Language::Indonesian, &[]);
    assert!(!none.contains("already attached"), "{none}");
}

fn aurora_files() -> Vec<ExampleFileInfo> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/example-files/aurora-mbr-2026-09.pptx");
    vec![ExampleFileInfo {
        name: "aurora-mbr-2026-09.pptx".into(),
        deck_facts: file_structure::deck_facts_of(&path),
        deck_marks: Some(Vec::new()),
        ..ExampleFileInfo::default()
    }]
}

#[test]
fn d_values_the_deck_has_no_place_for_become_the_items_of_the_narrative() {
    let before = step_of(P2, "fill_deck");
    assert_eq!(before["values"]["Month"], "{{#start.month#}}");

    let mended = deck_values::point_values_at_the_narrative(P2.to_owned(), &aurora_files());

    let fill = step_of(&mended, "fill_deck");
    assert_eq!(fill["values"], json!({ "items": "{{#write_report.structured_output.items#}}" }));
    // The app's own map follows, and what is left to ask is the tables.
    let mapped = deck_narrative_map::add_narrative_map(mended.clone(), &aurora_files(), Language::English);
    assert_eq!(step_of(&mapped, "fill_deck")["map"]["slides"][0]["for_each"], "items");
    let asked = deck_places::questions(&mapped, &aurora_files(), Language::English);
    assert!(asked[0].contains("overall performance paragraph of each country"), "{asked:?}");
    // A second round changes nothing.
    assert_eq!(deck_values::point_values_at_the_narrative(mended.clone(), &aurora_files()), mended);
}

#[test]
fn d_a_deck_with_marks_a_map_or_no_narrative_items_is_left_alone() {
    let with_marks = vec![ExampleFileInfo { deck_marks: Some(vec!["{{month}}".into()]), ..aurora_files().remove(0) }];
    assert_eq!(deck_values::point_values_at_the_narrative(P2.to_owned(), &with_marks), P2);
    assert_eq!(deck_values::point_values_at_the_narrative(P2.to_owned(), &[]), P2);
    // No entry list in the narrative: there is nothing to point at.
    let mut document: Json = serde_saphyr::from_str(P2).unwrap();
    let nodes = document["graph"]["nodes"].as_array_mut().unwrap();
    let narrative = nodes.iter_mut().find(|node| node["id"] == "write_report").unwrap();
    narrative["structured_output"]["schema"]["properties"].as_object_mut().unwrap().remove("items");
    let flat = serde_saphyr::to_string(&document).unwrap();
    assert_eq!(deck_values::point_values_at_the_narrative(flat.clone(), &aurora_files()), flat);
    // A deck with no slide per country has no map to follow.
    let mut no_family = aurora_files();
    no_family[0].deck_facts = None;
    assert_eq!(deck_values::point_values_at_the_narrative(P2.to_owned(), &no_family), P2);
}
