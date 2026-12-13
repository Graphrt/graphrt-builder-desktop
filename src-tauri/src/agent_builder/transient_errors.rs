//! A model call that failed for a reason that passes is made again, after a wait, instead of ending the build.
//!
//! Item 378's rerun 6: a `429 provider_rate_limited` (uc01, giliran 2, and uc02's first call) and a `stream_truncated`
//! (uc07) came back from Graphrt Credit and the build ended at once: a turn of the person's chat was lost without a
//! sound, and an agent was never made. Only a dropped connection was tried again. A busy provider is usually ready
//! a few seconds later, and the router may answer the same request with another provider.
//!
//! - a rate limit that is not an empty balance, a server error and an answer the router cut off are tried again, after
//!   a wait that grows (the provider's own `retry-after` when it gives one);
//! - the last try drops the model the build's mode named for the stage (the cheap one that was busy) and lets the
//!   router choose, so a busy model is not asked a third time;
//! - a cut-off stream was paid for in part, so it is tried again once, not three times; a rate limit is not charged.
//!
//! Anything about money or the request itself (credit, confirmation, a bad request, a context that is too long, sign-in)
//! is not retried: waiting does not change it.

use std::time::Duration;

use graphrt_llm::LlmError;

use super::model_choice;

/// Waits before the first, second and third new try of a rate limit or a server error.
const BACKOFF_SECONDS: [u64; 3] = [4, 10, 25];
/// Longest the provider's `retry-after` is waited.
const LONGEST_WAIT: Duration = Duration::from_secs(45);
/// Tries again of a stream the router cut off (the part that came was paid for).
const MOST_TRUNCATED_RETRIES: usize = 1;

/// What to do after a failed call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Retry {
    /// How long to wait before the call is made again.
    pub wait: Duration,
    /// Whether the call is made without the stage's own model (the router chooses).
    pub without_named_model: bool,
}

fn is_truncated(error: &LlmError) -> bool {
    let text = error.to_string().to_lowercase();
    text.contains("stream_truncated") || text.contains("stream truncated")
}

/// The new try for `error`, the `done`th time it comes back for this call (0 for the first); `None` when the error is
/// not one that passes or the tries are used up.
pub(super) fn retry_for(error: &LlmError, done: usize) -> Option<Retry> {
    let truncated = is_truncated(error);
    if truncated {
        return (done < MOST_TRUNCATED_RETRIES)
            .then_some(Retry { wait: scaled(Duration::from_secs(BACKOFF_SECONDS[0])), without_named_model: true });
    }
    let after_the_provider = match error {
        LlmError::RateLimit { .. } if model_choice::is_out_of_credit(error) => return None,
        LlmError::RateLimit { retry_after_ms, .. } => retry_after_ms.map(Duration::from_millis),
        LlmError::Server { status, .. } if *status >= 500 => None,
        _ => return None,
    };
    let step = *BACKOFF_SECONDS.get(done)?;
    let wait = after_the_provider.map_or(Duration::from_secs(step), |asked| asked.max(Duration::from_secs(step)));
    Some(Retry {
        wait: scaled(wait.min(LONGEST_WAIT)),
        // The last of the tries leaves the stage's model: the one that was busy is not asked again.
        without_named_model: done + 1 >= BACKOFF_SECONDS.len(),
    })
}

/// The waits are a thousandth of a second in tests.
fn scaled(wait: Duration) -> Duration {
    if cfg!(test) {
        Duration::from_millis(wait.as_millis().min(5) as u64)
    } else {
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limited(message: &str, after: Option<u64>) -> LlmError {
        LlmError::RateLimit { message: message.into(), retry_after_ms: after }
    }

    #[test]
    fn a_busy_provider_is_tried_three_times_and_the_last_without_the_stage_model() {
        let busy = limited("provider_rate_limited: the provider is rate limiting requests", None);
        let tries: Vec<Option<Retry>> = (0..4).map(|done| retry_for(&busy, done)).collect();
        assert!(tries[0].is_some() && tries[1].is_some() && tries[2].is_some());
        assert!(!tries[0].unwrap().without_named_model && !tries[1].unwrap().without_named_model);
        assert!(tries[2].unwrap().without_named_model);
        assert_eq!(tries[3], None);
    }

    #[test]
    fn an_empty_balance_and_a_confirmation_are_not_waited_for() {
        assert_eq!(retry_for(&limited("You have no credits remaining", None), 0), None);
        assert_eq!(retry_for(&LlmError::PaymentRequired("confirm_required".into()), 0), None);
        assert_eq!(retry_for(&LlmError::BadRequest("bad".into()), 0), None);
        assert_eq!(retry_for(&LlmError::Auth("no".into()), 0), None);
        assert_eq!(retry_for(&LlmError::ContextLength("long".into()), 0), None);
    }

    #[test]
    fn a_cut_off_stream_is_tried_once_because_the_first_was_paid_for() {
        let cut = LlmError::BadRequest("provider_error: stream_truncated".into());
        assert!(retry_for(&cut, 0).is_some_and(|retry| retry.without_named_model));
        assert_eq!(retry_for(&cut, 1), None);
    }

    #[test]
    fn a_server_error_is_tried_again_and_a_client_error_is_not() {
        assert!(retry_for(&LlmError::Server { status: 503, message: "overloaded".into() }, 0).is_some());
        assert_eq!(retry_for(&LlmError::Server { status: 404, message: "no".into() }, 0), None);
    }
}
