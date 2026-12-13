//! Item 378's rerun 5: N13 to N15, replayed with no model on what the round built
//! (`brief_check/fixtures/item378-rerun5-*-flow.yaml`) and on the requests the people wrote.

use serde_json::Value as Json;

use super::pii_guard;

const UC02_BEFORE_TURN_3: &str = include_str!("brief_check/fixtures/item378-rerun5-uc02-t2-flow.yaml");
const CASES: &str = include_str!("../../fixtures/use-cases/use-cases.json");

fn turn(id: &str, number: usize) -> String {
    let cases: Json = serde_json::from_str(CASES).expect("use-cases.json");
    cases
        .as_array()
        .and_then(|list| list.iter().find(|case| case["id"] == id))
        .and_then(|case| case["turns"][number - 1].as_str())
        .unwrap_or_else(|| panic!("no turn {number} of {id}"))
        .to_owned()
}

/// N15: uc02 turn 3 asked for a mask for personal data; the app wrapped the model steps with `pii-mask` and then refused
/// the draft three times because those steps "send data without asking". They send nothing: they run on this computer.
#[test]
fn the_pii_mask_steps_the_app_adds_are_not_steps_that_send_data() {
    let request = turn("uc02", 3);
    assert!(request.contains("nomor HP"), "{request}");
    let wrapped = pii_guard::add_pii_protection(UC02_BEFORE_TURN_3.to_owned(), &[], true, &request);
    let document: Json = serde_saphyr::from_str(&wrapped).expect("a document");
    let kinds: Vec<&str> = document["graph"]["nodes"]
        .as_array()
        .expect("steps")
        .iter()
        .filter_map(|node| node["type"].as_str())
        .filter(|kind| kind.starts_with("pii-mask."))
        .collect();
    assert!(kinds.contains(&"pii-mask.mask") && kinds.contains(&"pii-mask.unmask"), "{kinds:?}");
    let none = crate::flow::TrustedHosts::none();
    for kind in kinds {
        assert!(!crate::flow::is_sending_node(kind, &serde_json::Map::new(), &none), "{kind}");
    }
}
