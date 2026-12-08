use super::*;
use crate::agent_builder::file_structure::SlideFacts;

fn paragraph(words: usize) -> String {
    let mut text = String::from("Sales rose 4% in October. ");
    text.push_str(&"word ".repeat(words.saturating_sub(5)));
    text.push_str("done. Next.");
    text
}

fn deck() -> DeckFacts {
    DeckFacts {
        slides: vec![
            SlideFacts { number: 1, title: Some("Title".into()), texts: vec!["Title".into()], tables: Vec::new() },
            SlideFacts {
                number: 2,
                title: Some("ID".into()),
                texts: vec!["ID".into(), paragraph(60), "Source: CRM".into()],
                tables: Vec::new(),
            },
            SlideFacts {
                number: 3,
                title: Some("PH".into()),
                texts: vec!["PH".into(), paragraph(44)],
                tables: Vec::new(),
            },
        ],
    }
}

const FLOW: &str = r"
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: deck, type: file, label: Last month's deck (last-month.pptx) }
    - id: write
      type: llm
      prompt_template:
        - { role: system, text: 'You write the report.' }
    - id: fill
      type: pptx-template.fill
      template: 'uploads/{{#start.deck#}}'
      values:
        items: '{{#write.structured_output.items#}}'
";

fn files() -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "last-month.pptx".into(),
        deck_facts: Some(deck()),
        deck_marks: Some(Vec::new()),
        ..ExampleFileInfo::default()
    }]
}

#[test]
fn the_limit_is_the_longest_narrative_paragraph_and_a_quarter_more() {
    let longest = paragraph(60).split_whitespace().count();
    assert_eq!(word_limit(&deck()), Some((longest * 5).div_ceil(4).div_ceil(5) * 5));
    let mut none = deck();
    none.slides.truncate(1);
    assert_eq!(word_limit(&none), None);
}

#[test]
fn the_narrative_step_is_told_the_limit_once_in_the_language_of_the_job() {
    let told = add_word_limit(FLOW.to_owned(), &files(), Language::English);
    let limit = word_limit(&deck()).unwrap();
    assert!(told.contains(&format!("at most {limit} words")), "{told}");
    assert_eq!(add_word_limit(told.clone(), &files(), Language::English).matches(MARK).count(), 1);
    assert!(add_word_limit(FLOW.to_owned(), &files(), Language::Indonesian)
        .contains(&format!("paling banyak {limit} kata")));
}

#[test]
fn nothing_changes_without_a_deck_with_narrative() {
    assert_eq!(add_word_limit(FLOW.to_owned(), &[], Language::English), FLOW);
}
