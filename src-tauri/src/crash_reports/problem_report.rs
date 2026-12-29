//! "Report a problem": the app only opens the browser (or the mail program) and never
//! sends anything itself. The report form of the Graphrt console reads the technical
//! data after `#` of its address, the part a browser never sends to a server:
//!
//! `https://console.graphrt.com/report#produk=desktop&versi=0.4.13&sistem=Linux&arsitektur=x86_64&layar=/runs`
//!
//! The field names are the console's own (`readPrefill` of the form). The window only
//! says which screen it is on (a route pattern such as `/agents/:agentId/steps`, never
//! an address with ids) and, after a crash, the crash report's id. Everything else is
//! filled in here, every value is checked for its shape and length, and only links that
//! start with one of the fixed prefixes below can be opened. Agent content, prompts,
//! file names, the computer's user name, folders, keys, emails, team names and error
//! messages therefore cannot reach the link.

use serde::{Deserialize, Serialize};

use super::sharing::{open_in_browser, open_issue_in_browser, percent_encode, NEW_ISSUE_URL};
use crate::error::{AppError, AppResult};

/// The report form. Never changed by user input.
pub const REPORT_FORM_URL: &str = "https://console.graphrt.com/report";
/// The support address of graphrt (also in the README and on the form itself).
pub const SUPPORT_EMAIL: &str = "hello@graphrt.com";

/// The product this app is on the report form.
const PRODUCT: &str = "desktop";
/// How the product is named in the email.
const PRODUCT_NAME: &str = "Graphrt Desktop";
const MAX_SCREEN_CHARS: usize = 120;
/// Longest segment of a route pattern; the app's longest is `connect-whatsapp`.
const MAX_SCREEN_SEGMENT_CHARS: usize = 24;
const MAX_CRASH_ID_CHARS: usize = 64;

/// What the window knows about where the problem happened.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProblemReportContext {
    /// The route pattern of the screen, e.g. `/agents/:agentId/test-result`.
    #[serde(default)]
    pub screen: Option<String>,
    /// The id of a local crash report (`<UTC timestamp>-<8 hex>`), from the notice after a crash.
    #[serde(default)]
    pub crash_report_id: Option<String>,
}

/// How the report is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportChannel {
    /// The report form of the console (needs a Graphrt account).
    Form,
    /// An email to [`SUPPORT_EMAIL`] (for people without a Graphrt account).
    Email,
    /// A new GitHub issue of the public repository (everyone can read it).
    GithubIssue,
}

/// The language of the email's subject and of the names of its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportLanguage {
    Id,
    #[default]
    En,
}

/// One technical field, with the console's name for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportField {
    pub key: &'static str,
    pub value: String,
}

/// What "Copy details" puts on the clipboard: the fields and the form's link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemReportDetails {
    pub fields: Vec<ReportField>,
    pub form_url: String,
    pub support_email: &'static str,
}

/// The checked technical data of one report, in the order of the link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportFields {
    fields: Vec<ReportField>,
}

impl ReportFields {
    /// The fields of this copy of the app plus what the window said.
    ///
    /// @throws AppError::InvalidInput - when the screen or the crash id has the wrong shape
    pub fn for_this_app(context: &ProblemReportContext) -> AppResult<Self> {
        Self::build(env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, context)
    }

    fn build(version: &str, os: &str, arch: &str, context: &ProblemReportContext) -> AppResult<Self> {
        let mut fields = vec![ReportField { key: "produk", value: PRODUCT.to_owned() }];
        push_checked(&mut fields, "versi", version, is_version)?;
        push_checked(&mut fields, "sistem", system_name(os), is_system)?;
        push_checked(&mut fields, "arsitektur", arch, is_arch)?;
        if let Some(screen) = context.screen.as_deref().filter(|screen| !screen.is_empty()) {
            push_checked(&mut fields, "layar", screen, is_screen)?;
        }
        if let Some(crash_id) = context.crash_report_id.as_deref().filter(|id| !id.is_empty()) {
            push_checked(&mut fields, "nomor_crash", crash_id, is_crash_report_id)?;
        }
        Ok(Self { fields })
    }

