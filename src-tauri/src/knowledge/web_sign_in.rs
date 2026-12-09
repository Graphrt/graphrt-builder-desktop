//! Signing in to Google Drive or SharePoint / OneDrive from a browser page (Graphrt Studio).
//!
//! The desktop app opens the system browser and listens on the computer's loopback address
//! ([`super::connector_oauth::sign_in`]). A web server has no such address, so the flow is split:
//!
//! 1. [`begin`] makes the sign-in address (PKCE, `state`) with this server's own redirect address
//!    ([`super::web_host::set_oauth_redirect_uri`], one per team) and remembers the attempt;
//! 2. the person signs in in a window of their browser, which returns to the server's
//!    callback route, which calls [`complete`] with the `code` (or the service's refusal);
//! 3. the page, which waits with [`wait`], gets the sign-in id to pass with the new source.
//!
//! Tokens never reach the page: [`wait`] returns the same [`SignInResult`] as the desktop flow.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::Notify;

use super::connector_oauth::{authorization_url, finish_sign_in, resolve_client, ClientChoice, SignInResult};
use super::connectors::OAuthProvider;
use crate::error::{AppError, AppResult};
use crate::mcp::oauth::pkce::{random_state, Verifier};

/// How long a sign-in attempt stays open.
const ATTEMPT_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Attempts kept at once (the oldest go first).
const MAX_ATTEMPTS: usize = 64;
/// One [`wait`] returns after this long without an answer; the page asks again.
pub const WAIT_SLICE: Duration = Duration::from_secs(25);

/// What the page opens in the sign-in window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSignInStart {
    pub authorization_url: String,
    /// Names the attempt for [`wait`].
    pub state: String,
}

/// Where an attempt is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum WebSignInProgress {
    /// The person has not finished yet.
    Waiting,
    Done {
        sign_in_id: String,
        account_label: Option<String>,
    },
    Failed {
        message: String,
    },
}

enum Stage {
    Waiting,
    Exchanging,
    Done(SignInResult),
    Failed(String),
}

struct Attempt {
    /// Who started it: only that person's page may wait for it.
    owner: String,
    provider: OAuthProvider,
    client_id: String,
    client_secret: Option<String>,
    /// The PKCE verifier; taken when the code is exchanged (an attempt is used once).
    verifier: Option<Verifier>,
    redirect_uri: String,
    started: Instant,
    stage: Stage,
    changed: Arc<Notify>,
}

fn attempts() -> MutexGuard<'static, HashMap<String, Attempt>> {
    static ATTEMPTS: OnceLock<Mutex<HashMap<String, Attempt>>> = OnceLock::new();
    let table = ATTEMPTS.get_or_init(|| Mutex::new(HashMap::new()));
    // A panic while holding the lock leaves a table of plain data: keep serving.
    table.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn drop_old(table: &mut HashMap<String, Attempt>) {
    table.retain(|_, attempt| attempt.started.elapsed() < ATTEMPT_LIFETIME);
    while table.len() >= MAX_ATTEMPTS {
        let Some(oldest) = table.iter().min_by_key(|(_, attempt)| attempt.started).map(|(state, _)| state.clone())
        else {
            break;
        };
        table.remove(&oldest);
    }
}

/// Starts a sign-in for the person `owner`.
///
/// # Errors
/// `InvalidInput` when this host has no redirect address or no sign-in app for `provider` and the
/// person gave none; `Internal` when randomness is unavailable.
pub fn begin(owner: &str, provider: OAuthProvider, choice: ClientChoice) -> AppResult<WebSignInStart> {
    let redirect_uri = super::web_host::oauth_redirect_uri()
        .ok_or_else(|| AppError::InvalidInput("signing in from the browser is not set up on this server".into()))?
        .to_owned();
    let (client_id, client_secret) = resolve_client(provider, choice)?;
    let verifier = Verifier::generate().map_err(|error| AppError::Internal(error.to_string()))?;
    let state = random_state().map_err(|error| AppError::Internal(error.to_string()))?;
    let authorization_url = authorization_url(provider, &client_id, &redirect_uri, &verifier, &state)?;
    let mut table = attempts();
    drop_old(&mut table);
    table.insert(
        state.clone(),
        Attempt {
            owner: owner.to_owned(),
            provider,
            client_id,
            client_secret,
            verifier: Some(verifier),
            redirect_uri,
            started: Instant::now(),
            stage: Stage::Waiting,
            changed: Arc::new(Notify::new()),
        },
    );
    Ok(WebSignInStart { authorization_url, state })
}

fn progress_of(stage: &Stage) -> WebSignInProgress {
    match stage {
        Stage::Waiting | Stage::Exchanging => WebSignInProgress::Waiting,
        Stage::Done(done) => {
            WebSignInProgress::Done { sign_in_id: done.sign_in_id.clone(), account_label: done.account_label.clone() }
        }
        Stage::Failed(message) => WebSignInProgress::Failed { message: message.clone() },
    }
}

fn set_stage(state: &str, stage: Stage) {
    let mut table = attempts();
    if let Some(attempt) = table.get_mut(state) {
        attempt.stage = stage;
        attempt.changed.notify_waiters();
    }
}

