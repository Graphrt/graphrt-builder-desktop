use super::*;

const UC05: &str = include_str!("../brief_check/fixtures/item378-rerun2-uc05-flow.yaml");
const UC07: &str = include_str!("../brief_check/fixtures/item378-rerun2-uc07-flow.yaml");
const UC10: &str = include_str!("../brief_check/fixtures/item378-rerun3-uc10-flow.yaml");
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
