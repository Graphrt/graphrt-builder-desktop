//! A schedule asked for in the builder chat, and what the reply says about it.
//!
//! An evaluation of long chats found the builder writing "set it up for a 9:00 AM schedule"
//! while the saved trigger stayed `0 0 8 1 * *`, "the 3rd at 9" saved as the 1st, and "the 2nd
//! working day" saved as the 1st too. Two causes: the schedule was only written when an agent
//! was built, never when a chat change asked for one, and the reply was the model's account
//! of what it meant to do. Here a change that names a schedule is applied to the saved
//! trigger through the same words-to-cron reading as a build, and the sentence the person
//! reads is made from what is saved. A schedule cron cannot hold (the 2nd working day) is
//! said plainly and nothing is saved.

use super::guided;
use super::language::Language;
use crate::error::AppResult;
use crate::scheduler;
use crate::storage::models::{MissedRunPolicy, NewTrigger, Trigger};
use crate::storage::Database;
use when::Days;

/// The most working days a month has: `W#N` goes to 23.
const MAX_WORKING_DAY: u8 = 23;
/// The last day of the month a fixed date may be: later dates are skipped by shorter months.
const LAST_SAFE_DAY: u8 = 28;
mod when;

/// Words that make a bare hour ("at 9") a schedule change when the agent has a schedule.
const SCHEDULE_CONTEXT_WORDS: &[&str] =
    &["jadwal", "schedule", "run", "runs", "jalan", "jalankan", "waktu", "time", "trigger", "scheduled"];

/// Words that say how often something runs.
const REPEAT_WORDS: &[&str] = &[
    "every", "each", "daily", "weekly", "monthly", "hourly", "weekday", "weekdays", "setiap", "tiap", "harian",
    "mingguan", "bulanan", "hari", "minggu", "bulan", "day", "week", "month", "hour", "senin", "monday",
];

/// Words before "tanggal 6" that make it a date of the calendar and not a day of the month to run on.
const DATE_BEFORE: &[&str] =
    &["dari", "sampai", "hingga", "sejak", "sebelum", "setelah", "from", "since", "until", "before", "after"];

/// Words that name a repeat, as opposed to the day words ("hari", "senin") of a sentence about the data.
const REPEAT_CUES: &[&str] = &[
    "every", "each", "daily", "weekly", "monthly", "hourly", "weekday", "weekdays", "setiap", "tiap", "harian",
    "mingguan", "bulanan",
];

/// What the person can say instead of a schedule cron cannot hold: the nearest fixed date, as words the
/// next message can repeat, and whether that date can fall on a weekend (a working day was asked for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Suggestion {
    pub day: u8,
    pub hour: u8,
    pub weekend_possible: bool,
}

/// A schedule read from the person's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Requested {
    /// A schedule cron holds.
    Cron { cron: String, words: String },
    /// A schedule cron cannot hold (the 2nd working day, the 31st); nothing is saved for it.
    Unsupported { words: String, suggestion: Suggestion },
    /// Only a time of day (hour and minute), for the schedule the agent already has.
    HourOnly(u8, u8),
    /// Only the days of the week, for the schedule the agent already has ("Senin sampai Sabtu").
    DaysOnly(Days),
    /// The schedule is to change but the words name no time or how often ("move the schedule
    /// to lunch"): nothing is saved, the person is asked.
    Unclear,
}

/// What the change did to the saved schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Applied {
    /// The change names no schedule, or the agent has none to change by an hour alone.
    NotAsked,
    /// The saved trigger is now `cron`.
    Changed { cron: String, words: String, enabled: bool },
    /// Already what was asked.
    Unchanged,
    /// Asked for a schedule that cannot be saved; `saved` is what stays.
    Unsupported { words: String, saved: Option<String>, suggestion: Suggestion },
    /// The change moves the schedule but names no time; `saved` is what stays.
    Unclear { saved: Option<String> },
}

// ---------------------------------------------------------------------------------------
// Reading the words
// ---------------------------------------------------------------------------------------

/// The schedule `text` asks for: a date of the month, a working day of the month, or what a
/// build reads (daily, weekly, monthly on the 1st, weekdays, hourly). `None` when it names none.
pub(super) fn requested(text: &str, language: Language) -> Option<Requested> {
    requested_for(text, language, false)
}

