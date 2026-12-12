//! What the guided path covers, and the checks that keep it honest.
//!
//! A plan can write, look things up, ask the person, use a plugin operation and carry a
//! schedule. It cannot repeat over a list or work on files, and it can only act outside
//! the app through an operation it was offered.
//!
//! The plan carries its own evidence: the words of the job that say it sends something,
//! runs on a schedule, repeats for each item of a list or works on files
//! ([`JobWords`]). The model copies them; the app keeps a quote only when the job holds it
//! ([`verify_job_words`]). So the checks need no word list and work in any language, and a
//! small model cannot claim a schedule or a sending step the job never asked for. A small
//! model asked "does this job send something?" answers yes for plain writing jobs, which is
//! why it is asked for the words, never for a yes or a no.
//!
//! One word list is left, for the full path, which has no plan: the schedule words a
//! drafted document cannot carry ([`schedule_in_words`]).

use super::plan::{JobWords, Plan, PlanInput, PlanStep, Repeat, Schedule};
use crate::credentials::{ModelChoice, ModelProvider};
use crate::storage::models::AgentKind;

/// Words that start "for each one of a list" unless a time word follows ("every morning").
const EACH_WORDS: &[&str] = &["each", "every", "setiap", "tiap"];

const TIME_WORDS: &[&str] = &[
    "day",
    "morning",
    "afternoon",
    "evening",
    "night",
    "week",
    "month",
    "hour",
    "weekday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "hari",
    "pagi",
    "siang",
    "sore",
    "malam",
    "minggu",
    "bulan",
    "jam",
    "senin",
    "selasa",
    "rabu",
    "kamis",
    "jumat",
    "sabtu",
];

/// Words for a gathering a job may be about: a frequency next to one is the gathering's.
const MEETING_WORDS: &[&str] = &["rapat", "meeting", "meetings", "standup", "sync", "call", "briefing", "sprint"];

/// Words after "schedule" that make it a kind of thing the job is about ("schedule change", "schedule requests").
const SCHEDULE_NOUN_FOLLOWERS: &[&str] = &[
    "change",
    "changes",
    "conflict",
    "conflicts",
    "request",
    "requests",
    "notice",
    "notices",
    "confirmation",
    "confirmations",
];

/// Words that by themselves say the agent runs on a schedule.
const SCHEDULE_WORDS: &[&str] = &[
    "daily",
    "weekly",
    "hourly",
    "schedule",
    "schedules",
    "scheduled",
    "jadwal",
    "jadwalkan",
    "terjadwal",
    "harian",
    "mingguan",
    "monthly",
    "bulanan",
];

/// Whether a new agent of `kind` (or a change to one) is planned on the guided path when
/// `model` drafts it. A job the plan cannot express ([`is_out_of_reach`]) and a job that
/// gets no usable plan are still drafted in full.
///
/// - Ollama, every kind but a team (whose `agent` steps a plan does not have): a local
///   model reads about 4,000 tokens, less than the full drafting prompt.
/// - OpenAI, task agents: measured on the same jobs with gpt-4o-mini and gpt-4o
///   (`live_eval`), the guided path built as many or more working agents for every kind of
///   job. Chatbots and chains were not measured and stay on the full path.
/// - Other providers stay on the full path until they are measured: Anthropic and Gemini
///   take a schema differently, DeepSeek's API may not take one, local CLI models answer text.
pub(in crate::agent_builder) fn takes_guided_path(model: &ModelChoice, kind: AgentKind) -> bool {
    #[cfg(test)]
    match eval_path::forced() {
        Some(eval_path::Forced::Guided) => return kind != AgentKind::Team,
        Some(eval_path::Forced::Full) => return false,
        None => {}
    }
    match model.provider {
        ModelProvider::Ollama => kind != AgentKind::Team,
        // Measured on task agents only; chatbots and chains stay on the full path until measured.
        ModelProvider::Openai => kind == AgentKind::Task,
        _ => false,
    }
}

/// The measuring harness (`live_eval`) compares both paths on the same model: it forces one.
#[cfg(test)]
pub(in crate::agent_builder) mod eval_path {
    use std::sync::atomic::{AtomicU8, Ordering};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Forced {
        Guided,
        Full,
    }

    static FORCED: AtomicU8 = AtomicU8::new(0);

    pub fn force(path: Option<Forced>) {
        let value = match path {
            None => 0,
            Some(Forced::Guided) => 1,
            Some(Forced::Full) => 2,
        };
        FORCED.store(value, Ordering::SeqCst);
    }

