//! Stage 2 of item 370 in the builder's draft loop, with a scripted model: a change sent as a patch of steps, the
//! repair rounds that stop when the same problem comes back, and the build's cost limit that keeps the last draft.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;
use crate::storage::models::{AgentKind, NewAgent};

const APPROVAL_LOOP: &str = include_str!("../../fixtures/flows/approval_loop.yaml");
const INVALID_REFERENCE: &str = include_str!("../../fixtures/flows/invalid_reference.yaml");

fn builder_replaying(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["anthropic".into()],
    };
    (mock, builder)
}

fn fenced(yaml: &str) -> String {
    format!("Agent name: Broken\n```yaml\n{yaml}```\n")
}

/// A chat change answered with only the step it changes: the step is replaced by id, every other step stays.
#[tokio::test]
async fn a_change_sent_as_a_patch_replaces_only_its_step() {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Cafe offers".into(),
            kind: AgentKind::Task,
            description: "Send cafes an offer on WhatsApp after I approve each message.".into(),
            flow_yaml: APPROVAL_LOOP.into(),
        })
        .unwrap();
    let patch = r#"I made the message shorter.
```yaml
replace_steps:
  - id: draft_message
    type: llm
    title: Write a short message
    parent: each_cafe
    model:
      provider: anthropic
      name: claude-haiku-4-5
      completion_params: { temperature: 0.7, max_tokens: 300 }
    prompt_template:
      - role: system
        text: "You write short, friendly WhatsApp messages to small businesses. No more than 40 words."
      - role: user
        text: "Write a message to {{#each_cafe.item.name#}} ({{#each_cafe.item.address#}}) presenting this offer: {{#start.offer#}}"
```"#;
    let (mock, builder) = builder_replaying(vec![patch.to_owned()]);
    let revision =
        revise_agent_with_model(&db, &builder, &agent.id, "Make the message at most 40 words", &|_| {}).await.unwrap();
    assert_eq!(mock.requests().len(), 1, "one call: the patch applied and passed the checks");
    assert!(revision.agent.flow_yaml.contains("40 words"), "{}", revision.agent.flow_yaml);
    assert!(revision.agent.flow_yaml.contains("Send the WhatsApp message"), "the other steps stay");
    assert_eq!(revision.changed_step_ids, ["draft_message"]);
}

/// A patch that replaces a step that is not there with less than a step goes back as the problem of the round, and the
/// change asks again (a whole step under a new id is added, and a step to remove that is not there is already removed).
#[tokio::test]
async fn a_patch_that_does_not_apply_is_sent_back() {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Cafe offers".into(),
            kind: AgentKind::Task,
            description: "Send cafes an offer on WhatsApp after I approve each message.".into(),
            flow_yaml: APPROVAL_LOOP.into(),
        })
        .unwrap();
    let wrong = "```yaml\nreplace_steps:\n- id: no_such_step\n  title: Nothing\n```".to_owned();
    let (mock, builder) = builder_replaying(vec![wrong.clone(), wrong.clone(), wrong]);
    let error = revise_agent_with_model(&db, &builder, &agent.id, "Drop the extra step", &|_| {}).await.unwrap_err();
    assert!(matches!(error, AppError::DraftNotValid { .. }), "{error:?}");
    let requests = mock.requests();
    let repair = format!("{:?}", requests[1].messages.last().unwrap());
    assert!(repair.contains("no_such_step"), "the problem names the step: {repair}");
    assert!(repair.contains("replace_steps"), "a repair of a change offers a patch: {repair}");
}

