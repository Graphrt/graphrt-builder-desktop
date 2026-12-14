//! A local stand-in for an email account, for the rounds of the harness.
//!
//! Item 378's rerun 9 (uc03, uc04): the rig had no email credential, so the saved agent stopped at its first email step
//! (`No email password: set EMAIL_PASSWORD`) and everything after it was never tried. The harness now starts a small mail
//! server on this computer (`mock_email_server.mjs`: SMTP that keeps what it is given and IMAP over a made-up mailbox, over
//! TLS with a certificate made for the run), gives the `email` plugin a made-up account that only this server accepts, and
//! makes that plugin trust that one certificate. Nothing is sent anywhere and no real account is used. Off by default
//! (`GRAPHRT_MOCK_SERVICES=1`, see `mock_services`). The plugin code is the catalog's, apart from the one import added to a
//! copy the harness links from its own folder.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value as Json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

/// The server, written to the run's folder and started with `node`.
const SERVER_SCRIPT: &str = include_str!("mock_email_server.mjs");

/// The account the stand-in accepts: made up, and accepted by nothing else.
pub(super) const MOCK_USER: &str = "agent@mock.example.test";
/// Its password: the `EMAIL_PASSWORD` the plugin is given.
pub(super) const MOCK_PASSWORD: &str = "mock-email-password-not-real";

/// How long the server has to say which ports it listens on.
const START_TIMEOUT: Duration = Duration::from_secs(20);

/// A message the stand-in's SMTP server accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SentMail {
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    pub body: String,
}

/// The stand-in mail server of this process: its ports and the folder it keeps what it saw in.
pub(super) struct MockEmail {
    pub smtp_port: u16,
    pub imap_port: u16,
    folder: tempfile::TempDir,
    _child: Child,
}

impl MockEmail {
    /// Makes a certificate, starts the server and waits until it says where it listens.
    pub(super) async fn start() -> Result<Self, String> {
        let folder = tempfile::tempdir().map_err(|error| format!("no room for the mail stand-in's folder: {error}"))?;
        make_certificate(folder.path()).await?;
        let script = folder.path().join("mock_email_server.mjs");
        std::fs::write(&script, SERVER_SCRIPT)
            .map_err(|error| format!("could not write the mail stand-in: {error}"))?;
        let mut child = Command::new("node")
            .arg(&script)
            .arg(folder.path())
            .arg(MOCK_USER)
            .arg(MOCK_PASSWORD)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("could not start the mail stand-in (it needs `node`): {error}"))?;
        let stdout = child.stdout.take().ok_or("the mail stand-in has no output")?;
        let mut first = String::new();
        tokio::time::timeout(START_TIMEOUT, BufReader::new(stdout).read_line(&mut first))
            .await
            .map_err(|_| "the mail stand-in did not say where it listens in time".to_owned())?
            .map_err(|error| format!("the mail stand-in's output could not be read: {error}"))?;
        let (smtp_port, imap_port) = ports_of(&first)?;
        Ok(Self { smtp_port, imap_port, folder, _child: child })
    }

    /// What the `email` plugin is told to use: the stand-in's ports, the made-up account, and a state folder of the run
    /// (the plugin keeps its daily send count there, by default below the person's home).
    pub(super) fn settings(&self) -> Vec<(&'static str, String)> {
        let port = |number: u16| number.to_string();
        vec![
            ("EMAIL_SMTP_HOST", "127.0.0.1".to_owned()),
            ("EMAIL_SMTP_PORT", port(self.smtp_port)),
            ("EMAIL_SMTP_SECURE", "true".to_owned()),
            ("EMAIL_SMTP_USER", MOCK_USER.to_owned()),
            ("EMAIL_IMAP_HOST", "127.0.0.1".to_owned()),
            ("EMAIL_IMAP_PORT", port(self.imap_port)),
            ("EMAIL_IMAP_SECURE", "true".to_owned()),
            ("EMAIL_IMAP_USER", MOCK_USER.to_owned()),
            ("EMAIL_FROM", MOCK_USER.to_owned()),
            ("EMAIL_STATE_DIR", self.folder.path().join("state").display().to_string()),
        ]
    }

    /// The messages the server accepted, in order.
    pub(super) fn sent(&self) -> Vec<SentMail> {
        let text = std::fs::read_to_string(self.folder.path().join("sent.jsonl")).unwrap_or_default();
        text.lines().filter_map(sent_mail_of).collect()
    }

    /// The commands the server was given (`SMTP RCPT`, `IMAP UID FETCH`), without their arguments.
    pub(super) fn commands(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.folder.path().join("requests.log")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
}

