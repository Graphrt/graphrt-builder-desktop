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
    let cleaned = clean(said, Some(same), "graph:\n  nodes: []", "text", None, Language::English);
    assert_eq!(cleaned, "I did not change any step of the agent for this message.\nTrust api.example.com for lookups");
    let id = clean(said, Some(same), same, "text", None, Language::Indonesian);
    assert!(id.starts_with("Saya tidak mengubah langkah apa pun"), "{id}");
}

#[test]
fn an_answer_a_changed_document_and_a_new_agent_keep_the_models_words() {
    let said = "Here is why the deck has seven slides.";
    let same = "graph:\n  nodes: []\n";
    assert_eq!(clean(said, Some(same), same, "No change: the deck has seven slides.", None, Language::English), said);
    assert_eq!(clean(said, Some(same), "graph:\n  nodes: [a]\n", "text", None, Language::English), said);
    assert_eq!(clean(said, None, same, "text", None, Language::English), said);
}

#[test]
fn a_name_the_agent_already_has_is_said_to_be_there_and_one_it_cannot_add_is_said_so() {
    // Round 21, turn 5 of p2: the agent already had the code VN (the deck and the table of codes).
    let said = "I changed the report so it covers several markets at once.";
    let has_it = "graph:\n  sql: \"VALUES ('ID'), ('VN')\"\n";
    let en = clean(said, Some(has_it), has_it, "text", Some("Add Vietnam to the countries"), Language::English);
    assert_eq!(en, "Vietnam is already in the agent, so there was nothing to add.");
    let id = clean(said, Some(has_it), has_it, "text", Some("Tambahkan Vietnam ke negara"), Language::Indonesian);
    assert_eq!(id, "Vietnam sudah ada di agen, jadi tidak ada yang perlu ditambah.");
    let without = "graph:\n  sql: \"VALUES ('ID')\"\n";
    let cannot = clean(said, Some(without), without, "text", Some("Add Vietnam to the countries"), Language::English);
    assert!(cannot.starts_with("I could not add Vietnam:") && cannot.contains("where it should appear"), "{cannot}");
    // Both at once, and the app's own lines stay.
    let both = "I did it.\nTrust api.example.com for lookups";
    let said_both =
        clean(both, Some(has_it), has_it, "text", Some("Add Vietnam and Thailand to the report"), Language::English);
    assert!(
        said_both.starts_with("Vietnam is already in the agent") && said_both.contains("I could not add Thailand:")
    );
    assert!(said_both.ends_with("Trust api.example.com for lookups"), "{said_both}");
    // A message that adds no name keeps the plain sentence.
    let plain = clean(said, Some(has_it), has_it, "text", Some("add a chart"), Language::English);
    assert_eq!(plain, "I did not change any step of the agent for this message.");
}