/// Round 30's p1 spent six repair rounds on one problem. With example files (seven rounds allowed) the rounds now stop
/// when the same problem comes back after the targeted round: three calls, not eight.
#[tokio::test]
async fn the_same_problem_back_twice_stops_the_repair_rounds() {
    let db = Database::open_in_memory().unwrap();
    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("sales.csv");
    std::fs::write(&csv, "Country,GMV\nID,10\nPH,3\n").unwrap();
    let replies = vec![fenced(INVALID_REFERENCE); 8];
    let (mock, builder) = builder_replaying(replies);
    let request = BuildRequest {
        description: "Answer questions about our sales".into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };
    let error = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap_err();
    assert!(matches!(error, AppError::DraftNotValid { .. }), "{error:?}");
    // The first draft, one repair, the targeted repair, then the account of the failure.
    let calls = mock.requests().len();
    assert!(calls <= 4, "{calls} calls");
}

/// A repair round that would pass the build's limit is not started: the build keeps its last draft and says why.
#[tokio::test]
async fn the_cost_limit_keeps_the_last_draft() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(vec![fenced(INVALID_REFERENCE); 3]);
    let meter = build_spend::Meter::with_limits(1, 0);
    let request = BuildRequest { description: "Answer questions about our menu".into(), ..Default::default() };
    let built = build_spend::metered(meter.clone(), build_agent_with_model(&db, &builder, request, &|_| {})).await;
    let agent = built.expect("the last draft is kept");
    assert_eq!(mock.requests().len(), 1, "no repair round was paid");
    assert!(meter.limit_reached());
    let chat = format!("{:?}", db.list_builder_messages(&agent.id).unwrap());
    assert!(chat.contains("cost limit"), "{chat}");
}

const ROUND31_P2_FLOW: &str = include_str!("brief_check/fixtures/round31-p2-flow-t1.yaml");
const ROUND31_P2_FIX: &str = include_str!("brief_check/fixtures/round31-p2-fix-request.txt");

fn round31_p2_agent(db: &Database) -> Agent {
    db.create_agent(NewAgent {
        name: "Monthly CRM Channel Report".into(),
        kind: AgentKind::Task,
        description: "I want a monthly report on how our CRM channels performed. We have an Excel file with the numbers per country.".into(),
        flow_yaml: ROUND31_P2_FLOW.into(),
    })
    .unwrap()
}

/// Round 31 (defect A): the check's run of p2 failed at `numbers` with no `config/markets.csv` in its work folder. The
/// test runs now put the agent's rates there, as a real run has them in the agent's workspace.
#[test]
fn a_test_run_has_the_rates_of_the_agent_in_its_work_folder() {
    let db = Database::open_in_memory().unwrap();
    let agent = round31_p2_agent(&db);
    let root = tempfile::tempdir().unwrap();
    test_run::runner::put_rates(&db, &agent.id, ROUND31_P2_FLOW, root.path()).unwrap();
    assert!(!root.path().join(markets::PATH).exists(), "an agent without rates gets no file");

    let rates = "market,currency,usd_per_unit\nid,IDR,0.000061\nvn,VND,0.000039\n";
    crate::projects::built::save_markets(&db, &agent.id, rates).unwrap();
    test_run::runner::put_rates(&db, &agent.id, ROUND31_P2_FLOW, root.path()).unwrap();
    assert_eq!(std::fs::read_to_string(root.path().join(markets::PATH)).unwrap(), rates);

    let other = tempfile::tempdir().unwrap();
    test_run::runner::put_rates(&db, &agent.id, APPROVAL_LOOP, other.path()).unwrap();
    assert!(!other.path().join(markets::PATH).exists(), "a document that reads no rates gets none");
}

