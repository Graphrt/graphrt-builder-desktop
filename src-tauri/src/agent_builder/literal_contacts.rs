//! Addresses and numbers the builder wrote into the text of a guarded model step.
//!
//! A model step with `pii_guard: block` stops before the call when what it is about to send holds an email
//! address or a number of a person, and the guard does not know whose it is. Item 378's rerun 5 (uc04) wrote the
//! team's own shared mailbox into the system prompt ("using the shared mailbox support@...") and every run stopped with
//! `1 email (message 1 (system))`. The step never needs the address: the send step reads it from the settings, so the
//! literal is taken out of the text of each guarded step (the same shapes the guard stops on, see
//! `block_checks::leave_out_rules`) and the steps keep reading the values from their own sources.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value as Json;

/// What stands where an address or a number was.
const EMAIL_LEFT_OUT: &str = "[address left out]";
const NUMBER_LEFT_OUT: &str = "[number left out]";

static EMAIL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)+").ok());
/// A phone number with `+`, the local form of an Indonesian number, a long number (a card, a NIK) and a dotted NPWP.
static NUMBERS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"\+[0-9](?:[ .\-]?[0-9]){7,14}",
        r"(?:\b0|\b62[ .\-]?)8[0-9]{1,2}(?:[ .\-]?[0-9]){7,10}\b",
        r"[0-9](?:[ \-]?[0-9]){12,18}",
        r"\b[0-9]{2}\.[0-9]{3}\.[0-9]{3}\.[0-9]-[0-9]{3}\.[0-9]{3}\b",
    ]
    .iter()
    .filter_map(|pattern| Regex::new(pattern).ok())
    .collect()
});

/// An id the app gives an agent (`agents/<id>`) or, without dashes, a knowledge base (`kb_<id>`): a random UUID, with its
/// version and variant in place. Its digits can run long enough to look like a card, but it is nobody's number.
static APP_ID: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}|kb_[0-9a-f]{12}4[0-9a-f]{3}[89ab][0-9a-f]{15})\b",
    )
    .ok()
});

/// Where the ids of the app stand in `text`. One with digits only is taken for a number: a real id all but never is.
fn app_ids(text: &str) -> Vec<Range<usize>> {
    let Some(app_id) = APP_ID.as_ref() else { return Vec::new() };
    app_id
        .find_iter(text)
        .filter(|id| id.as_str().trim_start_matches("kb_").contains(|character: char| character.is_ascii_lowercase()))
        .map(|id| id.range())
        .collect()
}

/// `text` without the numbers of a person, leaving the ids of the app whole.
fn leave_numbers_out(text: &str) -> String {
    let without_numbers = |part: &str| {
        NUMBERS.iter().fold(part.to_owned(), |left, number| number.replace_all(&left, NUMBER_LEFT_OUT).into_owned())
    };
    let mut left = String::with_capacity(text.len());
    let mut after_last_id = 0;
    for id in app_ids(text) {
        left.push_str(&without_numbers(&text[after_last_id..id.start]));
        left.push_str(&text[id.clone()]);
        after_last_id = id.end;
    }
    left.push_str(&without_numbers(&text[after_last_id..]));
    left
}

fn is_guarded(node: &Json) -> bool {
    node.get("pii_guard").and_then(Json::as_str) == Some("block")
}

fn leave_out(text: &str) -> Option<String> {
    let mut left = text.to_owned();
    if let Some(email) = EMAIL.as_ref() {
        left = email.replace_all(&left, EMAIL_LEFT_OUT).into_owned();
    }
    left = leave_numbers_out(&left);
    (left != text).then_some(left)
}

fn strip_strings(value: &mut Json) -> usize {
    match value {
        Json::String(text) => match leave_out(text) {
            Some(left) => {
                *text = left;
                1
            }
            None => 0,
        },
        Json::Array(items) => items.iter_mut().map(strip_strings).sum(),
        Json::Object(fields) => fields.values_mut().map(strip_strings).sum(),
        _ => 0,
    }
}

/// `flow_yaml` with the addresses and numbers written in the text of its guarded model steps taken out. Unchanged when
/// there are none or the document cannot be read or written back.
pub(crate) fn leave_literals_out(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let changed: usize = nodes.iter_mut().filter(|node| is_guarded(node)).map(strip_strings).sum();
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{changed} text(s) of guarded model steps had an address or a number written in; left out");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after leaving addresses out of a prompt: {error}");
            flow_yaml
        }
    }
}

/// The fields of one line of a CSV file (a field in quotes may hold commas and doubled quotes).
fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '"' if quoted && characters.peek() == Some(&'"') => {
                field.push('"');
                characters.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            other => field.push(other),
        }
    }
    fields.push(field);
    fields
}

