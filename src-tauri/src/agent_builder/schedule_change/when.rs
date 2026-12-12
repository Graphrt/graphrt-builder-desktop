//! What a build's reading of a schedule leaves out: the minute, the days of the week and "every 15 minutes".
//!
//! Item 375's round found five of nine jobs saved with a schedule that was not the one asked for: "7.30" saved as 07:00,
//! "every 15 minutes on weekdays from 07:00 to 19:00" as 07:00 every day, "Monday to Saturday, Sunday off" as no change at
//! all, and a plain date in a sentence ("from 6 December 2026") as "every 6th". The build knows a schedule as an hour
//! and one of five repeats, so the rest is read here, from the words, for a new agent and for a chat change alike.
//!
//! Nothing here is about one job: a time is an hour and a minute, a day is one of the seven, and an interval is a
//! number with a unit.

use std::sync::OnceLock;

use regex::Regex;

use super::super::language::Language;

/// Names of the days of the week, Monday first, in the words of a request (lowercase).
const DAY_NAMES: [&[&str]; 7] = [
    &["senin", "monday", "mondays"],
    &["selasa", "tuesday", "tuesdays"],
    &["rabu", "wednesday", "wednesdays"],
    &["kamis", "thursday", "thursdays"],
    &["jumat", "friday", "fridays"],
    &["sabtu", "saturday", "saturdays"],
    &["minggu", "ahad", "sunday", "sundays"],
];

/// Short names, read only next to another day ("Mon-Fri").
const DAY_SHORT: [&[&str]; 7] =
    [&["mon"], &["tue", "tues"], &["wed"], &["thu", "thur", "thurs"], &["fri"], &["sat"], &["sun"]];

const CRON_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const ID_DAYS: [&str; 7] = ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"];
const EN_DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Words between the two ends of a range of days ("Senin sampai Sabtu", "Monday to Friday").
const RANGE_WORDS: &[&str] = &["sampai", "hingga", "to", "through", "thru", "until", "s", "d", "dengan"];
/// Words right after a day that say the agent rests that day ("Minggu libur").
const REST_AFTER: &[&str] = &["libur", "tutup", "off", "closed"];
/// Words right before a day that say the agent rests that day ("except Sunday").
const REST_BEFORE: &[&str] = &["kecuali", "except", "excluding", "selain", "bukan"];
/// Words before a day that make it a date of the calendar, not a day the agent runs ("dari tanggal 6").
const DATE_BEFORE: &[&str] =
    &["dari", "sampai", "hingga", "sejak", "sebelum", "setelah", "from", "since", "until", "before", "after"];

pub(super) const MONTH_NAMES: &[&str] = &[
    "januari",
    "februari",
    "maret",
    "april",
    "mei",
    "juni",
    "juli",
    "agustus",
    "september",
    "oktober",
    "november",
    "desember",
    "january",
    "february",
    "march",
    "may",
    "june",
    "july",
    "august",
    "october",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
    "des",
    "agu",
    "okt",
];

/// The days of the week a request asks to run on, Monday first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::agent_builder) struct Days([bool; 7]);

impl Days {
    pub(super) fn all() -> Self {
        Self([true; 7])
    }

    pub(super) fn weekdays() -> Self {
        Self([true, true, true, true, true, false, false])
    }

    fn none() -> Self {
        Self([false; 7])
    }

    fn count(self) -> usize {
        self.0.iter().filter(|day| **day).count()
    }

    /// The runs of consecutive days, each as first and last index.
    fn runs(self) -> Vec<(usize, usize)> {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (index, on) in self.0.iter().enumerate() {
            if !*on {
                continue;
            }
            match runs.last_mut() {
                Some(last) if last.1 + 1 == index => last.1 = index,
                _ => runs.push((index, index)),
            }
        }
        runs
    }

