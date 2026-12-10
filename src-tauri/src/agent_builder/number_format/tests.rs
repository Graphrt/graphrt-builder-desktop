use super::*;

const STEP: &str = r"
graph:
  nodes:
    - id: start
      type: start
    - id: write
      type: llm
      prompt_template:
        - { role: system, text: You write the report. }
        - { role: user, text: Write it. }
      grounding: { facts: [[numbers, data]], check: numbers }
    - id: other
      type: llm
      prompt_template:
        - { role: user, text: Say hello. }
";

fn step<'a>(document: &'a Json, id: &str) -> &'a Json {
    document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == id).unwrap()
}

fn patterns(flow: &str) -> Vec<(String, regex::Regex)> {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    step(&document, "write")["revise"]["checks"]["forbid"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (entry["name"].as_str().unwrap().to_owned(), regex::Regex::new(entry["pattern"].as_str().unwrap()).unwrap())
        })
        .collect()
}

#[test]
fn a_report_step_is_told_how_figures_are_written_and_checked_for_raw_ones() {
    let flow = add_number_format(STEP.to_owned(), Language::English);
    let document: Json = serde_saphyr::from_str(&flow).unwrap();
    let write = step(&document, "write");
    let system = write["prompt_template"][0]["text"].as_str().unwrap();
    assert!(system.starts_with("You write the report."), "{system}");
    assert!(system.contains(MARK) && system.contains("0.1773 is 17.73%"), "{system}");
    assert!(system.contains("2,600") && system.contains("USD 45,043"), "{system}");
    let names: Vec<&str> = write["revise"]["checks"]["forbid"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["raw_ratio", "raw_number"]);
    assert_eq!(write["revise"]["max_rounds"], 2);
    // A step that writes no report is not touched.
    assert!(step(&document, "other")["revise"].is_null());
    assert_eq!(step(&document, "other")["prompt_template"][0]["text"], "Say hello.");
}

#[test]
fn the_wording_follows_the_language_of_the_text() {
    let flow = add_number_format(STEP.to_owned(), Language::Indonesian);
    assert!(flow.contains("pemisah ribuan titik"), "{flow}");
    assert!(flow.contains("Tulis rasio sebagai persen"), "{flow}");
}

#[test]
fn nothing_is_added_twice() {
    let once = add_number_format(STEP.to_owned(), Language::English);
    assert_eq!(add_number_format(once.clone(), Language::English), once);
}

#[test]
fn the_checks_find_raw_figures_and_leave_written_ones() {
    let rules = patterns(&add_number_format(STEP.to_owned(), Language::English));
    let hits = |name: &str, text: &str| rules.iter().find(|(n, _)| n == name).unwrap().1.is_match(text);
    // What round 27's boxes said.
    for raw in [
        "CRM customer share 0.1773 and CRM sales share 0.1705.",
        "CRM sales change is down 0.1515.",
        "Indonesia has 0.19 of sales",
        "share (0,19)",
    ] {
        assert!(hits("raw_ratio", raw), "{raw}");
    }
    for raw in [
        "GMV local 4225942346.2.",
        "CRM sales of 45043.47 USD",
        "Indonesia has 2600 customers and 2987 orders",
        "11359 orders",
        "ended at 12345,5)",
    ] {
        assert!(hits("raw_number", raw), "{raw}");
    }
    // What a person writes.
    for good in [
        "CRM share is 17.73% and 0.45% of traffic",
        "Indonesia has 2,600 customers and USD 45,043 in sales",
        "In 2026 the 3rd campaign sent 1,250 emails",
        "Sales were up by 13% and ROAS 0.95x",
        "Indonesia (ID) reached 1999 users in 2025",
        "Revenue of 4,225,942,346 IDR, 10.19% up",
        "Mei 2026: 2.600 pelanggan dan 17,73%",
    ] {
        assert!(!hits("raw_ratio", good) && !hits("raw_number", good), "{good}");
    }
}

#[test]
fn a_step_that_is_revised_gets_the_time_of_every_round() {
    let flow = add_number_format(STEP.to_owned(), Language::English);
    let document: Json = serde_saphyr::from_str(&flow).unwrap();
    let write = step(&document, "write");
    // max_rounds 2: the answer and two revisions, each with the time of one call.
    assert_eq!(write["timeout_ms"], timeout_for(2, CALL_MS));
    assert_eq!(write["timeout_ms"], 360_000);
    // A limit the step has is the author's.
    let own = STEP.replace("      grounding:", "      timeout_ms: 90000\n      grounding:");
    let kept: Json = serde_saphyr::from_str(&add_number_format(own, Language::English)).unwrap();
    assert_eq!(step(&kept, "write")["timeout_ms"], 90_000);
}

#[test]
fn an_agent_built_with_the_checks_and_no_time_gets_the_time_at_its_next_change() {
    // Round 29's p1: `revise` with two rounds and the raw figure checks, no `timeout_ms`.
    let mut document: Json = serde_saphyr::from_str(&add_number_format(STEP.to_owned(), Language::English)).unwrap();
    for node in document["graph"]["nodes"].as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("timeout_ms");
    }
    let built_before = serde_saphyr::to_string(&document).unwrap();
    assert!(!built_before.contains("timeout_ms"), "{built_before}");
    let mended = add_number_format(built_before.clone(), Language::English);
    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    assert_eq!(step(&document, "write")["timeout_ms"], 360_000);
    assert_eq!(add_number_format(mended.clone(), Language::English), mended, "and only once");
}