/// [`requested`] for an agent that `has_schedule` already: "ganti jamnya jadi 7.30" moves its time with no other word
/// about a schedule.
pub(super) fn requested_for(text: &str, language: Language, has_schedule: bool) -> Option<Requested> {
    let words = split_words(text);
    // Every few minutes or hours, within the hours and days named: the build's reading has no place for it.
    if let Some((cron, words)) = when::interval_schedule(text, language) {
        return Some(Requested::Cron { cron, words });
    }
    let hour = guided::named_hour(text).unwrap_or(guided::DEFAULT_HOUR);
    if let Some(number) = nth_working_day(&words) {
        let words = match language {
            Language::Indonesian => format!("hari kerja ke-{number} setiap bulan pukul {hour:02}:00"),
            _ => format!("on working day {number} of every month at {hour:02}:00"),
        };
        // The scheduler holds it: `W#N` in the day-of-month field is the Nth Monday-to-Friday day of the month.
        if (1..=MAX_WORKING_DAY).contains(&number) {
            return Some(Requested::Cron { cron: format!("0 0 {hour} W#{number} * *"), words });
        }
        let suggestion = Suggestion { day: number.min(LAST_SAFE_DAY), hour, weekend_possible: true };
        return Some(Requested::Unsupported { words, suggestion });
    }
    // "every working day" / "setiap hari kerja": the weekday schedule a build knows as "weekdays".
    let each_working_day = words.windows(3).any(|triple| {
        ["every", "each", "setiap", "tiap"].contains(&triple[0].as_str())
            && ((triple[1] == "working" || triple[1] == "business") && triple[2] == "day"
                || (triple[1] == "hari" && triple[2] == "kerja"))
    });
    if each_working_day && day_of_month(&words).is_none() {
        let words = match language {
            Language::Indonesian => format!("Senin sampai Jumat pukul {hour:02}:00"),
            _ => format!("Monday to Friday at {hour:02}:00"),
        };
        return Some(Requested::Cron { cron: format!("0 0 {hour} * * Mon-Fri"), words });
    }
    if let Some(day) = day_of_month(&words) {
        if day > LAST_SAFE_DAY {
            let words = match language {
                Language::Indonesian => format!("setiap tanggal {day} pukul {hour:02}:00"),
                _ => format!("on day {day} of every month at {hour:02}:00"),
            };
            let suggestion = Suggestion { day: LAST_SAFE_DAY, hour, weekend_possible: false };
            return Some(Requested::Unsupported { words, suggestion });
        }
        let words = match language {
            Language::Indonesian => format!("setiap tanggal {day} pukul {hour:02}:00"),
            _ => format!("on day {day} of every month at {hour:02}:00"),
        };
        return Some(Requested::Cron { cron: format!("0 0 {hour} {day} * *"), words });
    }
    // "Senin sampai Sabtu", "Monday and Thursday", "Minggu libur": the days of the week, when the words are about
    // running ("jalankan", "setiap", "schedule"). A day alone in a sentence about the data is not one.
    // Read sentence by sentence: "Hari Minggu toko tutup ... ganti jamnya" is about the shop, and "tiap pagi" of the
    // job's first sentence must not make it a schedule (item 378's rerun: a warning about "Senin, Minggu").
    let days_asked = text.split(['.', '!', '?', '\n', ';']).find_map(|sentence| {
        let words = when::words_of(sentence);
        let says_when_to_run = words.iter().any(|word| {
            SCHEDULE_CONTEXT_WORDS.iter().any(|known| word.starts_with(known))
                || ["setiap", "tiap", "every", "each"].contains(&word.as_str())
        });
        if says_when_to_run {
            when::days_in(&words)
        } else {
            None
        }
    });
    {
        if let Some(days) = days_asked {
            let named_time = guided::named_hour(text).map(|hour| (hour, minute_of(text, hour)));
            return Some(match named_time {
                Some((hour, minute)) => Requested::Cron {
                    cron: format!("0 {minute} {hour} * * {}", days.cron()),
                    words: format!("{} {}", days.in_words(language), at_words(hour, minute, language)),
                },
                None => Requested::DaysOnly(days),
            });
        }
    }
    // "ubah jadwalnya jadi jam 9": a time and no word about how often. A build would read that
    // as daily, which would turn a monthly schedule into a daily one.
    let says_how_often = words.iter().any(|word| REPEAT_WORDS.contains(&word.as_str()));
    let mentions_schedule = words.iter().any(|word| SCHEDULE_CONTEXT_WORDS.iter().any(|known| word.starts_with(known)));
    // "Hari Minggu toko tutup ... ganti jamnya jadi 7.30": day words around the request are not how often it runs.
    let names_a_repeat = words.iter().any(|word| REPEAT_CUES.contains(&word.as_str()));
    if (!says_how_often && mentions_schedule) || (has_schedule && !names_a_repeat && moves_the_time(&words)) {
        if let Some(hour) = guided::named_hour(text).or_else(|| part_of_day_hour(&words)) {
            return Some(Requested::HourOnly(hour, minute_of(text, hour)));
        }
        // "move the schedule to lunch": a change of the schedule that names no time. A build's
        // reading would make it daily at the default hour, which drops the monthly date.
        if moves_the_schedule(&words) {
            return Some(Requested::Unclear);
        }
    }
    // "File stoknya diperbarui tiap sore": how often the data changes, not when the agent runs (item 378's rerun saved
    // 17:00 over the 07:00 the person asked). Only a message with a word about running is a schedule then.
    let about_the_data = describes_the_data(&words) && !mentions_schedule;
    if let Some((cron, words)) = guided::requested_schedule(text, language).filter(|_| !about_the_data) {
        let (cron, words) = with_minute(cron, words, text);
        return Some(Requested::Cron { cron, words });
    }
    // The same, when the build's reading found no schedule at all.
    match guided::named_hour(text) {
        Some(hour) if mentions_schedule => Some(Requested::HourOnly(hour, minute_of(text, hour))),
        _ => None,
    }
}

