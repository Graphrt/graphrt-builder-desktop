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
fn a_working_day_of_the_month_is_the_scheduler_s_and_a_working_day_no_month_has_or_a_late_date_cannot_be_saved() {
    for (text, cron) in [
        ("hari kerja ke-2 setiap bulan jam 8", "0 0 8 W#2 * *"),
        ("on the 2nd working day of each month at 9am", "0 0 9 W#2 * *"),
        ("third business day monthly", "0 0 8 W#3 * *"),
    ] {
        let Some(Requested::Cron { cron: written, .. }) = requested(text, English) else { panic!("{text}") };
        assert_eq!(written, cron, "{text}");
    }
    assert!(matches!(requested("on the 24th working day of each month", English), Some(Requested::Unsupported { .. })));
    assert!(matches!(requested("tiap tanggal 31 jam 8", Indonesian), Some(Requested::Unsupported { .. })));
    // Every working day is the weekday schedule, not a "working day 2".
    assert!(matches!(requested("every working day at 8am", English), Some(Requested::Cron { .. })));
}

#[test]
fn a_time_alone_changes_the_hour_of_the_schedule_there_is() {
    assert_eq!(requested("ubah jadwalnya jadi jam 9", Indonesian), Some(Requested::HourOnly(9, 0)));
    assert_eq!(requested("make it run at 9am", English), Some(Requested::HourOnly(9, 0)));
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
    assert!(matches!(working, Applied::Changed { enabled: true, .. }));
    assert_eq!(saved_cron(&db, &id), "0 0 8 W#2 * *");
    assert!(
        db.list_triggers(Some(&id)).unwrap()[0].next_fire_at.is_some(),
        "an enabled working day schedule keeps its next run"
    );
    // A working day no month has is refused and the schedule stays.
    let late = apply(&db, &id, "run on the 24th working day of each month at 8am", English);
    assert_eq!(saved_cron(&db, &id), "0 0 8 W#2 * *", "nothing saved for what the scheduler cannot hold");
    let reply = explanation_with("The schedule now runs on the 24th working day.", &late, English);
    assert!(reply.contains("I cannot save the schedule") && reply.contains("W#2"), "{reply}");
    assert!(!reply.contains("now runs on the 24th"), "{reply}");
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

/// The evaluation's p2 turn 5: a monthly 08:00 schedule, then a change with no date.
#[test]
fn moving_a_monthly_schedule_to_nine_keeps_the_date_and_changes_the_hour() {
    for (text, language, expected) in [
        ("Add Vietnam to the countries and move the schedule to 9 in the morning.", English, "0 0 9 1 * *"),
        ("pindahkan jadwalnya ke jam 9 pagi", Indonesian, "0 0 9 1 * *"),
        ("move the schedule to 7 in the evening", English, "0 0 19 1 * *"),
        ("change the schedule to the evening", English, "0 0 17 1 * *"),
    ] {
        let db = Database::open_in_memory().unwrap();
        let id = agent_with_trigger(&db, "0 0 8 1 * *", false);
        let applied = apply(&db, &id, text, language);
        assert!(matches!(applied, Applied::Changed { .. }), "{text}: {applied:?}");
        assert_eq!(saved_cron(&db, &id), expected, "{text}");
    }
}

#[test]
fn a_schedule_change_with_no_time_is_refused_and_nothing_is_saved() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_trigger(&db, "0 0 8 1 * *", false);

    let applied = apply(&db, &id, "move the schedule to lunch", English);

    assert_eq!(applied, Applied::Unclear { saved: Some("0 0 8 1 * *".into()) });
    assert_eq!(saved_cron(&db, &id), "0 0 8 1 * *", "the monthly schedule is not turned into a daily one");
    let reply = sentence(&applied, English).unwrap();
    assert!(reply.contains("could not tell which time") && reply.contains("0 0 8 1 * *"), "{reply}");
    // A message that does not move the schedule is not asked about it.
    assert_eq!(apply(&db, &id, "run the report with the new column", English), Applied::NotAsked);
}

