use super::*;

/// The final drafts of the fifth retest: p1 (per country and per segment, one system sentence) and p2.
const P1: &str = include_str!("../eval5_fixtures/p1-eval5.yaml");
const P2: &str = include_str!("../eval5_fixtures/p2-eval5.yaml");

const P1_REQUEST: &str = "Narasinya Bahasa Inggris, per negara dan per segmen, gaya singkat dan yakin";
const P2_REQUEST: &str = "I want a monthly report on the CRM channels, numbers per country. Also use the raw \
                          transactions CSV to count customers per segment.";

fn user_text(flow: &str, step: &str) -> String {
    let document: Json = serde_saphyr::from_str(flow).unwrap();
    let nodes = document.pointer("/graph/nodes").unwrap().as_array().unwrap().clone();
    let node = nodes.into_iter().find(|node| node["id"] == step).unwrap();
    node["prompt_template"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["role"] == "user")
        .map(|message| message["text"].as_str().unwrap_or_default().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_units_are_read_from_the_request() {
    let names: Vec<&str> = units_asked(P1_REQUEST).iter().map(|unit| unit.english).collect();
    assert_eq!(names, ["country", "segment"]);
    let names: Vec<&str> =
        units_asked("tiap negara dan tiap segmen, per toko").iter().map(|unit| unit.english).collect();
    assert_eq!(names, ["country", "segment", "store"]);
    assert!(units_asked("a report of the countries and the segments").is_empty());
}

#[test]
fn p2_is_told_to_write_an_entry_for_each_segment_and_to_title_in_words() {
    let mended = add_entry_lines(P2.to_owned(), P2_REQUEST, Language::English);
    let text = user_text(&mended, "write_report");
    // The system text already names each country: only the segment is added.
    assert!(text.contains("Also write one entry for each segment, none left out."), "{text}");
    assert!(!text.contains("for each country and"), "{text}");
    assert!(text.contains("title in words (the country or segment spelled out), never a code or a label"), "{text}");
}

#[test]
fn p1_as_drafted_has_its_entries_and_title_and_only_gets_the_two_lines_about_countries_and_segments() {
    // Its user message already carried the coverage line with "Title each entry with a readable name".
    let mended = add_entry_lines(P1.to_owned(), P1_REQUEST, Language::English);
    let text = user_text(&mended, "write_narrative");
    assert!(!text.contains("Also write one entry"), "{text}");
    assert_eq!(text.matches("spell").count(), 1, "{text}");
    assert!(text.contains("right after that country's entry"), "{text}");
    assert!(text.contains("blocks of another brand"), "{text}");
    assert_eq!(add_entry_lines(mended.clone(), P1_REQUEST, Language::English), mended);
}

#[test]
fn p1_with_its_own_per_country_and_per_segment_only_gets_a_title_line() {
    // What the coverage line of the blocks leaves out once the system text covers the entries.
    let paragraph = user_text(P1, "write_narrative");
    let line_at = paragraph.find("Write one entry for each of these names").unwrap();
    let without_line = P1.replace(&paragraph[line_at..], "").replace("\n\n\n", "\n");
    let without_line = serde_saphyr::from_str::<Json>(&without_line).map(|_| without_line).unwrap();
    let mended = add_entry_lines(without_line, P1_REQUEST, Language::English);
    let text = user_text(&mended, "write_narrative");
    assert!(!text.contains("Also write one entry") && !text.contains("of these names"), "{text}");
    assert!(
        text.contains("(the country or segment spelled out), never a code or a label copied from a sheet."),
        "{text}"
    );
    // The status is told once to be plain sentences, with the advice only when the request asks for it.
    assert!(text.contains("(never a column name with an underscore)."), "{text}");
    assert!(text.ends_with("never a list of the checks that were done."), "{text}");
    let asking =
        add_entry_lines(P1.to_owned(), "per country, and end each part with a recommendation", Language::English);
    assert!(user_text(&asking, "write_narrative").contains("one sentence of concrete advice"));
}

#[test]
fn a_second_round_and_a_reworded_line_add_nothing() {
    let once = add_entry_lines(P2.to_owned(), P2_REQUEST, Language::English);
    assert_eq!(add_entry_lines(once.clone(), P2_REQUEST, Language::English), once);
    // The same in the other language: an English agent revised in Indonesian keeps one line.
    assert_eq!(add_entry_lines(once.clone(), "tiap negara dan tiap segmen", Language::Indonesian), once);
    let reworded =
        once.replace("Give each entry a title in words (the country or segment spelled out)", "Titles: readable name");
    assert_eq!(add_entry_lines(reworded.clone(), "per segment", Language::English).matches("Also write").count(), 1);
}

#[test]
fn the_sentence_is_in_the_language_asked() {
    let mended = add_entry_lines(P2.to_owned(), "laporan per negara dan per segmen", Language::Indonesian);
    let text = user_text(&mended, "write_report");
    assert!(text.contains("Tulis juga satu entri untuk setiap segmen, tidak ada yang terlewat."), "{text}");
    assert!(text.contains("judul berupa negara dan segmen yang dieja lengkap"), "{text}");
}

#[test]
fn a_step_that_writes_no_titled_items_or_reads_no_data_is_left_alone() {
    let flat = P2.replace("title:\n                    type: string", "label:\n                    type: string");
    assert_eq!(add_entry_lines(flat.clone(), P2_REQUEST, Language::English), flat);
    let none = "graph:\n  nodes:\n    - { id: start, type: start }\n";
    assert_eq!(add_entry_lines(none.to_owned(), P2_REQUEST, Language::English), none);
}
