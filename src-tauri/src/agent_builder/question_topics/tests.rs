use super::*;

#[test]
fn the_mark_of_a_known_subject_is_taken_off_and_any_other_bracket_is_the_questions() {
    assert_eq!(
        split("[currency] Which currency do the sales use?"),
        (Some("currency".into()), "Which currency do the sales use?".into())
    );
    assert_eq!(split("[Scope]   Which brand?").0.as_deref(), Some("scope"));
    assert_eq!(split("[draft] Which one?"), (None, "[draft] Which one?".into()));
    assert_eq!(split("Which currency?"), (None, "Which currency?".into()));
}

#[test]
fn a_builder_question_about_a_subject_the_app_asked_about_is_left_out() {
    // Round 20, first reply: the app asked about the money of the file, and the builder asked about it again.
    let (questions, subjects) = unmarked(vec![
        "[currency] Which currency do the sales in the transactions file use?".into(),
        "[deck] Which number goes in which slide?".into(),
        "Which month does the report cover?".into(),
    ]);
    assert_eq!(questions.len(), 3);

    let kept = without_asked(questions, &subjects, &["currency"]);

    assert_eq!(kept, ["Which number goes in which slide?", "Which month does the report cover?"]);
}

#[test]
fn nothing_goes_when_the_app_asked_nothing_or_the_builder_marked_nothing() {
    let (questions, subjects) = unmarked(vec!["Which currency?".into()]);
    assert_eq!(without_asked(questions.clone(), &subjects, &["currency"]), questions);
    let (marked, subjects) = unmarked(vec!["[currency] Which currency?".into()]);
    assert_eq!(without_asked(marked.clone(), &subjects, &[]), marked);
}
