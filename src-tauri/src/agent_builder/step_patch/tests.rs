use serde_json::Value as Json;

use super::*;

const P2_AGENT: &str = include_str!("../round29_fixtures/p2-agent.yaml");

const SMALL: &str = r#"version: "1"
name: small
graph:
  nodes:
  - id: start
    type: start
  - id: write
    type: llm
    title: Write
    prompt: old prompt
  - id: end
    type: end
  edges:
  - source: start
    target: write
  - source: write
    target: end
"#;

fn nodes_of(document: &str) -> Vec<Json> {
    let value: Json = serde_saphyr::from_str(document).unwrap();
    value["graph"]["nodes"].as_array().cloned().unwrap()
}

fn edges_of(document: &str) -> Vec<(String, String)> {
    let value: Json = serde_saphyr::from_str(document).unwrap();
    value["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
        .collect()
}

#[test]
fn a_patch_replaces_adds_and_removes_steps_by_id() {
    let reply = r#"I fixed the prompt and added a check.
```yaml
replace_steps:
- id: write
  type: llm
  title: Write
  prompt: new prompt
add_steps:
- id: check
  type: text-check
remove_edges:
- {source: write, target: end}
add_edges:
- {source: write, target: check}
- {source: check, target: end}
```"#;
    let patched = document_of(reply, Some(SMALL)).unwrap().unwrap();
    let nodes = nodes_of(&patched);
    let ids: Vec<&str> = nodes.iter().map(|node| node["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["start", "write", "end", "check"]);
    assert_eq!(nodes[1]["prompt"], "new prompt");
    assert_eq!(
        edges_of(&patched),
        [("start".into(), "write".into()), ("write".into(), "check".into()), ("check".into(), "end".into())]
    );
    assert!(patched.contains("name: small"), "the rest of the document stays");
}

#[test]
fn removing_a_step_takes_its_edges_out() {
    let reply = "```yaml\nremove_steps: [write]\nadd_edges:\n- {source: start, target: end}\n```";
    let patched = document_of(reply, Some(SMALL)).unwrap().unwrap();
    assert_eq!(nodes_of(&patched).len(), 2);
    assert_eq!(edges_of(&patched), [("start".into(), "end".into())]);
}

#[test]
fn a_patch_that_does_not_apply_says_why() {
    let cases = [
        ("```yaml\nreplace_steps:\n- id: nope\n  title: Nope\n```", "`replace_steps` names step `nope`"),
        ("```yaml\nadd_steps:\n- type: llm\n```", "has no `id`"),
        ("```yaml\nadd_steps: write\n```", "is not a list"),
    ];
    for (reply, expected) in cases {
        let problem = document_of(reply, Some(SMALL)).unwrap().unwrap_err();
        assert!(problem.contains(expected), "{expected} missing from {problem}");
    }
}

#[test]
fn a_whole_document_or_no_base_is_not_a_patch() {
    assert!(document_of(&format!("```yaml\n{SMALL}```"), Some(SMALL)).is_none(), "a document is read as before");
    assert!(document_of("```yaml\nreplace_steps: []\n```", None).is_none(), "nothing to patch");
    assert!(document_of("No change: the agent already does that.", Some(SMALL)).is_none());
    assert!(document_of("```yaml\nreplace_steps: []\nother: 1\n```", Some(SMALL)).is_none(), "only patch keys");
}

#[test]
fn the_offer_goes_with_a_change_only() {
    let offered = with_patch_offer("Fix the deck.".into(), true);
    assert!(offered.starts_with("Fix the deck.") && offered.contains("replace_steps"), "{offered}");
    assert_eq!(with_patch_offer("Fix the deck.".into(), false), "Fix the deck.");
}

/// Round 29's p2: the second turn wrote the whole document (16,000 tokens, cut four times) to change the narrative and
/// the deck. As a patch the same change is those two steps: under the report's target of 8,000 tokens.
#[test]
fn a_patch_of_round_29_p2_is_a_fraction_of_the_document() {
    let nodes = nodes_of(P2_AGENT);
    let changed: Vec<Json> =
        nodes.iter().filter(|node| matches!(node["id"].as_str(), Some("write" | "fill_deck"))).cloned().collect();
    assert_eq!(changed.len(), 2);
    let patch = serde_saphyr::to_string(&serde_json::json!({ "replace_steps": changed })).unwrap();
    let reply = format!("I changed the narrative and the deck.\n```yaml\n{patch}```");
    let patched = document_of(&reply, Some(P2_AGENT)).unwrap().unwrap();
    assert_eq!(nodes_of(&patched), nodes, "replacing the steps with themselves changes nothing");
    // About four characters a token.
    let patch_tokens = reply.len() / 4;
    let document_tokens = P2_AGENT.len() / 4;
    assert!(patch_tokens < 8_000, "{patch_tokens}");
    assert!(patch_tokens * 2 < document_tokens, "{patch_tokens} vs {document_tokens}");
}

/// Round 32's p2: the fix after the check came back as a patch of the `write` step, with a check that lists
/// `fields: [items[*].status]` (not YAML as written). The app asked for the whole document instead, and the builder
/// wrote 12,838 tokens and four repair rounds. The patch is now read.
#[test]
fn the_patch_of_round_32_p2_is_read() {
    let reply = include_str!("../brief_check/fixtures/round32-p2-fix-reply.txt");
    let patch = patch_in(reply).expect("the patch is read");
    let steps = patch.get("replace_steps").and_then(Json::as_array).expect("replace_steps");
    assert_eq!(steps[0]["id"], "write");
    assert!(reply.contains("fields: [items[*].status]"));
    let mended = super::super::shape::quote_selector_lists("      fields: [items[*].status, b]\n".to_owned());
    assert_eq!(mended, "      fields: [\"items[*].status\", b]\n");
    let untouched = "      fields: [a, b]\n".to_owned();
    assert_eq!(super::super::shape::quote_selector_lists(untouched.clone()), untouched);
    let nested = "  facts: [[numbers, data, value]]\n  bad: [items[*].x]\n".to_owned();
    assert_eq!(
        super::super::shape::quote_selector_lists(nested),
        "  facts: [[numbers, data, value]]\n  bad: [\"items[*].x\"]\n",
        "a nested list stays a list"
    );
}

/// A patch that does not read even after the mends is asked again with the reader's words, never the whole document.
#[test]
fn an_unreadable_patch_is_asked_again() {
    let broken = "```yaml\nreplace_steps:\n- id: write\n  type: llm\n  prompt: [unclosed\n```";
    let error = unreadable_patch(broken).expect("the patch does not read");
    let request = patch_again_request(&error);
    assert!(
        request.contains("could not be read as YAML") && request.contains("Do not write the whole document"),
        "{request}"
    );
    let round32 = include_str!("../brief_check/fixtures/round32-p2-fix-reply.txt");
    assert!(unreadable_patch(round32).is_none(), "round 32's patch reads after the mends");
    assert!(unreadable_patch(&format!("```yaml\n{SMALL}```")).is_none(), "a whole document is not a patch");
}

/// Item 374's turn 2 (economy build, the change by Sonnet): the model wrote its patch in two fences, the first with a
/// stray `replace_steps_end: null`. Only the second was read, and its edges named steps of the first (`month_recap`).
/// The repair round after it sent those steps again with `add_steps`, and was told they were in the document. Both
/// fences are one patch now, and a step sent again with `add_steps` replaces the one the document has.
#[test]
fn the_two_fence_patch_of_item_374_turn_2_is_one_patch() {
    let base = include_str!("../brief_check/fixtures/item374-economy-flow-t1.yaml");
    let reply = include_str!("../brief_check/fixtures/item374-economy-turn2-reply-12.txt");
    let patched = document_of(reply, Some(base)).expect("a patch").expect("it applies");
    let ids: Vec<String> =
        nodes_of(&patched).iter().filter_map(|node| node["id"].as_str().map(str::to_owned)).collect();
    for id in ["compute_metrics", "month_recap", "read_campaign_detail", "campaign_check", "campaign_slides", "end"] {
        assert!(ids.iter().any(|known| known == id), "{id} missing from {ids:?}");
    }
    // Every edge names a step of the document.
    for (source, target) in edges_of(&patched) {
        assert!(ids.contains(&source) && ids.contains(&target), "{source} -> {target}");
    }
    let compute = nodes_of(&patched).into_iter().find(|node| node["id"] == "compute_metrics").unwrap();
    assert!(serde_json::to_string(&compute).unwrap().contains("segment_customers"), "the first fence's step is in");

    // The repair round's reply adds `month_recap` and the campaign steps again: they replace the ones there.
    let repair = include_str!("../brief_check/fixtures/item374-economy-turn2-reply-13.txt");
    let repaired = document_of(repair, Some(&patched)).expect("a patch").expect("it applies");
    let count = |id: &str| nodes_of(&repaired).iter().filter(|node| node["id"] == id).count();
    assert_eq!(count("month_recap"), 1);
    assert_eq!(count("read_campaign_detail"), 1);
}

#[test]
fn a_step_added_again_replaces_the_one_there() {
    let reply = "```yaml\nadd_steps:\n- id: write\n  type: llm\n  title: New\n```";
    let patched = document_of(reply, Some(SMALL)).unwrap().unwrap();
    let writes: Vec<Json> = nodes_of(&patched).into_iter().filter(|node| node["id"] == "write").collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0]["title"], "New");
}

#[test]
fn a_stray_key_with_nothing_in_it_does_not_hide_a_patch() {
    let reply = "```yaml\nremove_steps: [write]\nreplace_steps_end: null\n```";
    assert!(document_of(reply, Some(SMALL)).unwrap().is_ok());
    let not_a_patch = "```yaml\nremove_steps: [write]\nother: 1\n```";
    assert!(document_of(not_a_patch, Some(SMALL)).is_none(), "a key with a value is not a patch key");
}

/// Item 374's round 2 (economy): asked to add a personal-data check of the uplift blocks, Flash-Lite wrote it under
/// `replace_steps` with a new id. The step is added now; a step to remove that is not there is already removed.
#[test]
fn a_whole_step_under_a_new_id_in_replace_steps_is_added() {
    let base = include_str!("../brief_check/fixtures/item374-r2-economy-draft-01.yaml");
    let reply = include_str!("../brief_check/fixtures/item374-r2-economy-repair-reply-02.txt");
    let patched = document_of(reply, Some(base)).expect("a patch").expect("it applies");
    let ids: Vec<String> =
        nodes_of(&patched).iter().filter_map(|node| node["id"].as_str().map(str::to_owned)).collect();
    assert!(ids.iter().any(|id| id == "check_uplift_pii"), "{ids:?}");
    assert_eq!(ids.iter().filter(|id| *id == "calculate_metrics").count(), 1, "a known id is replaced");

    let removed = document_of("```yaml\nremove_steps: [nope]\n```", Some(SMALL)).unwrap().unwrap();
    assert_eq!(nodes_of(&removed), nodes_of(SMALL));
    let half =
        document_of("```yaml\nreplace_steps:\n- id: nope\n  title: Nope\n```", Some(SMALL)).unwrap().unwrap_err();
    assert!(half.contains("its steps: `start`"), "{half}");
}
