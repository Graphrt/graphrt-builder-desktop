//! Whole chats with a scripted model about the questions asked before a build ([`ask_first`]): the question, the
//! answer and the agent that is built from both. No real model is called.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;

const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

const PIPELINE_JOB: &str = "Pipeline laporan bulanan bergaya MAP dengan QC: ambil data dari CRM dan data warehouse, \
                            bersihkan dan gabungkan, lakukan quality check (duplikat, nilai kosong, total tidak \
                            cocok), kalau QC gagal berhenti dan beri tahu saya, kalau lolos buat laporan PDF dan \
                            minta approval manager sebelum dikirim ke klien. Jalankan tiap tanggal 1 jam 8 pagi.";
const RATE_JOB: &str = "Pantau harga kurs USD ke IDR setiap hari jam 9 dan kirim email ke saya kalau kursnya di atas \
                        16.500.";

fn builder_replaying(replies: &[String]) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

fn draft_reply(name: &str) -> String {
    format!("Agen ini menjawab pertanyaan.\nAgent name: {name}\n```yaml\n{SIMPLE_ANSWER}```\n")
}

fn first_reply(db: &Database, agent: &Agent) -> String {
    db.list_builder_messages(&agent.id).unwrap().first().and_then(|message| message.explanation.clone()).unwrap()
}

fn step_ids(agent: &Agent) -> Vec<String> {
    flow::summarize_flow(&agent.flow_yaml).unwrap().steps.into_iter().map(|step| step.id).collect()
}

/// Builds `job` against the catalog of the rate and mail plugins with a model that would reply `replies`.
async fn built(db: &Database, job: &str, replies: &[String]) -> (Agent, Arc<MockModel>) {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::rates_catalog())));
    let (mock, builder) = builder_replaying(replies);
    let request = BuildRequest { description: job.into(), kind: Some(AgentKind::Task), ..Default::default() };
    let agent = build_agent_with_model(db, &builder, request, &|_| {}).await.unwrap();
    crate::plugins::active::publish_catalog(None);
    (agent, mock)
}

/// One chat message to `agent_id` against the same catalog.
async fn said(db: &Database, agent_id: &str, message: &str, replies: &[String]) -> (RevisionResult, Arc<MockModel>) {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::rates_catalog())));
    let (mock, builder) = builder_replaying(replies);
    let result = revise_agent_with_model(db, &builder, agent_id, message, &|_| {}).await.unwrap();
    crate::plugins::active::publish_catalog(None);
    (result, mock)
}

#[tokio::test]
async fn a_scheduled_job_with_no_source_is_asked_before_anything_is_built() {
    let db = Database::open_in_memory().unwrap();
    let (agent, mock) = built(&db, PIPELINE_JOB, &[draft_reply("Laporan bulanan")]).await;

    assert!(mock.requests().is_empty(), "no model is called to ask");
    assert!(step_ids(&agent).is_empty(), "no step is made on a guess: {:?}", step_ids(&agent));
    let reply = first_reply(&db, &agent);
    assert!(reply.starts_with("Sebelum agen ini saya buat, saya perlu jawabanmu dulu"), "{reply}");
    assert!(reply.contains("- Datanya diambil dari mana? Agen ini berjalan sendiri sesuai jadwal"), "{reply}");
    assert!(reply.contains("API, WhatsApp, email (Gmail atau Outlook), file (CSV/Excel), spreadsheet"), "{reply}");
    assert!(!reply.contains("menempelkannya"), "nothing is assumed meanwhile: {reply}");
    assert!(db.list_triggers(Some(&agent.id)).unwrap().is_empty(), "no schedule for an agent with no steps");
    assert!(ask_first::is_waiting(&db, &agent.id));
}

