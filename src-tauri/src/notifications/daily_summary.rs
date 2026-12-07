//! "Daily summary at 18:00" (Settings > Notifications): once a day, at or after
//! [`SUMMARY_HOUR`] local time, one notification ([`NotificationKind::DailySummary`]) counting
//! the runs of the last 24 hours by outcome. Covering a full 24 hours (not only since midnight)
//! means a run started after yesterday's summary is never left out.
//!
//! A background loop checks every [`CHECK_INTERVAL`]; the date of the last
//! summary is stored (`app.daily_summary_last_sent`) so a restart does not
//! send it twice. If the app was not running at 18:00, the summary comes when
//! it starts later that evening. Days without runs send nothing. Test runs
//! from the builder are not counted.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Timelike, Utc};

use super::{NotificationCenter, NotificationDraft, NotificationKind, NotificationTarget, Severity};
use crate::desktop::app_settings::AppSettings;
use crate::desktop::ui_language::{DailyStatus, UiStrings};
use crate::error::AppResult;
use crate::storage::models::{Run, RunStatus, RunTrigger};
use crate::storage::Database;

/// Local hour from which the day's summary is due.
pub const SUMMARY_HOUR: u32 = 18;
/// How often the loop checks whether a summary is due.
const CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
const KEY_LAST_SENT_DATE: &str = "app.daily_summary_last_sent";

/// Starts the daily summary loop on the host's runtime.
pub fn spawn(db: Arc<Database>, center: Arc<NotificationCenter>) {
    crate::host::spawn(async move {
        let mut ticker = tokio::time::interval(CHECK_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(error) = send_if_due(&db, &center, chrono::Local::now()) {
                log::warn!("could not send the daily summary: {error}");
            }
        }
    });
}

/// Sends today's summary when it is due and not sent yet (the center applies the person's
/// choice for this kind); returns whether a summary was made.
///
/// # Errors
/// `Database` when settings or runs cannot be read or the date cannot be stored.
pub fn send_if_due<Zone: TimeZone>(db: &Database, center: &NotificationCenter, now: DateTime<Zone>) -> AppResult<bool> {
    let settings = AppSettings::load_or_default(db);
    if now.hour() < SUMMARY_HOUR {
        return Ok(false);
    }
    let today = now.date_naive().to_string();
    if db.get_setting(KEY_LAST_SENT_DATE)?.as_deref() == Some(today.as_str()) {
        return Ok(false);
    }
    let since = (now.with_timezone(&Utc) - chrono::Duration::hours(24)).to_rfc3339();
    let runs: Vec<Run> =
        db.list_runs_started_since(&since, None)?.into_iter().filter(|run| run.trigger != RunTrigger::Test).collect();
    db.set_setting(KEY_LAST_SENT_DATE, &today)?;
    let strings = settings.ui_strings();
    let Some(body) = describe_runs(strings, &runs) else {
        return Ok(false);
    };
    center.publish(
        NotificationDraft::new(NotificationKind::DailySummary, Severity::Info, strings.daily_summary_title(), body)
            .with_target(NotificationTarget::None),
    );
    Ok(true)
}

/// "5 runs in the last 24 hours: 3 succeeded, 1 failed, 1 waiting for you", or
/// `None` when nothing ran.
fn describe_runs(strings: UiStrings, runs: &[Run]) -> Option<String> {
    if runs.is_empty() {
        return None;
    }
    let count = |statuses: &[RunStatus]| runs.iter().filter(|run| statuses.contains(&run.status)).count();
    let parts: Vec<(usize, DailyStatus)> = [
        (count(&[RunStatus::Succeeded]), DailyStatus::Succeeded),
        (count(&[RunStatus::Failed]), DailyStatus::Failed),
        (count(&[RunStatus::Paused]), DailyStatus::Waiting),
        (count(&[RunStatus::Running]), DailyStatus::Running),
        (count(&[RunStatus::Aborted]), DailyStatus::Stopped),
    ]
    .into_iter()
    .filter(|(status_count, _)| *status_count > 0)
    .collect();
    Some(strings.daily_summary_body(runs.len(), &parts))
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;
    use crate::host::{BroadcastEvents, EventHandle};
    use crate::storage::models::{AgentKind, NewAgent};

    fn center(db: &Arc<Database>) -> NotificationCenter {
        NotificationCenter::new(db.clone(), EventHandle::new(Arc::new(BroadcastEvents::new())))
    }

    fn jakarta_time(hour: u32) -> DateTime<FixedOffset> {
        let jakarta = FixedOffset::east_opt(7 * 3600).unwrap();
        let today = Utc::now().with_timezone(&jakarta).date_naive();
        jakarta.from_local_datetime(&today.and_hms_opt(hour, 30, 0).unwrap()).unwrap()
    }

    fn database_with_runs() -> Arc<Database> {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let agent = db
            .create_agent(NewAgent {
                name: "Morning email digest".into(),
                kind: AgentKind::Task,
                description: String::new(),
                flow_yaml: "nodes: []".into(),
            })
            .unwrap();
        let succeeded = db.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        db.finish_run(&succeeded.id, RunStatus::Succeeded, None, None).unwrap();
        let failed = db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        db.finish_run(&failed.id, RunStatus::Failed, None, Some("offline")).unwrap();
        let test_run = db.insert_run(&agent.id, 1, RunTrigger::Test).unwrap();
        db.finish_run(&test_run.id, RunStatus::Failed, None, None).unwrap();
        db
    }

    #[test]
    fn sends_once_a_day_after_six_pm() {
        let db = database_with_runs();
        let center = center(&db);
        assert!(!send_if_due(&db, &center, jakarta_time(17)).unwrap(), "not before 18:00");
        assert!(send_if_due(&db, &center, jakarta_time(18)).unwrap());
        assert!(!send_if_due(&db, &center, jakarta_time(21)).unwrap(), "only once a day");

        let shown = center.list(false, 10).unwrap();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].kind, NotificationKind::DailySummary);
        assert_eq!(shown[0].title, "Your agents today");
        assert_eq!(shown[0].body, "2 runs in the last 24 hours: 1 succeeded, 1 failed", "test runs are left out");
    }

    #[test]
    fn a_day_without_runs_sends_nothing() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let center = center(&db);
        assert!(!send_if_due(&db, &center, jakarta_time(18)).unwrap());
        assert!(center.list(false, 10).unwrap().is_empty());
    }

    #[test]
    fn nothing_ran_means_no_text() {
        assert_eq!(describe_runs(UiStrings::new(crate::desktop::ui_language::UiLanguage::En), &[]), None);
    }
}
