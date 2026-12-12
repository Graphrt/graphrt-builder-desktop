//! Item 378's rerun 4: the five faults the owner asked to fix first (N1 to N5), replayed with no model on the agents the
//! round built (`brief_check/fixtures/item378-rerun4-*-flow.yaml`, the document each agent had at the end) and on the
//! requests the people wrote (`fixtures/use-cases/use-cases.json`).

use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;
use super::{block_checks, item_fields, settings_table, sheet_write, sql_checks};

const UC02: &str = include_str!("brief_check/fixtures/item378-rerun4-uc02-flow.yaml");
const UC03: &str = include_str!("brief_check/fixtures/item378-rerun4-uc03-flow.yaml");
const UC04: &str = include_str!("brief_check/fixtures/item378-rerun4-uc04-flow.yaml");
const UC07: &str = include_str!("brief_check/fixtures/item378-rerun4-uc07-flow.yaml");
const UC08: &str = include_str!("brief_check/fixtures/item378-rerun4-uc08-flow.yaml");
const UC10: &str = include_str!("brief_check/fixtures/item378-rerun4-uc10-flow.yaml");
const CASES: &str = include_str!("../../fixtures/use-cases/use-cases.json");

fn document(flow: &str) -> Json {
    serde_saphyr::from_str(flow).expect("a document")
}

fn nodes(flow: &str) -> Vec<Json> {
    document(flow)["graph"]["nodes"].as_array().expect("steps").clone()
}

