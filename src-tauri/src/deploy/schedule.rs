//! Schedules of an agent that runs online on AWS Lambda (Graphrt Studio's "Publish as API").
//!
//! The person's schedule is the same one the Schedule screen of the desktop app takes: a cron
//! expression with seconds first (`0 0 9 * * Mon-Fri`) and an IANA time zone
//! ([`crate::scheduler`]). Online, Amazon EventBridge Scheduler fires it, so the agent runs with no
//! editor open and nothing runs between two fires. `graphrt deploy --target lambda --direct
//! --schedule` makes the schedules; this module turns the person's choices into those flags.
//!
//! EventBridge reads six fields (`minute hour day-of-month month day-of-week year`), with one of
//! the two day fields as `?`, and fires at most once a minute. Day names and numbers mean the
//! same in both (1 is Sunday), so only the seconds go, the year is added and `?` is placed.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::{AppError, AppResult};
use crate::scheduler::cron_schedule::ZonedSchedule;

/// The most schedules one online agent may have (graphrt's own limit).
pub const MAX_ONLINE_SCHEDULES: usize = 20;
/// Name of the time zone a schedule has when the person did not pick one.
pub const DEFAULT_TIMEZONE: &str = "Asia/Jakarta";

/// One schedule of an online agent. Keep `src/api/deployTypes.ts` in sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineSchedule {
    /// A short name: letters, digits, `-` and `_`.
    pub name: String,
    /// A cron expression with seconds first, as the Schedule screen takes it.
    pub cron: String,
    /// IANA time zone the expression is read in.
    #[serde(default = "default_timezone")]
    pub timezone: String,
    /// The agent's inputs for every run of this schedule.
    #[serde(default)]
    pub inputs: Map<String, Value>,
}

fn default_timezone() -> String {
    DEFAULT_TIMEZONE.to_owned()
}

/// The EventBridge expression of a cron expression with seconds first.
///
/// # Errors
/// `InvalidInput` with a plain sentence when the expression is not valid, fires at a second other
/// than 0 (EventBridge goes by the minute) or names both days of the month and days of the week.
pub fn eventbridge_expression(cron: &str) -> AppResult<String> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    let [seconds, minute, hour, day_of_month, month, day_of_week, rest @ ..] = fields.as_slice() else {
        return Err(AppError::InvalidInput(
            "A schedule needs six parts: second, minute, hour, day of month, month and day of week, like \"0 0 9 * * Mon-Fri\"".into(),
        ));
    };
    let year = match rest {
        [] => "*",
        [year] => year,
        _ => return Err(AppError::InvalidInput("A schedule has at most seven parts, the last one the year".into())),
    };
    if *seconds != "0" {
        return Err(AppError::InvalidInput(
            "An online schedule runs at the start of a minute: use 0 for the seconds. To run more often, repeat \
             the minutes, like \"0 */15 * * * *\""
                .into(),
        ));
    }
    let (day_of_month, day_of_week) = match (*day_of_month, *day_of_week) {
        ("*", "*") | ("*", "?") | ("?", "*") => ("*", "?"),
        ("?", week) => ("?", week),
        (day, "*" | "?") => (day, "?"),
        ("*", week) => ("?", week),
        _ => {
            return Err(AppError::InvalidInput(
                "Choose days of the month or days of the week for a schedule, not both".into(),
            ))
        }
    };
    Ok(format!(
        "cron({minute} {hour} {day_of_month} {} {} {year})",
        month.to_ascii_uppercase(),
        day_of_week.to_ascii_uppercase()
    ))
}

impl OnlineSchedule {
    /// Checks the schedule: its name, its expression and its time zone, the way the local scheduler would.
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence.
    pub fn checked(&self) -> AppResult<Self> {
        let name = self.name.trim();
        let plain = !name.is_empty()
            && name.len() <= 40
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !plain {
            return Err(AppError::InvalidInput(format!(
                "A schedule's name is 1 to 40 letters, digits, - or _ (not \"{name}\")"
            )));
        }
        let cron = self.cron.split_whitespace().collect::<Vec<_>>().join(" ");
        ZonedSchedule::parse(&cron, &self.timezone)?;
        eventbridge_expression(&cron)?;
        Ok(Self { name: name.to_owned(), cron, timezone: self.timezone.trim().to_owned(), inputs: self.inputs.clone() })
    }

    /// The JSON of one `--schedule`.
    ///
    /// # Errors
    /// `InvalidInput` when the expression cannot be sent to EventBridge.
    fn argument(&self) -> AppResult<String> {
        Ok(json!({
            "name": self.name,
            "expression": eventbridge_expression(&self.cron)?,
            "timezone": self.timezone,
            "inputs": self.inputs,
        })
        .to_string())
    }
}