#[test]
fn a_schedule_that_cannot_be_saved_names_what_to_say_instead() {
    let Some(Requested::Unsupported { words, suggestion }) =
        requested("hari kerja ke-24 setiap bulan jam 8", Indonesian)
    else {
        panic!("a working day no month has is not saved");
    };
    assert_eq!(suggestion, Suggestion { day: 24, hour: 8, weekend_possible: true });
    let told = sentence(&Applied::Unsupported { words, saved: None, suggestion }, Indonesian).unwrap();
    assert!(told.contains("Balas \"tanggal 24 jam 8\""), "{told}");
    assert!(told.contains("akhir pekan"), "{told}");

    let Some(Requested::Unsupported { words, suggestion }) = requested("every month on day 31 at 9am", English) else {
        panic!("a late date is not saved");
    };
    assert_eq!(suggestion.day, 28);
    let told =
        sentence(&Applied::Unsupported { words, saved: Some("0 0 8 1 * *".into()), suggestion }, English).unwrap();
    assert!(told.contains("Reply \"day 28 at 9:00\"") && told.contains("The saved schedule is unchanged"), "{told}");
    assert!(!told.contains("weekend"), "{told}");
}

// ---------------------------------------------------------------------------------------
// Item 375's round: the messages of the chats whose saved schedule was not the one asked for
// ---------------------------------------------------------------------------------------

/// uc03 turn 4: a daily 08:00 schedule, "ganti jamnya jadi 7.30 pagi" with a sentence about Sunday before it.
const UC03_TURN4: &str =
    "Hari Minggu toko tutup, jadi Senin pagi tidak usah kirim (kemarin Minggu). Dan ganti jamnya jadi 7.30 pagi.";
/// uc04 turn 5.
const UC04_TURN5: &str =
    "Run it every 15 minutes on weekdays from 07:00 to 19:00 Jakarta time, and only on emails that arrived since the last run.";
/// uc10 turn 3.
const UC10_TURN3: &str = "Jalankan Senin sampai Sabtu saja, Minggu libur.";
/// uc06 turn 3: a date of the calendar in a sentence about the due dates.
const UC06_TURN3: &str = "Kalau total hasil baca tidak sama dengan subtotal dikurangi diskon ditambah PPN, tandai baris itu 'perlu dicek', jangan diam-diam diperbaiki. Tambahkan sheet kedua berisi total per vendor dan faktur yang jatuh tempo dalam 14 hari ke depan dari tanggal 6 Desember 2026.";

#[test]
fn the_round_s_five_messages_are_saved_as_asked() {
    for (text, language, before, after) in [
        (UC03_TURN4, Indonesian, "0 0 8 * * *", "0 30 7 * * *"),
        (UC04_TURN5, English, "0 0 7 * * *", "0 */15 7-18 * * Mon-Fri"),
        (UC10_TURN3, Indonesian, "0 0 7 * * *", "0 0 7 * * Mon-Sat"),
        ("Jalankan tiap Senin dan Kamis jam 9", Indonesian, "0 0 7 * * *", "0 0 9 * * Mon,Thu"),
    ] {
        let db = Database::open_in_memory().unwrap();
        let id = agent_with_trigger(&db, before, false);
        let applied = apply(&db, &id, text, language);
        assert!(matches!(applied, Applied::Changed { .. }), "{text}: {applied:?}");
        assert_eq!(saved_cron(&db, &id), after, "{text}");
        let said = sentence(&applied, language).unwrap();
        assert!(said.contains(&format!("`{after}`")), "{said}");
    }
}

#[test]
fn the_words_of_a_saved_schedule_name_the_minute_and_the_days() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_trigger(&db, "0 0 8 * * *", false);
    let said = sentence(&apply(&db, &id, UC03_TURN4, Indonesian), Indonesian).unwrap();
    assert!(said.contains("pukul 07:30"), "{said}");
    let id = agent_with_trigger(&db, "0 0 7 * * *", false);
    let said = sentence(&apply(&db, &id, UC10_TURN3, Indonesian), Indonesian).unwrap();
    assert!(said.contains("Senin sampai Sabtu pukul 07:00"), "{said}");
    let said = sentence(&apply(&db, &id, UC04_TURN5, English), English).unwrap();
    assert!(said.contains("every 15 minutes, Monday to Friday, from 07:00 to 18:45"), "{said}");
}