fn edges(flow: &str) -> Vec<(String, String)> {
    document(flow)["graph"]["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
        .collect()
}

/// What the person wrote in turn `number` (1-based) of the use case `id`.
fn turn(id: &str, number: usize) -> String {
    let cases: Json = serde_json::from_str(CASES).expect("use-cases.json");
    cases
        .as_array()
        .and_then(|list| list.iter().find(|case| case["id"] == id))
        .and_then(|case| case["turns"][number - 1].as_str())
        .unwrap_or_else(|| panic!("no turn {number} of {id}"))
        .to_owned()
}

fn reads_of(flow: &str, step: &str, source: &str) -> usize {
    let node = nodes(flow).into_iter().find(|node| node["id"] == step).expect("a step");
    sql_checks::read_paths(&node, source).len()
}

// N1: the model's input held a phone number (uc03) and three emails (uc10) although the app's check was in the document.

#[test]
fn n1_the_rows_a_model_reads_are_the_ones_the_check_that_leaves_contacts_out_hands_on() {
    for (flow, sources, models) in [
        (UC03, vec!["baca_transaksi"], vec!["susun_pesan"]),
        (UC10, vec!["baca_sheet_stok", "baca_sheet_supplier"], vec!["susun_pesan", "susun_email_supplier"]),
    ] {
        // As the round left them: the check is there, the model still reads the sheet's own rows, and the check of the
        // app's validation does not see it (it saw a check "covering" the path).
        for model in &models {
            for source in &sources {
                assert!(reads_of(flow, model, source) > 0, "{model} reads {source} in the recording");
            }
        }
        let before = sql_checks::facts_without_pii_check(flow);
        assert!(before.is_some(), "the validation names the raw read of the rows: {before:?}");
        let mended = block_checks::add_personal_data_checks(flow.to_owned());
        for model in &models {
            for source in &sources {
                assert_eq!(reads_of(&mended, model, source), 0, "{model} no longer reads the rows of {source}");
                assert!(
                    reads_of(&mended, model, &format!("{source}_personal_data_check")) > 0,
                    "{model} reads {source}'s check"
                );
                assert!(
                    !edges(&mended).contains(&((*source).to_owned(), (*model).to_owned())),
                    "{model} does not wait for {source} alone"
                );
                assert!(
                    edges(&mended).contains(&(format!("{source}_personal_data_check"), (*model).to_owned())),
                    "{model} waits for the check of {source}"
                );
            }
        }
        assert_eq!(
            sql_checks::facts_without_pii_check(&mended),
            None,
            "nothing is left for the validation to send back"
        );
        assert_eq!(block_checks::add_personal_data_checks(mended.clone()), mended, "once is enough");
    }
}

#[test]
fn n1_the_supplier_addresses_the_agent_writes_to_stay_out_of_what_the_model_reads() {
    // uc10 writes to its suppliers: the address a message goes to is read by the sending step, never by the model.
    let mended = block_checks::add_personal_data_checks(UC10.to_owned());
    let senders: Vec<Json> = nodes(&mended).into_iter().filter(|node| node["type"] == "email.send_email").collect();
    assert!(!senders.is_empty());
    for model in ["susun_pesan", "susun_email_supplier"] {
        let node = nodes(&mended).into_iter().find(|node| node["id"] == model).unwrap();
        assert!(!node.to_string().contains("baca_sheet_supplier.data"), "{model}: {node}");
    }
}

// N2: the trial of the check made a document graphrt refuses.

#[test]
fn n2_the_trial_of_an_approval_inside_a_loop_is_a_document_graphrt_reads() {
    use super::test_run::rewrite::{plan, Mode};
    for mode in [Mode::Fixture, Mode::Real] {
        let planned = plan(UC07, mode, &crate::flow::TrustedHosts::none(), None).expect("a plan");
        let steps = nodes(&planned.yaml);
        for id in ["approve_tokotekno", "approve_gadgetbarat", "approve_elektromart"] {
            let step = steps.iter().find(|step| step["id"] == id).unwrap_or_else(|| panic!("no step {id}"));
            assert_eq!(step["parent"], "each_product", "{mode:?}: {id} stays inside its loop: {step}");
        }
        // graphrt refuses an edge between two scopes ("edge ... crosses scopes"): every edge joins steps of one loop body,
        // or of no loop. (The plugin steps of the document are not installed in a unit test, so it is not compiled here.)
        let parents: std::collections::HashMap<String, Option<String>> = steps
            .iter()
            .map(|step| (step["id"].as_str().unwrap().to_owned(), step["parent"].as_str().map(str::to_owned)))
            .collect();
        for (source, target) in edges(&planned.yaml) {
            assert_eq!(parents[&source], parents[&target], "{mode:?}: edge {source} -> {target} crosses scopes");
        }
    }
}

// N3: the file the agent reads was not made, or held one row of three.

#[test]
fn n3_a_document_that_reads_its_own_settings_file_gets_a_row_for_each_setting_with_its_default() {
    let csv = settings_table::completed(UC07, None).expect("a file for uc07");
    assert!(csv.starts_with("setting,value,note\n"), "{csv}");
    assert!(csv.contains("price_change_threshold,5.0,"), "{csv}");

    // uc10 had one row (the channel the app moved) and read two more.
    let had = "setting,value,note\nslack_channel,#gudang,Channel Slack\n";
    let csv = settings_table::completed(UC10, Some(had)).expect("the rest of the rows");
    assert!(csv.contains("slack_channel,#gudang,Channel Slack"), "the person's row is kept: {csv}");
    assert!(csv.contains("jam_kirim,07:00,"), "{csv}");
    assert!(csv.contains("pengali_stok,2.0,"), "{csv}");
    assert_eq!(settings_table::completed(UC10, Some(&csv)), None, "a whole file is left as it is");

    // uc03 reads one setting with no default: the row is there, empty, for the person to fill in.
    let csv = settings_table::completed(UC03, None).expect("a file for uc03");
    assert!(csv.contains("kirim_slack_channel,,"), "{csv}");

    // A document that does not read the file has nothing to make.
    assert_eq!(settings_table::completed(UC04, None), None);
}

// N5: uc04 read a field its rows do not have, and never wrote to the sheet.

fn uc04_files() -> Vec<ExampleFileInfo> {
    vec![
        ExampleFileInfo {
            name: "inbox-sample.csv".into(),
            columns: ["id", "received_at", "from", "subject", "body"].map(str::to_owned).to_vec(),
            ..ExampleFileInfo::default()
        },
        ExampleFileInfo {
            name: "triage-sheet-template.xlsx".into(),
            sheets: vec!["Triage".into()],
            ..ExampleFileInfo::default()
        },
    ]
}

#[test]
fn n5_a_loop_over_the_rows_of_a_file_reads_only_columns_the_file_has() {
    let problem = item_fields::item_field_problem(UC04, &uc04_files()).expect("uid is not a column of the inbox");
    assert!(problem.contains("`fetch_email_body` reads `triage_each.item.uid`"), "{problem}");
    assert!(problem.contains("\"subject\"") && problem.contains("\"body\""), "the columns are listed: {problem}");
    // The fields the file has are read freely, in any case.
    let fixed = UC04.replace("triage_each.item.uid", "triage_each.item.ID");
    assert_eq!(item_fields::item_field_problem(&fixed, &uc04_files()), None);
    assert_eq!(item_fields::item_field_problem(UC04, &[]), None, "no example file, nothing to compare");
}

#[test]
fn n5_a_request_to_log_into_a_sheet_needs_a_step_that_writes_to_one() {
    let request = format!("{}\n{}", turn("uc04", 1), turn("uc04", 2));
    let problem = sheet_write::missing_sheet_write(UC04, &request).expect("uc04 wrote nothing to the sheet");
    assert!(problem.contains("excel-csv.write"), "{problem}");
    let written =
        UC04.replace("  - id: end\n", "  - id: write_sheet\n    type: excel-csv.write\n    rows: []\n  - id: end\n");
    assert!(written.contains("excel-csv.write"));
    assert_eq!(sheet_write::missing_sheet_write(&written, &request), None);
    // Agents of the round that were not asked for a sheet are left alone.
    for (id, flow) in [("uc03", UC03), ("uc07", UC07), ("uc10", UC10)] {
        let asked: String = (1..=4).map(|number| turn(id, number)).collect::<Vec<_>>().join("\n");
        assert_eq!(sheet_write::missing_sheet_write(flow, &asked), None, "{id}");
    }
}

// N4: the turns the app could not build.

#[test]
fn n4_the_turns_that_failed_in_the_round_are_kept_as_requests_of_the_check() {
    let db = crate::storage::Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "Notulen".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: turn("uc08", 1),
            flow_yaml: UC08.into(),
        })
        .unwrap();
    let failed = crate::error::AppError::DraftNotValid {
        problem: "the email is sent with no approval".into(),
        explanation: None,
    };
    super::unbuilt::note_outcome(&db, &agent.id, &turn("uc08", 4), &Err::<(), _>(failed));
    let kept = super::unbuilt::kept(&db, &agent.id);
    assert_eq!(kept, vec![turn("uc08", 4)]);
    let items = super::unbuilt::items(&kept);
    assert!(items[0].text.contains("tabel tugas (Excel)"), "{}", items[0].text);
    // uc02's turn 3 is the other one the round lost.
    let uc02 = db
        .create_agent(crate::storage::models::NewAgent {
            name: "Chatbot".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: turn("uc02", 1),
            flow_yaml: UC02.into(),
        })
        .unwrap();
    let failed = crate::error::AppError::DraftNotValid { problem: "x".into(), explanation: None };
    super::unbuilt::note_outcome(&db, &uc02.id, &turn("uc02", 3), &Err::<(), _>(failed));
    assert_eq!(super::unbuilt::kept(&db, &uc02.id), vec![turn("uc02", 3)]);
}