    fn value(&self, key: &str) -> Option<&str> {
        self.fields.iter().find(|field| field.key == key).map(|field| field.value.as_str())
    }

    /// `https://console.graphrt.com/report#produk=desktop&versi=…`.
    pub fn form_url(&self) -> String {
        let pairs: Vec<String> =
            self.fields.iter().map(|field| format!("{}={}", field.key, percent_encode(&field.value))).collect();
        format!("{REPORT_FORM_URL}#{}", pairs.join("&"))
    }

    /// `mailto:hello@graphrt.com?subject=…&body=…` with the fields as lines, named in `language`.
    pub fn email_url(&self, language: ReportLanguage) -> String {
        let (subject, opening) = match language {
            ReportLanguage::Id => ("Laporan masalah", "Yang terjadi:"),
            ReportLanguage::En => ("Problem report", "What happened:"),
        };
        let lines: Vec<String> = self
            .fields
            .iter()
            .map(|field| {
                let value = if field.key == "produk" { PRODUCT_NAME } else { field.value.as_str() };
                format!("{}: {value}", field_name(field.key, language))
            })
            .collect();
        let body = format!("{opening}\n\n\n{}", lines.join("\n"));
        format!("mailto:{SUPPORT_EMAIL}?subject={}&body={}", percent_encode(subject), percent_encode(&body))
    }

    /// A new GitHub issue with the version, system and screen filled in (no crash content).
    pub fn issue_url(&self) -> String {
        let mut body = String::from(
            "**What happened**\n\n<!-- A sentence or two helps. Everyone can read this issue: please do not paste secrets or personal data. -->\n\n",
        );
        body.push_str(&format!("- graphrt: {}\n", self.value("versi").unwrap_or_default()));
        body.push_str(&format!(
            "- System: {} {}\n",
            self.value("sistem").unwrap_or_default(),
            self.value("arsitektur").unwrap_or_default()
        ));
        if let Some(screen) = self.value("layar") {
            body.push_str(&format!("- Screen: `{screen}`\n"));
        }
        if let Some(crash_id) = self.value("nomor_crash") {
            body.push_str(&format!("- Crash report: `{crash_id}`\n"));
        }
        format!("{NEW_ISSUE_URL}?title={}&body={}", percent_encode("Problem: "), percent_encode(&body))
    }

    pub fn details(&self) -> ProblemReportDetails {
        ProblemReportDetails { fields: self.fields.clone(), form_url: self.form_url(), support_email: SUPPORT_EMAIL }
    }
}

/// Opens the report in the browser or the mail program. Nothing is sent: the person does that.
///
/// @throws AppError::InvalidInput - when the context has the wrong shape
/// @throws AppError::Internal - when the browser cannot be started
pub fn open_problem_report(
    context: &ProblemReportContext,
    channel: ReportChannel,
    language: ReportLanguage,
) -> AppResult<()> {
    let fields = ReportFields::for_this_app(context)?;
    match channel {
        ReportChannel::Form => open_report_link(&fields.form_url()),
        ReportChannel::Email => open_report_link(&fields.email_url(language)),
        ReportChannel::GithubIssue => open_issue_in_browser(&fields.issue_url()),
    }
}

/// Opens a link of the report form or a mail to the support address; nothing else.
///
/// @throws AppError::InvalidInput - when the link starts with neither prefix
/// @throws AppError::Internal - when the browser cannot be started
pub fn open_report_link(url: &str) -> AppResult<()> {
    if !is_report_link(url) {
        return Err(AppError::InvalidInput("only graphrt's report form or support email can be opened".into()));
    }
    open_in_browser(url)
}

