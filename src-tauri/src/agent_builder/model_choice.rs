//! What the person is told when the builder's model fails, and which other connected models
//! they can pick.
//!
//! Two failures ended a long build chat with nothing to act on: "rate limited: You have no
//! credits remaining" (the owner's OpenAI credit was used up) and "the AI model could not write
//! a working agent". Both now name the model that was used, say what happened, and list the
//! other models that are connected. The builder never moves to another model by itself: a
//! stronger model costs more, so the person picks it in Connections > AI models.

use graphrt_llm::LlmError;

use crate::credentials::{self, CredentialStore, ModelChoice};
use crate::error::AppError;
use crate::storage::Database;

/// Most other models named in a message.
const MAX_OFFERED_MODELS: usize = 4;

/// Phrases providers use when an account has no credit or quota left (as opposed to a short
/// burst of too many requests, which passes by itself).
const OUT_OF_CREDIT_PHRASES: &[&str] = &[
    "no credits",
    "insufficient_quota",
    "exceeded your current quota",
    "check your plan and billing",
    "credit balance",
    "billing",
    "quota exceeded",
    "out of credits",
];

/// `provider/model`, as people read it in Connections.
pub(crate) fn label(choice: &ModelChoice) -> String {
    format!("{}/{}", choice.provider.registry_name(), choice.name)
}

/// Whether the provider says the account has no credit or quota left.
pub(crate) fn is_out_of_credit(error: &LlmError) -> bool {
    let text = error.to_string().to_lowercase();
    OUT_OF_CREDIT_PHRASES.iter().any(|phrase| text.contains(phrase))
}

/// The sentence for a failed model call: which model, what happened.
pub(super) fn failure_text(error: &LlmError, choice: &ModelChoice) -> String {
    let model = label(choice);
    if is_out_of_credit(error) {
        return format!(
            "{} has no credits or quota left, so {model} could not draft the agent. Add credit at the provider, \
             or pick another connected model in Connections > AI models ({error})",
            choice.provider.registry_name()
        );
    }
    format!("the model {model} could not draft the agent: {error}")
}

/// The connected models of the providers other than `current`'s, one per provider (its
/// recommended model): the current provider's own models are no help when its credit is gone,
/// and the recommended one is a cheaper model than the one in use. Never contacts a provider.
pub(crate) fn other_connected_models(
    db: &Database,
    store: &CredentialStore,
    current: &ModelChoice,
) -> Vec<ModelChoice> {
    let Ok(registry) = credentials::build_model_registry(store, db) else { return Vec::new() };
    let mut others: Vec<ModelChoice> = credentials::ModelProvider::all()
        .into_iter()
        .filter(|provider| registry.names().any(|name| name == provider.registry_name()))
        .filter_map(|provider| credentials::recommended_model(db, provider).map(|name| ModelChoice { provider, name }))
        .filter(|choice| choice.provider != current.provider)
        .collect();
    others.truncate(MAX_OFFERED_MODELS);
    others
}

/// "Other connected models: a/x, b/y. Choose one in Connections > AI models." or, when there is
/// none, how to connect one.
fn offer_sentence(others: &[ModelChoice]) -> String {
    if others.is_empty() {
        return "No other model is connected: add one in Connections > AI models.".to_owned();
    }
    let names: Vec<String> = others.iter().map(label).collect();
    format!(
        "Other connected models: {}. Choose one as the default in Connections > AI models, then try again.",
        names.join(", ")
    )
}