/// Whether the text names a day of the month or a working day of it ("tanggal 3", "the 15th of every month",
/// "the 2nd working day"). A text that only says "monthly" names none: a build reads it as the 1st, which is its
/// own default and not something the person asked for.
pub(super) fn names_a_day(text: &str) -> bool {
    let words = split_words(text);
    nth_working_day(&words).is_some() || day_of_month(&words).is_some()
}

/// The hour a bare part of the day stands for ("in the evening"), as a build reads it.
fn part_of_day_hour(words: &[String]) -> Option<u8> {
    words.iter().find_map(|word| match word.as_str() {
        "morning" | "pagi" => Some(guided::DEFAULT_HOUR),
        "noon" | "siang" => Some(12),
        "afternoon" | "evening" | "sore" => Some(17),
        "night" | "malam" => Some(20),
        _ => None,
    })
}

/// The minute of the time the text names at `hour` ("7.30 pagi" is 30); 0 when it names no minute at that hour.
fn minute_of(text: &str, hour: u8) -> u8 {
    when::clock_time(text).filter(|(named, _)| *named == hour).map_or(0, |(_, minute)| minute)
}

/// `cron` and its `words` with the minute the text names ("07:30"): a build reads the hour only.
fn with_minute(cron: String, words: String, text: &str) -> (String, String) {
    let mut fields: Vec<String> = cron.split_whitespace().map(str::to_owned).collect();
    let Some((hour, minute)) = when::clock_time(text) else { return (cron, words) };
    let plain_hour = fields.get(2).and_then(|field| field.parse::<u8>().ok());
    if fields.len() != 6 || fields[1] != "0" || minute == 0 || plain_hour != Some(hour) {
        return (cron, words);
    }
    fields[1] = minute.to_string();
    let words = words.replace(&format!("{hour:02}:00"), &format!("{hour:02}:{minute:02}"));
    (fields.join(" "), words)
}

fn at_words(hour: u8, minute: u8, language: Language) -> String {
    match language {
        Language::Indonesian => format!("pukul {hour:02}:{minute:02}"),
        _ => format!("at {hour:02}:{minute:02}"),
    }
}

