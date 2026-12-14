use super::*;

const UC05: &str = include_str!("../brief_check/fixtures/item378-rerun2-uc05-flow.yaml");
const UC07: &str = include_str!("../brief_check/fixtures/item378-rerun2-uc07-flow.yaml");
const UC10: &str = include_str!("../brief_check/fixtures/item378-rerun3-uc10-flow.yaml");
const UC03_RERUN6: &str = include_str!("../brief_check/fixtures/item378-rerun6-uc03-flow.yaml");
const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");

fn request_of(id: &str) -> String {
    let cases: Json = serde_json::from_str(CASES).unwrap();
    let case = cases.as_array().unwrap().iter().find(|case| case["id"] == id).unwrap();
    let turns: Vec<&str> = case["turns"].as_array().unwrap().iter().filter_map(Json::as_str).collect();
    let answers: Vec<&str> =
        case["answers"].as_array().into_iter().flatten().filter_map(|answer| answer["say"].as_str()).collect();
    format!("{}\n{}", turns.join("\n"), answers.join("\n"))
}

fn inputs_of(flow: &str) -> Vec<String> {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["type"] == "start")
        .flat_map(|node| node["variables"].as_array().cloned().unwrap_or_default())
        .filter_map(|variable| variable["variable"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn inputs_that_hold_a_threshold_or_a_recipient_become_rows_of_the_table_and_what_read_them_reads_the_table() {
    // uc07: a threshold with a default and a recipient nobody gave a default (item 375, fault 10).
    let moved = move_to_table(UC07, &request_of("uc07")).expect("uc07 has settings");
    assert!(moved.settings.contains(&"email_recipient".to_owned()), "{:?}", moved.settings);
    assert!(moved.settings.contains(&"send_slack_channel".to_owned()), "{:?}", moved.settings);
    // An input no step reads is not a setting (another check sends it back); the others are the person's.
    assert!(
        !inputs_of(&moved.flow_yaml).contains(&"email_recipient".to_owned()),
        "no input the person did not ask for"
    );
    assert!(moved.csv.starts_with("setting,value,note\n"), "{}", moved.csv);
    assert!(moved.csv.contains("send_slack_channel,#pricing,"), "{}", moved.csv);
    assert!(
        moved.csv.contains("email_recipient,owner@gadgetgarasi.example.test,"),
        "the only address of the chat: {}",
        moved.csv
    );
    assert!(moved.flow_yaml.contains("{{#settings.data.value.email_recipient#}}"), "{}", moved.flow_yaml);
    assert!(
        !moved.flow_yaml.contains("#start.email_recipient#") && !moved.flow_yaml.contains("#start.threshold_percent#")
    );
    assert!(reads_file(&moved.flow_yaml));
    // The step comes right after `start` and what followed `start` follows it.
    let document: Json = serde_saphyr::from_str(&moved.flow_yaml).unwrap();
    let edges = document["graph"]["edges"].as_array().unwrap();
    assert!(edges.iter().any(|edge| edge["source"] == "start" && edge["target"] == "settings"), "{edges:?}");
    assert!(!edges.iter().any(|edge| edge["source"] == "start" && edge["target"] != "settings"), "{edges:?}");
    // Done once: the document now reads the file.
    assert_eq!(move_to_table(&moved.flow_yaml, &request_of("uc07")), None);
}

#[test]
fn an_address_and_a_channel_written_into_a_plugin_step_become_rows() {
    // uc10: the email step has `to: gudang@...`, the Slack step `body.channel: '#gudang'`.
    let moved = move_to_table(UC10, &request_of("uc10")).expect("uc10 has addresses");
    assert!(moved.csv.contains("gudang@warunggrosir.example.test"), "{}", moved.csv);
    assert!(moved.csv.contains("#gudang"), "{}", moved.csv);
    assert!(!moved.flow_yaml.contains("to: gudang@warunggrosir.example.test"), "{}", moved.flow_yaml);
    assert!(moved.flow_yaml.contains("{{#settings.data.value.kirim_email_to#}}"), "{}", moved.flow_yaml);
    assert!(moved.flow_yaml.contains("{{#settings.data.value.kirim_slack_channel#}}"), "{}", moved.flow_yaml);
    // The text of a message that happens to hold an address is not a recipient.
    assert!(moved.flow_yaml.contains("{{#tinjau_notifikasi.pesan_revisi#}}"));
}

#[test]
fn an_input_the_request_says_the_person_gives_at_each_run_stays_an_input() {
    let flow = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: recipient_email, type: text-input, required: true, label: Recipient }\n    - id: send\n      type: email.send_email\n      to: \"{{#start.recipient_email#}}\"\n      text: hi\n  edges:\n    - { source: start, target: send }\n";
    assert_eq!(move_to_table(flow, "Each run I choose the recipient of the report"), None);
    assert!(move_to_table(flow, "Send the report to my team").is_some());
}

#[test]
fn inputs_that_are_not_settings_stay_and_a_flow_with_nothing_to_move_is_left_alone() {
    // uc05 keeps the repository inputs; its Slack channel and recipient move.
    let moved = move_to_table(UC05, &request_of("uc05")).expect("uc05 has settings");
    let inputs = inputs_of(&moved.flow_yaml);
    assert!(inputs.contains(&"repo_owner".to_owned()) && inputs.contains(&"repo_name".to_owned()), "{inputs:?}");
    assert!(
        !inputs.contains(&"slack_channel".to_owned()) && !inputs.contains(&"recipient_email".to_owned()),
        "{inputs:?}"
    );
    assert!(
        moved.csv.contains("slack_channel,#eng-weekly,")
            && moved.csv.contains("recipient_email,lead@acme-billing.example.test,")
    );
    assert_eq!(move_to_table("not a document", ""), None);
}

#[test]
fn a_number_with_a_default_and_a_required_recipient_without_one_become_rows_the_person_fills_in() {
    let flow = "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - { variable: threshold_percent, type: number, required: false, default: 5, label: Threshold }\n        - { variable: email_penerima, type: text-input, required: true, label: Penerima }\n    - id: check\n      type: code\n      variables:\n        - { variable: t, value_selector: [start, threshold_percent] }\n    - id: send\n      type: email.send_email\n      to: \"{{#start.email_penerima#}}\"\n      text: \"{{#check.out#}}\"\n  edges:\n    - { source: start, target: check }\n    - { source: check, target: send }\n";
    let moved = move_to_table(flow, "Kirim notulen ke tim").expect("both are settings");
    assert!(inputs_of(&moved.flow_yaml).is_empty(), "{:?}", inputs_of(&moved.flow_yaml));
    assert!(
        moved.csv.contains("threshold_percent,5,Threshold") && moved.csv.contains("email_penerima,,Penerima"),
        "{}",
        moved.csv
    );
    assert!(moved
        .flow_yaml
        .contains("TRY_CAST((SELECT value FROM settings WHERE setting = 'threshold_percent') AS DOUBLE)"));
    assert!(!moved.flow_yaml.contains("#start.email_penerima#"), "{}", moved.flow_yaml);
}

#[test]
fn the_table_keeps_the_values_the_person_edited_and_adds_the_rows_it_lacks() {
    let edited = "setting,value,note\nthreshold_percent,8,mine\n";
    let added = "setting,value,note\nthreshold_percent,5,x\nemail_recipient,a@b.co,y\n";
    assert_eq!(merged(Some(edited), added), "setting,value,note\nthreshold_percent,8,mine\nemail_recipient,a@b.co,y\n");
    assert_eq!(merged(None, added), added);
}

#[test]
fn the_table_says_where_it_is_in_the_language_of_the_person() {
    let said = note(&["threshold_percent".to_owned()], Language::Indonesian);
    assert!(
        said.contains("`config/settings.csv`")
            && said.contains("`threshold_percent`")
            && said.contains("Ubah nilainya"),
        "{said}"
    );
    assert!(note(&["a".to_owned()], Language::English).contains("Edit the values"));
}

/// Every flow the rounds recorded (item 374's deck cases, item 375's use cases, item 378's reruns): what moves leaves no
/// reference to an input that is gone, and the document still reads.
#[test]
fn the_recorded_flows_keep_every_reference_when_their_settings_move() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_builder/brief_check/fixtures");
    let (mut flows, mut moved_count) = (0, 0);
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("yaml") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        if !text.contains("\ngraph:") && !text.starts_with("graph:") {
            continue;
        }
        flows += 1;
        let Some(moved) = move_to_table(&text, "") else { continue };
        moved_count += 1;
        // References to an input that does not exist: what the recording already had stays, nothing is added.
        let dangling = |flow: &str| -> Vec<String> {
            let inputs = inputs_of(flow);
            let document: Json = serde_saphyr::from_str(flow).unwrap();
            let body: String = document["graph"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|node| node["type"] != "start")
                .map(Json::to_string)
                .collect();
            body.split("{{#start.")
                .skip(1)
                .map(|reference| {
                    reference.split("#}}").next().unwrap_or_default().split('.').next().unwrap_or_default().to_owned()
                })
                .filter(|root| !inputs.contains(root))
                .collect()
        };
        let before = dangling(&text);
        for root in dangling(&moved.flow_yaml) {
            assert!(before.contains(&root), "{}: `{root}` is read and gone", path.display());
        }
        assert!(moved.csv.lines().count() > 1, "{}", path.display());
    }
    assert!(flows >= 30, "the recordings are found: {flows}");
    println!("{moved_count} of {flows} recorded flows had settings to move");
}

