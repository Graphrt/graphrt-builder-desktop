//! One line per builder model call: who served it, what it was priced as and why a backup answered, as
//! the Graphrt router says it (`x_graphrt` of the stream). The next measuring round reads it from the
//! log instead of a proxy in front of the router.

use graphrt_llm::ChatResponse;

/// What a finished call says about itself, for the log. Without a router in front of the model
/// (a person's own key) only the tokens are there.
pub(crate) fn line(response: &ChatResponse) -> String {
    let usage = &response.usage;
    let mut line = format!(
        "builder call: {} prompt tokens, {} completion tokens, {} cache read, {} cache write, finish {:?}",
        usage.prompt_tokens,
        usage.completion_tokens,
        usage.cache_read_tokens,
        usage.cache_write_tokens,
        response.finish_reason
    );
    let Some(served) = &response.served else { return line };
    let mut add = |name: &str, value: Option<&str>| {
        if let Some(value) = value {
            line.push_str(&format!(", {name} {value}"));
        }
    };
    add("tier", served.tier.as_deref());
    add("served by", served.served_model.as_deref());
    add("provider", served.served_provider.as_deref());
    add("priced as", served.priced_model.as_deref());
    add("fallback reason", served.fallback_reason.as_deref());
    // The waits the router measured (stream calls): when the first token came and when the model began to think.
    let mut add_ms = |name: &str, value: Option<u64>| {
        if let Some(value) = value {
            line.push_str(&format!(", {name} {value} ms"));
        }
    };
    add_ms("first token", served.first_token_ms);
    add_ms("began to think", served.thinking_started_ms);
    add_ms("client waited for the first token", served.request_first_token_ms);
    if served.fallback {
        line.push_str(", a backup answered");
    }
    if served.escalated {
        line.push_str(", redone one tier up");
    }
    line
}

#[cfg(test)]
mod tests {
    use graphrt_llm::types::ServedBy;
    use graphrt_llm::{ChatResponse, FinishReason};

    use super::line;

    /// The router's usage chunk and its `x_graphrt` come after the chunk that finishes the reply (round 17 saw its
    /// harness lose both by reading at the finish): what the app collects has both, and the line says so.
    #[tokio::test]
    async fn the_served_by_and_the_usage_that_come_after_the_finish_are_in_the_line() {
        use graphrt_llm::ChatDelta;
        let deltas = vec![
            Ok(ChatDelta::Text("a document".into())),
            Ok(ChatDelta::Finish(FinishReason::Stop)),
            Ok(ChatDelta::Served(ServedBy {
                tier: Some("pro".into()),
                served_model: Some("claude-opus-5-5".into()),
                fallback: true,
                fallback_reason: Some("gemini-3.1-pro-preview:timeout/first token after 60s".into()),
                ..ServedBy::default()
            })),
            Ok(ChatDelta::Usage(graphrt_core::Usage {
                prompt_tokens: 24_139,
                completion_tokens: 16_201,
                cache_read_tokens: 7,
                ..Default::default()
            })),
        ];
        let stream: graphrt_llm::ChatStream = Box::pin(futures::stream::iter(deltas));
        let response = graphrt_llm::collect(stream, |_| {}).await.unwrap();

        let line = line(&response);
        for part in ["24139 prompt tokens", "16201 completion tokens", "7 cache read", "tier pro", "claude-opus-5-5"] {
            assert!(line.contains(part), "{part} missing from: {line}");
        }
        assert!(line.contains("timeout/first token after 60s"), "the reason is whole: {line}");
    }

    fn response(served: Option<ServedBy>) -> ChatResponse {
        let mut response =
            ChatResponse { finish_reason: Some(FinishReason::Length), served, ..ChatResponse::default() };
        response.usage.prompt_tokens = 900;
        response.usage.completion_tokens = 8192;
        response
    }

    #[test]
    fn the_line_names_who_served_what_it_was_priced_as_and_why_a_backup_answered() {
        let served = ServedBy {
            tier: Some("pro".into()),
            served_model: Some("gemini-2.5-pro".into()),
            served_provider: Some("google".into()),
            priced_model: Some("claude-sonnet-4".into()),
            fallback: true,
            fallback_reason: Some("claude-sonnet-4:timeout".into()),
            escalated: false,
            first_token_ms: Some(111_000),
            thinking_started_ms: Some(1_353),
            request_first_token_ms: Some(111_500),
        };
        let line = line(&response(Some(served)));
        for part in ["first token 111000 ms", "began to think 1353 ms", "client waited for the first token 111500 ms"] {
            assert!(line.contains(part), "{part} missing from: {line}");
        }
        for part in [
            "900 prompt tokens",
            "8192 completion tokens",
            "tier pro",
            "served by gemini-2.5-pro",
            "priced as claude-sonnet-4",
            "fallback reason claude-sonnet-4:timeout",
            "a backup answered",
        ] {
            assert!(line.contains(part), "{part} missing from: {line}");
        }
    }

    #[test]
    fn a_call_without_a_router_only_has_its_tokens() {
        let line = line(&response(None));
        assert!(line.contains("8192 completion tokens"));
        assert!(!line.contains("tier") && !line.contains("priced"), "{line}");
    }
}