#[tokio::test]
async fn the_answer_builds_the_agent_that_waited_from_the_request_and_the_answer() {
    let db = Database::open_in_memory().unwrap();
    let (agent, _) = built(&db, PIPELINE_JOB, &[]).await;

    let answer = "CRM pakai HubSpot, warehouse di BigQuery";
    // The draft checks no data with the built-in steps: the QC check sends it back once, then gives up with a note
    // (soft, [`waivers::DATA_QC`]).
    let drafts = vec![draft_reply("Laporan Bulanan Klien"); 2];
    let (result, mock) = said(&db, &agent.id, answer, &drafts).await;

    assert_eq!(result.agent.id, agent.id, "the agent that waited is filled, no second agent");
    assert_eq!(db.list_agents().unwrap().len(), 1);
    assert_eq!(result.agent.name, "Laporan Bulanan Klien");
    assert_eq!(result.summary, "Agen dibuat dari jawabanmu");
    assert!(!step_ids(&result.agent).is_empty(), "{:?}", step_ids(&result.agent));
    assert!(!ask_first::is_waiting(&db, &agent.id));
    let request = mock.requests()[0].messages[1].text();
    assert!(request.contains("Build this agent."), "a build, not a change: {request}");
    assert!(request.contains("and they answered\n<<<\nCRM pakai HubSpot, warehouse di BigQuery\n>>>"), "{request}");
    assert!(request.contains("never with a pasted start input"), "{request}");
    assert!(!request.contains("the person pastes the data each run"), "{request}");
    let sent_back = mock.requests()[1].messages.last().map(|message| message.text()).unwrap_or_default();
    assert!(sent_back.contains("does not make them with the built-in steps"), "{sent_back}");
    // The schedule the job asked for is saved (turned off) now that the agent has steps.
    let [trigger] = db.list_triggers(Some(&agent.id)).unwrap().try_into().expect("one schedule");
    assert!(!trigger.enabled);
    assert!(!result.explanation.contains("Datanya diambil dari mana?"), "not asked again: {}", result.explanation);
    // The next message is an ordinary change.
    let retitled = draft_reply("Laporan Bulanan Klien").replace("Answer the question", "Jawab pertanyaan");
    let (changed, _) = said(&db, &agent.id, "Ubah judul langkahnya", &[retitled.clone(), retitled]).await;
    assert_ne!(changed.summary, "Agen dibuat dari jawabanmu");
}

#[tokio::test]
async fn an_email_with_no_account_is_asked_and_the_answer_names_the_plugin_to_the_builder() {
    let db = Database::open_in_memory().unwrap();
    let (agent, mock) = built(&db, RATE_JOB, &[draft_reply("Kurs")]).await;

    assert!(mock.requests().is_empty());
    let reply = first_reply(&db, &agent);
    assert!(
        reply.contains("- Email-nya dikirim dari akun mana? Pilihan: Gmail, Outlook atau Microsoft 365"),
        "{reply}"
    );
    // The rate needs no question: the job says what to read, and the plugin for it is found by the search.
    assert!(!reply.contains("Datanya diambil dari mana?"), "{reply}");

    let (result, mock) = said(&db, &agent.id, "Gmail", &[draft_reply("Pantau Kurs")]).await;
    let request = mock.requests()[0].messages[1].text();
    assert!(request.contains("Plugin `gmail-api`"), "the answer leads the plugin search: {request}");
    assert!(request.contains("send through the app they named"), "{request}");
    assert_eq!(result.agent.id, agent.id);
}

/// Item 378 (item 375's round): four jobs with example files spent their first turn on this question and were not
/// checked against the request. With the files the build goes on to the model, told not to guess the account.
#[tokio::test]
async fn a_job_with_example_files_is_drafted_and_the_model_is_told_not_to_pick_the_account() {
    let db = Database::open_in_memory().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let csv = folder.path().join("kurs.csv");
    std::fs::write(&csv, "tanggal,kurs\n2026-12-01,16400\n2026-12-02,16550\n").unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::mail_catalog(&[]))));
    let drafts = vec![draft_reply("Kurs"); 4];
    let (mock, builder) = builder_replaying(&drafts);
    let request = BuildRequest {
        description: RATE_JOB.into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };
    // (the scripted draft reads no file, so the build ends without an agent: what matters is that it was not held)
    let outcome = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    crate::plugins::active::publish_catalog(None);

    assert!(outcome.is_err(), "the scripted draft is refused");
    assert!(db.list_agents().unwrap().is_empty(), "no agent waits for an answer");
    let asked_to_the_model = mock.requests()[0].messages[1].text();
    assert!(
        asked_to_the_model.contains("Sending email: the job sends by email without saying from which account"),
        "{asked_to_the_model}"
    );
}