/// Item 378's rerun 6 (uc03, uc05, uc07, uc10): the model read `config/settings.csv` with a step of its own, so the app left
/// the document alone, and the email step still sent to a literal address and the Slack step posted in a literal channel.
#[test]
fn a_document_that_reads_the_file_itself_still_gets_its_literal_addresses_and_channels_in_the_table() {
    assert!(reads_file(UC03_RERUN6));
    assert!(UC03_RERUN6.contains("to: owner@rotimentari.example.test"));
    let moved = move_to_table(UC03_RERUN6, &request_of("uc03")).expect("the literal addresses move");
    assert!(!moved.flow_yaml.contains("owner@rotimentari.example.test"), "{}", moved.flow_yaml);
    assert!(!moved.flow_yaml.contains("channel: \"#penjualan-harian\""), "{}", moved.flow_yaml);
    assert!(
        moved.csv.contains("owner@rotimentari.example.test") && moved.csv.contains("#penjualan-harian"),
        "{}",
        moved.csv
    );
    assert!(moved.flow_yaml.contains("{{#app_settings.data.value."), "{}", moved.flow_yaml);
    // The model's own step and its rows are as they were; the app's rows are read by a step of its own after `start`.
    assert!(
        moved.flow_yaml.contains("setting = 'ambang_penurunan'")
            || moved.flow_yaml.contains("path: config/settings.csv")
    );
    let document: Json = serde_saphyr::from_str(&moved.flow_yaml).unwrap();
    let edges = document["graph"]["edges"].as_array().unwrap();
    assert!(edges.iter().any(|edge| edge["source"] == "start" && edge["target"] == "app_settings"), "{edges:?}");
    assert!(!edges.iter().any(|edge| edge["source"] == "start" && edge["target"] != "app_settings"), "{edges:?}");
    // The person's file keeps what is in it: the new rows are added to it, the old ones stay.
    let theirs = "setting,value,note\nambang_penurunan,15,Alert threshold\n";
    let whole = merged(Some(theirs), &moved.csv);
    assert!(whole.starts_with(theirs.trim_end()) && whole.contains("owner@rotimentari.example.test"), "{whole}");
    // Once is enough.
    assert_eq!(move_to_table(&moved.flow_yaml, &request_of("uc03")), None);
}