/// Round 31 (defect B): the check's fix request of p2 was answered by the app, "Where does the input data come
/// from?", with no model call, and taken for the builder's question. As a request of the app it now reaches the model.
#[tokio::test]
async fn the_fix_request_of_the_check_reaches_the_model() {
    let db = Database::open_in_memory().unwrap();
    let agent = round31_p2_agent(&db);
    // As a message of the person, the app asks about the data source itself (what round 31 met).
    let (person_mock, builder) = builder_replaying(vec![]);
    let as_typed = revise_agent_with_model(&db, &builder, &agent.id, ROUND31_P2_FIX, &|_| {}).await.unwrap();
    assert_eq!(person_mock.requests().len(), 0);
    assert!(as_typed.explanation.contains("Where does the input data come from"), "{}", as_typed.explanation);

    let reply = "No change: the rates file `config/markets.csv` is filled by the app before the run.";
    let (mock, builder) = builder_replaying(vec![reply.to_owned()]);
    // (The test has none of the agent's plugins, so what the model answers may not pass the checks: what matters here
    // is that the model, not the app, answers.)
    let from_the_app = revise_from_the_app(&db, &builder, &agent.id, ROUND31_P2_FIX, &|_| {}).await;
    assert!(!mock.requests().is_empty(), "the builder's model is asked");
    if let Ok(revision) = &from_the_app {
        assert!(!revision.explanation.contains("Where does the input data come from"), "{}", revision.explanation);
    }
    let sent = format!("{:?}", mock.requests()[0].messages);
    assert!(sent.contains("config/markets.csv"), "the request reached the model");
}

const ROUND32_P1_FLOW: &str = include_str!("brief_check/fixtures/round32-p1-flow-t1.yaml");

/// Round 32 (defect D): right after p1's build the deck's plugins were not installed, and the check could not run the
/// agent at all. The run now says which plugins it lacked, the check installs those the trial run may install, and
/// shows the steps of the others as what they would do.
#[tokio::test]
async fn the_check_installs_the_deck_plugins_and_previews_the_others() {
    use crate::agent_builder::brief_check::{config, run};
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Report CRM bulanan".into(),
            kind: AgentKind::Task,
            description: "Report CRM bulanan Aurora Run lima negara".into(),
            flow_yaml: ROUND32_P1_FLOW.into(),
        })
        .unwrap();
    let credentials = crate::credentials::CredentialStore::in_memory();
    let asked: std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>> = std::sync::Arc::default();
    let recorded = asked.clone();
    let install =
        move |names: Vec<String>| -> futures::future::BoxFuture<'static, Result<(), dry_run::InstallFailure>> {
            recorded.lock().unwrap().push(names);
            Box::pin(async { Err(dry_run::InstallFailure::NoService) })
        };
    let installable = config::config().installable_plugins.clone();
    let env = run::RunEnv {
        cheap_model_failures: &[],
        agent_model_retry: false,
        installable: &installable,
        install: &install,
        files: &[],
        models: None,
    };
    // An example file for each file input (their content is never read: the run stops before its first step).
    let trusted = crate::flow::TrustedHosts::none();
    let inputs =
        test_run::rewrite::plan(ROUND32_P1_FLOW, test_run::rewrite::Mode::Real, &trusted, None).unwrap().file_inputs;
    let folder = tempfile::tempdir().unwrap();
    let examples: Vec<String> = inputs
        .iter()
        .map(|name| {
            let path = folder.path().join(format!("{name}.xlsx"));
            std::fs::write(&path, b"x").unwrap();
            path.display().to_string()
        })
        .collect();
    let outcome = run::on_examples(
        &db,
        &credentials,
        &agent.id,
        ROUND32_P1_FLOW,
        &examples,
        "claude-haiku-5-5",
        &[],
        language::Language::Indonesian,
        &env,
    )
    .await;
    assert!(outcome.not_run.is_some(), "nothing can run in a test without plugins: {outcome:?}");
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "one install, of the plugins the trial may install: {asked:?}");
    for plugin in ["pptx-template", "text-compare"] {
        assert!(asked[0].contains(&plugin.to_owned()), "{plugin} is installed: {asked:?}");
    }
    assert!(!asked[0].contains(&"local-files".to_owned()), "local-files is not installed by the check: {asked:?}");

    let (install, preview) = run::to_install_or_preview(
        &["local-files".into(), "pptx-template".into(), "text-compare".into(), "duckdb".into()],
        &installable,
    );
    assert_eq!(install, ["pptx-template", "text-compare", "duckdb"]);
    assert_eq!(preview, ["local-files"]);

    // The previewed plugin's step becomes a preview of what it would write; the deck step stays a real step.
    let plan =
        test_run::rewrite::plan_previewing(ROUND32_P1_FLOW, test_run::rewrite::Mode::Real, &trusted, None, &preview)
            .unwrap();
    let role = |kind: &str| plan.steps.iter().find(|step| step.kind == kind).map(|step| step.role);
    assert_eq!(role("local-files.write_file"), Some(test_run::rewrite::Role::DryRun));
    assert_eq!(role("pptx-template.fill"), Some(test_run::rewrite::Role::Real));
    assert!(!plan.yaml.contains("local-files.write_file"), "the write is not run");
}