fn is_report_link(url: &str) -> bool {
    url.starts_with(&format!("{REPORT_FORM_URL}#")) || url.starts_with(&format!("mailto:{SUPPORT_EMAIL}?"))
}

fn push_checked(
    fields: &mut Vec<ReportField>,
    key: &'static str,
    value: &str,
    is_valid: fn(&str) -> bool,
) -> AppResult<()> {
    if !is_valid(value) {
        return Err(AppError::InvalidInput(format!("the {key} of a problem report has the wrong shape")));
    }
    fields.push(ReportField { key, value: value.to_owned() });
    Ok(())
}

/// The system as the form shows it.
fn system_name(os: &str) -> &str {
    match os {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

fn field_name(key: &str, language: ReportLanguage) -> &'static str {
    let (id, en) = match key {
        "produk" => ("Produk", "Product"),
        "versi" => ("Versi aplikasi", "App version"),
        "sistem" => ("Sistem", "System"),
        "arsitektur" => ("Arsitektur", "Architecture"),
        "layar" => ("Halaman", "Page"),
        "nomor_crash" => ("Nomor crash", "Crash number"),
        _ => ("", ""),
    };
    match language {
        ReportLanguage::Id => id,
        ReportLanguage::En => en,
    }
}

fn length_between(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.chars().count())
}

/// The form's `^[0-9A-Za-z.+_-]{1,40}$`.
fn is_version(value: &str) -> bool {
    length_between(value, 1, 40) && value.chars().all(|c| c.is_ascii_alphanumeric() || ".+_-".contains(c))
}

/// The form's `^[A-Za-z0-9 ._()-]{1,60}$`.
fn is_system(value: &str) -> bool {
    length_between(value, 1, 60) && value.chars().all(|c| c.is_ascii_alphanumeric() || " ._()-".contains(c))
}

/// The form's `^[A-Za-z0-9_-]{1,20}$`.
fn is_arch(value: &str) -> bool {
    length_between(value, 1, 20) && value.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
}

/// A route pattern such as `/agents/:agentId/steps`, within the form's `^\/[A-Za-z0-9/:_.-]{0,119}$`.
/// Stricter than the form: each segment is a lowercase word (`test-result`) or a parameter
/// (`:agentId`) of at most [`MAX_SCREEN_SEGMENT_CHARS`], so a name, a folder or a key does not fit.
fn is_screen(value: &str) -> bool {
    let Some(rest) = value.strip_prefix('/') else { return false };
    length_between(value, 1, MAX_SCREEN_CHARS) && (rest.is_empty() || rest.split('/').all(is_screen_segment))
}

fn is_screen_segment(segment: &str) -> bool {
    if !length_between(segment, 1, MAX_SCREEN_SEGMENT_CHARS) {
        return false;
    }
    match segment.strip_prefix(':') {
        Some(parameter) => !parameter.is_empty() && parameter.chars().all(|c| c.is_ascii_alphabetic()),
        None => {
            segment.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && !segment.starts_with('-')
        }
    }
}