#[test]
fn a_phone_number_in_a_field_of_a_message_step_is_a_row_but_the_text_of_a_message_is_not() {
    let flow = "graph:\n  nodes:\n    - { id: start, type: start }\n    - { id: send, type: whatsapp-web.send_message, to: \"+6281234567890\", text: \"call +6281234567891 now\" }\n  edges:\n    - { source: start, target: send }\n";
    let moved = move_to_table(flow, "Send a WhatsApp message to my manager").expect("the number moves");
    assert!(moved.csv.contains("+6281234567890"), "{}", moved.csv);
    assert!(moved.flow_yaml.contains("call +6281234567891 now"), "{}", moved.flow_yaml);
}

/// The approval of uc10 told the person where the draft goes by writing the address and the channel; it says the rows now.
#[test]
fn a_text_that_names_a_moved_address_or_channel_reads_the_row_too() {
    let moved = move_to_table(UC10, &request_of("uc10")).expect("uc10 has addresses");
    assert!(!moved.flow_yaml.contains("gudang@warunggrosir.example.test"), "{}", moved.flow_yaml);
    let flow = "graph:\n  nodes:\n    - { id: start, type: start }\n    - { id: ask, type: human-input, prompt: \"Sent to #gudang and #gudang-lama and a@b.test\" }\n    - { id: post, type: slack.api_request, channel: \"#gudang\" }\n    - { id: mail, type: email.send_email, to: a@b.test }\n  edges:\n    - { source: start, target: ask }\n";
    let moved = move_to_table(flow, "Post it").expect("moves");
    let ask = &moved.flow_yaml;
    assert!(
        ask.contains(
            "Sent to {{#settings.data.value.post_channel#}} and #gudang-lama and {{#settings.data.value.mail_to#}}"
        ),
        "{ask}"
    );
}

