use super::*;
use crate::agent_builder::file_structure::{DeckFacts, SlideFacts};

const PARAGRAPH_ID: &str =
    "Indonesia converted 486 customers, 18.2% of all customers, and drove USD 53,088 in sales, up 4% on last month. \
Email brought most of the sales while WhatsApp had the better conversion rate. \
Keep the winback flow running and test a second WhatsApp send for dormant customers.";
const PARAGRAPH_PH: &str = "The Philippines converted 212 customers, 12.1% of all customers, and drove USD 21,400 in sales, down 3% on last month. \
Email carried the month while WhatsApp was not used. \
Add one WhatsApp campaign to the loyalty segment before the next payday.";

fn slide(number: usize, title: &str, texts: &[&str]) -> SlideFacts {
    SlideFacts {
        number,
        title: Some(title.to_owned()),
        texts: std::iter::once(title.to_owned()).chain(texts.iter().map(|text| (*text).to_owned())).collect(),
        tables: Vec::new(),
    }
}

fn deck() -> DeckFacts {
    DeckFacts {
        slides: vec![
            slide(1, "Monthly report", &["September 2026"]),
            slide(2, "Aurora Run ID", &["Overall performance:", PARAGRAPH_ID, "Source: CRM export"]),
            slide(3, "Aurora Run ID tables", &["Total 5 107,725 46.23%"]),
            slide(4, "Aurora Run PH", &["Overall performance:", PARAGRAPH_PH]),
        ],
    }
}

fn files() -> Vec<ExampleFileInfo> {
    vec![ExampleFileInfo {
        name: "last-month.pptx".into(),
        deck_facts: Some(deck()),
        deck_marks: Some(Vec::new()),
        ..ExampleFileInfo::default()
    }]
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
        - { role: user, text: 'Facts: {{#numbers.data.value#}}' }
    - id: fill
      type: pptx-template.fill
      template: 'uploads/{{#start.deck#}}'
      values:
        items: '{{#write.structured_output.items#}}'
";

#[test]
fn the_examples_are_narrative_paragraphs_of_different_slides() {
    let examples = examples_of(&deck());

    assert_eq!(examples.len(), 2, "{examples:?}");
    assert!(
        examples[0].starts_with("Indonesia converted") && examples[1].starts_with("The Philippines"),
        "{examples:?}"
    );
}

#[test]
fn labels_captions_and_table_rows_are_no_examples() {
    let mut only_short = deck();
    only_short.slides.retain(|slide| slide.number != 2 && slide.number != 4);
    assert!(examples_of(&only_short).is_empty());
}

#[test]
fn a_paragraph_with_a_contact_is_never_an_example() {
    let mut with_email = deck();
    with_email.slides[1].texts[2] = format!("{PARAGRAPH_ID} Write to ana@example.test.");
    let examples = examples_of(&with_email);
    assert_eq!(examples.len(), 1);
    assert!(examples[0].starts_with("The Philippines"));
}

#[test]
fn the_narrative_step_is_told_the_style_once() {
    let told = add_style_examples(FLOW.to_owned(), &files(), Language::English);
    let again = add_style_examples(told.clone(), &files(), Language::English);

    assert!(told.contains(MARK) && told.contains("Indonesia converted 486 customers"), "{told}");
    assert!(told.contains("Never copy a name, a figure or a claim"), "{told}");
    assert_eq!(told.matches(MARK).count(), 1);
    assert_eq!(again.matches(MARK).count(), 1);
}

#[test]
fn the_instruction_is_in_the_language_of_the_person() {
    let told = add_style_examples(FLOW.to_owned(), &files(), Language::Indonesian);
    assert!(told.contains("Ikuti gaya paragraf berikut"), "{told}");
}

#[test]
fn a_flow_without_a_narrative_step_or_a_deck_stays_as_it_is() {
    assert_eq!(add_style_examples(FLOW.to_owned(), &[], Language::English), FLOW);
    let no_items = FLOW.replace("structured_output.items", "structured_output.summary");
    assert_eq!(add_style_examples(no_items.clone(), &files(), Language::English), no_items);
}