    /// The cron day-of-week field: `Mon-Sat`, `Mon,Thu`, `*` for every day.
    pub(in crate::agent_builder) fn cron(self) -> String {
        if self.count() == 7 {
            return "*".to_owned();
        }
        self.runs()
            .iter()
            .map(|(first, last)| match last - first {
                0 => CRON_DAYS[*first].to_owned(),
                1 => format!("{},{}", CRON_DAYS[*first], CRON_DAYS[*last]),
                _ => format!("{}-{}", CRON_DAYS[*first], CRON_DAYS[*last]),
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    /// "Senin sampai Sabtu", "Senin dan Kamis", "setiap hari".
    pub(super) fn in_words(self, language: Language) -> String {
        let indonesian = language == Language::Indonesian;
        let names = if indonesian { ID_DAYS } else { EN_DAYS };
        if self.count() == 7 {
            return if indonesian { "setiap hari" } else { "every day" }.to_owned();
        }
        let joiner = if indonesian { " sampai " } else { " to " };
        let parts: Vec<String> = self
            .runs()
            .iter()
            .map(|(first, last)| match last - first {
                0 => names[*first].to_owned(),
                1 => format!("{} {} {}", names[*first], if indonesian { "dan" } else { "and" }, names[*last]),
                _ => format!("{}{joiner}{}", names[*first], names[*last]),
            })
            .collect();
        parts.join(", ")
    }

    /// The days of a cron day-of-week field (`Mon-Fri`, `Mon,Thu`, `*`), `None` for a field this does not read.
    #[cfg(test)]
    pub(super) fn of_cron(field: &str) -> Option<Self> {
        if field == "*" {
            return Some(Self::all());
        }
        let mut days = Self::none();
        for part in field.split(',') {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            let index = |name: &str| CRON_DAYS.iter().position(|day| day.eq_ignore_ascii_case(name));
            let (first, last) = (index(first)?, index(last)?);
            if first > last {
                return None;
            }
            days.0[first..=last].iter_mut().for_each(|day| *day = true);
        }
        Some(days)
    }
}

fn is_clock_word(word: &str) -> bool {
    ["jam", "pukul", "at", "by", "to", "jadi", "menjadi", "ke"].contains(&word)
}

/// The words of `text`, lowercase, split on anything that is not a letter or a digit.
pub(super) fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace("jum'at", "jumat")
        .replace("jum\u{2019}at", "jumat")
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn day_index(word: &str, lone_short: bool) -> Option<usize> {
    let full = DAY_NAMES.iter().position(|names| names.contains(&word));
    full.or_else(|| lone_short.then(|| DAY_SHORT.iter().position(|names| names.contains(&word))).flatten())
}

/// The days `words` ask to run on: a range ("Senin sampai Sabtu"), a list ("Monday and Thursday"), weekdays, or every
/// day but the ones that rest ("Minggu libur"). `None` when they name none.
///
/// @example "Senin sampai Sabtu saja, Minggu libur" is Monday to Saturday
/// @example "every 15 minutes on weekdays" is Monday to Friday
pub(super) fn days_in(words: &[String]) -> Option<Days> {
    let mut on = Days::none();
    let mut off = Days::none();
    let mut index = 0;
    while index < words.len() {
        let word = words[index].as_str();
        let before = index.checked_sub(1).map(|at| words[at].as_str());
        let after = words.get(index + 1).map(String::as_str);
        // "minggu" is a week unless the day is meant: "hari Minggu", "Senin sampai Minggu", "Minggu libur".
        let sunday_ok = |at: usize| {
            words[at] != "minggu"
                || at.checked_sub(1).is_some_and(|b| words[b] == "hari" || is_range_end(words, b))
                || words.get(at + 1).is_some_and(|next| REST_AFTER.contains(&next.as_str()))
                || words.get(at.wrapping_sub(1)).is_some_and(|b| REST_BEFORE.contains(&b.as_str()))
                || words.get(at + 1).and_then(|next| day_index(next, false)).is_some()
        };
        let next_is_day = after.is_some_and(|next| day_index(next, true).is_some());
        let prev_is_day = before.is_some_and(|prev| day_index(prev, true).is_some());
        let Some(first) = day_index(word, next_is_day || prev_is_day).filter(|_| sunday_ok(index)) else {
            // "weekdays", "hari kerja": Monday to Friday; "weekend", "akhir pekan": Saturday and Sunday.
            if ["weekday", "weekdays"].contains(&word)
                || (word == "hari" && after == Some("kerja"))
                || (word == "working" && ["day", "days"].contains(&after.unwrap_or_default()))
            {
                on.0.iter_mut().zip(Days::weekdays().0).for_each(|(day, weekday)| *day |= weekday);
            }
            index += 1;
            continue;
        };
        // A date of the calendar ("dari tanggal 6 Desember", "from Monday 6 December"): not a day to run on.
        if before.is_some_and(|prev| DATE_BEFORE.contains(&prev))
            && after.is_some_and(|next| next.parse::<u8>().is_ok() || MONTH_NAMES.contains(&next))
        {
            index += 1;
            continue;
        }
        let rests = after.is_some_and(|next| REST_AFTER.contains(&next))
            || before.is_some_and(|prev| REST_BEFORE.contains(&prev));
        if rests {
            off.0[first] = true;
            index += 1;
            continue;
        }
        // The other end of a range: "Senin sampai Sabtu", "Mon-Fri".
        let mut at = index + 1;
        while words.get(at).is_some_and(|next| RANGE_WORDS.contains(&next.as_str())) {
            at += 1;
        }
        // "Mon-Fri" loses its hyphen when the words are split: two short names side by side are a range, two full
        // names ("Monday, Wednesday") a list.
        let short = |word: &str| DAY_SHORT.iter().any(|names| names.contains(&word));
        let joined = at > index + 1 || (short(word) && words.get(at).is_some_and(|next| short(next)));
        let last = words.get(at).and_then(|next| day_index(next, true)).filter(|_| joined && sunday_end_ok(words, at));
        match last {
            Some(last) => {
                let mut day = first;
                loop {
                    on.0[day] = true;
                    if day == last {
                        break;
                    }
                    day = (day + 1) % 7;
                }
                index = at + 1;
            }
            None => {
                on.0[first] = true;
                index += 1;
            }
        }
    }
    let any_on = on.count() > 0;
    let any_off = off.count() > 0;
    match (any_on, any_off) {
        (false, false) => None,
        (true, _) => {
            let kept: Vec<bool> = on.0.iter().zip(off.0).map(|(day, rest)| *day && !rest).collect();
            let mut days = Days::none();
            days.0.copy_from_slice(&kept);
            (days.count() > 0).then_some(days)
        }
        (false, true) => {
            let mut days = Days::all();
            days.0.iter_mut().zip(off.0).for_each(|(day, rest)| *day = !rest);
            (days.count() > 0).then_some(days)
        }
    }
}

/// Whether the word at `at` ends a range that began before it ("Senin sampai Minggu").
fn is_range_end(words: &[String], before: usize) -> bool {
    RANGE_WORDS.contains(&words[before].as_str())
}

/// "minggu" ends a range only after a range word ("sampai Minggu"): as the next word it is a week.
fn sunday_end_ok(words: &[String], at: usize) -> bool {
    words[at] != "minggu"
        || at.checked_sub(1).is_some_and(|before| is_range_end(words, before) || words[before] == "hari")
}

/// A number of minutes or hours between runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Interval {
    pub every: u8,
    pub minutes: bool,
}

fn interval_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)\b(?:every|each|setiap|tiap)\s+(?:(\d{1,3})\s*)?(minutes?|mins?|menit|hours?|jam)\b")
            .expect("the interval pattern is valid")
    })
}