/// Checks the schedules of one agent: each valid, names apart, not too many.
///
/// # Errors
/// `InvalidInput` with a plain sentence.
pub fn checked_schedules(schedules: &[OnlineSchedule]) -> AppResult<Vec<OnlineSchedule>> {
    if schedules.len() > MAX_ONLINE_SCHEDULES {
        return Err(AppError::InvalidInput(format!("An agent can have at most {MAX_ONLINE_SCHEDULES} schedules")));
    }
    let checked: Vec<OnlineSchedule> = schedules.iter().map(OnlineSchedule::checked).collect::<AppResult<_>>()?;
    for (index, schedule) in checked.iter().enumerate() {
        if checked[..index].iter().any(|earlier| earlier.name == schedule.name) {
            return Err(AppError::InvalidInput(format!("Two schedules are named \"{}\"", schedule.name)));
        }
    }
    Ok(checked)
}

/// The `graphrt deploy` flags that leave the function with exactly these schedules: one
/// `--schedule` each, or `--no-schedules` when there are none.
///
/// # Errors
/// `InvalidInput` when a schedule is not valid.
pub fn deploy_arguments(schedules: &[OnlineSchedule]) -> AppResult<Vec<String>> {
    if schedules.is_empty() {
        return Ok(vec!["--no-schedules".to_owned()]);
    }
    let mut arguments = Vec::with_capacity(schedules.len() * 2);
    for schedule in schedules {
        arguments.extend(["--schedule".to_owned(), schedule.argument()?]);
    }
    Ok(arguments)
}

/// Whether `graphrt deploy --help` lists `--schedule` (graphrt 0.12.2 and later).
pub fn help_lists_schedules(deploy_help: &str) -> bool {
    deploy_help.contains("--no-schedules")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(name: &str, cron: &str) -> OnlineSchedule {
        OnlineSchedule { name: name.into(), cron: cron.into(), timezone: "Asia/Jakarta".into(), inputs: Map::new() }
    }

    #[test]
    fn a_local_expression_becomes_an_eventbridge_one() {
        assert_eq!(eventbridge_expression("0 0 9 * * Mon-Fri").unwrap(), "cron(0 9 ? * MON-FRI *)");
        assert_eq!(eventbridge_expression("0 30 8 * * *").unwrap(), "cron(30 8 * * ? *)");
        assert_eq!(eventbridge_expression("0 0 7 1 * *").unwrap(), "cron(0 7 1 * ? *)");
        assert_eq!(eventbridge_expression("0 */15 * * * *").unwrap(), "cron(*/15 * * * ? *)");
        assert_eq!(eventbridge_expression("0 0 9 * Jan-Mar Mon,Wed 2027").unwrap(), "cron(0 9 ? JAN-MAR MON,WED 2027)");
    }

    #[test]
    fn what_eventbridge_cannot_do_is_said_in_plain_words() {
        let seconds = eventbridge_expression("30 0 9 * * *").unwrap_err().to_string();
        assert!(seconds.contains("seconds"), "{seconds}");
        assert!(eventbridge_expression("0 0 9 1 * Mon").is_err(), "both day fields");
        assert!(eventbridge_expression("0 9 * * *").is_err(), "five parts");
        assert!(eventbridge_expression("0 0 9 * * * 2027 x").is_err());
    }

    #[test]
    fn the_flags_leave_the_function_with_exactly_these_schedules() {
        assert_eq!(deploy_arguments(&[]).unwrap(), vec!["--no-schedules"]);
        let mut morning = schedule("morning", "0 0 9 * * Mon-Fri");
        morning.inputs.insert("city".into(), json!("Jakarta"));
        let arguments = deploy_arguments(&[morning]).unwrap();
        assert_eq!(arguments[0], "--schedule");
        let sent: Value = serde_json::from_str(&arguments[1]).unwrap();
        assert_eq!(sent["name"], "morning");
        assert_eq!(sent["expression"], "cron(0 9 ? * MON-FRI *)");
        assert_eq!(sent["timezone"], "Asia/Jakarta");
        assert_eq!(sent["inputs"]["city"], "Jakarta");
    }

    #[test]
    fn schedules_are_checked_like_the_local_ones() {
        assert!(schedule("morning", "0 0 9 * * Mon-Fri").checked().is_ok());
        assert!(schedule("has space", "0 0 9 * * *").checked().is_err());
        assert!(schedule("", "0 0 9 * * *").checked().is_err());
        assert!(schedule("a", "not cron").checked().is_err());
        let mut elsewhere = schedule("a", "0 0 9 * * *");
        elsewhere.timezone = "Mars/Olympus".into();
        assert!(elsewhere.checked().is_err());
        let twice = [schedule("a", "0 0 9 * * *"), schedule("a", "0 0 10 * * *")];
        assert!(checked_schedules(&twice).unwrap_err().to_string().contains("Two schedules"));
        let many: Vec<OnlineSchedule> =
            (0..=MAX_ONLINE_SCHEDULES).map(|n| schedule(&format!("s{n}"), "0 0 9 * * *")).collect();
        assert!(checked_schedules(&many).is_err());
    }

    #[test]
    fn an_older_graphrt_is_told_from_its_help() {
        assert!(help_lists_schedules("--schedule <JSON>\n--no-schedules"));
        assert!(!help_lists_schedules("--channel <KIND>"));
    }
}