/// A local crash report id: `20260102T030405678Z-0a1b2c3d` (the store's `<timestamp>-<8 hex>`).
fn is_crash_report_id(value: &str) -> bool {
    let Some((timestamp, suffix)) = value.split_once('-') else { return false };
    let timestamp_bytes = timestamp.as_bytes();
    value.len() <= MAX_CRASH_ID_CHARS
        && timestamp_bytes.len() == 19
        && timestamp_bytes[8] == b'T'
        && timestamp_bytes[18] == b'Z'
        && timestamp_bytes[..8].iter().chain(&timestamp_bytes[9..18]).all(u8::is_ascii_digit)
        && suffix.len() == 8
        && suffix.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRASH_ID: &str = "20261226T081500123Z-0a1b2c3d";

    fn fields(screen: Option<&str>, crash_id: Option<&str>) -> AppResult<ReportFields> {
        let context =
            ProblemReportContext { screen: screen.map(str::to_owned), crash_report_id: crash_id.map(str::to_owned) };
        ReportFields::build("0.4.13", "linux", "x86_64", &context)
    }

    fn fragment_pairs(url: &str) -> Vec<(String, String)> {
        let (_, fragment) = url.split_once('#').expect("a fragment");
        url::form_urlencoded::parse(fragment.as_bytes())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect()
    }

    #[test]
    fn the_form_link_carries_the_fields_after_the_hash() {
        let url = fields(Some("/agents/:agentId/test-result"), None).unwrap().form_url();
        assert_eq!(
            url,
            "https://console.graphrt.com/report#produk=desktop&versi=0.4.13&sistem=Linux&arsitektur=x86_64&layar=%2Fagents%2F%3AagentId%2Ftest-result"
        );
        assert!(!url.contains('?'), "nothing goes in the query, which browsers send to the server");
    }

    #[test]
    fn the_form_reads_back_exactly_the_fields() {
        let url = fields(Some("/runs/problems"), Some(CRASH_ID)).unwrap().form_url();
        let pairs = fragment_pairs(&url);
        let expected = [
            ("produk", "desktop"),
            ("versi", "0.4.13"),
            ("sistem", "Linux"),
            ("arsitektur", "x86_64"),
            ("layar", "/runs/problems"),
            ("nomor_crash", CRASH_ID),
        ];
        assert_eq!(pairs, expected.map(|(key, value)| (key.to_owned(), value.to_owned())));
    }

    #[test]
    fn this_build_fills_in_its_own_version_and_system() {
        let report = ReportFields::for_this_app(&ProblemReportContext::default()).unwrap();
        assert_eq!(report.value("versi"), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(report.value("sistem"), Some(system_name(std::env::consts::OS)));
        assert_eq!(report.value("arsitektur"), Some(std::env::consts::ARCH));
        assert_eq!(report.value("layar"), None);
        assert_eq!(report.value("nomor_crash"), None);
    }

    #[test]
    fn a_screen_that_is_not_a_route_pattern_is_refused() {
        let refused = [
            "agents/x",
            "/agents/x?runId=1",
            "/agents/x#frag",
            "/home/jane/Documents/report.xlsx ",
            "/C:\\Users\\jane",
            "/agents/../settings",
            "/agents//steps",
            "/agents/émile",
            "/a b",
            "/sk-abc123&layar=/x",
        ];
        for screen in refused {
            assert!(matches!(fields(Some(screen), None), Err(AppError::InvalidInput(_))), "{screen:?} must be refused");
        }
        let segments_of_20 = |count: usize| format!("/{}", vec!["a".repeat(20); count].join("/"));
        assert!(fields(Some(&segments_of_20(5)), None).is_ok(), "105 characters");
        assert!(matches!(fields(Some(&segments_of_20(6)), None), Err(AppError::InvalidInput(_))), "126 characters");
        assert!(fields(Some(&format!("/{}", "a".repeat(MAX_SCREEN_SEGMENT_CHARS + 1))), None).is_err());
        for screen in
            ["/", "/home", "/agents/:agentId/connect-whatsapp", "/knowledge/:knowledgeBaseId", "/new/building"]
        {
            assert!(fields(Some(screen), None).is_ok(), "{screen:?} is a route pattern");
        }
    }

    #[test]
    fn only_a_crash_report_id_is_taken_as_the_crash_number() {
        for crash_id in [
            "jane@example.com",
            "20261226T081500123Z-0A1B2C3D",
            "20261226T081500123Z-0a1b2c3",
            "20261226T081500123Z-0a1b2c3d-extra",
            "20261226X081500123Z-0a1b2c3d",
            "../20261226T081500123Z-0a1b2c3d",
        ] {
            assert!(
                matches!(fields(None, Some(crash_id)), Err(AppError::InvalidInput(_))),
                "{crash_id:?} must be refused"
            );
        }
        assert!(fields(None, Some(CRASH_ID)).is_ok());
    }

    #[test]
    fn unknown_fields_from_the_window_are_refused() {
        let with_text = serde_json::json!({ "screen": "/home", "prompt": "write to jane@example.com" });
        assert!(serde_json::from_value::<ProblemReportContext>(with_text).is_err());
        let known = serde_json::json!({ "screen": "/home", "crashReportId": CRASH_ID });
        assert!(serde_json::from_value::<ProblemReportContext>(known).is_ok());
    }

    #[test]
    fn the_email_goes_to_the_support_address_with_the_lines_filled_in() {
        let report = fields(Some("/settings"), None).unwrap();
        let url = report.email_url(ReportLanguage::Id);
        assert!(url.starts_with("mailto:hello@graphrt.com?subject=Laporan%20masalah&body="));
        let body: String = url::form_urlencoded::parse(url.split_once('?').unwrap().1.as_bytes())
            .find(|(key, _)| key == "body")
            .map(|(_, value)| value.into_owned())
            .unwrap();
        assert_eq!(
            body,
            "Yang terjadi:\n\n\nProduk: Graphrt Desktop\nVersi aplikasi: 0.4.13\nSistem: Linux\nArsitektur: x86_64\nHalaman: /settings"
        );
        assert!(report.email_url(ReportLanguage::En).contains("subject=Problem%20report"));
    }

    #[test]
    fn the_issue_link_names_the_crash_number_and_not_its_content() {
        let url = fields(Some("/home"), Some(CRASH_ID)).unwrap().issue_url();
        assert!(url.starts_with(&format!("{NEW_ISSUE_URL}?title=")));
        assert!(url.contains("0.4.13") && url.contains("Linux"));
        assert!(url.contains(CRASH_ID));
        assert!(!url.contains("Trace") && !url.contains("panic"));
    }

    #[test]
    fn only_the_form_and_the_support_address_can_be_opened() {
        for url in [
            "https://console.graphrt.com/report",
            "https://console.graphrt.com/report?x=1",
            "https://console.graphrt.com/reports#produk=desktop",
            "https://console.graphrt.com.evil.example/report#x",
            "https://example.com/#https://console.graphrt.com/report#",
            "mailto:someone@example.com?subject=x",
            "mailto:hello@graphrt.com.evil.example?x",
            "file:///etc/passwd",
        ] {
            assert!(matches!(open_report_link(url), Err(AppError::InvalidInput(_))), "{url:?} must be refused");
        }
        assert!(is_report_link("https://console.graphrt.com/report#produk=desktop"));
        assert!(is_report_link("mailto:hello@graphrt.com?subject=x"));
    }

    #[test]
    fn every_link_starts_with_its_fixed_prefix() {
        let report = fields(Some("/home"), Some(CRASH_ID)).unwrap();
        assert!(is_report_link(&report.form_url()));
        assert!(is_report_link(&report.email_url(ReportLanguage::En)));
        assert!(report.issue_url().starts_with(&format!("{NEW_ISSUE_URL}?")));
    }

    /// Names, folders, keys, emails and error text do not fit a route pattern, whatever the
    /// window sends. (The window itself only ever sends patterns: `src/lib/reportProblem.ts`.)
    #[test]
    fn private_words_cannot_reach_the_link() {
        let leaks = [
            "/agents/Invoice for PT Maju/steps",
            "/Users/jane/Library",
            "/sk-proj-abcdef0123456789abcdef",
            "/agents/budi.santoso/steps",
            "/jane@example.com",
            "/connection refused: 10.0.0.1",
            "/Team Rahasia",
            "/C:/Users/budi/Documents/laporan.xlsx?x",
        ];
        for leak in leaks {
            assert!(fields(Some(leak), None).is_err(), "{leak:?} must be refused");
        }
    }
}