/// Words that say the time of the schedule is to change: "ganti jamnya jadi", "change the time to".
fn moves_the_time(words: &[String]) -> bool {
    const MOVE_WORDS: &[&str] =
        &["move", "change", "set", "shift", "reschedule", "pindahkan", "pindah", "ubah", "ganti", "geser", "make"];
    const TIME_NOUNS: &[&str] = &["jam", "jamnya", "pukul", "waktu", "waktunya", "time", "hour"];
    words.iter().enumerate().any(|(index, word)| {
        MOVE_WORDS.contains(&word.as_str())
            && words[index + 1..(index + 4).min(words.len())].iter().any(|next| TIME_NOUNS.contains(&next.as_str()))
    })
}

/// Verbs of what happens to the data, not to the agent ("diperbarui", "is updated").
const DATA_CHANGE_VERBS: &[&str] = &[
    "diperbarui",
    "diupdate",
    "diisi",
    "masuk",
    "berubah",
    "datang",
    "updated",
    "refreshed",
    "changes",
    "arrives",
    "exported",
    "diekspor",
    "diunggah",
];

/// Whether a repeat word of the text follows a verb about the data ("diperbarui tiap sore", "is exported every day").
fn describes_the_data(words: &[String]) -> bool {
    words.iter().enumerate().any(|(index, word)| {
        DATA_CHANGE_VERBS.contains(&word.as_str())
            && words[index + 1..(index + 6).min(words.len())].iter().any(|next| REPEAT_CUES.contains(&next.as_str()))
    })
}

/// Words that say the schedule itself is to move, next to a word for the schedule.
fn moves_the_schedule(words: &[String]) -> bool {
    const SCHEDULE_NOUNS: &[&str] = &["jadwal", "jadwalnya", "schedule", "trigger"];
    const MOVE_WORDS: &[&str] =
        &["move", "change", "set", "shift", "reschedule", "pindahkan", "pindah", "ubah", "ganti", "geser", "make"];
    words.iter().any(|word| SCHEDULE_NOUNS.contains(&word.as_str()))
        && words.iter().any(|word| MOVE_WORDS.contains(&word.as_str()))
}

fn split_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A number written as "2", "2nd", "ke2" or "kedua".
fn number_of(word: &str) -> Option<u8> {
    let named = [
        ("pertama", 1),
        ("first", 1),
        ("kedua", 2),
        ("second", 2),
        ("ketiga", 3),
        ("third", 3),
        ("keempat", 4),
        ("fourth", 4),
        ("kelima", 5),
        ("fifth", 5),
    ];
    if let Some((_, number)) = named.iter().find(|(name, _)| *name == word) {
        return Some(*number);
    }
    let digits = word.trim_end_matches(|character: char| character.is_alphabetic());
    let suffix = &word[digits.len()..];
    if !suffix.is_empty() && !["st", "nd", "rd", "th"].contains(&suffix) {
        return None;
    }
    digits.parse::<u8>().ok().filter(|number| (1..=31).contains(number))
}

/// "hari kerja ke-2", "2nd working day", "second business day": the nth working day.
fn nth_working_day(words: &[String]) -> Option<u8> {
    let is_working_day = |index: usize| {
        let pair = |first: &str, second: &str| {
            words.get(index).is_some_and(|word| word == first)
                && words.get(index + 1).is_some_and(|word| word == second)
        };
        pair("hari", "kerja")
            || pair("working", "day")
            || pair("business", "day")
            || words.get(index).is_some_and(|word| word == "workday")
    };
    let position = (0..words.len()).find(|index| is_working_day(*index))?;
    let near = words[position.saturating_sub(3)..(position + 5).min(words.len())].iter();
    near.filter(|word| !["hari", "kerja", "working", "day", "business", "workday"].contains(&word.as_str()))
        .find_map(|word| number_of(word))
}