/// The service sent the browser back: `code` on success, `refusal` (its `error` text) otherwise.
/// Exchanges the code and records the result for [`wait`]. A state that is unknown, already used
/// or too old is refused with `InvalidInput`.
///
/// # Errors
/// `InvalidInput` for an unknown, used or expired `state`; the exchange's own error is kept on the attempt.
pub async fn complete(state: &str, code: Option<&str>, refusal: Option<&str>) -> AppResult<()> {
    let taken = {
        let mut table = attempts();
        match table.get_mut(state) {
            Some(attempt)
                if attempt.started.elapsed() < ATTEMPT_LIFETIME && matches!(attempt.stage, Stage::Waiting) =>
            {
                attempt.stage = Stage::Exchanging;
                attempt.verifier.take().map(|verifier| {
                    (
                        attempt.provider,
                        attempt.client_id.clone(),
                        attempt.client_secret.clone(),
                        verifier,
                        attempt.redirect_uri.clone(),
                    )
                })
            }
            _ => None,
        }
    };
    let Some((provider, client_id, client_secret, verifier, redirect_uri)) = taken else {
        return Err(AppError::InvalidInput("this sign-in link is no longer valid; start again".into()));
    };
    let code = code.map(str::trim).filter(|code| !code.is_empty());
    let result = match (code, refusal) {
        (Some(code), _) => finish_sign_in(provider, client_id, client_secret, code, &redirect_uri, &verifier).await,
        (None, Some(_)) => Err(AppError::InvalidInput("the sign-in was cancelled or refused".into())),
        (None, None) => Err(AppError::InvalidInput("the service sent no sign-in code".into())),
    };
    match result {
        Ok(done) => {
            set_stage(state, Stage::Done(done));
            Ok(())
        }
        Err(error) => {
            set_stage(state, Stage::Failed(plain_message(&error)));
            Err(error)
        }
    }
}

fn plain_message(error: &AppError) -> String {
    match error {
        AppError::InvalidInput(message) => message.clone(),
        _ => "the sign-in could not be finished; try again".to_owned(),
    }
}

/// Waits up to `slice` for the attempt to finish. Done and failed attempts are given once and
/// forgotten; a waiting one is answered `Waiting` so the page asks again.
///
/// # Errors
/// `InvalidInput` for an unknown or expired attempt, or one that belongs to another person.
pub async fn wait(owner: &str, state: &str, slice: Duration) -> AppResult<WebSignInProgress> {
    let deadline = Instant::now() + slice;
    loop {
        let notified = {
            let mut table = attempts();
            let attempt = table
                .get_mut(state)
                .filter(|attempt| attempt.owner == owner && attempt.started.elapsed() < ATTEMPT_LIFETIME)
                .ok_or_else(|| AppError::InvalidInput("the sign-in expired; sign in again".into()))?;
            let progress = progress_of(&attempt.stage);
            if progress != WebSignInProgress::Waiting {
                table.remove(state);
                return Ok(progress);
            }
            let changed = Arc::clone(&attempt.changed);
            drop(table);
            changed
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || tokio::time::timeout(left, notified.notified()).await.is_err() {
            return Ok(WebSignInProgress::Waiting);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own_client() -> ClientChoice {
        ClientChoice { client_id: Some("app-1".into()), client_secret: Some("shh".into()) }
    }

    #[tokio::test]
    async fn an_attempt_waits_then_refuses_a_wrong_person_and_an_unknown_state() {
        super::super::web_host::set_oauth_redirect_uri("https://team.studio.example/knowledge/oauth/callback".into());
        let start = begin("acc_1", OAuthProvider::Google, own_client()).unwrap();
        assert!(start.authorization_url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(start
            .authorization_url
            .contains("redirect_uri=https%3A%2F%2Fteam.studio.example%2Fknowledge%2Foauth%2Fcallback"));
        assert!(start.authorization_url.contains(&format!("state={}", start.state)));
        assert!(!start.authorization_url.contains("shh"), "the client secret never goes in the address");
        // Nothing yet: the page is told to ask again, and only its own person may ask.
        let waiting = wait("acc_1", &start.state, Duration::from_millis(30)).await.unwrap();
        assert_eq!(waiting, WebSignInProgress::Waiting);
        assert!(wait("acc_2", &start.state, Duration::from_millis(10)).await.is_err());
        assert!(wait("acc_1", "nope", Duration::from_millis(10)).await.is_err());
        assert!(complete("nope", Some("c"), None).await.is_err());
    }

    #[tokio::test]
    async fn a_refusal_ends_the_attempt_once() {
        super::super::web_host::set_oauth_redirect_uri("https://team.studio.example/knowledge/oauth/callback".into());
        let start = begin("acc_1", OAuthProvider::Microsoft, own_client()).unwrap();
        let waiter = {
            let state = start.state.clone();
            tokio::spawn(async move { wait("acc_1", &state, Duration::from_secs(5)).await })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(complete(&start.state, None, Some("access_denied")).await.is_err());
        let progress = waiter.await.unwrap().unwrap();
        assert!(matches!(progress, WebSignInProgress::Failed { .. }), "{progress:?}");
        // The state works once: a second callback with it is refused.
        assert!(complete(&start.state, Some("c"), None).await.is_err());
        assert!(wait("acc_1", &start.state, Duration::from_millis(10)).await.is_err());
    }

    #[test]
    fn without_a_client_and_without_the_host_apps_there_is_nothing_to_sign_in_with() {
        super::super::web_host::set_oauth_redirect_uri("https://team.studio.example/knowledge/oauth/callback".into());
        let nothing = ClientChoice::default();
        // The desktop build of the tests has no built in client unless the environment sets one.
        if OAuthProvider::Microsoft.built_in_client().is_none() {
            assert!(begin("acc_1", OAuthProvider::Microsoft, nothing).is_err());
        }
    }
}
