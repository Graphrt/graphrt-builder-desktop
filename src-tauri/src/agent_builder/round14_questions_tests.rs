//! The faults of the fourteenth round (gpt-5.4-mini, `/tmp/builder-adv-eval-loop/round-14`) replayed from what the
//! round left. No model is called.

use super::*;

/// What p1's builder said in its first turn, with its four questions.
const P1_TURN1: &str = include_str!("round14_fixtures/p1-turn1-reply.md");
const P1_BRIEF: &str = "Tiap tanggal 3 jam 9 pagi saya perlu report CRM bulanan buat brand Aurora Run di lima negara. \
    Sebelum disimpan dan dikirim ke tim, saya mau baca dan setujui dulu.";

fn questions_of_p1() -> Vec<String> {
    P1_TURN1.lines().filter_map(|line| line.strip_prefix("- ")).map(str::to_owned).collect()
}

#[test]
fn the_question_p1_answered_itself_is_not_asked_and_the_ones_that_need_the_person_stay() {
    let asked = questions_of_p1();
    assert_eq!(asked.len(), 4, "{asked:?}");

    let kept = derivable_questions::without_derivable(asked, P1_BRIEF);

    assert_eq!(kept.len(), 3, "{kept:?}");
    assert!(kept.iter().all(|question| !question.contains("Saya asumsikan")), "{kept:?}");
    assert!(kept[0].starts_with("Kolom `DF`"), "the brands are the person's to choose: {kept:?}");
}