/// "tanggal 3", "on the 15th of every month", "day 5 of the month": a date of the month.
fn day_of_month(words: &[String]) -> Option<u8> {
    let monthly = words.iter().any(|word| ["bulan", "bulanan", "month", "monthly", "tanggal"].contains(&word.as_str()));
    if !monthly {
        return None;
    }
    for (index, word) in words.iter().enumerate() {
        let next = words.get(index + 1).map(String::as_str).and_then(number_of);
        // "dari tanggal 6 Desember 2026", "sampai tanggal 3": a date of the calendar the job is about, not a day to
        // run on. A month name or a year after the number, or "from"/"until" before the word, say so.
        let calendar_date = index.checked_sub(1).is_some_and(|before| DATE_BEFORE.contains(&words[before].as_str()))
            || words.get(index + 2).is_some_and(|after| {
                when::MONTH_NAMES.contains(&after.as_str()) || (after.len() == 4 && after.parse::<u16>().is_ok())
            });
        if ["tanggal", "date"].contains(&word.as_str()) && !calendar_date {
            if let Some(day) = next {
                return Some(day);
            }
        }
        // "day 5", only with a month in the words (checked above).
        if word == "day" {
            if let Some(day) = next {
                return Some(day);
            }
        }
        // "the 15th of every month": an ordinal with its suffix, followed by of/each/every/month.
        if word.ends_with("st") || word.ends_with("nd") || word.ends_with("rd") || word.ends_with("th") {
            let followed = words[index + 1..(index + 4).min(words.len())]
                .iter()
                .any(|later| ["of", "each", "every", "month", "monthly"].contains(&later.as_str()));
            if let (Some(day), true) = (number_of(word), followed) {
                return Some(day);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------------------
// Saving it
// ---------------------------------------------------------------------------------------

/// Applies the schedule the change `instruction` asks for to the agent's saved trigger: the
/// first one is changed (its on or off state kept); an agent with none gets one, turned off,
/// as a build saves it. Never touches a schedule the change does not name.
pub(super) fn apply(db: &Database, agent_id: &str, instruction: &str, language: Language) -> Applied {
    let triggers = match db.list_triggers(Some(agent_id)) {
        Ok(triggers) => triggers,
        Err(error) => {
            log::warn!("could not read the schedule of agent {agent_id}: {error}");
            return Applied::NotAsked;
        }
    };
    let existing = triggers.first();
    let Some(requested) = requested_for(instruction, language, existing.is_some()) else { return Applied::NotAsked };
    let (cron, words) = match requested {
        Requested::Unsupported { words, suggestion } => {
            return Applied::Unsupported {
                words,
                saved: existing.map(|trigger| trigger.cron_expression.clone()),
                suggestion,
            };
        }
        Requested::Unclear => {
            return Applied::Unclear { saved: existing.map(|trigger| trigger.cron_expression.clone()) }
        }
        Requested::Cron { cron, words } => (cron, words),
        Requested::HourOnly(hour, minute) => {
            let Some(trigger) = existing else { return Applied::NotAsked };
            match with_time(&trigger.cron_expression, hour, minute) {
                Some(cron) => (cron, at_words(hour, minute, language)),
                None => return Applied::NotAsked,
            }
        }
        Requested::DaysOnly(days) => {
            match with_days(existing.map(|trigger| trigger.cron_expression.as_str()), days, language) {
                Some(changed) => changed,
                None => return Applied::NotAsked,
            }
        }
    };
    if existing.is_some_and(|trigger| same_cron(&trigger.cron_expression, &cron)) {
        return Applied::Unchanged;
    }
    match save(db, agent_id, existing, &cron) {
        Ok(enabled) => Applied::Changed { cron, words, enabled },
        Err(error) => {
            log::warn!("could not save the schedule of agent {agent_id}: {error}");
            Applied::NotAsked
        }
    }
}

/// The schedule the person's messages leave asked for: what [`apply`] saves, message after message, from the oldest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asked {
    pub cron: String,
    pub words: String,
    /// The day of the month is the 1st only because a build reads "monthly" so: a default and not an ask.
    pub default_day: bool,
}

/// The schedule `messages` (the person's, oldest first: the request that built the agent, then each change) ask for. A
/// later message that names a schedule replaces the one before; one that only moves the time or the days of the week
/// changes that one, as [`apply`] does ("Senin sampai Sabtu" after "tiap pagi jam 7" is Monday to Saturday at 07:00, not
/// what the first message said). `None` when none names a schedule cron holds.
pub(super) fn asked_over(messages: &[&str], language: Language) -> Option<Asked> {
    let mut asked: Option<Asked> = None;
    for message in messages {
        let Some(requested) = requested_for(message, language, asked.is_some()) else { continue };
        let current = asked.as_ref();
        let next = match requested {
            Requested::Cron { cron, words } => {
                let default_day = !names_a_day(message) && cron.split_whitespace().nth(3) == Some("1");
                Some(Asked { cron, words, default_day })
            }
            Requested::HourOnly(hour, minute) => current.and_then(|asked| {
                with_time(&asked.cron, hour, minute).map(|cron| Asked {
                    cron,
                    words: at_words(hour, minute, language),
                    default_day: asked.default_day,
                })
            }),
            Requested::DaysOnly(days) => current.and_then(|asked| {
                with_days(Some(&asked.cron), days, language).map(|(cron, words)| Asked {
                    cron,
                    words,
                    default_day: asked.default_day,
                })
            }),
            // What cron cannot hold, or a change with no time: nothing is saved for it, so what was asked before stays.
            Requested::Unsupported { .. } | Requested::Unclear => None,
        };
        if next.is_some() {
            asked = next;
        }
    }
    asked
}

fn save(db: &Database, agent_id: &str, existing: Option<&Trigger>, cron: &str) -> AppResult<bool> {
    let timezone = existing
        .map(|trigger| trigger.timezone.clone())
        .unwrap_or_else(|| iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_owned()));
    let new_trigger = NewTrigger {
        agent_id: agent_id.to_owned(),
        cron_expression: cron.to_owned(),
        timezone: timezone.clone(),
        missed_run_policy: existing.map_or(MissedRunPolicy::Skip, |trigger| trigger.missed_run_policy),
        inputs: existing.map_or_else(|| serde_json::json!({}), |trigger| trigger.inputs.clone()),
    };
    match existing {
        Some(trigger) => {
            // Checked even when turned off, so a schedule that cannot run is never saved.
            let next = scheduler::next_fire_after(cron, &timezone, chrono::Utc::now())?;
            let stored_next = if trigger.enabled { next } else { None };
            db.update_trigger(&trigger.id, new_trigger, stored_next.as_deref())?;
            Ok(trigger.enabled)
        }
        None => {
            scheduler::next_fire_after(cron, &timezone, chrono::Utc::now())?;
            let created = db.create_trigger(new_trigger, None)?;
            db.set_trigger_enabled(&created.id, false, None)?;
            Ok(false)
        }
    }
}

/// `cron` with its hour field set, "0 0 8 1 * *" and 9 giving "0 0 9 1 * *"; an hourly
/// schedule becomes daily at that hour. `None` for a cron that is not six fields.
#[cfg(test)]
fn with_hour(cron: &str, hour: u8) -> Option<String> {
    with_time(cron, hour, 0)
}

/// `cron` with its hour and minute set ("0 0 8 * * Mon-Fri" and 7:30 giving "0 30 7 * * Mon-Fri"). `None` for a cron
/// that is not six fields or that repeats within the day (every 15 minutes, hours 7 to 18): a time alone does not say
/// what to do with those.
fn with_time(cron: &str, hour: u8, minute: u8) -> Option<String> {
    let mut fields: Vec<String> = cron.split_whitespace().map(str::to_owned).collect();
    if fields.len() != 6 || fields[1].contains(['/', '-', ',']) || fields[2].contains(['/', '-', ',']) {
        return None;
    }
    fields[1] = minute.to_string();
    fields[2] = hour.to_string();
    Some(fields.join(" "))
}

/// The cron and the words of the saved schedule `cron` (none: a daily one at the default hour) on `days` only.
/// `None` for a schedule on a date of the month, which has no days of the week to change.
fn with_days(cron: Option<&str>, days: Days, language: Language) -> Option<(String, String)> {
    let default = format!("0 0 {} * * *", guided::DEFAULT_HOUR);
    let mut fields: Vec<String> = cron.unwrap_or(&default).split_whitespace().map(str::to_owned).collect();
    if fields.len() != 6 || fields[3] != "*" {
        return None;
    }
    fields[5] = days.cron();
    let mut words = days.in_words(language);
    if let (Ok(minute), Ok(hour)) = (fields[1].parse::<u8>(), fields[2].parse::<u8>()) {
        words = format!("{words} {}", at_words(hour, minute, language));
    }
    Some((fields.join(" "), words))
}

fn same_cron(left: &str, right: &str) -> bool {
    left.split_whitespace().eq(right.split_whitespace())
}

// ---------------------------------------------------------------------------------------
// What the reply says
// ---------------------------------------------------------------------------------------

/// The sentence the person reads about the schedule, made from what is saved; `None` when
/// the change had nothing to say about it.
pub(super) fn sentence(applied: &Applied, language: Language) -> Option<String> {
    let indonesian = language == Language::Indonesian;
    match applied {
        Applied::NotAsked | Applied::Unchanged => None,
        Applied::Changed { cron, words, enabled } => {
            Some(match (indonesian, enabled) {
                (true, true) => format!("Jadwal diubah: {words} (tersimpan `{cron}`)."),
                (true, false) => {
                    format!("Jadwal diubah: {words} (tersimpan `{cron}`). Jadwal ini belum aktif; aktifkan di halaman Jadwal.")
                }
                (false, true) => format!("Schedule changed: {words} (saved as `{cron}`)."),
                (false, false) => {
                    format!("Schedule changed: {words} (saved as `{cron}`). It is not turned on yet; turn it on on the Schedule page.")
                }
            })
        }
        Applied::Unclear { saved } => {
            let kept = match (saved, indonesian) {
                (Some(cron), true) => format!("Jadwal tersimpan tidak berubah (`{cron}`)."),
                (Some(cron), false) => format!("The saved schedule is unchanged (`{cron}`)."),
                (None, true) => "Belum ada jadwal yang tersimpan.".to_owned(),
                (None, false) => "No schedule is saved.".to_owned(),
            };
            Some(if indonesian {
                format!("Saya tidak bisa menangkap jam yang Anda maksud untuk jadwalnya. {kept} Sebut jamnya, misalnya \"jam 9 pagi\".")
            } else {
                format!("I could not tell which time you want for the schedule. {kept} Name the time, for example \"9 in the morning\".")
            })
        }
        Applied::Unsupported { words, saved, suggestion } => {
            let kept = match (saved, indonesian) {
                (Some(cron), true) => format!("Jadwal tersimpan tidak berubah (`{cron}`)."),
                (Some(cron), false) => format!("The saved schedule is unchanged (`{cron}`)."),
                (None, true) => "Belum ada jadwal yang tersimpan.".to_owned(),
                (None, false) => "No schedule is saved.".to_owned(),
            };
            let next = suggestion_text(suggestion, indonesian);
            Some(if indonesian {
                format!(
                    "Saya belum bisa menyimpan jadwal \"{words}\": jadwal hanya bisa harian, mingguan, hari kerja, \
                     atau tanggal tetap 1 sampai 28 setiap bulan. {kept} {next}"
                )
            } else {
                format!(
                    "I cannot save the schedule \"{words}\": a schedule can be daily, weekly, on weekdays, or on a \
                     fixed date from 1 to 28 of each month. {kept} {next}"
                )
            })
        }
    }
}

/// The change summary for a change that only touched the schedule.
pub(super) fn summary(applied: &Applied, language: Language) -> String {
    match (applied, language == Language::Indonesian) {
        (Applied::Changed { .. }, true) => "Jadwal diubah".to_owned(),
        (Applied::Changed { .. }, false) => "Schedule changed".to_owned(),
        (_, true) => "Jadwal tidak diubah".to_owned(),
        (_, false) => "Schedule not changed".to_owned(),
    }
}

/// A note for the drafting model when `text` asks for a schedule the app cannot save: the
/// model is not to model it with steps (an evaluation got a step that counted working days
/// and whose result nothing read). The app tells the person what is saved.
pub(super) fn drafting_note(text: &str, language: Language) -> Option<String> {
    match requested(text, language)? {
        Requested::Unsupported { .. } => Some(
            "The request names a schedule the app cannot save (a working day of the month, or a date after the 28th). \
             The app saves schedules and tells the person; do not add steps, inputs or plugin calls to work out \
             that date, and do not say the schedule is set. Leave the rest of the request as it is."
                .to_owned(),
        ),
        _ => None,
    }
}

/// The schedule sentence of a new agent whose job names a date of the month or a schedule
/// cron cannot hold, or `None` when a build's own reading stands. The build saved its reading
/// first (the 1st for any monthly job), so this corrects it: changed to the date, or, for
/// what cron cannot hold, removed, so no trigger says something the person did not ask.
pub(super) fn for_new_agent(db: &Database, agent_id: &str, job: &str, language: Language) -> Option<String> {
    let applied = apply(db, agent_id, job, language);
    // Only a chat change answers "which time?"; a job description without one has nothing to ask.
    if matches!(applied, Applied::Unclear { .. }) {
        return None;
    }
    if let Applied::Unsupported { .. } = &applied {
        for trigger in db.list_triggers(Some(agent_id)).unwrap_or_default() {
            if let Err(error) = db.delete_trigger(&trigger.id) {
                log::warn!("could not remove the schedule of agent {agent_id}: {error}");
            }
        }
        let (words, suggestion) = unsupported_parts(&applied);
        return sentence(&Applied::Unsupported { words, saved: None, suggestion }, language);
    }
    sentence(&applied, language)
}

fn unsupported_parts(applied: &Applied) -> (String, Suggestion) {
    match applied {
        Applied::Unsupported { words, suggestion, .. } => (words.clone(), suggestion.clone()),
        _ => (String::new(), Suggestion { day: LAST_SAFE_DAY, hour: guided::DEFAULT_HOUR, weekend_possible: false }),
    }
}

/// The sentence that says what to write to get the nearest schedule the app can save.
fn suggestion_text(suggestion: &Suggestion, indonesian: bool) -> String {
    let Suggestion { day, hour, weekend_possible } = suggestion;
    match (indonesian, weekend_possible) {
        (true, true) => format!(
            "Yang bisa saya simpan: tanggal tetap. Balas \"tanggal {day} jam {hour}\" untuk menyimpannya. Tanggal itu bisa \
             jatuh di akhir pekan pada beberapa bulan, dan jadwal tetap jalan di hari itu. Atau atur sendiri di halaman Jadwal."
        ),
        (true, false) => format!(
            "Yang bisa saya simpan: tanggal terakhir yang aman. Balas \"tanggal {day} jam {hour}\" untuk menyimpannya, \
             atau atur sendiri di halaman Jadwal."
        ),
        (false, true) => format!(
            "What I can save is a fixed date. Reply \"day {day} at {hour}:00\" to save it. That date falls on a weekend in \
             some months, and the schedule still runs that day. Or set it yourself on the Schedule page."
        ),
        (false, false) => format!(
            "What I can save is the last safe date. Reply \"day {day} at {hour}:00\" to save it, or set it yourself on the \
             Schedule page."
        ),
    }
}

/// `explanation` without the sentences that talk about a schedule, then the true sentence.
/// The model's own account of a schedule is dropped whenever the change asked for one: it
/// wrote what it meant to do, and the saved trigger is what counts.
pub(super) fn explanation_with(explanation: &str, applied: &Applied, language: Language) -> String {
    let Some(note) = sentence(applied, language) else {
        return explanation.to_owned();
    };
    let kept: Vec<String> = explanation
        .lines()
        .filter_map(|line| {
            // Lines the app reads back (questions, trust buttons) are not prose.
            if line.starts_with("Trust ") || line.starts_with("Questions:") || line.trim_start().starts_with("- ") {
                return Some(line.to_owned());
            }
            let sentences: Vec<&str> =
                line.split_inclusive(". ").filter(|sentence| !talks_about_a_schedule(sentence)).collect();
            let rest = sentences.concat();
            (!rest.trim().is_empty()).then_some(rest)
        })
        .collect();
    format!("{}\n{note}", kept.join("\n").trim_end()).trim().to_owned()
}

fn talks_about_a_schedule(sentence: &str) -> bool {
    let lowered = sentence.to_lowercase();
    [
        "schedule",
        "jadwal",
        "trigger",
        "every day at",
        "every month",
        "setiap hari",
        "setiap bulan",
        "tiap bulan",
        "working day",
        "hari kerja",
        "runs on",
        "runs at",
        "run at",
        "run on",
        "berjalan",
    ]
    .iter()
    .any(|word| lowered.contains(word))
}

#[cfg(test)]
mod tests;