/// `error` of a build or a change with the model that was used and the other connected
/// models added, for the two failures a stronger model can fix: the model call failed, or
/// the model could not write a valid agent. Other errors pass through.
pub(crate) fn with_offer(error: AppError, used: &ModelChoice, others: &[ModelChoice]) -> AppError {
    match error {
        AppError::Model(message) => AppError::Model(format!("{message}. {}", offer_sentence(others))),
        AppError::DraftNotValid { problem, explanation } => {
            let account = match explanation.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
                Some(text) => format!("{text}\n\n(Model used: {}. {})", label(used), offer_sentence(others)),
                None => format!(
                    "The AI model {} could not write a working agent for this request. Try again, describe the \
                     job in fewer steps, or use a stronger model. {}",
                    label(used),
                    offer_sentence(others)
                ),
            };
            AppError::DraftNotValid { problem, explanation: Some(account) }
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::CredentialStore;
    use crate::credentials::ModelProvider;

    fn choice(provider: ModelProvider, name: &str) -> ModelChoice {
        ModelChoice { provider, name: name.to_owned() }
    }

    #[test]
    fn an_account_without_credit_is_told_apart_from_a_busy_one() {
        let no_credit = LlmError::RateLimit { message: "You have no credits remaining".into(), retry_after_ms: None };
        let quota = LlmError::RateLimit { message: "You exceeded your current quota".into(), retry_after_ms: None };
        let busy = LlmError::RateLimit { message: "Too many requests, slow down".into(), retry_after_ms: Some(1000) };

        assert!(is_out_of_credit(&no_credit) && is_out_of_credit(&quota));
        assert!(!is_out_of_credit(&busy));
    }

    #[test]
    fn the_failure_names_the_provider_and_the_model() {
        let used = choice(ModelProvider::AzureOpenai, "gpt-5.4-mini");
        let no_credit = LlmError::RateLimit { message: "You have no credits remaining".into(), retry_after_ms: None };

        let text = failure_text(&no_credit, &used);

        assert!(
            text.contains("azure-openai") && text.contains("gpt-5.4-mini") && text.contains("no credits"),
            "{text}"
        );
        let other = failure_text(&LlmError::Server { status: 503, message: "overloaded".into() }, &used);
        assert!(other.contains("gpt-5.4-mini") && other.contains("overloaded"), "{other}");
    }

    #[test]
    fn a_quota_error_lists_the_other_connected_models() {
        let used = choice(ModelProvider::Openai, "gpt-5.4-mini");
        let others =
            [choice(ModelProvider::Gemini, "gemini-3.8-flash"), choice(ModelProvider::Anthropic, "claude-haiku-5-5")];

        let AppError::Model(message) = with_offer(AppError::Model("openai has no credits".into()), &used, &others)
        else {
            panic!("still a model error")
        };

        assert!(
            message.contains("gemini/gemini-3.8-flash") && message.contains("anthropic/claude-haiku-5-5"),
            "{message}"
        );
        assert!(message.contains("Connections > AI models"), "{message}");
    }

    #[test]
    fn a_draft_the_model_could_not_write_says_which_model_and_what_else_is_connected() {
        let used = choice(ModelProvider::Openai, "gpt-5.4-mini");
        let others = [choice(ModelProvider::Anthropic, "claude-haiku-5-5")];
        let failed = AppError::DraftNotValid { problem: "bad".into(), explanation: None };

        let message = with_offer(failed, &used, &others).to_string();

        assert!(message.contains("openai/gpt-5.4-mini") && message.contains("anthropic/claude-haiku-5-5"), "{message}");
        let none =
            with_offer(AppError::DraftNotValid { problem: "bad".into(), explanation: None }, &used, &[]).to_string();
        assert!(none.contains("No other model is connected"), "{none}");
        let explained = with_offer(
            AppError::DraftNotValid { problem: "bad".into(), explanation: Some("I could not read the file.".into()) },
            &used,
            &others,
        )
        .to_string();
        assert!(
            explained.starts_with("I could not read the file.")
                && explained.contains("Model used: openai/gpt-5.4-mini"),
            "{explained}"
        );
    }

    #[test]
    fn other_errors_pass_through() {
        let used = choice(ModelProvider::Openai, "gpt-5.4-mini");
        let error = with_offer(AppError::InvalidInput("describe the change".into()), &used, &[]);
        assert!(matches!(error, AppError::InvalidInput(_)));
    }

    #[test]
    fn only_connected_providers_other_than_the_one_in_use_are_offered() {
        let store = CredentialStore::in_memory();
        let db = Database::open_in_memory().unwrap();
        store.set_api_key(ModelProvider::Openai, "sk-test").unwrap();
        store.set_api_key(ModelProvider::Gemini, "key-test").unwrap();
        let used = choice(ModelProvider::Openai, "gpt-5.4-mini");

        let others = other_connected_models(&db, &store, &used);

        assert_eq!(others, vec![choice(ModelProvider::Gemini, "gemini-3.8-flash")], "no Anthropic key, none offered");
        let AppError::Model(message) =
            super::super::offer_other_models(AppError::Model("openai has no credits".into()), &db, &store, &used)
        else {
            panic!("still a model error")
        };
        assert!(message.contains("gemini/gemini-3.8-flash") && !message.contains("anthropic"), "{message}");
    }
}