    pub fn forced() -> Option<Forced> {
        match FORCED.load(Ordering::SeqCst) {
            1 => Some(Forced::Guided),
            2 => Some(Forced::Full),
            _ => None,
        }
    }
}

/// `words` with every quote the job does not hold emptied: what the model copied must be
/// the job's own words (case, spacing and the punctuation around it aside).
///
/// @example a "send" quote "send it by email" stays for the job "Write a note and send it by email."
pub(super) fn verify_job_words(words: &mut JobWords, job: &str) {
    let job = comparable(job);
    for quote in [
        &mut words.send,
        &mut words.when,
        &mut words.for_each,
        &mut words.files,
        &mut words.given,
        &mut words.hand_over,
    ] {
        let wanted = comparable(quote);
        let holds_it = wanted.chars().filter(|character| character.is_alphanumeric()).count() >= 3
            && (job.contains(&wanted) || holds_in_order(&job, &wanted));
        if !holds_it {
            quote.clear();
        }
    }
}

/// Why the job needs the full workflow format, from the plan's checked words: repeating
/// for each item of a list, working on files, or sending with no operation offered to send
/// with. `None` when a plan can do the job.
pub(super) fn out_of_reach(words: &JobWords, has_offered_operations: bool) -> Option<&'static str> {
    if !words.for_each.is_empty() {
        Some("the job repeats for each item of a list")
    } else if !words.files.is_empty() {
        Some("the job works on files")
    } else if !words.send.is_empty() && !has_offered_operations {
        Some("the job sends something and no operation can send it")
    } else {
        None
    }
}

/// Words of an input's name or label that say the person gives a file, not text.
const FILE_INPUT_WORDS: &[&str] = &[
    "file",
    "files",
    "filepath",
    "path",
    "folder",
    "xlsx",
    "excel",
    "spreadsheet",
    "pdf",
    "attachment",
    "attachments",
    "upload",
    "berkas",
    "lampiran",
];

/// Why the job needs the full workflow format when a plan input is a file the person gives
/// ("Excel summary file path"): a plan has no `file` input and no step that reads one, and a
/// small model does not always quote the job's file words ([`out_of_reach`]). `None` when
/// every input is text.
///
/// @example an input labelled "Transactions CSV file" gives `Some("the job works on files")`.
pub(super) fn file_input(inputs: &[PlanInput]) -> Option<&'static str> {
    let names_a_file = |text: &str| words(text).iter().any(|word| FILE_INPUT_WORDS.contains(&word.as_str()));
    inputs
        .iter()
        .any(|input| names_a_file(&input.name) || names_a_file(&input.label))
        .then_some("the job works on files")
}

/// A sentence for the model when its own words say the job sends something and no step
/// does; `None` when the plan does what it says.
/// A step only counts when its operation sends (`sends` says which do): a plan whose only
/// plugin step lists emails still sends nothing.
pub(super) fn missing_action(plan: &Plan, sends: impl Fn(&str) -> bool) -> Option<String> {
    let has_plugin_step =
        plan.steps.iter().any(|step| matches!(step, PlanStep::Use { operation, .. } if sends(operation)));
    (!plan.job_words.send.is_empty() && !has_plugin_step).then(|| {
        format!(
            "the job says \"{}\", but no step does it; add a \"use\" step with the operation that does it, after \
             the step that writes what is sent",
            plan.job_words.send
        )
    })
}

/// The plan's schedule, kept only when the job's own words ask for one: a small model adds
/// "daily at 10" to jobs that never said when. Words that say when without a schedule
/// mean every day at the usual hour.
///
/// When those words name how often in a way the plan's schedule disagrees with, the words
/// win: the plan's `repeat` once had no "monthly", and a model wrote "every month" as
/// "every Monday at 00:00".
pub(super) fn checked_schedule(plan: &Plan) -> Option<Schedule> {
    if plan.job_words.when.is_empty() {
        return None;
    }
    let from_words = schedule_in_words(&plan.job_words.when);
    let schedule = match (plan.schedule, from_words) {
        (Some(planned), Some(said)) if planned.repeat != said.repeat && said.repeat != Repeat::Daily => said,
        (Some(planned), _) => planned,
        (None, Some(said)) => said,
        (None, None) => Schedule::daily(),
    };
    // An hour the words name ("jam 10 pagi") wins over the plan's, and is never "every hour".
    match clock_hour(&plan.job_words.when) {
        Some(hour) if schedule.repeat == Repeat::Hourly => Some(Schedule { repeat: Repeat::Daily, hour }),
        Some(hour) => Some(Schedule { hour, ..schedule }),
        None => Some(schedule),
    }
}