/// Opsi C: a chat change is offered the patch from its first request (round 32's p2 wrote the whole document, about
/// 18,800 tokens, on each of turns 2 to 5), and the reply format of a change asks for the steps it changes.
#[tokio::test]
async fn a_chat_change_is_offered_a_patch_from_its_first_request() {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Cafe offers".into(),
            kind: AgentKind::Task,
            description: "Send cafes an offer on WhatsApp after I approve each message.".into(),
            flow_yaml: APPROVAL_LOOP.into(),
        })
        .unwrap();
    let (mock, builder) = builder_replaying(vec![]);
    let _ = revise_agent_with_model(&db, &builder, &agent.id, "Make the message at most 40 words", &|_| {}).await;
    let first = &mock.requests()[0];
    let user = format!("{:?}", first.messages.last().unwrap());
    assert!(user.contains("replace_steps"), "the first request offers the patch");
    // The reply format ends the user message, so the system prompt is the build's (the provider's cache holds it).
    assert!(user.contains("only the steps you change"), "the reply format asks for the changed steps");
    let system = format!("{:?}", first.messages.first().unwrap());
    assert!(!system.contains("# Reply format"), "{system}");
}

/// Item 374's round 3 (R3): the check after turn 3 sent its fix request ("... the monthly period ...") through the
/// change, the change read it as a schedule and saved "the 1st of every month at 08:00" over the person's 2nd working
/// day. A request the app writes never touches the schedule; the same words typed by the person still do.
#[tokio::test]
async fn a_fix_request_of_the_check_leaves_the_persons_schedule_alone() {
    use crate::storage::models::{MissedRunPolicy, NewTrigger};
    let fix_request = include_str!("brief_check/fixtures/item374-r3-economy-fix-request.txt");
    assert!(
        schedule_change::requested(fix_request, language::Language::English).is_some(),
        "the request reads like a schedule"
    );
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Cafe offers".into(),
            kind: AgentKind::Task,
            description: "Send cafes an offer on WhatsApp after I approve each message.".into(),
            flow_yaml: APPROVAL_LOOP.into(),
        })
        .unwrap();
    db.create_trigger(
        NewTrigger {
            agent_id: agent.id.clone(),
            cron_expression: "0 0 8 W#2 * *".into(),
            timezone: "Asia/Jakarta".into(),
            missed_run_policy: MissedRunPolicy::Skip,
            inputs: serde_json::json!({}),
        },
        None,
    )
    .unwrap();
    let changed = APPROVAL_LOOP.replace("No more than 60 words.", "No more than 50 words.");
    assert_ne!(changed, APPROVAL_LOOP, "the fixture's prompt changed; update this test");
    let (_, builder) = builder_replaying(vec![fenced(&changed)]);
    revise_from_the_app(&db, &builder, &agent.id, fix_request, &|_| {}).await.unwrap();
    let saved = db.list_triggers(Some(&agent.id)).unwrap();
    assert_eq!(saved[0].cron_expression, "0 0 8 W#2 * *");
}
