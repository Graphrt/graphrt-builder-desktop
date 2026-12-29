//! Settings > Privacy and data > Crash reports, the next-launch notice and
//! frontend error reporting. Everything stays on this computer; sharing is
//! a GitHub issue the user opens and submits themselves.
// Parts of this file only exist in the desktop app; Graphrt Studio builds the rest.
#![cfg_attr(not(feature = "desktop"), allow(unused_imports, dead_code))]

use std::path::PathBuf;
use std::sync::Arc;

use crate::host::State;
use serde::Serialize;

use crate::crash_reports::problem_report::{
    self, ProblemReportContext, ProblemReportDetails, ReportChannel, ReportFields, ReportLanguage,
};
use crate::crash_reports::sharing;
use crate::crash_reports::store::{CrashReportExportSummary, CrashReportSummary};
use crate::crash_reports::{CrashReportStore, FrontendErrorInput};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

type CrashReports<'a> = State<'a, Arc<CrashReportStore>>;

/// The "graphrt closed unexpectedly" notice (`src/api/crashReportTypes.ts`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashNotice {
    pub report: CrashReportSummary,
    /// The user opted in, so the notice offers "Open a GitHub issue".
    pub offers_sharing: bool,
}

/// Every saved report, newest first.
#[crate::host::command(desktop_only)]
pub fn list_crash_reports(crash_reports: CrashReports<'_>) -> AppResult<Vec<CrashReportSummary>> {
    crash_reports.list()
}

/// One report as pretty JSON, exactly what would be shared.
#[crate::host::command(desktop_only)]
pub fn get_crash_report(crash_reports: CrashReports<'_>, report_id: String) -> AppResult<String> {
    crash_reports.read_json(&report_id)
}

/// Deletes every saved report; returns how many.
#[crate::host::command(desktop_only)]
pub fn delete_all_crash_reports(crash_reports: CrashReports<'_>) -> AppResult<usize> {
    crash_reports.delete_all()
}

/// Writes every report into one JSON file (the path comes from the save dialog).
#[crate::host::command(desktop_only)]
pub fn export_crash_reports(crash_reports: CrashReports<'_>, path: String) -> AppResult<CrashReportExportSummary> {
    crash_reports.export_all(&PathBuf::from(path))
}

/// Saves a report for an error the window caught (error boundary, `window.onerror`,
/// `unhandledrejection`). Scrubbed before it is written.
#[crate::host::command(desktop_only)]
pub fn report_frontend_error(crash_reports: CrashReports<'_>, error: FrontendErrorInput) -> AppResult<()> {
    crash_reports.record_frontend_error(error)?;
    Ok(())
}

/// The newest panic from an earlier launch the user has not dismissed, if any.
#[crate::host::command(desktop_only)]
pub fn get_crash_notice(crash_reports: CrashReports<'_>, state: State<'_, AppState>) -> AppResult<Option<CrashNotice>> {
    let dismissed_through = sharing::load_dismissed_through(&state.db)?;
    let Some(report) = crash_reports.latest_unseen_panic(dismissed_through.as_deref())? else {
        return Ok(None);
    };
    Ok(Some(CrashNotice { report, offers_sharing: sharing::load_offers_sharing(&state.db)? }))
}

/// Hides the notice for this report and every older one.
#[crate::host::command(desktop_only)]
pub fn dismiss_crash_notice(state: State<'_, AppState>, report_id: String) -> AppResult<()> {
    sharing::save_dismissed_through(&state.db, &report_id)
}

/// Whether the user opted in to "offer to share crash reports".
#[crate::host::command(desktop_only)]
pub fn get_crash_report_sharing(state: State<'_, AppState>) -> AppResult<bool> {
    sharing::load_offers_sharing(&state.db)
}

#[crate::host::command(desktop_only)]
pub fn set_crash_report_sharing(state: State<'_, AppState>, offers_sharing: bool) -> AppResult<bool> {
    sharing::save_offers_sharing(&state.db, offers_sharing)?;
    Ok(offers_sharing)
}

/// Opens a prefilled GitHub "new issue" page for the report. Only when the user
/// opted in; nothing is submitted.
#[crate::host::command(desktop_only)]
pub fn open_crash_report_issue(
    crash_reports: CrashReports<'_>,
    state: State<'_, AppState>,
    report_id: String,
) -> AppResult<()> {
    if !sharing::load_offers_sharing(&state.db)? {
        return Err(AppError::InvalidInput("turn on \"offer to share crash reports\" in Settings first".into()));
    }
    let report = crash_reports.load(&report_id)?;
    sharing::open_issue_in_browser(&sharing::build_issue_url(&report))
}

/// "Report a problem": opens the report form, an email to support or a GitHub issue with
/// this app's version and system and the screen the window names. Nothing is sent.
#[crate::host::command(desktop_only)]
pub fn open_problem_report(
    context: ProblemReportContext,
    channel: ReportChannel,
    language: ReportLanguage,
) -> AppResult<()> {
    problem_report::open_problem_report(&context, channel, language)
}

/// What "Copy details" of "Report a problem" copies: the checked fields and the form's link.
#[crate::host::command(desktop_only)]
pub fn get_problem_report_details(context: ProblemReportContext) -> AppResult<ProblemReportDetails> {
    Ok(ReportFields::for_this_app(&context)?.details())
}
