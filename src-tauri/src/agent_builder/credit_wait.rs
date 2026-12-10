//! A build that Graphrt Credit asks to confirm waits for the person and goes on.
//!
//! The sixteenth round's build stopped at its sixth call with `402 confirm_required` ("this step will use a lot of
//! your credit") after five calls had been paid, and the whole build failed: the person could confirm, but only to
//! start again from nothing. The router's confirmation is bound to the request, so it cannot be given once for the
//! whole build; but it can be given for the request that is waiting. This asks the app's own dialog (the one that
//! offers "use the credit" or "cancel", through a progress message that carries the refusal), waits for the answer as long as
//! the router's token lives, and lets the caller send the same request again with `x-graphrt-confirm`. No answer in
//! time, or "cancel", ends the call with the refusal as before, in the words the dialog uses.

use std::time::Duration;

use graphrt_llm::LlmError;

use super::credentials::ModelProvider;
use super::{BuildProgress, BuildStage, CreditNotice, ModelChoice, ProgressSink};
use crate::graphrt_credit::{CreditRefusal, RefusalKind};

/// How long the person has: the router's `confirm_token` lives 120 seconds (a second in tests).
pub(super) fn wait() -> Duration {
    if cfg!(test) {
        Duration::from_secs(1)
    } else {
        Duration::from_secs(115)
    }
}
/// Most confirmations one model call waits for (each is a request the router found large again).
pub(super) const MAX_PER_CALL: usize = 3;

/// The confirmation this error asks for, when it is one (Graphrt Credit only).
pub(super) fn refusal_to_confirm(choice: &ModelChoice, error: &LlmError) -> Option<CreditRefusal> {
    if choice.provider != ModelProvider::Graphrt {
        return None;
    }
    CreditRefusal::from_llm_error(error).filter(|refusal| refusal.kind == RefusalKind::ConfirmRequired)
}

/// Tells the screen to ask and waits up to `wait` for the answer; `true` when the person agreed.
pub(super) async fn confirmed(
    refusal: &CreditRefusal,
    stage: BuildStage,
    on_progress: ProgressSink<'_>,
    wait: Duration,
) -> bool {
    on_progress(BuildProgress {
        stage,
        message: "Waiting for your confirmation".to_owned(),
        draft: None,
        credit: Some(CreditNotice {
            reason: refusal.kind.code().to_owned(),
            detail: refusal.detail.clone(),
            confirm_token: refusal.confirm_token.clone(),
        }),
        asks_first: None,
    });
    crate::graphrt_credit::wait_for_confirmation(wait).await
}

/// The confirmations are one table for the process: the tests that wait for one take turns.
#[cfg(test)]
pub(super) static TEST_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
mod tests;