/// The input for the text the person gives, added to a plan whose own words say the person
/// gives one ("the notes I paste") but that has no long-text input to receive it.
pub(super) fn input_for_given_text(plan: &Plan) -> Option<PlanInput> {
    if plan.job_words.given.is_empty() || plan.inputs.iter().any(|input| input.long_text) {
        return None;
    }
    // "a short thank-you note" quoted as given when a step writes that very note: it is
    // what the agent makes, not what the person hands it.
    let quoted = comparable(&plan.job_words.given);
    let quoted_words: Vec<&str> = quoted.split(' ').collect();
    let is_what_a_step_writes = plan.steps.iter().any(|step| {
        let PlanStep::Write { instruction, .. } = step else { return false };
        let written = comparable(instruction);
        let written_words: Vec<&str> = written.split(' ').collect();
        let shared = quoted_words.iter().filter(|word| written_words.contains(word)).count();
        shared * 10 >= quoted_words.len() * 7
    });
    if is_what_a_step_writes {
        return None;
    }
    let mut name = "text".to_owned();
    while plan.inputs.iter().any(|input| input.name == name) {
        name.push('_');
    }
    let label = plan.job_words.given.clone();
    Some(PlanInput { name, label, long_text: true, value: String::new() })
}

/// Lowercase words of `text` joined by single spaces, without punctuation.
/// Most words of the job between two words of a quote that leaves them out: llama3.2 quoted
/// "kirim lewat email" from "kirim ringkasannya lewat email".
const MAX_WORDS_LEFT_OUT: usize = 2;

/// Whether every word of `quote` is a whole word of `job`, in the quote's order, with at most
/// [`MAX_WORDS_LEFT_OUT`] other words between two of them (both already [`comparable`]).
fn holds_in_order(job: &str, quote: &str) -> bool {
    let job_words: Vec<&str> = job.split(' ').collect();
    let quote_words: Vec<&str> = quote.split(' ').filter(|word| !word.is_empty()).collect();
    let Some((first, rest)) = quote_words.split_first() else { return false };
    job_words.iter().enumerate().filter(|(_, word)| *word == first).any(|(start, _)| {
        let mut at = start;
        rest.iter().all(|wanted| {
            let window = job_words.iter().enumerate().skip(at + 1).take(MAX_WORDS_LEFT_OUT + 1);
            match window.into_iter().find(|(_, word)| *word == wanted) {
                Some((found, _)) => {
                    at = found;
                    true
                }
                None => false,
            }
        })
    })
}

