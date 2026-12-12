//! Item 378: the five faults of item 375's router round that spoil a built agent, replayed with no model on what the
//! round recorded: the turns the person wrote (`fixtures/use-cases/use-cases.json`) and the flows each agent ended with
//! (`brief_check/fixtures/item375-*-flow.yaml`). Each case below is one use case of the round and what the app does
//! with it now; no case is special to its job, the checks they run are the ones every build and change goes through.
#![cfg(test)]

use std::collections::BTreeMap;

use super::provider_choice::email_senders_to_ask;
use super::schedule_change::{requested_for, Requested};
use super::{ask_first, data_source, delivery, grounded_gate, language, BuildRequest};

const CASES: &str = include_str!("../../fixtures/use-cases/use-cases.json");

const FLOWS: [(&str, &str); 8] = [
    ("uc03", include_str!("brief_check/fixtures/item375-uc03-flow.yaml")),
    ("uc04", include_str!("brief_check/fixtures/item375-uc04-flow.yaml")),
    ("uc05", include_str!("brief_check/fixtures/item375-uc05-flow.yaml")),
    ("uc06", include_str!("brief_check/fixtures/item375-uc06-flow.yaml")),
    ("uc07", include_str!("brief_check/fixtures/item375-uc07-flow.yaml")),
    ("uc08", include_str!("brief_check/fixtures/item375-uc08-flow.yaml")),
    ("uc09", include_str!("brief_check/fixtures/item375-uc09-flow.yaml")),
    ("uc10", include_str!("brief_check/fixtures/item375-uc10-flow.yaml")),
];

fn case(id: &str) -> serde_json::Value {
    let cases: serde_json::Value = serde_json::from_str(CASES).unwrap();
    cases.as_array().unwrap().iter().find(|case| case["id"] == id).unwrap().clone()
}

fn turns(id: &str) -> Vec<String> {
    case(id)["turns"].as_array().unwrap().iter().map(|turn| turn.as_str().unwrap().to_owned()).collect()
}

fn chat_channels() -> Vec<super::channels::Channel> {
    let channel = |name: &str, title: &str, description: &str| super::channels::Channel {
        name: name.into(),
        title: title.into(),
        description: description.into(),
        warning: None,
    };
    vec![
        channel("email", "Email (SMTP & IMAP)", "Send and read email over SMTP and IMAP"),
        channel("gmail-api", "Gmail", "Send email with a Gmail account"),
        channel("slack", "Slack", "Post messages to Slack channels"),
        channel("telegram-bot", "Telegram Bot", "Send Telegram messages"),
    ]
}

fn flow_of(id: &str) -> &'static str {
    FLOWS.iter().find(|(name, _)| *name == id).unwrap().1
}

/// What each turn of the use case asks of the schedule, as the app reads it for an agent that has one.
fn schedule_readings(id: &str) -> Vec<String> {
    let all = turns(id);
    let language = language::detect(&all[0]);
    all.iter()
        .enumerate()
        .map(|(index, turn)| match requested_for(turn, language, index > 0) {
            Some(Requested::Cron { cron, .. }) => cron,
            Some(Requested::HourOnly(hour, minute)) => format!("time {hour}:{minute:02}"),
            Some(Requested::DaysOnly(days)) => format!("days {}", days.cron()),
            Some(other) => format!("{other:?}"),
            None => String::new(),
        })
        .collect()
}

/// Defect 2: the schedules the five chats asked for are the ones read from their turns, turn by turn.
#[test]
fn defect_2_the_schedule_each_turn_of_the_round_asked_for_is_the_one_the_app_reads() {
    let expected: BTreeMap<&str, Vec<&str>> = BTreeMap::from([
        // 07:30 asked in turn 4 (the round saved 08:00 and told 07:00)
        ("uc03", vec!["0 0 8 * * *", "", "", "time 7:30"]),
        // "schedule change" is a kind of email, not a schedule; every 15 minutes on weekdays from 07:00 to 19:00 in turn 5
        ("uc04", vec!["", "", "", "", "0 */15 7-18 * * Mon-Fri"]),
        ("uc05", vec!["0 0 9 * * Mon", "", "", ""]),
        // "tanggal 6 Desember 2026" in turn 3 is a date of the due-date list, not every 6th
        ("uc06", vec!["0 0 8 * * Mon", "", "", ""]),
        // "at 3 competitors" is not 03:00
        ("uc07", vec!["0 0 8 * * *", "", "", "0 0 7 * * *"]),
        // "rapat mingguan" is the meeting of the job, not a Monday 08:00 the person never asked
        ("uc08", vec!["", "", "", "", ""]),
        ("uc09", vec!["0 0 8 1 * *", "", "", "", "0 0 8 W#3 * *"]),
        // Monday to Saturday, Sunday off, in turn 3 (the round answered "no change")
        ("uc10", vec!["0 0 7 * * *", "", "days Mon-Sat", "", ""]),
    ]);
    for (id, readings) in expected {
        assert_eq!(schedule_readings(id), readings, "{id}");
    }
}

