use chrono::NaiveDate;

use super::*;

fn day(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a date")
}

#[test]
fn the_shared_file_parses_and_every_entry_has_a_replacement_on_its_own_provider() {
    let data = parse(DATA).expect("src/lib/modelLifecycle.json parses");
    assert!(NaiveDate::parse_from_str(&data.read_on, "%Y-%m-%d").is_ok());
    for entry in &data.closing {
        assert!(["openai", "anthropic", "gemini", "deepseek"].contains(&entry.provider.as_str()), "{}", entry.provider);
        let replacement = entry.replacement.as_deref().or_else(|| recommended(&entry.provider));
        let replacement = replacement.unwrap_or_else(|| panic!("{:?} has no replacement", entry.names));
        assert!(
            closing(&entry.provider, replacement, day("2027-02-26")).is_none(),
            "{replacement} replaces {:?} but is on the list itself",
            entry.names
        );
        // The app has no DeepSeek price: the note says the price is not known.
        assert!(
            entry.provider == "deepseek" || crate::engine::prices::has_list_price(&entry.provider, replacement),
            "the note shows the price of {replacement}"
        );
    }
}

#[test]
fn deepseek_retired_its_old_names_on_24_july_2026_and_recommends_deepseek_flash() {
    assert_eq!(recommended("deepseek"), Some("deepseek-flash"));
    for model in ["deepseek-chat", "deepseek-reasoner"] {
        let before = closing("deepseek", model, day("2026-07-23")).expect("listed");
        assert!(!before.closed, "{model}");
        let after = closing("deepseek", model, day("2026-07-24")).expect("listed");
        assert!(after.closed, "{model}");
        assert_eq!((after.replacement.as_str(), after.answered_by.as_deref()), ("deepseek-flash", None));
    }
    // deepseek-chat was the Flash model without thinking, deepseek-reasoner the Flash model thinking.
    assert!(closing("deepseek", "deepseek-chat", day("2026-12-29")).unwrap().thinking_off);
    assert!(!closing("deepseek", "deepseek-reasoner", day("2026-12-29")).unwrap().thinking_off);
    for model in ["deepseek-flash", "deepseek-v4-pro", "deepseek-v4-flash"] {
        assert!(closing("deepseek", model, day("2027-02-26")).is_none(), "{model}");
        let rule = rule_for("deepseek", model).expect("a rule");
        assert!(rule.thinks_by_default && rule.tools_need_thinking_off && rule.app_requests_without_thinking);
    }
}

#[test]
fn the_openai_default_is_gpt_5_4_mini_and_not_on_the_list() {
    assert_eq!(recommended("openai"), Some("gpt-5.4-mini"));
    assert!(closing("openai", "gpt-5.4-mini", day("2027-02-26")).is_none());
    assert_eq!(recommended("azure-openai"), None);
    assert_eq!(recommended("graphrt"), None);
}

#[test]
fn gpt_4o_mini_closes_on_14_january_2027_and_moves_to_the_default() {
    let before = closing("openai", "gpt-4o-mini", day("2027-01-13")).expect("listed");
    assert_eq!(before.closes, day("2027-01-14"));
    assert!(!before.closed);
    assert_eq!(before.replacement, "gpt-5.4-mini");
    assert_eq!(before.answered_by, None);
    assert!(closing("openai", "gpt-4o-mini", day("2027-01-14")).expect("listed").closed);
    // A dated name the vendor lists, whatever the case and spaces.
    assert!(closing("openai", " GPT-4o-mini-2024-07-18 ", day("2027-01-14")).expect("dated").closed);
    assert_eq!(closing("openai", "gpt-4o", day("2027-01-14")).expect("listed").replacement, "gpt-5.4");
    assert!(closing("openai", "gpt-5", day("2026-12-29")).expect("already closed").closed);
}

#[test]
fn azure_graphrt_and_bedrock_keep_their_own_dates() {
    for provider in ["azure-openai", "graphrt", "bedrock", "ollama", "codex-cli"] {
        assert!(closing(provider, "gpt-4o-mini", day("2027-02-26")).is_none(), "{provider}");
    }
    // A name that only starts like a listed one is not on the list.
    assert!(closing("openai", "gpt-4o-mini-tts", day("2027-02-26")).is_none());
}

#[test]
fn gemini_names_google_answers_with_another_model_say_which() {
    let flash = closing("gemini", "gemini-2.5-flash", day("2026-12-29")).expect("listed");
    assert!(flash.closed);
    assert_eq!(flash.answered_by.as_deref(), Some("gemini-3.5-flash-lite"));
    assert_eq!(flash.replacement, "gemini-3.5-flash-lite");
    let pro = closing("gemini", "gemini-2.5-pro", day("2026-12-29")).expect("listed");
    assert_eq!(pro.answered_by.as_deref(), Some("gemini-3.8-flash"));
}

#[test]
fn claude_models_anthropic_retired_or_retires() {
    let opus = closing("anthropic", "claude-opus-4-5-20251101", day("2027-01-21")).expect("listed");
    assert!(!opus.closed);
    assert_eq!(opus.replacement, "claude-opus-5-5");
    assert!(closing("anthropic", "claude-sonnet-4-5", day("2026-12-29")).expect("retired").closed);
    assert!(closing("anthropic", "claude-haiku-5-5", day("2027-02-26")).is_none());
}

#[test]
fn gpt_6_luna_and_gpt_5_4_take_tools_only_without_reasoning() {
    assert!(tools_only_without_reasoning("openai", "gpt-6-luna"));
    assert!(tools_only_without_reasoning("openai", "GPT-6-luna-2026-05-18"));
    assert!(!tools_only_without_reasoning("openai", "gpt-6-luna-mini"));
    // From GPT-5.4 on (OpenAI's migrate-to-responses guide).
    assert!(tools_only_without_reasoning("openai", "gpt-5.4-mini"));
    assert!(tools_only_without_reasoning("openai", "gpt-5.4-2026-03-05"));
    assert!(!tools_only_without_reasoning("openai", "gpt-4o-mini"));
    assert!(!tools_only_without_reasoning("azure-openai", "gpt-6-luna"));
    // A fine-tuned name counts as its base model.
    assert_eq!(base_model("ft:gpt-4o-mini-2024-07-18:acme::abc"), "gpt-4o-mini");
    assert!(closing("openai", "ft:gpt-4o-mini-2024-07-18:acme::abc", day("2027-01-14")).is_some_and(|c| c.closed));
}