/// "every 15 minutes", "setiap 2 jam", "tiap menit". "setiap jam 10" is a time of day, not an interval: hours need a
/// number before the unit.
///
/// @example `interval("Run it every 15 minutes")` is 15 minutes
pub(super) fn interval(text: &str) -> Option<Interval> {
    let found = interval_pattern().captures(text)?;
    let unit = found.get(2)?.as_str().to_lowercase();
    let minutes = unit.starts_with("min") || unit == "menit";
    let every = found.get(1).and_then(|number| number.as_str().parse::<u8>().ok());
    match (every, minutes) {
        (Some(every), true) if (1..=59).contains(&every) => Some(Interval { every, minutes: true }),
        (None, true) => Some(Interval { every: 1, minutes: true }),
        (Some(every), false) if (2..=23).contains(&every) => Some(Interval { every, minutes: false }),
        _ => None,
    }
}

fn window_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(
            r"(?i)(?:(?:from|dari|between|antara)\s+(?:jam\s+|pukul\s+)?|\b)(\d{1,2})(?:[:.](\d{2}))?\s*(?:am|pm)?\s*(?:to|until|till|sampai|hingga|and|dan|-|\u{2013})\s*(?:jam\s+|pukul\s+)?(\d{1,2})(?:[:.](\d{2}))?",
        )
        .expect("the window pattern is valid")
    })
}

/// The hours a request limits an interval to ("from 07:00 to 19:00"): first hour and the last full hour. The run
/// that would start at the end time itself is the first one left out, so a window ending at 19:00 runs until 18:xx.
pub(super) fn window(text: &str) -> Option<(u8, u8)> {
    for found in window_pattern().captures_iter(text) {
        let number = |at: usize| found.get(at).and_then(|part| part.as_str().parse::<u8>().ok());
        let (Some(start), Some(end)) = (number(1), number(3)) else { continue };
        let end_minute = number(4).unwrap_or(0);
        // "15 to 30 minutes": numbers of an interval are not hours.
        let whole = found.get(0).map_or("", |all| all.as_str()).to_lowercase();
        if start > 23 || end > 24 || end <= start || whole.contains("menit") || whole.contains("minute") {
            continue;
        }
        // Without a word that says "from" or a clock mark the pair is only read when it is written as a time.
        let marked = found.get(2).is_some()
            || found.get(4).is_some()
            || whole.contains("from")
            || whole.contains("dari")
            || whole.contains("between")
            || whole.contains("antara");
        if !marked {
            continue;
        }
        let last = if end_minute == 0 { end - 1 } else { end };
        return Some((start, last.max(start)));
    }
    None
}