#[tokio::test]
async fn a_job_a_person_runs_and_a_job_that_names_its_source_are_built_at_once() {
    let db = Database::open_in_memory().unwrap();
    for job in [
        "Tulis balasan sopan untuk keluhan pelanggan yang saya tempel, dalam Bahasa Indonesia.",
        "Cek daftar tagihan pelanggan, cari yang lewat jatuh tempo, tulis draf pengingat. Jangan kirim ke mana pun.",
        "Tiap awal bulan, ambil data penjualan dari file CSV yang saya upload, hitung total per produk.",
    ] {
        let (agent, mock) = built(&db, job, &[draft_reply("Agen")]).await;
        assert_eq!(mock.requests().len(), 1, "{job}");
        assert!(!step_ids(&agent).is_empty(), "{job}");
        assert!(!ask_first::is_waiting(&db, &agent.id), "{job}");
    }
}

#[tokio::test]
async fn the_test_run_of_an_agent_that_waits_says_to_answer_first() {
    let db = Database::open_in_memory().unwrap();
    let (agent, _) = built(&db, PIPELINE_JOB, &[]).await;
    let credentials = crate::credentials::CredentialStore::in_memory();

    let report =
        test_run::test_agent(&db, &credentials, &agent.id, test_run::Mode::Fixture, &|_| {}, None).await.unwrap();

    assert_eq!(report.status, test_run::Status::NotRun);
    assert!(report.error.as_deref().unwrap().contains("jawab dulu pertanyaan di chat"), "{:?}", report.error);
}

/// Item 374: the answer to a question asked before the build is a build in the mode the person picked (the draft names
/// the mode's draft model, its repair the repair model), and the mode is kept with the agent for its later changes.
#[tokio::test]
async fn the_answer_builds_in_the_mode_picked_before_the_question_and_later_changes_keep_it() {
    let db = Database::open_in_memory().unwrap();
    let on_credit = |replies: &[String]| {
        let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
        let builder = BuilderModel {
            model: mock.clone(),
            choice: ModelChoice { provider: ModelProvider::Graphrt, name: "graphrt-auto".into() },
            available_providers: vec!["openai".into(), "graphrt".into()],
        };
        (mock, builder)
    };
    let models = |mock: &MockModel| mock.requests().iter().map(|request| request.model.clone()).collect::<Vec<_>>();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::rates_catalog())));

    let (_, builder) = on_credit(&[]);
    let request = BuildRequest {
        description: PIPELINE_JOB.into(),
        kind: Some(AgentKind::Task),
        mode: Some("economy".into()),
        ..Default::default()
    };
    let economy = build_modes::StageModels::of(build_modes::config(), Some("economy"));
    let agent = build_modes::in_mode(economy, build_agent_with_model(&db, &builder, request, &|_| {})).await.unwrap();
    assert!(ask_first::is_waiting(&db, &agent.id));

    // The answer comes as a chat message, outside any build: the mode comes from the waiting request.
    let (mock, builder) = on_credit(&vec![draft_reply("Laporan Bulanan Klien"); 2]);
    revise_agent_with_model(&db, &builder, &agent.id, "CRM pakai HubSpot, warehouse di BigQuery", &|_| {})
        .await
        .unwrap();
    assert_eq!(models(&mock), ["gemini-3.8-flash", "gemini-3.5-flash-lite"], "a build: draft, then its repair");
    assert_eq!(build_modes::saved_mode(&db, &agent.id).as_deref(), Some("economy"));

    let retitled = draft_reply("Laporan Bulanan Klien").replace("Answer the question", "Jawab pertanyaan");
    let (mock, builder) = on_credit(&[retitled.clone(), retitled]);
    revise_agent_with_model(&db, &builder, &agent.id, "Ubah judul langkahnya", &|_| {}).await.unwrap();
    assert!(models(&mock).iter().all(|model| model == "gemini-3.5-flash-lite"), "{:?}", models(&mock));
    crate::plugins::active::publish_catalog(None);
}
