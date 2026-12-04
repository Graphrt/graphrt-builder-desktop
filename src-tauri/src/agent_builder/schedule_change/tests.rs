use super::*;
use crate::agent_builder::language::Language::{English, Indonesian};
use crate::storage::models::{AgentKind, NewAgent};

fn cron(text: &str, language: Language) -> Option<String> {
    match requested(text, language)? {
        Requested::Cron { cron, .. } => Some(cron),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_date_of_the_month_is_not_the_first() {
    assert_eq!(cron("laporan tiap bulan tanggal 3 jam 9", Indonesian).as_deref(), Some("0 0 9 3 * *"));
    assert_eq!(cron("Setiap tanggal 15 pukul 7 pagi kirim laporan", Indonesian).as_deref(), Some("0 0 7 15 * *"));
    assert_eq!(cron("Send the report on the 15th of every month at 9am", English).as_deref(), Some("0 0 9 15 * *"));
    assert_eq!(cron("run it monthly on day 5 at 10am", English).as_deref(), Some("0 0 10 5 * *"));
}

#[test]
fn the_existing_readings_still_hold() {
    assert_eq!(cron("Setiap jam 10 pagi scrape 10 bisnis", Indonesian).as_deref(), Some("0 0 10 * * *"));
    assert_eq!(cron("laporan setiap awal bulan", Indonesian).as_deref(), Some("0 0 8 1 * *"));
    assert_eq!(cron("every weekday at 7am", English).as_deref(), Some("0 0 7 * * Mon-Fri"));
    assert_eq!(requested("Make the greeting warmer", English), None);
}

#[test]
fn a_working_day_of_the_month_or_a_late_date_cannot_be_saved() {
    for text in
        ["hari kerja ke-2 setiap bulan jam 8", "on the 2nd working day of each month", "second business day monthly"]
    {
        assert!(matches!(requested(text, English), Some(Requested::Unsupported { .. })), "{text}");
    }
    assert!(matches!(requested("tiap tanggal 31 jam 8", Indonesian), Some(Requested::Unsupported { .. })));
    // Every working day is the weekday schedule, not a "working day 2".
    assert!(matches!(requested("every working day at 8am", English), Some(Requested::Cron { .. })));
}

#[test]
fn a_time_alone_changes_the_hour_of_the_schedule_there_is() {
    assert_eq!(requested("ubah jadwalnya jadi jam 9", Indonesian), Some(Requested::HourOnly(9)));
    assert_eq!(requested("make it run at 9am", English), Some(Requested::HourOnly(9)));
    assert_eq!(requested("send the message at 9am", English), None, "no word about the schedule");
    assert_eq!(with_hour("0 0 8 1 * *", 9).as_deref(), Some("0 0 9 1 * *"));
    assert_eq!(with_hour("0 0 * * * *", 9).as_deref(), Some("0 0 9 * * *"));
}

fn agent_with_trigger(db: &Database, cron: &str, enabled: bool) -> String {
    let agent = db
        .create_agent(NewAgent {
            name: "Report".into(),
            kind: AgentKind::Task,
            description: "monthly report".into(),
            flow_yaml: include_str!("../../../fixtures/flows/simple_answer.yaml").into(),
        })
        .unwrap();
    let trigger = db
        .create_trigger(
            NewTrigger {
                agent_id: agent.id.clone(),
                cron_expression: cron.into(),
                timezone: "Asia/Jakarta".into(),
                missed_run_policy: MissedRunPolicy::Skip,
                inputs: serde_json::json!({}),
            },
            None,
        )
        .unwrap();
    if !enabled {
        db.set_trigger_enabled(&trigger.id, false, None).unwrap();
    }
    agent.id
}

fn saved_cron(db: &Database, agent_id: &str) -> String {
    db.list_triggers(Some(agent_id)).unwrap().remove(0).cron_expression
}

#[test]
fn a_change_to_nine_really_changes_the_saved_trigger_and_the_reply_says_so() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_trigger(&db, "0 0 8 1 * *", false);

    let applied = apply(&db, &id, "ubah jadwalnya jadi jam 9", Indonesian);

    assert_eq!(saved_cron(&db, &id), "0 0 9 1 * *");
    let reply = explanation_with("Saya sudah mengubah jadwal ke jam 9. Langkah lain sama.", &applied, Indonesian);
    assert!(reply.contains("tersimpan `0 0 9 1 * *`") && reply.contains("belum aktif"), "{reply}");
    assert!(!reply.contains("sudah mengubah jadwal ke jam 9"), "the model's own claim is dropped: {reply}");
    assert!(reply.contains("Langkah lain sama."), "{reply}");
}

#[test]
fn a_date_asked_in_the_chat_is_saved_and_a_working_day_is_refused_without_changing_anything() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_trigger(&db, "0 0 8 1 * *", true);

    let third = apply(&db, &id, "kirim tiap bulan tanggal 3 jam 9", Indonesian);
    assert!(matches!(third, Applied::Changed { enabled: true, .. }));
    assert_eq!(saved_cron(&db, &id), "0 0 9 3 * *");
    assert!(db.list_triggers(Some(&id)).unwrap()[0].next_fire_at.is_some(), "an enabled schedule keeps its next run");

    let working = apply(&db, &id, "run on the 2nd working day of each month at 8am", English);
    assert_eq!(saved_cron(&db, &id), "0 0 9 3 * *", "nothing saved for what cron cannot hold");
    let reply = explanation_with("The schedule now runs on the 2nd working day.", &working, English);
    assert!(reply.contains("I cannot save the schedule") && reply.contains("0 0 9 3 * *"), "{reply}");
    assert!(!reply.contains("now runs on the 2nd working day"), "{reply}");
}

#[test]
fn a_change_that_names_no_schedule_leaves_the_trigger_and_the_reply_alone() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_trigger(&db, "0 0 8 1 * *", false);

    let applied = apply(&db, &id, "Make the greeting warmer", English);

    assert_eq!(applied, Applied::NotAsked);
    assert_eq!(saved_cron(&db, &id), "0 0 8 1 * *");
    assert_eq!(
        explanation_with("Warmer greeting. Schedule untouched.", &applied, English),
        "Warmer greeting. Schedule untouched."
    );
    assert_eq!(apply(&db, &id, "tiap bulan tanggal 1 jam 8", Indonesian), Applied::Unchanged);
}

#[test]
fn an_agent_without_a_schedule_gets_one_turned_off() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_trigger(&db, "0 0 8 1 * *", false);
    db.delete_trigger(&db.list_triggers(Some(&id)).unwrap()[0].id).unwrap();

    let applied = apply(&db, &id, "every day at 10am", English);

    assert!(matches!(applied, Applied::Changed { enabled: false, .. }));
    let [trigger] = db.list_triggers(Some(&id)).unwrap().try_into().unwrap();
    assert_eq!((trigger.cron_expression.as_str(), trigger.enabled), ("0 0 10 * * *", false));
}