fn clock_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)(\d{1,2})\s*[:.]\s*(\d{2})(?:\s*(am|pm|pagi|siang|sore|malam))?")
            .expect("the clock pattern is valid")
    })
}

/// The first time of day with minutes the text names ("07:30", "7.30 pagi", "at 9:15 pm"), as hour and minute. A number
/// like "4.250.000" or "16,85" is not a time: a time is marked by a colon, a word before it ("jam", "at", "jadi") or a part
/// of the day after it.
///
/// @example `clock_time("ganti jamnya jadi 7.30 pagi")` is 7:30
pub(super) fn clock_time(text: &str) -> Option<(u8, u8)> {
    for found in clock_pattern().captures_iter(text) {
        let whole = found.get(0)?;
        let characters: Vec<char> = text.chars().collect();
        let start_char = text[..whole.start()].chars().count();
        let end_char = start_char + whole.as_str().chars().count();
        let before = start_char.checked_sub(1).and_then(|at| characters.get(at)).copied();
        let after = characters.get(end_char).copied();
        // Part of a longer number ("4.250.000", "1.234,50", "16,85").
        if before.is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',')
            || after.is_some_and(|c| {
                c.is_ascii_digit()
                    || (matches!(c, '.' | ',') && characters.get(end_char + 1).is_some_and(char::is_ascii_digit))
            })
        {
            continue;
        }
        let (Some(hour), Some(minute)) = (
            found.get(1).and_then(|part| part.as_str().parse::<u8>().ok()),
            found.get(2).and_then(|part| part.as_str().parse::<u8>().ok()),
        ) else {
            continue;
        };
        if hour > 23 || minute > 59 {
            continue;
        }
        let part_of_day = found.get(3).map(|part| part.as_str().to_lowercase());
        let colon = whole.as_str().contains(':');
        let word_before = text[..whole.start()]
            .split(|character: char| !character.is_alphanumeric())
            .rfind(|word| !word.is_empty())
            .is_some_and(|word| is_clock_word(&word.to_lowercase()));
        if !colon && !word_before && part_of_day.is_none() {
            continue;
        }
        let hour = match part_of_day.as_deref() {
            Some("pm" | "sore" | "malam") if hour < 12 => hour + 12,
            Some("siang") if hour < 11 => hour + 12,
            Some("am") if hour == 12 => 0,
            _ => hour,
        };
        return Some((hour, minute));
    }
    None
}

