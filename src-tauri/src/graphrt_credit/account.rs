//! Signing in to Graphrt Credit with the person's Graphrt (collab) account.
//!
//! The router takes a person's collab access token (`gca1.`, about ten minutes), and collab hands out
//! a new one from a refresh token that changes with every use. Neither belongs in the credential
//! entry of Graphrt Credit: an access token there would be dead before the next request. So signing
//! in saves [`SIGNED_IN_MARKER`] in that entry instead (it is not a secret: it only says "ask the
//! account"), and every request, balance check and top up asks the account for a fresh token through
//! [`resolve_token`]. The refresh token itself stays where `crate::collab` keeps it (the OS keychain,
//! `collab:<server>`), and `Collab::access` refreshes it one request at a time.
//!
//! A pasted token (a service token for a team server, or a person's own token) keeps working: it is not
//! the marker, so it is used as it is.

use std::fmt;
use std::sync::{Arc, RwLock};

use futures::future::BoxFuture;

use crate::error::{AppError, AppResult};

/// What the Graphrt Credit entry holds when the person signed in with their account.
pub const SIGNED_IN_MARKER: &str = "graphrt-account:collab";

/// Gives a fresh access token of the signed in Graphrt account.
pub trait AccountTokens: Send + Sync + fmt::Debug {
    /// An access token the router accepts now, refreshing the sign in when needed.
    ///
    /// # Errors
    /// `Credentials` when the sign in ended (sign in again); other errors when collab cannot be reached.
    fn access(&self) -> BoxFuture<'_, AppResult<String>>;
}

static PROVIDER: RwLock<Option<Arc<dyn AccountTokens>>> = RwLock::new(None);

/// Tells Graphrt Credit where account tokens come from (the desktop app registers its `Collab` at start).
pub fn register_account_tokens(provider: Arc<dyn AccountTokens>) {
    if let Ok(mut slot) = PROVIDER.write() {
        *slot = Some(provider);
    }
}

fn registered() -> Option<Arc<dyn AccountTokens>> {
    PROVIDER.read().ok().and_then(|slot| slot.clone())
}

/// True when the stored value says "use the signed in account".
pub fn is_signed_in_marker(stored: &str) -> bool {
    stored == SIGNED_IN_MARKER
}

/// The token to send for what is stored: the stored token itself, or a fresh account token for the marker.
///
/// # Errors
/// `Credentials` with words for the person when the sign in ended or this build cannot sign in.
pub async fn resolve_token(stored: &str) -> AppResult<String> {
    resolve_with(stored, registered().as_deref()).await
}

pub(super) async fn resolve_with(stored: &str, provider: Option<&dyn AccountTokens>) -> AppResult<String> {
    if !is_signed_in_marker(stored) {
        return Ok(stored.to_owned());
    }
    let provider = provider.ok_or_else(|| AppError::Credentials(SIGN_IN_AGAIN.into()))?;
    match provider.access().await {
        Ok(token) => Ok(token),
        // The reason collab gives is about "the team server"; here it is the Graphrt account.
        Err(AppError::Credentials(_)) => Err(AppError::Credentials(SIGN_IN_AGAIN.into())),
        Err(other) => Err(other),
    }
}

/// What a person reads when the account is not signed in any more.
pub const SIGN_IN_AGAIN: &str = "Your Graphrt sign in ended. Sign in again from Connections > AI models.";