// N1 (uc04): the model of a loop over the rows of the inbox read the sender's address.

#[test]
fn n1_a_model_inside_a_loop_reads_the_fields_of_the_row_and_the_messages_with_contacts_left_out() {
    let mended = block_checks::add_item_personal_data_checks(block_checks::add_personal_data_checks(UC04.to_owned()));
    let all = nodes(&mended);
    let model = all.iter().find(|node| node["id"] == "triage_model").unwrap();
    let text = model.to_string();
    assert!(!text.contains("triage_each.item.from") && !text.contains("fetch_email_body.data"), "{text}");
    assert!(text.contains("triage_each_from_personal_data_check.fixed"), "{text}");
    assert!(text.contains("fetch_email_body_personal_data_check.fixed"), "{text}");
    // The checks are steps of the loop, in order: start of the loop, check, model.
    for check in ["triage_each_from_personal_data_check", "fetch_email_body_personal_data_check"] {
        let step = all.iter().find(|node| node["id"] == check).unwrap_or_else(|| panic!("no step {check}"));
        assert_eq!(step["parent"], "triage_each", "{step}");
        assert!(edges(&mended).contains(&(check.to_owned(), "triage_model".to_owned())), "{check} before the model");
    }
    // The step that sends keeps reading the address of the row: the reply goes to the person who wrote.
    let send = all.iter().find(|node| node["id"] == "send_approved_email").unwrap();
    assert!(send.to_string().contains("triage_each.item.from"), "{send}");
    // Nothing more is added the second time.
    assert_eq!(
        block_checks::add_item_personal_data_checks(block_checks::add_personal_data_checks(mended.clone())),
        mended
    );
}

#[test]
fn n1_the_checks_of_a_loop_make_a_document_graphrt_reads() {
    let small = r#"
version: "1"
name: rows
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: rows, type: json, required: true }] }
    - { id: each, type: iteration, iterator_selector: [start, rows], output_selector: [pick, output] }
    - { id: each_start, type: iteration-start, parent: each }
    - id: from_check
      type: text-check
      parent: each
      text: [each, item, from]
      forbid: [{ detect: email, replace: "" }, { detect: phone, replace: "" }]
      on_fail: output
    - { id: pick, type: template-transform, parent: each, template: "{{ v }}", variables: [{ variable: v, value_selector: [from_check, fixed] }] }
    - { id: end, type: end, outputs: [{ variable: all, value_selector: [each, output] }] }
  edges:
    - { source: start, target: each }
    - { source: each_start, target: from_check }
    - { source: from_check, target: pick }
    - { source: each, target: end }
"#;
    crate::flow::compile_draft(small).expect("graphrt reads a check inside a loop over the row's field");
}