#[test]
fn an_address_the_text_of_a_model_step_says_stays_literal_for_the_app_to_leave_out_and_a_message_to_the_person_reads_the_row(
) {
    let flow = r#"version: "1"
name: stock
graph:
  nodes:
    - { id: start, type: start, variables: [] }
    - id: write
      type: llm
      pii_guard: block
      prompt_template:
        - { role: system, text: "Mail the owner at gudang@warunggrosir.example.test" }
    - { id: ask, type: human-input, prompt: "Goes to gudang@warunggrosir.example.test", actions: [{ id: ok, title: Send, outcome: approve }] }
    - { id: send, type: email.send_email, to: gudang@warunggrosir.example.test }
  edges:
    - { source: start, target: write }
    - { source: write, target: ask }
    - { source: ask, target: send }
"#;
    let moved = move_to_table(flow, "mail the stock list to the owner").expect("the address moves");
    let document: Json = serde_saphyr::from_str(&moved.flow_yaml).unwrap();
    let text_of = |id: &str| {
        document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap().to_string()
    };
    // The model never reads the address from the row (a guarded step stops on it); the text the person reads does.
    assert!(!text_of("write").contains("{{#settings.data.value."), "{}", text_of("write"));
    assert!(text_of("ask").contains("{{#settings.data.value."), "{}", text_of("ask"));
    assert!(text_of("send").contains("{{#settings.data.value."), "{}", text_of("send"));
    // The app leaves the literal out of the guarded step afterwards.
    let left = crate::agent_builder::literal_contacts::leave_literals_out(moved.flow_yaml);
    assert!(!left.contains("Mail the owner at gudang@"), "{left}");
}

// Item 378's rerun 9: the recipient row of the table was empty and the agent was saved as if it could run.
const RERUN9_UC03: &str = include_str!("../brief_check/fixtures/item378-rerun9-uc03-flow.yaml");
const RERUN9_UC07: &str = include_str!("../brief_check/fixtures/item378-rerun9-uc07-flow.yaml");
const RERUN9_UC08: &str = include_str!("../brief_check/fixtures/item378-rerun9-uc08-flow.yaml");

/// What the catalog says of the email step, and of a chat message that needs a channel and a text.
fn required(kind: &str) -> Vec<String> {
    match kind {
        "email.send_email" => vec!["to".into(), "subject".into()],
        "slack.post_message" => vec!["channel".into(), "text".into()],
        _ => Vec::new(),
    }
}

#[test]
fn an_empty_row_that_is_all_a_required_field_reads_is_found_with_its_step() {
    let csv = "setting,value,note\nrecipient_emails,,Email peserta rapat\n";
    let found = empty_required_with(RERUN9_UC08, csv, &required);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (found[0].setting.as_str(), found[0].step_id.as_str(), found[0].field.as_str()),
        ("recipient_emails", "send_email_notes", "to")
    );
    let words = empty_required_words(&found, Language::Indonesian);
    assert!(words.starts_with("Belum siap dijalankan"), "{words}");
    assert!(words.contains("`recipient_emails`") && words.contains("config/settings.csv"), "{words}");
    assert!(empty_required_words(&found, Language::English).starts_with("Not ready to run"));
}

#[test]
fn a_filled_row_or_an_optional_field_is_not_a_gap() {
    let filled = "setting,value,note\nrecipient_emails,\"a@x.example, b@x.example\",\n";
    assert!(empty_required_with(RERUN9_UC08, filled, &required).is_empty());
    // The same document with a step that does not need the field: the empty row is the person's to fill, nothing stops.
    assert!(empty_required_with(RERUN9_UC08, "setting,value,note\nrecipient_emails,,\n", &|_| Vec::new()).is_empty());
    // A row nobody reads in a required field.
    assert!(empty_required_with(RERUN9_UC08, "setting,value,note\nother,,\n", &required).is_empty());
}

#[test]
fn the_row_is_found_in_any_agent_whose_required_field_reads_it() {
    // uc03: a Slack channel with a value and an email recipient row with none.
    let csv = "setting,value,note\nkirim_slack_channel,#penjualan-harian,\nemail_tujuan,,\nkirim_email_to,owner@rotimentari.example.test,\n";
    let found = empty_required_with(RERUN9_UC03, csv, &required);
    assert_eq!(found.iter().map(|gap| gap.setting.as_str()).collect::<Vec<_>>(), ["email_tujuan"], "{found:?}");
    // uc07: the model read the table as a sheet and asked for a row that is not in it: the recipient is empty too.
    let csv = "setting,value,note\nsend_slack_report_channel,#pricing,\n";
    let found = empty_required_with(RERUN9_UC07, csv, &required);
    assert_eq!(found.iter().map(|gap| gap.setting.as_str()).collect::<Vec<_>>(), ["email_recipient"], "{found:?}");
}

#[test]
fn a_field_with_another_address_beside_the_empty_row_is_not_empty() {
    let flow = RERUN9_UC08.replace(
        "to: \"{{#settings.data.value.recipient_emails#}}\"",
        "to: \"{{#settings.data.value.recipient_emails#}}, boss@x.example\"",
    );
    assert!(empty_required_with(&flow, "setting,value,note\nrecipient_emails,,\n", &required).is_empty());
}

#[test]
fn a_read_of_another_sheet_is_not_a_setting() {
    let flow = RERUN9_UC07.replace("config/settings.csv", "data/other.csv");
    assert!(empty_required_with(&flow, "setting,value,note\nx,,\n", &required).is_empty());
}
