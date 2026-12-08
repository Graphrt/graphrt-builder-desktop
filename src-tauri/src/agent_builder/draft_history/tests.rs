use super::*;

fn document(size: usize) -> String {
    format!("```yaml\nversion: \"1\"\n{}\n```", "  - id: step\n".repeat(size))
}

#[test]
fn only_the_documents_of_earlier_rounds_go_and_the_sentences_and_problems_stay() {
    let mut messages = vec![
        Message::system("rules"),
        Message::user("Build this agent."),
        Message::assistant(format!("I build it.\nAgent name: X\n{}", document(400))),
        Message::user("The problem: the table `a` does not exist."),
        Message::assistant(format!("I fixed the table.\n{}", document(400))),
        Message::user("The problem: a rule reads a key the facts lack."),
    ];
    let before: usize = messages.iter().map(|message| message.text().len()).sum();

    drop_earlier_drafts(&mut messages, 2);

    let after: usize = messages.iter().map(|message| message.text().len()).sum();
    assert!(after * 3 < before, "{before} -> {after}");
    assert!(
        messages[2].text().starts_with("I build it.\nAgent name: X\n```yaml\n# an earlier draft, left out"),
        "{}",
        messages[2].text()
    );
    assert!(
        messages[4].text().starts_with("I fixed the table.\n```yaml\n# an earlier draft"),
        "{}",
        messages[4].text()
    );
    assert_eq!(messages[3].text(), "The problem: the table `a` does not exist.");
    assert_eq!(messages[1].text(), "Build this agent.", "the request before the loop is never touched");
}

#[test]
fn a_reply_without_a_document_or_with_an_unclosed_fence_is_left_as_it_is() {
    let mut messages = vec![
        Message::user("x"),
        Message::assistant("Which sheet holds the targets?"),
        Message::user("y"),
        Message::assistant("```yaml\nversion: 1"),
    ];
    drop_earlier_drafts(&mut messages, 1);
    assert_eq!(messages[1].text(), "Which sheet holds the targets?");
    assert_eq!(messages[3].text(), "```yaml\nversion: 1");
}

#[test]
fn the_growth_of_a_build_is_flat_in_documents() {
    // Seven rounds of repair: without this each call carried every earlier document.
    let mut messages = vec![Message::user("Build this agent.")];
    let mut sizes = Vec::new();
    for round in 0..7 {
        drop_earlier_drafts(&mut messages, 1);
        messages.push(Message::assistant(format!("round {round}\n{}", document(400))));
        messages.push(Message::user(format!("problem {round}")));
        sizes.push(messages.iter().map(|message| message.text().len()).sum::<usize>());
    }
    let one_document = document(400).len();
    assert!(sizes[6] < sizes[0] + one_document / 2, "{sizes:?}");
}