/// Defect 1: a job that comes with its example files is not held for the account question, and the answer to a question
/// about where the email is sent from is not the source of the data.
#[test]
fn defect_1_a_job_with_example_files_is_drafted_and_the_answer_is_not_taken_for_its_source() {
    for id in ["uc03", "uc04", "uc05", "uc10"] {
        let first = turns(id)[0].clone();
        let with_files =
            BuildRequest { description: first.clone(), example_files: vec!["a.xlsx".into()], ..Default::default() };
        assert!(!ask_first::may_hold(&with_files), "{id}: its first turn was a question");
        // The same job with no file is still asked, as before.
        let without = BuildRequest { description: first, ..Default::default() };
        assert!(ask_first::may_hold(&without), "{id}");
    }
    // uc05 and uc10 read an API and an Excel file: "Email me at x" in the answer says where the result goes.
    for id in ["uc05", "uc10", "uc03"] {
        let source = data_source::detect(&turns(id)[0], true);
        assert!(!matches!(source, data_source::Source::Open), "{id}: {source:?}");
        assert_ne!(source, data_source::Source::Named(data_source::Kind::Email), "{id}");
    }
    // The question about the account is still the app's, for the reply of the draft.
    let catalog = crate::plugins::tests::mail_catalog(&[]);
    let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
    let facts = super::provider_choice::facts_of(&operations, Some(&catalog));
    assert_eq!(email_senders_to_ask(&turns("uc03")[0], &facts).len(), 3);
}

/// Defect 4: the agents that were told to notify Slack and the owner's email.
#[test]
fn defect_4_a_notification_the_job_names_has_a_step_that_sends_it() {
    let channels = chat_channels();
    for id in ["uc03", "uc04", "uc05", "uc06", "uc07", "uc08", "uc09", "uc10"] {
        // What a change sees: the job and everything the person asked for after it.
        let whole = turns(id).join("\n");
        let problem = delivery::missing_delivery(flow_of(id), &whole, &channels, false);
        let missing = matches!(id, "uc05" | "uc10");
        assert_eq!(problem.is_some(), missing, "{id}: {problem:?}");
    }
}

/// Defect 5: the text of uc03 had numbers its own check could not place and went on to the approval card and the send.
#[test]
fn defect_5_a_grounded_text_that_reaches_a_send_is_stopped_before_the_card() {
    let mut gated: Vec<&str> = Vec::new();
    for (id, flow) in FLOWS {
        if grounded_gate::add_gates(flow.to_owned()) != flow {
            gated.push(id);
        }
    }
    assert!(gated.contains(&"uc03"), "{gated:?}");
    // The others write a file, a deck or a draft: nothing they say leaves the computer on its own.
    assert_eq!(gated, ["uc03"]);
}

/// Item 378, P2 (faults 7 and 9 of the report): the recorded flows with an address in the SQL and a temperature on the
/// router's own choice of model.
#[test]
fn p2_the_address_in_uc09_s_sql_and_the_temperature_of_the_router_s_steps_are_found_in_the_recordings() {
    let problem =
        super::sql_addresses::address_in_query_problem(flow_of("uc09")).expect("uc09 wrote the CFO's address in SQL");
    assert!(problem.contains("cfo"), "{problem}");
    for id in ["uc03", "uc04", "uc05", "uc06", "uc07", "uc08", "uc10"] {
        assert_eq!(super::sql_addresses::address_in_query_problem(flow_of(id)), None, "{id}");
    }
    let uc03 = flow_of("uc03");
    assert!(uc03.contains("temperature"));
    let mended = super::router_params::drop_temperature_for_router_choice(uc03.to_owned());
    assert!(!mended.contains("temperature"), "uc03's steps ask the router and take no temperature");
}
