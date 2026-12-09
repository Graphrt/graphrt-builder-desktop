use super::*;

#[test]
fn a_numbered_list_with_no_text_goes_with_the_sentence_that_leads_into_it() {
    // Round 19, turn 5 of p2.
    let said = "I changed the report so it covers several markets at once. Two questions: 1. 2. Still open from before: the brand or store filter.";
    assert_eq!(
        drop_empty_enumeration(said),
        "I changed the report so it covers several markets at once. Still open from before: the brand or store filter."
    );
    assert_eq!(drop_empty_enumeration("Two questions: 1. 2."), "");
}

#[test]
fn a_numbered_list_with_text_and_dates_are_left_alone() {
    let said = "Two questions: 1. Which brand? 2. Which month? On 2.5 percent of the rows, in 2026.";
    assert_eq!(drop_empty_enumeration(said), said);
    assert_eq!(drop_empty_enumeration("Step 1. 2026 was fine."), "Step 1. 2026 was fine.");
}

#[test]
fn a_change_that_left_the_document_as_it_was_does_not_describe_a_change() {
    let said = "I changed the report so it covers several markets at once.\nTrust api.example.com for lookups";
    let same = "graph:\n  nodes: []\n";
    let cleaned = clean(said, Some(same), "graph:\n  nodes: []", "text", Language::English);
    assert_eq!(cleaned, "I did not change any step of the agent for this message.\nTrust api.example.com for lookups");
    let id = clean(said, Some(same), same, "text", Language::Indonesian);
    assert!(id.starts_with("Saya tidak mengubah langkah apa pun"), "{id}");
}

#[test]
fn an_answer_a_changed_document_and_a_new_agent_keep_the_models_words() {
    let said = "Here is why the deck has seven slides.";
    let same = "graph:\n  nodes: []\n";
    assert_eq!(clean(said, Some(same), same, "No change: the deck has seven slides.", Language::English), said);
    assert_eq!(clean(said, Some(same), "graph:\n  nodes: [a]\n", "text", Language::English), said);
    assert_eq!(clean(said, None, same, "text", Language::English), said);
}