/// The settings of the table that hold an address or a number of a person, with what stands where they were read.
pub(super) fn contact_settings(settings_csv: &str) -> Vec<(String, &'static str)> {
    settings_csv
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields = csv_fields(line);
            let (key, value) = (fields.first()?.trim().to_owned(), fields.get(1)?.trim().to_owned());
            let shape = if EMAIL.as_ref().is_some_and(|email| email.is_match(&value)) {
                EMAIL_LEFT_OUT
            } else if leave_numbers_out(&value) != value {
                NUMBER_LEFT_OUT
            } else {
                return None;
            };
            (!key.is_empty()).then_some((key, shape))
        })
        .collect()
}

fn replace_reads(value: &mut Json, reads: &[(Regex, &'static str)]) -> usize {
    match value {
        Json::String(text) => {
            let mut changed = 0;
            for (read, stands) in reads {
                if read.is_match(text) {
                    *text = read.replace_all(text, *stands).into_owned();
                    changed += 1;
                }
            }
            changed
        }
        Json::Array(items) => items.iter_mut().map(|item| replace_reads(item, reads)).sum(),
        Json::Object(fields) => fields.values_mut().map(|item| replace_reads(item, reads)).sum(),
        _ => 0,
    }
}

/// `flow_yaml` with the reads of an address or a number of the owner's settings taken out of the text of its guarded model
/// steps (`{{#app_settings.data.value.kirim_email_to#}}` where the table holds an email): the guard stops on the value
/// the table holds, and the step never needs it, the step that sends reads the row. The model steps of a document read the
/// table when the model wrote the read or when the app moved an address there; the value the owner wrote is theirs, but the
/// engine's guard cannot tell. Unchanged when the table holds no such value, no guarded step reads one, or the document
/// cannot be read or written back.
pub(crate) fn leave_setting_reads_out(flow_yaml: String, settings_csv: Option<&str>) -> String {
    let contacts = settings_csv.map(contact_settings).unwrap_or_default();
    if contacts.is_empty() {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let owner_steps: Vec<String> = nodes
        .iter()
        .filter(|node| super::owner_data::is_owner_source(node))
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    let reads: Vec<(Regex, &'static str)> = owner_steps
        .iter()
        .flat_map(|step| contacts.iter().map(move |(key, stands)| (step, key, *stands)))
        .filter_map(|(step, key, stands)| {
            let pattern =
                format!(r"\{{\{{#{}\.data\.(?:value|facts)\.{}#\}}\}}", regex::escape(step), regex::escape(key));
            Regex::new(&pattern).ok().map(|read| (read, stands))
        })
        .collect();
    if reads.is_empty() {
        return flow_yaml;
    }
    let changed: usize = nodes.iter_mut().filter(|node| is_guarded(node)).map(|node| replace_reads(node, &reads)).sum();
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{changed} read(s) of an address of the settings left out of guarded model steps");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after leaving a setting out of a prompt: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RERUN5_UC04: &str = include_str!("brief_check/fixtures/item378-rerun5-uc04-flow.yaml");

    #[test]
    fn the_shared_mailbox_in_the_system_prompt_of_rerun5_uc04_is_left_out() {
        assert!(RERUN5_UC04.contains("support@meridian-logistics.example.test"));
        let left = leave_literals_out(RERUN5_UC04.to_owned());
        assert!(!left.contains('@') || !left.contains("example.test"), "{left}");
        assert!(left.contains("using the shared mailbox [address left out]"), "{left}");
        // The step still reads its values from their sources.
        assert!(left.contains("{{#process_emails.item.subject#}}"));
        assert!(left.contains("pii_guard: block"));
        assert_eq!(leave_literals_out(left.clone()), left, "a second pass changes nothing");
    }

    #[test]
    fn numbers_are_left_out_and_steps_without_the_guard_are_not_touched() {
        let flow = |guard: &str| {
            format!(
                "version: \"1\"\nname: T\ngraph:\n  nodes:\n    - id: m\n      type: llm\n      prompt_template:\n      - role: system\n        text: Call +62 812 5550 0111 or 0812-5550-0111 or write to ops@example.test\n{guard}  edges: []\n"
            )
        };
        let guarded = leave_literals_out(flow("      pii_guard: block\n"));
        assert!(!guarded.contains("5550") && !guarded.contains("ops@"), "{guarded}");
        assert_eq!(guarded.matches("[number left out]").count(), 2, "{guarded}");
        let open = flow("");
        assert_eq!(leave_literals_out(open.clone()), open);
    }

    /// Ids of agents whose digits run long enough, across the dashes, to look like a card or a NIK.
    const IDS_WITH_LONG_DIGIT_RUNS: [&str; 4] = [
        "b1f18186-8543-4561-a4b8-50b747151b71",
        "ab14befe-43ef-4bd5-9328-68909128cc5d",
        "92940360-0084-4bb2-8a05-3db30ba3e864",
        "1aa87350-1705-4512-8e3d-768c86929495",
    ];
    /// A knowledge base id: the same kind of id without the dashes.
    const KNOWLEDGE_ID: &str = "kb_9294036000844bb28a053db30ba3e864";

    #[test]
    fn a_guarded_step_keeps_the_ids_of_the_agents_and_the_knowledge_it_uses() {
        for id in IDS_WITH_LONG_DIGIT_RUNS {
            let flow = format!(
                "version: \"1\"\nname: T\ngraph:\n  nodes:\n    - id: m\n      type: agent\n      pii_guard: block\n      tools: [agents/{id}]\n      dataset_ids: [{KNOWLEDGE_ID}]\n      prompt_template:\n      - role: system\n        text: Ask agents/{id} first\n  edges: []\n"
            );
            assert_eq!(leave_literals_out(flow.clone()), flow);
        }
    }

    #[test]
    fn a_number_next_to_an_id_is_still_left_out_and_the_id_stays() {
        for id in IDS_WITH_LONG_DIGIT_RUNS {
            for number in [
                "+62 812 5550 0111",
                "0812-5550-0111",
                "4111 1111 1111 1111",
                "3174051203900001",
                "09.254.294.3-407.000",
            ] {
                let text = format!("{number} {id} {number}, agents/{id}:{number}");
                let expected = format!("{NUMBER_LEFT_OUT} {id} {NUMBER_LEFT_OUT}, agents/{id}:{NUMBER_LEFT_OUT}");
                assert_eq!(leave_out(&text), Some(expected), "{text}");
            }
            assert_eq!(leave_out(&format!("{id} ops@example.test")), Some(format!("{id} {EMAIL_LEFT_OUT}")));
            assert_eq!(leave_out(&format!("{id}@example.test")), Some(EMAIL_LEFT_OUT.to_owned()));
        }
    }

    #[test]
    fn a_number_inside_text_that_only_looks_like_an_id_is_left_out() {
        for text in [
            // Cut short, one group too many digits, only digits, and no version and variant of an id.
            "b1f18186-8543-4561-a4b8",
            "ab14befe-43ef-4bd5-9328-6890912811115",
            "41111111-1111-4111-8111-111111111111",
            "92940360-0084-0bb2-0a05-3db30ba3e864",
            "order-4111111111111111-b",
            "kb_4111111111111111",
            "kb_41111111111141118111111111111111",
        ] {
            assert!(leave_out(text).is_some_and(|left| left.contains(NUMBER_LEFT_OUT)), "{text}");
        }
    }

    #[test]
    fn a_setting_that_holds_an_id_is_not_a_contact() {
        let table = format!("setting,value\nhelper,{}\nphone,0812-5550-0111\n", IDS_WITH_LONG_DIGIT_RUNS[0]);
        assert_eq!(contact_settings(&table), [("phone".to_owned(), NUMBER_LEFT_OUT)]);
    }

    const WITH_SETTINGS: &str = "version: \"1\"\nname: T\ngraph:\n  nodes:\n    - id: app_settings\n      type: duckdb.query\n      tables:\n        settings:\n          path: config/settings.csv\n      sql: SELECT 1 AS facts\n    - id: m\n      type: llm\n      pii_guard: block\n      prompt_template:\n      - role: system\n        text: Send it to {{#app_settings.data.value.kirim_email_to#}} at {{#app_settings.data.value.jam_kirim#}}, limit {{#app_settings.data.value.limit#}}\n  edges: []\n";
    const TABLE: &str = "setting,value,note\nkirim_email_to,gudang@warunggrosir.example.test,\"to of the step \"\"Send\"\"\"\njam_kirim,08:00,hour\nlimit,3,x\n";

    #[test]
    fn the_address_of_the_settings_is_not_read_into_a_guarded_step_but_the_hour_and_the_limit_are() {
        let left = leave_setting_reads_out(WITH_SETTINGS.to_owned(), Some(TABLE));
        assert!(!left.contains("kirim_email_to"), "{left}");
        assert!(left.contains("Send it to [address left out] at {{#app_settings.data.value.jam_kirim#}}"), "{left}");
        assert!(left.contains("{{#app_settings.data.value.limit#}}"), "{left}");
        assert_eq!(leave_setting_reads_out(left.clone(), Some(TABLE)), left);
    }

    #[test]
    fn a_step_without_the_guard_and_a_table_without_an_address_keep_their_reads() {
        let open = WITH_SETTINGS.replace("      pii_guard: block\n", "");
        assert_eq!(leave_setting_reads_out(open.clone(), Some(TABLE)), open);
        assert_eq!(
            leave_setting_reads_out(WITH_SETTINGS.to_owned(), Some("setting,value,note\nlimit,3,x\n")),
            WITH_SETTINGS
        );
        assert_eq!(leave_setting_reads_out(WITH_SETTINGS.to_owned(), None), WITH_SETTINGS);
        // A read of a step that is not the owner's table is not touched.
        let other = WITH_SETTINGS.replace("path: config/settings.csv", "path: uploads/stock.csv");
        assert_eq!(leave_setting_reads_out(other.clone(), Some(TABLE)), other);
    }
}