#[test]
fn a_date_of_the_calendar_in_a_sentence_is_not_a_day_of_the_month_to_run_on() {
    let db = Database::open_in_memory().unwrap();
    let id = agent_with_trigger(&db, "0 0 8 * * Mon", false);
    assert_eq!(requested(UC06_TURN3, Indonesian), None);
    assert_eq!(apply(&db, &id, UC06_TURN3, Indonesian), Applied::NotAsked);
    assert_eq!(saved_cron(&db, &id), "0 0 8 * * Mon");
    // The answer the app suggests still saves a date of the month.
    assert_eq!(cron("tanggal 28 jam 9", Indonesian).as_deref(), Some("0 0 9 28 * *"));
}

#[test]
fn a_time_without_a_word_about_the_schedule_is_only_a_change_of_time_for_an_agent_that_has_one() {
    assert_eq!(requested("ganti jamnya jadi 7.30 pagi", Indonesian), None);
    assert_eq!(requested_for("ganti jamnya jadi 7.30 pagi", Indonesian, true), Some(Requested::HourOnly(7, 30)));
    // A message about the text it writes is not about the schedule.
    assert_eq!(requested_for("tulis pesan pukul 9 pagi di judulnya", Indonesian, true), None);
    // A day of the week in a sentence about the data is not a schedule either.
    assert_eq!(requested_for("Hari Minggu toko tutup, jadi Senin pagi tidak usah kirim", Indonesian, true), None);
}

#[test]
fn a_minute_stays_in_the_schedule_a_build_reads_from_the_job() {
    assert_eq!(cron("Setiap hari jam 7.30 pagi kirim rekap", Indonesian).as_deref(), Some("0 30 7 * * *"));
    assert_eq!(cron("every weekday at 17:45", English).as_deref(), Some("0 45 17 * * Mon-Fri"));
    // The hour alone, as before.
    assert_eq!(cron("every weekday at 7am", English).as_deref(), Some("0 0 7 * * Mon-Fri"));
}

#[test]
fn every_cron_of_these_readings_is_one_the_scheduler_holds() {
    for cron in ["0 30 7 * * *", "0 */15 7-18 * * Mon-Fri", "0 0 7 * * Mon-Sat", "0 0 9 * * Mon,Thu", "0 0 */2 * * *"] {
        crate::scheduler::next_fire_after(cron, "Asia/Jakarta", chrono::Utc::now())
            .unwrap_or_else(|error| panic!("{cron}: {error}"));
    }
}

/// Item 378's rerun: a sentence about the data was read as the schedule, and the days of a sentence about the shop as
/// the days of the schedule.
#[test]
fn a_sentence_about_the_data_or_the_shop_is_not_about_when_the_agent_runs() {
    let note = "File stoknya diperbarui di folder yang sama tiap sore; untuk uji pakai file contoh.";
    assert_eq!(requested_for(note, Indonesian, true), None);
    assert_eq!(requested_for("The export is updated every evening", English, true), None);
    // The job's own words still are a schedule, and a message about running too.
    assert_eq!(cron("Setiap sore kirim rekap", Indonesian).as_deref(), Some("0 0 17 * * *"));
    assert!(matches!(requested_for("Jalankan tiap sore", Indonesian, true), Some(Requested::Cron { .. })));
    // The first sentence's "tiap pagi" does not give the second sentence's days a schedule.
    let both = "Hari Minggu toko tutup, jadi Senin pagi tidak usah kirim. Tiap pagi rekap.";
    assert!(!matches!(requested_for(both, Indonesian, true), Some(Requested::DaysOnly(_))));
}
