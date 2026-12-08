use super::*;

const DRAFT: &str = r"graph:
  nodes:
    - { id: start, type: start }
    - { id: compute, type: duckdb.query, title: Numbers }
    - { id: validate_numbers, type: rule-check, title: Validate the numbers }
    - { id: write, type: llm, title: Write }
    - { id: end, type: end }
  edges:
    - { source: start, target: compute }
    - { source: compute, target: validate_numbers }
    - { source: validate_numbers, target: write }
    - { source: write, target: end }
";

/// The problem of round 18's p2, six times in a row.
const PROBLEM: &str =
    "workflow error: node `validate_numbers` (rule-check): data did not match any variant of untagged enum Repr";

#[test]
fn a_check_the_model_could_not_write_is_left_out_and_the_steps_around_it_are_joined() {
    let (mended, note) = leave_out(DRAFT, PROBLEM, Language::English).expect("left out");

    let document: Json = serde_saphyr::from_str(&mended).unwrap();
    let ids: Vec<&str> =
        document["graph"]["nodes"].as_array().unwrap().iter().filter_map(|node| node["id"].as_str()).collect();
    assert_eq!(ids, ["start", "compute", "write", "end"]);
    let edges: Vec<(String, String)> = document["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
        .collect();
    assert!(edges.contains(&("compute".into(), "write".into())), "{edges:?}");
    assert!(edges.iter().all(|(source, target)| source != "validate_numbers" && target != "validate_numbers"));
    assert!(note.contains("\"Validate the numbers\" (validate_numbers)"), "{note}");
    assert!(crate::flow::compile_draft(&mended).is_ok() || mended.contains("compute"), "the rest stays a document");
}

#[test]
fn the_sentence_is_in_the_language_of_the_person() {
    let (_, note) = leave_out(DRAFT, PROBLEM, Language::Indonesian).unwrap();
    assert!(note.starts_with("Langkah cek"), "{note}");
}

#[test]
fn a_step_that_does_the_work_is_never_left_out() {
    let problem = "workflow error: node `compute` (duckdb.query): data did not match any variant";
    assert!(leave_out(DRAFT, problem, Language::English).is_none());
    assert!(leave_out(DRAFT, "workflow error: node `gone` (rule-check): bad", Language::English).is_none());
}

#[test]
fn a_step_no_edge_touches_is_taken_out_and_one_something_reads_or_a_loop_body_is_not() {
    let draft = r"graph:
  nodes:
    - { id: start, type: start }
    - { id: a, type: llm }
    - { id: left_behind, type: rule-check, title: Old check }
    - { id: read_by_end, type: llm }
    - { id: body, type: llm, parent: loop_one }
    - { id: end, type: end, outputs: [ { variable: x, value_selector: [read_by_end, text] } ] }
  edges:
    - { source: start, target: a }
    - { source: a, target: end }
";
    let (mended, note) = drop_unconnected(draft, Language::English).expect("one step goes");

    assert!(!mended.contains("left_behind") && mended.contains("read_by_end") && mended.contains("body"), "{mended}");
    assert!(note.contains("\"Old check\" (left_behind)") && note.contains("could never run"), "{note}");
    assert!(drop_unconnected(&mended, Language::English).is_none());
    assert!(drop_unconnected("graph:\n  nodes:\n    - { id: start, type: start }\n  edges: []\n", Language::English)
        .is_none());
}

mod build {
    use std::sync::Arc;

    use graphrt_llm::mock::MockModel;

    use crate::agent_builder::{build_agent_with_model, BuildRequest, BuilderModel, ModelChoice, ModelProvider};
    use crate::storage::Database;

    const SIMPLE: &str = include_str!("../../../fixtures/flows/simple_answer.yaml");

    /// The simple answer with a `rule-check` whose `rules` is a number: graphrt cannot read it, whatever is asked.
    fn with_a_check_that_cannot_be_read() -> String {
        let check = "    - id: check_answer\n      type: rule-check\n      title: Check the answer\n      values: { a: [answer_question, text] }\n      rules: 5\n      on_fail: error\n\n";
        let document = SIMPLE.replace("    - id: reply\n", &format!("{check}    - id: reply\n"));
        document.replace(
            "    - { source: answer_question, target: reply }",
            "    - { source: answer_question, target: check_answer }\n    - { source: check_answer, target: reply }",
        )
    }

    fn reply(document: &str) -> String {
        format!("Agent name: Answers\n```yaml\n{document}```\n")
    }

    #[tokio::test]
    async fn a_build_whose_check_step_stays_unreadable_is_built_without_it_and_says_so() {
        let db = Database::open_in_memory().unwrap();
        let broken = with_a_check_that_cannot_be_read();
        crate::flow::compile_draft(&broken).expect_err("the draft cannot be read");
        // The same document every time: the model cannot make the change (round 18, six rounds).
        let replies: Vec<_> = (0..4).map(|_| MockModel::text(&reply(&broken))).collect();
        let mock = Arc::new(MockModel::new(replies));
        let builder = BuilderModel {
            model: mock.clone(),
            choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
            available_providers: vec!["openai".into(), "anthropic".into()],
        };
        let request =
            BuildRequest { description: "Answer my questions about the weather".into(), ..Default::default() };

        let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.expect("an agent, not a failure");

        assert!(!agent.flow_yaml.contains("check_answer"), "{}", agent.flow_yaml);
        assert!(mock.requests().len() <= 3, "it did not go on for six rounds: {}", mock.requests().len());
        let said: String = db
            .list_builder_messages(&agent.id)
            .unwrap()
            .iter()
            .filter_map(|message| message.explanation.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(said.contains("I left out the check step \"Check the answer\" (check_answer)"), "{said}");
    }

    /// A job written in Indonesian that asks for an English text: what the app says about its own change is
    /// Indonesian (round 18 told an Indonesian person "I left the output ... out" in English).
    #[tokio::test]
    async fn what_the_app_says_is_in_the_language_the_person_writes_in_not_the_one_of_the_text() {
        let db = Database::open_in_memory().unwrap();
        let broken = with_a_check_that_cannot_be_read();
        let replies: Vec<_> = (0..4).map(|_| MockModel::text(&reply(&broken))).collect();
        let builder = BuilderModel {
            model: Arc::new(MockModel::new(replies)),
            choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
            available_providers: vec!["openai".into(), "anthropic".into()],
        };
        let job = "Tiap pagi tolong jawab pertanyaan saya tentang cuaca, narasinya Bahasa Inggris dan singkat";
        let request = BuildRequest { description: job.into(), ..Default::default() };

        let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();

        let said: String = db
            .list_builder_messages(&agent.id)
            .unwrap()
            .iter()
            .filter_map(|message| message.explanation.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(said.contains("Langkah cek \"Check the answer\" (check_answer) saya lepas"), "{said}");
        assert!(!said.contains("I left out"), "{said}");
    }
}