/// The certificate and key the server uses, made for this run only (`openssl`): the plugin is told to trust it.
async fn make_certificate(folder: &Path) -> Result<(), String> {
    let key: PathBuf = folder.join("key.pem");
    let cert: PathBuf = folder.join("cert.pem");
    let made = Command::new("openssl")
        .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=127.0.0.1"])
        .args(["-addext", "subjectAltName=IP:127.0.0.1", "-keyout"])
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .output()
        .await
        .map_err(|error| format!("could not make a certificate for the mail stand-in (it needs `openssl`): {error}"))?;
    if made.status.success() {
        Ok(())
    } else {
        Err(format!("openssl could not make a certificate: {}", String::from_utf8_lossy(&made.stderr).trim()))
    }
}

/// `{"smtp":1,"imap":2}` (the server's first line) as the two ports.
fn ports_of(line: &str) -> Result<(u16, u16), String> {
    let found: Json = serde_json::from_str(line.trim())
        .map_err(|error| format!("the mail stand-in said `{}`: {error}", line.trim()))?;
    let port = |name: &str| {
        found[name]
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .ok_or_else(|| format!("the mail stand-in gave no {name} port"))
    };
    Ok((port("smtp")?, port("imap")?))
}

/// One line of the server's `sent.jsonl`: the envelope and the message as it arrived.
fn sent_mail_of(line: &str) -> Option<SentMail> {
    let found: Json = serde_json::from_str(line).ok()?;
    let raw = found["raw"].as_str()?;
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    let subject = head
        .lines()
        .find_map(|header| header.strip_prefix("Subject:"))
        .map(|text| text.trim().to_owned())
        .unwrap_or_default();
    Some(SentMail {
        from: found["from"].as_str()?.to_owned(),
        to: found["to"].as_array()?.iter().filter_map(|to| to.as_str().map(str::to_owned)).collect(),
        subject,
        body: body.trim().to_owned(),
    })
}

/// The module that makes the `email` plugin trust the stand-in's certificate. It changes one thing: a TLS connection to this
/// computer is not refused for a certificate nobody signed. Any other host is checked as before.
pub(super) fn trust_module() -> String {
    r#"// Written by the harness of the rounds: the mail servers of this run are on this computer, with a certificate made for it.
import tls from "node:tls";
const realConnect = tls.connect;
tls.connect = (...args) => {
  const options = args.find((argument) => argument && typeof argument === "object");
  if (options && ["127.0.0.1", "localhost"].includes(String(options.host ?? options.servername ?? ""))) {
    options.rejectUnauthorized = false;
  }
  return realConnect(...args);
};
"#
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_says_its_ports_on_one_line() {
        assert_eq!(ports_of("{\"smtp\":2525,\"imap\":1993}\n"), Ok((2525, 1993)));
        assert!(ports_of("{\"smtp\":2525}").is_err());
        assert!(ports_of("not json").is_err());
        assert!(ports_of("{\"smtp\":99999,\"imap\":1}").is_err(), "a port is 16 bits");
    }

    #[test]
    fn a_message_the_server_kept_is_read_back_with_its_subject_and_body() {
        let line = serde_json::json!({
            "from": MOCK_USER,
            "to": ["tim@example.test", "ani@example.test"],
            "raw": "From: a\r\nSubject: Rekap harian\r\nMIME-Version: 1.0\r\n\r\nHalo tim\r\nsalam"
        })
        .to_string();
        let mail = sent_mail_of(&line).unwrap();
        assert_eq!(mail.from, MOCK_USER);
        assert_eq!(mail.to, ["tim@example.test", "ani@example.test"]);
        assert_eq!((mail.subject.as_str(), mail.body.as_str()), ("Rekap harian", "Halo tim\r\nsalam"));
        assert_eq!(sent_mail_of("{}"), None);
    }

    #[test]
    fn the_account_is_made_up_and_the_plugin_is_pointed_at_this_computer_only() {
        assert!(MOCK_PASSWORD.contains("mock") && MOCK_USER.ends_with(".example.test"));
        let trust = trust_module();
        assert!(trust.contains("127.0.0.1") && trust.contains("rejectUnauthorized = false"));
        // Only a connection to this computer is let through: the host is compared, not matched by a pattern.
        assert!(!trust.contains("endsWith") && !trust.contains("RegExp"));
    }
}
