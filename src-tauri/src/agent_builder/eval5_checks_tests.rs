//! The fifth retest's p1 draft through the whole build with a scripted model: what is sent back to
//! the model, and what the person is asked. No real model is called, so these show what the app
//! does around the answer, not how a real model words it.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;

const P1: &str = include_str!("eval5_fixtures/p1-eval5.yaml");

const P1_JOB: &str = "Tiap tanggal 3 jam 9 pagi saya perlu report CRM bulanan buat brand Aurora Run di lima negara. \
Total Email + WA harus sama dengan total CRM. Hasil akhirnya deck PowerPoint dengan layout sama kayak deck bulan \
lalu, plus file ringkasan temuan pengecekan angka.";

const DECK_QUESTION: &str =
    "Untuk deck bulan lalu, apakah aurora-mbr-2026-09.pptx memang template yang harus diisi lagi bulan ini?";

fn reply(flow: &str) -> String {
    format!(
        "Saya buat alurnya.\nQuestions:\n- {DECK_QUESTION}\n- Mau dikirim lewat mana: WhatsApp atau email?\n\
         Agent name: Laporan CRM\n```yaml\n{flow}```\n"
    )
}

/// The draft without the rule that compares a part with a part: what a model does when told to leave
/// it out because the other source is not known.
fn without_the_rule(flow: &str) -> String {
    let start = flow.find("    - id: mismatch_email_wa").unwrap();
    let end = flow[start..].find("    on_fail: output").unwrap() + start;
    format!("{}{}", &flow[..start], &flow[end..])
}

/// The repaired draft: without the rule, and without the "Saluran kirim" choice the recorded draft
/// asked at every run and no step read (`exact_work::unused_inputs` sends that back on its own).
fn repaired(flow: &str) -> String {
    let flow = without_the_rule(flow);
    let start = flow.find("    - variable: send_channel").unwrap();
    let end = flow[start..].find("  - id: read_crm_summary").unwrap() + start;
    format!("{}{}", &flow[..start], &flow[end..])
}

#[tokio::test]
async fn a_part_against_a_part_goes_back_and_the_person_is_asked_for_the_file_and_not_for_the_deck() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    let db = Database::open_in_memory().unwrap();
    let mock = Arc::new(MockModel::new(vec![MockModel::text(&reply(P1)), MockModel::text(&reply(&repaired(P1)))]));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into(), "azure-openai".into()],
    };
    let request = BuildRequest { description: P1_JOB.into(), kind: Some(AgentKind::Task), ..Default::default() };

    let built = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    crate::plugins::active::publish_catalog(None);

    let agent = built.unwrap();
    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "one repair round");
    let repair = requests[1].messages.last().unwrap().text();
    assert!(repair.contains("rule `mismatch_email_wa` says it checks the sum"), "{repair}");
    assert!(repair.contains("compares `facts.raw_totals.total_email` with `facts.raw_totals.total_wa`"), "{repair}");
    assert!(!agent.flow_yaml.contains("mismatch_email_wa"));
    let explanation = db.list_builder_messages(&agent.id).unwrap()[0].explanation.clone().unwrap();
    assert!(!explanation.contains("memang template"), "{explanation}");
    assert!(explanation.contains("Mau dikirim lewat mana"), "{explanation}");
    assert!(explanation.contains("Anda minta sebuah file hasil"), "{explanation}");
}