/// The cron and the words of a schedule that runs every few minutes or hours, from the words of `text`: within the hours
/// of its window and on the days it names. `None` when the text names no interval.
///
/// @example "every 15 minutes on weekdays from 07:00 to 19:00" is `0 */15 7-18 * * Mon-Fri`
pub(super) fn interval_schedule(text: &str, language: Language) -> Option<(String, String)> {
    let every = interval(text)?;
    let words = words_of(text);
    let days = days_in(&words).unwrap_or_else(Days::all);
    let window = window(text);
    let hours = match (window, every.minutes) {
        (Some((first, last)), _) if first == last => first.to_string(),
        (Some((first, last)), true) => format!("{first}-{last}"),
        (Some((first, last)), false) => format!("{first}-{last}/{}", every.every),
        (None, true) => "*".to_owned(),
        (None, false) => format!("*/{}", every.every),
    };
    let minutes = if every.minutes { format!("*/{}", every.every) } else { "0".to_owned() };
    let cron = format!("0 {minutes} {hours} * * {}", days.cron());
    let indonesian = language == Language::Indonesian;
    let unit = match (every.minutes, indonesian) {
        (true, true) => "menit",
        (true, false) => "minutes",
        (false, true) => "jam",
        (false, false) => "hours",
    };
    let mut said =
        if indonesian { format!("setiap {} {unit}", every.every) } else { format!("every {} {unit}", every.every) };
    if days.count() < 7 {
        said = format!("{said}, {}", days.in_words(language));
    }
    if let Some((first, last)) = window {
        let last_minute = if every.minutes { (59 / every.every) * every.every } else { 0 };
        said = if indonesian {
            format!("{said}, pukul {first:02}:00 sampai {last:02}:{last_minute:02}")
        } else {
            format!("{said}, from {first:02}:00 to {last:02}:{last_minute:02}")
        };
    }
    Some((cron, said))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days(text: &str) -> Option<String> {
        days_in(&words_of(text)).map(Days::cron)
    }

    #[test]
    fn a_range_a_list_and_a_day_that_rests_are_the_days_of_the_week() {
        assert_eq!(days("Senin sampai Sabtu saja, Minggu libur").as_deref(), Some("Mon-Sat"));
        assert_eq!(days("Monday to Friday").as_deref(), Some("Mon-Fri"));
        assert_eq!(days("only Mon-Fri").as_deref(), Some("Mon-Fri"));
        assert_eq!(days("setiap Senin dan Kamis").as_deref(), Some("Mon,Thu"));
        assert_eq!(days("every Monday, Wednesday and Friday").as_deref(), Some("Mon,Wed,Fri"));
        assert_eq!(days("Minggu libur").as_deref(), Some("Mon-Sat"));
        assert_eq!(days("every day except Sunday").as_deref(), Some("Mon-Sat"));
        assert_eq!(days("on weekdays").as_deref(), Some("Mon-Fri"));
        assert_eq!(days("hari kerja saja").as_deref(), Some("Mon-Fri"));
        assert_eq!(days("setiap Jum'at").as_deref(), Some("Fri"));
    }

    #[test]
    fn a_week_a_date_and_a_shop_that_is_closed_are_not_days_to_run_on() {
        assert_eq!(days("tiap minggu"), None);
        assert_eq!(days("minggu depan"), None);
        assert_eq!(days("rapat mingguan"), None);
        assert_eq!(days("dari Senin 6 Desember"), None);
    }

    #[test]
    fn days_are_written_the_way_cron_and_a_person_read_them() {
        let monday_to_saturday = days_in(&words_of("Senin sampai Sabtu")).unwrap();
        assert_eq!(monday_to_saturday.in_words(Language::Indonesian), "Senin sampai Sabtu");
        assert_eq!(monday_to_saturday.in_words(Language::English), "Monday to Saturday");
        assert_eq!(Days::of_cron("Mon-Fri"), Some(Days::weekdays()));
        assert_eq!(Days::of_cron("Mon,Thu").map(Days::cron).as_deref(), Some("Mon,Thu"));
        assert_eq!(Days::of_cron("*"), Some(Days::all()));
        assert_eq!(Days::of_cron("W#2"), None);
        assert_eq!(Days::all().cron(), "*");
    }

    #[test]
    fn the_minute_of_a_time_is_read_and_a_number_is_not_a_time() {
        assert_eq!(clock_time("ganti jamnya jadi 7.30 pagi"), Some((7, 30)));
        assert_eq!(clock_time("every day at 07:30"), Some((7, 30)));
        assert_eq!(clock_time("jam 8.15 malam"), Some((20, 15)));
        assert_eq!(clock_time("at 9:15 pm"), Some((21, 15)));
        assert_eq!(clock_time("Rp 4.250.000 dan turun 16,85%"), None);
        assert_eq!(clock_time("total 3.50 unit"), None);
    }

    #[test]
    fn an_interval_with_its_window_and_its_days_is_one_cron() {
        let (cron, said) = interval_schedule(
            "Run it every 15 minutes on weekdays from 07:00 to 19:00 Jakarta time",
            Language::English,
        )
        .unwrap();
        assert_eq!(cron, "0 */15 7-18 * * Mon-Fri");
        assert_eq!(said, "every 15 minutes, Monday to Friday, from 07:00 to 18:45");
        let (cron, said) = interval_schedule(
            "jalankan tiap 30 menit, dari jam 7 sampai jam 19, Senin sampai Jumat",
            Language::Indonesian,
        )
        .unwrap();
        assert_eq!(cron, "0 */30 7-18 * * Mon-Fri");
        assert_eq!(said, "setiap 30 menit, Senin sampai Jumat, pukul 07:00 sampai 18:30");
        assert_eq!(interval_schedule("every 2 hours", Language::English).unwrap().0, "0 0 */2 * * *");
        assert_eq!(interval_schedule("setiap 5 menit", Language::Indonesian).unwrap().0, "0 */5 * * * *");
        // "setiap jam 10" is the time of day.
        assert_eq!(interval_schedule("Setiap jam 10 pagi scrape 10 bisnis", Language::Indonesian), None);
        assert_eq!(interval_schedule("every month", Language::English), None);
    }
}