fn comparable(text: &str) -> String {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The schedule the description's own words give, for a plan that carries none: "every
/// morning" is daily at 08:00, "every month" the 1st of the month at 08:00. `None` when the
/// description names no schedule.
pub(super) fn schedule_in_words(description: &str) -> Option<Schedule> {
    let words = words(description);
    let follows_each = |time_words: &[&str]| {
        words.windows(2).any(|pair| EACH_WORDS.contains(&pair[0].as_str()) && time_words.contains(&pair[1].as_str()))
    };
    // "rapat mingguan", "weekly meeting": how often the meeting the job is about is held, not when the agent runs.
    let describes_a_meeting = |index: usize| {
        let near = |at: Option<usize>| {
            at.and_then(|at| words.get(at)).is_some_and(|word| MEETING_WORDS.contains(&word.as_str()))
        };
        near(index.checked_sub(1)) || near(Some(index + 1))
    };
    // "schedule change" as a kind of email is not a schedule for the agent either.
    let names_a_kind_of_request = |index: usize| {
        words.get(index + 1).is_some_and(|next| SCHEDULE_NOUN_FOLLOWERS.contains(&next.as_str()))
            || index.checked_sub(1).and_then(|before| words.get(before)).is_some_and(|before| before == "perubahan")
    };
    let has = |candidates: &[&str]| {
        words.iter().enumerate().any(|(index, word)| {
            candidates.contains(&word.as_str()) && !describes_a_meeting(index) && !names_a_kind_of_request(index)
        })
    };
    let is_scheduled = has(SCHEDULE_WORDS)
        || follows_each(TIME_WORDS)
        || has_phrase(&words, &[&["tiap", "awal", "bulan"], &["setiap", "awal", "bulan"]]);
    if !is_scheduled {
        return None;
    }
    let clock_hour = clock_hour(description);
    // "setiap jam 10 pagi" is every day at 10, not every hour: a number after "jam" is the hour.
    let says_every_hour = has(&["hourly"]) || (follows_each(&["hour", "jam"]) && clock_hour.is_none());
    let repeat = if says_every_hour {
        Repeat::Hourly
    } else if has(&["monthly", "bulanan"])
        || follows_each(&["month", "bulan"])
        || has_phrase(&words, &[&["tiap", "awal", "bulan"], &["setiap", "awal", "bulan"]])
    {
        Repeat::Monthly
    } else if has(&["weekly", "mingguan"])
        || follows_each(&["week", "minggu", "monday", "senin"])
        || has_phrase(&words, &[&["tiap", "hari", "senin"], &["setiap", "hari", "senin"]])
    {
        // Weekly runs on Monday, so only Monday is a weekly day here.
        Repeat::Weekly
    } else if follows_each(&["weekday"]) {
        Repeat::Weekdays
    } else {
        Repeat::Daily
    };
    let hour = if let Some(hour) = clock_hour {
        hour
    } else if has(&["evening", "afternoon", "sore"]) {
        17
    } else if has(&["night", "malam"]) {
        20
    } else {
        Schedule::daily().hour
    };
    Some(Schedule { repeat, hour })
}

/// Words that may stand between an hour and its part of the day: "9 in the morning", "9 di pagi hari".
const PART_OF_DAY_FILLERS: &[&str] = &["in", "the", "of", "di", "pada", "hari", "o", "clock"];

/// Words before an hour of the day: "jam 10", "pukul 7", "at 10".
const CLOCK_WORDS: &[&str] = &["jam", "pukul", "at"];

/// The hour of the day `text` names, 0 to 23: "jam 10 pagi" → 10, "pukul 7 malam" → 19,
/// "at 10 am" / "10am" → 10, "at 3 pm" → 15, "at 17:30" → 17 (minutes are dropped: a
/// schedule runs on the hour). `None` when it names no hour.
///
/// @example `clock_hour("Setiap jam 10 pagi tolong scrape") == Some(10)`
/// @example `clock_hour("Check prices every hour") == None`
pub(super) fn clock_hour(text: &str) -> Option<u8> {
    let words = words(text);
    for (index, word) in words.iter().enumerate() {
        let next = words.get(index + 1).map(String::as_str);
        // "10am", "3pm"
        for (suffix, is_afternoon) in [("am", false), ("pm", true)] {
            if let Some(number) = word.strip_suffix(suffix).and_then(|digits| digits.parse::<u8>().ok()) {
                if (1..=12).contains(&number) {
                    return Some(twelve_hour(number, is_afternoon));
                }
            }
        }
        let Ok(number) = word.parse::<u8>() else { continue };
        if number > 23 {
            continue;
        }
        let previous = index.checked_sub(1).and_then(|before| words.get(before)).map(String::as_str);
        // "5 products at 3 competitors": the number counts what the next word names, it is not an hour.
        let counts_something = next.is_some_and(|next| next.len() >= 4 && next.ends_with('s'));
        let after_a_clock_word = previous.is_some_and(|previous| CLOCK_WORDS.contains(&previous)) && !counts_something;
        // "17:30" or "07.30" (split into "17", "30"), with or without "jam"/"at" before it.
        let has_minutes = next.is_some_and(|minutes| minutes.len() == 2 && minutes.parse::<u8>().is_ok_and(|m| m < 60))
            && text_has_clock_separator(text, word, next.unwrap_or_default());
        // The part of the day after the number: "10 pagi", "7 malam", "3 pm", "9 in the morning".
        let after_number = &words[(index + 1 + usize::from(has_minutes)).min(words.len())..];
        let part_of_day = after_number.iter().map(String::as_str).find(|word| !PART_OF_DAY_FILLERS.contains(word));
        let shifts_to_afternoon = match part_of_day {
            Some("pm" | "sore" | "malam" | "afternoon" | "evening" | "night") => Some(true),
            Some("siang") => Some(number < 11),
            Some("am" | "pagi" | "morning") => Some(false),
            _ => None,
        };
        if let Some(is_afternoon) = shifts_to_afternoon.filter(|_| number <= 12) {
            return Some(twelve_hour(number, is_afternoon));
        }
        if after_a_clock_word || has_minutes {
            return Some(number);
        }
    }
    None
}

/// 12-hour clock → 0..23: 12 am is 0, 12 pm is 12.
fn twelve_hour(number: u8, is_afternoon: bool) -> u8 {
    match (number % 12, is_afternoon) {
        (hour, false) => hour,
        (hour, true) => hour + 12,
    }
}

/// Whether `hours` and `minutes` are written as one time ("17:30", "07.30") in `text`.
fn text_has_clock_separator(text: &str, hours: &str, minutes: &str) -> bool {
    [':', '.'].iter().any(|separator| text.contains(&format!("{hours}{separator}{minutes}")))
}

/// Words that say the person hands the agent a web address.
const LINK_WORDS: &[&str] = &["link", "links", "url", "urls", "tautan", "website", "webpage"];

/// Whether the description says the person gives the agent a link to read ("the web page
/// at a link I give", "tautan yang saya kirim").
///
/// @example `gives_a_link("Summarize the page at a link I give") == true`
/// @example `gives_a_link("Look up the Wikipedia summary for Jakarta") == false`
pub(super) fn gives_a_link(description: &str) -> bool {
    let words = words(description);
    words.iter().any(|word| LINK_WORDS.contains(&word.as_str())) || has_phrase(&words, &[&["web", "page"]])
}

fn has_phrase(words: &[String], phrases: &[&[&str]]) -> bool {
    phrases.iter().any(|phrase| {
        words.windows(phrase.len()).any(|window| window.iter().map(String::as_str).eq(phrase.iter().copied()))
    })
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn plan_with(steps: Vec<PlanStep>) -> Plan {
        Plan {
            summary: String::new(),
            name: String::new(),
            inputs: Vec::new(),
            steps,
            schedule: None,
            job_words: JobWords::default(),
            job: String::new(),
            language: String::new(),
        }
    }

    fn write_step() -> PlanStep {
        PlanStep::Write { title: "Write".into(), instruction: "Write it.".into() }
    }

    fn job_words(send: &str, when: &str, for_each: &str, files: &str) -> JobWords {
        JobWords {
            send: send.into(),
            when: when.into(),
            for_each: for_each.into(),
            files: files.into(),
            given: String::new(),
            hand_over: String::new(),
        }
    }

    #[test]
    fn a_quote_that_leaves_out_a_word_or_two_of_the_job_still_counts() {
        let job = "Ringkas catatan rapat yang saya tempel lalu kirim ringkasannya lewat email ke alamat yang saya isi";
        let mut words =
            JobWords { send: "kirim lewat email".into(), when: "setiap hari".into(), ..JobWords::default() };
        verify_job_words(&mut words, job);
        assert_eq!(words.send, "kirim lewat email", "\"ringkasannya\" left out");
        assert!(words.when.is_empty(), "never in the job");
        let mut too_far = JobWords { send: "ringkas email".into(), ..JobWords::default() };
        verify_job_words(&mut too_far, job);
        assert!(too_far.send.is_empty(), "six words apart is not one phrase");
        let mut reordered = JobWords { send: "email kirim".into(), ..JobWords::default() };
        verify_job_words(&mut reordered, job);
        assert!(reordered.send.is_empty());
    }

    #[test]
    fn a_text_the_job_says_the_person_gives_gets_an_input() {
        let mut plan = plan_with(vec![write_step()]);
        plan.inputs =
            vec![PlanInput { name: "text".into(), label: "Email".into(), long_text: false, value: String::new() }];
        assert_eq!(input_for_given_text(&plan), None);
        plan.job_words.given = "catatan rapat yang saya tempel".into();
        let input = input_for_given_text(&plan).unwrap();
        assert_eq!(
            (input.name.as_str(), input.label.as_str(), input.long_text),
            ("text_", "catatan rapat yang saya tempel", true)
        );
        plan.inputs.push(input);
        assert_eq!(input_for_given_text(&plan), None, "one is enough");

        // gpt-4o-mini quoted the note it is asked to write as "given".
        let mut writes_it = plan_with(vec![PlanStep::Write {
            title: "Write".into(),
            instruction: "Write a short thank-you note to the customer.".into(),
        }]);
        writes_it.job_words.given = "a short thank-you note to a customer".into();
        assert_eq!(input_for_given_text(&writes_it), None);
    }

    #[test]
    fn only_quotes_the_job_holds_are_kept() {
        let mut words = job_words("Send it by EMAIL!", "every morning", "for each customer", "the PDF");
        verify_job_words(&mut words, "Every morning write a note and send it by email.");
        assert_eq!(words, job_words("Send it by EMAIL!", "every morning", "", ""));
        // Indonesian (or any language) works the same way.
        let mut words = job_words("kirim ringkasannya lewat email", "", "", "");
        verify_job_words(
            &mut words,
            "Ringkas catatan rapat lalu kirim ringkasannya lewat email ke alamat yang saya isi",
        );
        assert_eq!(words.send, "kirim ringkasannya lewat email");
        // Too short to be evidence.
        let mut words = job_words("a", "", "", "");
        verify_job_words(&mut words, "a note");
        assert!(words.send.is_empty());
    }

    #[test]
    fn lists_files_and_sending_without_an_operation_need_the_full_format() {
        assert_eq!(out_of_reach(&job_words("", "", "", ""), false), None);
        assert!(out_of_reach(&job_words("", "", "send each one", ""), true).unwrap().contains("each item"));
        assert!(out_of_reach(&job_words("", "", "", "the file I attach"), true).unwrap().contains("files"));
        assert!(out_of_reach(&job_words("post it to Slack", "", "", ""), false).unwrap().contains("no operation"));
        assert_eq!(out_of_reach(&job_words("post it to Slack", "every day", "", ""), true), None);
    }

    #[test]
    fn an_input_for_a_file_needs_the_full_format() {
        let input = |name: &str, label: &str| PlanInput {
            name: name.into(),
            label: label.into(),
            long_text: false,
            value: String::new(),
        };
        assert_eq!(file_input(&[input("city", "City"), input("notes", "Meeting notes")]), None);
        for file in [
            input("summary_path", "Excel summary"),
            input("data", "Transactions CSV file"),
            input("laporan", "Lokasi berkas laporan"),
        ] {
            assert_eq!(file_input(&[input("city", "City"), file.clone()]), Some("the job works on files"), "{file:?}");
        }
    }

    #[test]
    fn a_plan_whose_words_say_send_but_that_sends_nothing_is_sent_back() {
        let mut only_writes = plan_with(vec![write_step()]);
        assert_eq!(missing_action(&only_writes, |_| true), None);
        only_writes.job_words.send = "send it by email".into();
        assert!(missing_action(&only_writes, |_| true).unwrap().contains("\"send it by email\""));
        let sends = Plan {
            job_words: job_words("send it by email", "", "", ""),
            ..plan_with(vec![
                write_step(),
                PlanStep::Use {
                    title: "Send".into(),
                    instruction: "Send it".into(),
                    operation: "email.send_email".into(),
                    fields: BTreeMap::new(),
                },
            ])
        };
        assert_eq!(missing_action(&sends, |_| true), None);
        // A plugin step that only reads does not send.
        assert!(missing_action(&sends, |_| false).is_some());
    }

    #[test]
    fn a_schedule_stays_only_when_the_job_says_when() {
        let mut plan = plan_with(vec![write_step()]);
        plan.schedule = Some(Schedule { repeat: Repeat::Daily, hour: 10 });
        assert_eq!(checked_schedule(&plan), None, "llama3.2 added a schedule nobody asked for");
        plan.job_words.when = "every morning".into();
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Daily, hour: 10 }));
        plan.schedule = None;
        assert_eq!(checked_schedule(&plan), Some(Schedule::daily()));
    }

    #[test]
    fn the_hour_the_words_name_wins_over_the_plans() {
        let mut plan = plan_with(vec![write_step()]);
        // What gpt-4o-mini planned for "Setiap jam 10 pagi ...": "setiap jam" read as every hour.
        plan.schedule = Some(Schedule { repeat: Repeat::Hourly, hour: 0 });
        plan.job_words.when = "Setiap jam 10 pagi".into();
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Daily, hour: 10 }));
        plan.schedule = Some(Schedule { repeat: Repeat::Weekly, hour: 8 });
        plan.job_words.when = "every Monday at 3 pm".into();
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Weekly, hour: 15 }));
    }

    #[test]
    fn a_link_the_person_gives_is_told_apart_from_a_site_the_job_names() {
        assert!(gives_a_link("Read the web page at a link I give and summarize it in three bullet points"));
        assert!(gives_a_link("Ringkas halaman dari tautan yang saya kirim"));
        assert!(gives_a_link("Summarize the URL I paste"));
        assert!(!gives_a_link("Look up the Wikipedia page summary for Jakarta and write a two sentence summary of it"));
        assert!(!gives_a_link("Write a polite reply to a customer complaint that I paste in"));
    }

    /// Item 375's uc08: the meeting is weekly, the agent is run when the person has a transcript.
    #[test]
    fn how_often_a_meeting_is_held_is_not_when_the_agent_runs() {
        assert_eq!(
            schedule_in_words(
                "Buatkan agent yang mengubah transkrip rapat jadi notulen. Contohnya rapat mingguan tim produk kami"
            ),
            None
        );
        assert_eq!(schedule_in_words("Summarize our weekly meeting notes that I paste"), None);
        // The meeting does not hide a schedule that is asked for.
        assert_eq!(
            schedule_in_words("Setiap Senin kirim ringkasan rapat mingguan"),
            Some(Schedule { repeat: Repeat::Weekly, hour: 8 })
        );
    }

    /// Item 375's uc04 and uc07: "schedule change" was a kind of email, "at 3 competitors" was not 03:00.
    #[test]
    fn a_word_of_the_job_is_not_a_schedule_when_it_names_something_else() {
        assert_eq!(schedule_in_words("sort emails into billing, schedule change and spam"), None);
        assert_eq!(
            schedule_in_words("watch the prices of 5 products at 3 competitors every morning"),
            Some(Schedule::daily())
        );
        assert_eq!(clock_hour("5 products at 3 competitors"), None);
        assert_eq!(clock_hour("every day at 3 pm"), Some(15));
        assert_eq!(clock_hour("jalan jam 3 sore"), Some(15));
    }

    #[test]
    fn schedules_are_read_from_plain_words() {
        let daily = Schedule::daily();
        assert_eq!(schedule_in_words("Every morning tell me the weather"), Some(daily));
        assert_eq!(schedule_in_words("Setiap pagi ringkas berita"), Some(daily));
        assert_eq!(
            schedule_in_words("Send a daily report in the evening"),
            Some(Schedule { repeat: Repeat::Daily, hour: 17 })
        );
        assert_eq!(schedule_in_words("Check prices every hour"), Some(Schedule { repeat: Repeat::Hourly, hour: 8 }));
        assert_eq!(schedule_in_words("Laporan mingguan penjualan"), Some(Schedule { repeat: Repeat::Weekly, hour: 8 }));
        assert_eq!(schedule_in_words("Write a reply to every complaint I paste"), None);
        assert_eq!(
            schedule_in_words("Setiap jam ringkas harga emas"),
            Some(Schedule { repeat: Repeat::Hourly, hour: 8 })
        );
        assert_eq!(schedule_in_words("Translate a text"), None);
    }

    #[test]
    fn a_time_of_day_is_the_hour_of_a_daily_run_not_every_hour() {
        let at_ten = Some(Schedule { repeat: Repeat::Daily, hour: 10 });
        assert_eq!(
            schedule_in_words(
                "Setiap jam 10 pagi tolong scrape 10 bisnis di bandar lampung. Setiap hari harus berbeda beda ya"
            ),
            at_ten
        );
        assert_eq!(schedule_in_words("Every day at 10 am find ten cafes"), at_ten);
        assert_eq!(
            schedule_in_words("Tiap hari pukul 07.30 kirim ringkasan"),
            Some(Schedule { repeat: Repeat::Daily, hour: 7 })
        );
        assert_eq!(
            schedule_in_words("Setiap malam jam 9 malam rangkum"),
            Some(Schedule { repeat: Repeat::Daily, hour: 21 })
        );
        assert_eq!(
            schedule_in_words("Every Monday at 3pm send the report"),
            Some(Schedule { repeat: Repeat::Weekly, hour: 15 })
        );
        assert_eq!(
            schedule_in_words("Every day at 17:30 check prices"),
            Some(Schedule { repeat: Repeat::Daily, hour: 17 })
        );
    }

    #[test]
    fn clock_hours_are_read_from_plain_words() {
        assert_eq!(clock_hour("Setiap jam 10 pagi"), Some(10));
        assert_eq!(clock_hour("jam 2 siang"), Some(14));
        assert_eq!(clock_hour("at 12 am"), Some(0));
        assert_eq!(clock_hour("at 12 pm"), Some(12));
        assert_eq!(clock_hour("10am"), Some(10));
        assert_eq!(clock_hour("move the schedule to 9 in the morning"), Some(9));
        assert_eq!(clock_hour("run it at 7 in the evening"), Some(19));
        assert_eq!(clock_hour("pindahkan ke jam 9 pagi"), Some(9));
        assert_eq!(clock_hour("scrape 10 in the cafes"), None);
        assert_eq!(clock_hour("scrape 10 bisnis"), None);
        assert_eq!(clock_hour("every hour"), None);
        assert_eq!(clock_hour("Setiap jam"), None);
        assert_eq!(clock_hour("find 10 cafes at 25 places"), None);
    }

    #[test]
    fn a_month_is_monthly_never_monday() {
        let monthly = Some(Schedule { repeat: Repeat::Monthly, hour: 8 });
        for description in [
            "Every month I make a CRM report per brand from our spreadsheets and transaction data: tables of \
             numbers plus a written insight. Please automate it.",
            "Make the sales report every month",
            "Send me a monthly summary",
            "Each month, total the invoices",
            "At the start of every month, write the report",
            "On the 1st of every month, write the report",
            "Tiap bulan saya bikin report per brand dari spreadsheet",
            "Setiap bulan rangkum transaksi",
            "Tiap awal bulan saya bikin report penjualan",
            "Setiap awal bulan kirim ringkasan",
            "Buat laporan bulanan penjualan",
        ] {
            assert_eq!(schedule_in_words(description), monthly, "{description}");
        }
        assert_eq!(
            schedule_in_words("Every month, in the evening, send the totals"),
            Some(Schedule { repeat: Repeat::Monthly, hour: 17 })
        );
    }

    #[test]
    fn a_monday_is_still_weekly() {
        let weekly = Some(Schedule { repeat: Repeat::Weekly, hour: 8 });
        for description in [
            "Every Monday send the team a summary",
            "Each week list the open tasks",
            "Tiap Senin kirim ringkasan tim",
            "Setiap hari Senin kirim ringkasan",
            "Tiap minggu rangkum tiket",
        ] {
            assert_eq!(schedule_in_words(description), weekly, "{description}");
        }
        assert_eq!(
            schedule_in_words("Every weekday at the start of the day, list my meetings"),
            Some(Schedule { repeat: Repeat::Weekdays, hour: 8 })
        );
        assert_eq!(schedule_in_words("Every day tell me the weather"), Some(Schedule::daily()));
    }

    #[test]
    fn the_words_of_the_job_correct_a_plan_that_wrote_a_month_as_a_monday() {
        let mut plan = plan_with(vec![write_step()]);
        // What a model wrote for "Every month ..." when the plan had no "monthly".
        plan.schedule = Some(Schedule { repeat: Repeat::Weekly, hour: 0 });
        plan.job_words.when = "Every month".into();
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Monthly, hour: 8 }));
        plan.job_words.when = "Tiap awal bulan".into();
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Monthly, hour: 8 }));
        // A plan that agrees with the words keeps its own hour.
        plan.schedule = Some(Schedule { repeat: Repeat::Monthly, hour: 9 });
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Monthly, hour: 9 }));
        // No schedule in the plan: the words give one.
        plan.schedule = None;
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Monthly, hour: 8 }));
        // A real Monday stays as the plan wrote it.
        plan.schedule = Some(Schedule { repeat: Repeat::Weekly, hour: 9 });
        plan.job_words.when = "every Monday".into();
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Weekly, hour: 9 }));
        // Words that say only "when" leave the plan's own repeat alone.
        plan.schedule = Some(Schedule { repeat: Repeat::Weekdays, hour: 7 });
        plan.job_words.when = "every morning".into();
        assert_eq!(checked_schedule(&plan), Some(Schedule { repeat: Repeat::Weekdays, hour: 7 }));
    }

    #[test]
    fn ollama_plans_every_kind_but_a_team_and_openai_plans_tasks() {
        let local = ModelChoice { provider: ModelProvider::Ollama, name: "llama3.2".into() };
        for kind in [AgentKind::Task, AgentKind::Chatbot, AgentKind::Chain] {
            assert!(takes_guided_path(&local, kind), "{kind:?}");
        }
        assert!(!takes_guided_path(&local, AgentKind::Team));
        let cloud = ModelChoice { provider: ModelProvider::Openai, name: "gpt-4o-mini".into() };
        assert!(takes_guided_path(&cloud, AgentKind::Task));
        for kind in [AgentKind::Chatbot, AgentKind::Chain, AgentKind::Team] {
            assert!(!takes_guided_path(&cloud, kind), "{kind:?}");
        }
    }

    #[test]
    fn providers_not_measured_on_the_guided_path_draft_in_full() {
        for provider in [
            ModelProvider::Anthropic,
            ModelProvider::Gemini,
            ModelProvider::Deepseek,
            ModelProvider::ClaudeCodeCli,
            ModelProvider::CodexCli,
        ] {
            let model = ModelChoice { provider, name: "m".into() };
            assert!(!takes_guided_path(&model, AgentKind::Task), "{provider:?}");
        }
    }
}
