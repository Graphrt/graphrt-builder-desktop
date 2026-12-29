use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use super::fixture::{sample_of_schema, source_sample};
use super::language::Language;
use super::rewrite::{plan, Mode, Role};
use super::runner::{execute, Ended, Setup};
use super::*;
use crate::flow::TrustedHosts;

/// Reads orders from an API, writes a reminder with a model, asks first, then posts it.
const REMINDERS: &str = r#"
version: "1"
name: reminders
env:
  - { name: API_TOKEN, type: secret }
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: month, type: text-input, required: true, label: Month }
    - id: fetch
      type: http-request
      title: Read the orders
      method: get
      url: "https://api.example.invalid/orders?month={{#start.month#}}"
      headers: "Authorization: Bearer {{#env.API_TOKEN#}}"
    - id: write
      type: llm
      title: Write the reminder
      model: { provider: anthropic, name: claude-sonnet-4-5 }
      prompt_template:
        - { role: user, text: "Remind {{#fetch.json.items.0.name#}} about {{#fetch.json.items.0.amount#}}" }
    - id: ask
      type: human-input
      title: Ask before sending
      prompt: "Send this?\n\n{{#write.text#}}"
      actions:
        - { id: send, title: Send }
        - { id: cancel, title: Cancel }
    - id: post
      type: http-request
      title: Post the reminder
      method: post
      url: "https://api.example.invalid/reminders"
      headers: "Authorization: Bearer {{#env.API_TOKEN#}}"
      body: { type: json, data: '{"text": "{{#write.text#}}", "to": "{{#fetch.json.items.0.name#}}"}' }
    - id: end
      type: end
      outputs:
        - { variable: reminder, value_selector: [write, text] }
  edges:
    - { source: start, target: fetch }
    - { source: fetch, target: write }
    - { source: write, target: ask }
    - { source: ask, target: post, handle: send }
    - { source: post, target: end }
"#;

fn no_hosts() -> TrustedHosts {
    TrustedHosts::none()
}

fn nodes_of(yaml: &str) -> Vec<Json> {
    let document: Json = serde_saphyr::from_str(yaml).unwrap();
    document["graph"]["nodes"].as_array().unwrap().clone()
}

fn edges_of(yaml: &str) -> Vec<(String, String, Option<String>)> {
    let document: Json = serde_saphyr::from_str(yaml).unwrap();
    document["graph"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            (
                edge["source"].as_str().unwrap().to_owned(),
                edge["target"].as_str().unwrap().to_owned(),
                edge.get("handle").and_then(Json::as_str).map(str::to_owned),
            )
        })
        .collect()
}

fn node<'a>(nodes: &'a [Json], id: &str) -> &'a Json {
    nodes.iter().find(|node| node["id"] == id).unwrap_or_else(|| panic!("no step {id}"))
}

fn role(plan: &rewrite::Plan, id: &str) -> Role {
    plan.steps.iter().find(|step| step.id == id).unwrap().role
}

#[test]
fn a_step_that_sends_is_replaced_by_its_preview_in_both_modes() {
    for mode in [Mode::Fixture, Mode::Real] {
        let plan = plan(REMINDERS, mode, &no_hosts(), None).unwrap();
        assert_eq!(role(&plan, "post"), Role::DryRun, "{mode:?}");
        let nodes = nodes_of(&plan.yaml);
        let post = node(&nodes, "post");
        assert_eq!(post["type"], "template-transform", "{mode:?}: nothing is sent");
        let template = post["template"].as_str().unwrap();
        assert!(template.contains("https://api.example.invalid/reminders"), "{template}");
        // The secret in the headers never reaches the preview.
        assert!(!template.contains("API_TOKEN") && !post.to_string().contains("env.API_TOKEN"), "{post}");
    }
}

#[test]
fn an_approval_goes_on_along_the_branch_that_sends() {
    let plan = plan(REMINDERS, Mode::Fixture, &no_hosts(), None).unwrap();
    assert_eq!(role(&plan, "ask"), Role::Approval);
    let edges = edges_of(&plan.yaml);
    assert!(edges.contains(&("ask".into(), "post".into(), None)), "{edges:?}");
    assert!(edges.iter().all(|(_, _, handle)| handle.is_none()), "no branch is left: {edges:?}");
}

/// An approval whose two ways meet again in a step that joins them (item 378's uc09: a report saved after "approve",
/// a status for "skip").
const APPROVAL_THAT_JOINS: &str = r#"
version: "1"
name: report
graph:
  nodes:
    - { id: start, type: start, variables: [] }
    - { id: facts, type: template-transform, template: "facts" }
    - id: ask
      type: human-input
      title: Save the report?
      prompt: "Save it?"
      actions:
        - { id: approve, title: Save, outcome: approve }
        - { id: skip, title: Skip, outcome: reject }
    - { id: saved, type: template-transform, template: "saved" }
    - { id: skipped, type: template-transform, template: "skipped" }
    - id: status
      type: variable-aggregator
      variables:
        - [saved, output]
        - [skipped, output]
    - id: end
      type: end
      outputs:
        - { variable: status, value_selector: [status, output] }
  edges:
    - { source: start, target: facts }
    - { source: facts, target: ask }
    - { source: ask, target: saved, handle: approve }
    - { source: ask, target: skipped, handle: skip }
    - { source: saved, target: status }
    - { source: skipped, target: status }
    - { source: status, target: end }
"#;

#[test]
fn the_way_an_approval_does_not_take_is_cut_off_so_the_step_that_joins_the_ways_does_not_wait_for_it() {
    let plan = plan(APPROVAL_THAT_JOINS, Mode::Real, &no_hosts(), None).unwrap();
    let edges = edges_of(&plan.yaml);
    assert!(edges.contains(&("ask".into(), "saved".into(), None)), "{edges:?}");
    assert!(
        !edges.iter().any(|(source, target, _)| source == "skipped" || target == "skipped"),
        "the skipped way has no edge in or out: {edges:?}"
    );
    // The aggregator still reads the step, so the document compiles; it just never runs.
    assert!(nodes_of(&plan.yaml).iter().any(|node| node["id"] == "skipped"));
    assert!(edges.contains(&("saved".into(), "status".into(), None)), "{edges:?}");
}

#[test]
fn fixture_mode_replaces_reads_and_models_and_real_mode_keeps_them() {
    let fixture = plan(REMINDERS, Mode::Fixture, &no_hosts(), Some(Kind::Api)).unwrap();
    assert_eq!(role(&fixture, "fetch"), Role::Fixture);
    assert_eq!(role(&fixture, "write"), Role::Fixture);
    let nodes = nodes_of(&fixture.yaml);
    assert!(nodes.iter().all(|node| node["id"] != "fetch"), "the read is taken out");
    assert_eq!(node(&nodes, "write")["model"]["provider"], rewrite::FIXTURE_PROVIDER);
    // The steps after the read now read the sample, built from what they read of it.
    let prompt = node(&nodes, "write")["prompt_template"][0]["text"].as_str().unwrap();
    assert!(prompt.contains("{{#start.fixture_fetch.items.0.name#}}"), "{prompt}");
    let (_, sample) = fixture.inputs.iter().find(|(name, _)| name == "fixture_fetch").unwrap();
    assert_eq!(sample["items"][0]["name"], "Contoh Nama");
    assert_eq!(sample["items"][0]["amount"], 100);
    let edges = edges_of(&fixture.yaml);
    assert!(edges.contains(&("start".into(), "write".into(), None)), "{edges:?}");
    // The secret only the read used is no longer asked for.
    assert!(!fixture.yaml.contains("API_TOKEN"), "{}", fixture.yaml);

    // Real: the model is the agent's own; a lookup carrying values to a host not trusted stays on its sample.
    let real = plan(REMINDERS, Mode::Real, &no_hosts(), None).unwrap();
    assert_eq!(role(&real, "fetch"), Role::Fixture);
    assert_eq!(role(&real, "write"), Role::Real);
    let trusted = TrustedHosts::from_entries(["api.example.invalid"]);
    let real = plan(REMINDERS, Mode::Real, &trusted, None).unwrap();
    assert_eq!(role(&real, "fetch"), Role::Real, "a lookup on a trusted host is made for real");
    let nodes = nodes_of(&real.yaml);
    assert_eq!(node(&nodes, "write")["model"]["provider"], "anthropic");
    assert_eq!(node(&nodes, "fetch")["type"], "http-request");
    assert_eq!(role(&real, "post"), Role::DryRun, "nothing is sent for real either");
}

#[test]
fn the_sample_of_a_source_follows_what_is_read_or_the_source_named() {
    let reads = vec![vec!["rows".to_owned(), "0".to_owned(), "email".to_owned()], vec!["total".to_owned()]];
    let sample = source_sample(&reads, None);
    assert_eq!(sample["rows"][0]["email"], "pelanggan@contoh.id");
    assert_eq!(sample["total"], 100);
    let whole = source_sample(&[], Some(Kind::Whatsapp));
    assert!(whole["items"][0]["text"].is_string() && whole["items"][0]["from"].is_string(), "{whole}");
    let email = source_sample(&[], Some(Kind::Email));
    assert!(email["items"][0]["subject"].is_string(), "{email}");
}

#[test]
fn a_sample_has_the_shape_of_its_schema() {
    let schema = json!({
        "type": "object",
        "properties": {
            "score": { "type": "number" },
            "tags": { "type": "array", "items": { "type": "string" } },
            "kind": { "enum": ["a", "b"] },
            "ok": { "type": "boolean" },
            "country": { "type": "string" }
        }
    });
    let sample = sample_of_schema(&schema);
    // Round 33's replay: `country` has `count` in it, and a number broke the schema of the step.
    assert!(sample["country"].is_string(), "{sample}");
    assert_eq!(sample["score"], 1);
    assert_eq!(sample["tags"].as_array().unwrap().len(), 1);
    assert_eq!(sample["kind"], "a");
    assert_eq!(sample["ok"], true);
}

fn database() -> Database {
    Database::open_in_memory().unwrap()
}

/// A test on fixtures goes to the end with no network, no key and no model call, and says what it would send.
#[tokio::test]
async fn a_fixture_test_runs_the_agent_and_previews_what_it_would_send() {
    let db = database();
    let trusted = no_hosts();
    let plan = plan(REMINDERS, Mode::Fixture, &trusted, Some(Kind::Api)).unwrap();
    let credentials = CredentialStore::in_memory();
    let setup = Setup {
        db: &db,
        credentials: &credentials,
        mode: Mode::Fixture,
        trusted_hosts: &trusted,
        example_paths: &[],
        agent_id: None,
        models: None,
        language: Language::English,
    };
    let execution = execute(&plan, &setup).await;
    assert_eq!(execution.ended, Ended::Succeeded, "{execution:?}");
    assert_eq!(execution.model_calls, 0, "the fixture model costs nothing");
    let report = report_of(&plan, &execution, Mode::Fixture, Some(Kind::Api), Language::English);
    assert_eq!(report.status, Status::Passed);
    assert_eq!(report.input_source.as_deref(), Some("API"));
    assert_eq!(report.output.len(), 1, "{report:?}");
    assert!(report.output[0].text.contains("Sample answer"), "{:?}", report.output);
    assert_eq!(report.would_send.len(), 1, "{report:?}");
    let preview = &report.would_send[0].preview;
    assert!(preview.contains("https://api.example.invalid/reminders"), "{preview}");
    assert!(preview.contains("Sample answer"), "the message it would send is shown: {preview}");
    assert!(preview.contains("Contoh Nama"), "{preview}");
    let states: Vec<(&str, StepState)> = report.steps.iter().map(|step| (step.id.as_str(), step.state)).collect();
    assert_eq!(
        states,
        [
            ("fetch", StepState::Fixture),
            ("write", StepState::Fixture),
            ("ask", StepState::ApprovalSkipped),
            ("post", StepState::DryRun)
        ]
    );
}

/// A step that fails is reported with its error, and the steps after it as not reached.
const BROKEN: &str = r#"
version: "1"
name: broken
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: name, type: text-input, required: true, label: Name }
    - id: shape
      type: template-transform
      title: Shape the greeting
      template: "{{ not_a_function() }}"
      variables: []
    - id: write
      type: llm
      title: Write the greeting
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "Greet {{#shape.output#}}" }
    - id: end
      type: end
      outputs: [ { variable: greeting, value_selector: [write, text] } ]
  edges:
    - { source: start, target: shape }
    - { source: shape, target: write }
    - { source: write, target: end }
"#;

#[tokio::test]
async fn a_failing_step_is_reported_with_the_steps_not_reached() {
    let db = database();
    let trusted = no_hosts();
    let credentials = CredentialStore::in_memory();
    let setup = Setup {
        db: &db,
        credentials: &credentials,
        mode: Mode::Fixture,
        trusted_hosts: &trusted,
        example_paths: &[],
        agent_id: None,
        models: None,
        language: Language::Indonesian,
    };
    let plan = plan(BROKEN, Mode::Fixture, &trusted, None).unwrap();
    let execution = execute(&plan, &setup).await;
    assert!(matches!(&execution.ended, Ended::Failed { id, .. } if id == "shape"), "{execution:?}");
    let report = report_of(&plan, &execution, Mode::Fixture, None, Language::Indonesian);
    assert_eq!(report.status, Status::Failed);
    assert!(report.error.as_deref().unwrap().starts_with("Langkah \"Shape the greeting\" gagal"), "{report:?}");
    let states: Vec<StepState> = report.steps.iter().map(|step| step.state).collect();
    assert_eq!(states, [StepState::Failed, StepState::NotReached]);
    assert!(report.steps[0].note.is_some());
    assert!(is_fixable(&plan, &execution, Mode::Fixture));
}

fn report(status: Status, error: Option<&str>) -> TestRunReport {
    TestRunReport {
        mode: Mode::Fixture,
        status,
        input_source: None,
        output: Vec::new(),
        steps: Vec::new(),
        would_send: Vec::new(),
        error: error.map(str::to_owned),
        fix_attempts: 0,
        fixes: Vec::new(),
        model_calls: ModelCalls::default(),
        agent_version: 0,
    }
}

#[tokio::test]
async fn a_passing_test_asks_the_builder_for_nothing() {
    let fixes = AtomicUsize::new(0);
    let result = run_with_fixes(
        || async { (report(Status::Passed, None), false) },
        |_| async {
            fixes.fetch_add(1, Ordering::SeqCst);
            Some("changed".to_owned())
        },
        Language::English,
    )
    .await;
    assert_eq!((result.status, result.fix_attempts, fixes.load(Ordering::SeqCst)), (Status::Passed, 0, 0));
    assert_eq!(result.model_calls.builder, 0);
}

#[tokio::test]
async fn the_builder_fixes_a_failing_test_and_the_second_run_passes() {
    let runs = AtomicUsize::new(0);
    let requests = std::sync::Mutex::new(Vec::new());
    let result = run_with_fixes(
        || async {
            if runs.fetch_add(1, Ordering::SeqCst) == 0 {
                (report(Status::Failed, Some("The step \"Write\" failed: boom")), true)
            } else {
                (report(Status::Passed, None), true)
            }
        },
        |request| {
            requests.lock().unwrap().push(request);
            async { Some("Changed 1 step".to_owned()) }
        },
        Language::English,
    )
    .await;
    assert_eq!(result.status, Status::Passed);
    assert_eq!((result.fix_attempts, result.fixes.clone()), (1, vec!["Changed 1 step".to_owned()]));
    assert_eq!(result.model_calls.builder, 1);
    assert!(requests.lock().unwrap()[0].contains("boom"), "the builder is told what failed");
}

#[tokio::test]
async fn the_builder_fixes_at_most_twice_and_the_last_result_is_shown_as_it_is() {
    let runs = AtomicUsize::new(0);
    let result = run_with_fixes(
        || async {
            let attempt = runs.fetch_add(1, Ordering::SeqCst);
            (report(Status::Failed, Some(&format!("failure {attempt}"))), true)
        },
        |_| async { Some("tried".to_owned()) },
        Language::Indonesian,
    )
    .await;
    assert_eq!(runs.load(Ordering::SeqCst), 3, "one test and one after each fix");
    assert_eq!((result.status, result.fix_attempts), (Status::Failed, MAX_FIXES));
    assert_eq!(result.error.as_deref(), Some("failure 2"));
    assert_eq!(result.model_calls.builder, 2);
}

#[tokio::test]
async fn nothing_is_fixed_when_the_builder_changed_nothing_or_no_change_can_help() {
    let runs = AtomicUsize::new(0);
    let unchanged = run_with_fixes(
        || async {
            runs.fetch_add(1, Ordering::SeqCst);
            (report(Status::Failed, Some("x")), true)
        },
        |_| async { None },
        Language::English,
    )
    .await;
    assert_eq!((runs.load(Ordering::SeqCst), unchanged.fix_attempts, unchanged.status), (1, 0, Status::Failed));

    let not_fixable = run_with_fixes(
        || async { (report(Status::Failed, Some("401 from the API")), false) },
        |_| async { Some("never".to_owned()) },
        Language::English,
    )
    .await;
    assert_eq!((not_fixable.fix_attempts, not_fixable.model_calls.builder), (0, 0));
}

#[test]
fn a_real_run_does_not_ask_the_builder_to_fix_a_read_that_failed() {
    let trusted = TrustedHosts::from_entries(["api.example.invalid"]);
    let plan = plan(REMINDERS, Mode::Real, &trusted, None).unwrap();
    let failed = |id: &str| Execution {
        ended: Ended::Failed { id: id.to_owned(), error: "boom".to_owned() },
        succeeded: Vec::new(),
        outputs: Default::default(),
        model_calls: 0,
        missing_plugins: Vec::new(),
        tokens: Vec::new(),
        files: Vec::new(),
        partial: Vec::new(),
        denied_calls: Vec::new(),
    };
    assert!(
        !is_fixable(&plan, &failed("fetch"), Mode::Real),
        "a wrong key or a closed service is not the agent's fault"
    );
    assert!(is_fixable(&plan, &failed("write"), Mode::Real));
    let fixture_plan = self::plan(REMINDERS, Mode::Fixture, &no_hosts(), None).unwrap();
    assert!(is_fixable(&fixture_plan, &failed("write"), Mode::Fixture));
    assert!(!is_fixable(&plan, &Execution { ended: Ended::Succeeded, ..failed("x") }, Mode::Real));
}

#[test]
fn a_run_that_ended_well_with_items_that_failed_is_a_failed_test_the_builder_fixes_unless_it_was_a_read_outside() {
    let trusted = TrustedHosts::from_entries(["api.example.invalid"]);
    let plan = plan(REMINDERS, Mode::Real, &trusted, None).unwrap();
    let partial = |step: &str| crate::run_summary::PartialFailure {
        step_id: "each".to_owned(),
        title: "Check each".to_owned(),
        failed: 2,
        total: 5,
        first_error: "missing output `our_price`".to_owned(),
        handled: false,
        failed_steps: vec![step.to_owned()],
    };
    let ended_well = |step: &str| Execution {
        ended: Ended::Succeeded,
        succeeded: Vec::new(),
        outputs: Default::default(),
        model_calls: 0,
        missing_plugins: Vec::new(),
        tokens: Vec::new(),
        files: Vec::new(),
        partial: vec![partial(step)],
        denied_calls: Vec::new(),
    };
    // The test is not passed, and says how many of how many.
    let report = report_of(&plan, &ended_well("write"), Mode::Real, None, Language::English);
    assert_eq!(report.status, Status::Failed);
    assert_eq!(
        report.error.as_deref(),
        Some("Step \"Check each\" failed on 2 of 5 sample items: missing output `our_price`")
    );
    let report = report_of(&plan, &ended_well("write"), Mode::Real, None, Language::Indonesian);
    assert!(report
        .error
        .as_deref()
        .is_some_and(|said| said.starts_with("Langkah \"Check each\" gagal pada 2 dari 5 butir")));
    // The builder is asked to fix a step of the document, and not a read from outside that a real run cannot mend.
    assert!(is_fixable(&plan, &ended_well("write"), Mode::Real));
    assert!(!is_fixable(&plan, &ended_well("fetch"), Mode::Real));
    // A run that did all of its work passes as before.
    let clean = Execution { partial: Vec::new(), ..ended_well("write") };
    assert_eq!(report_of(&plan, &clean, Mode::Real, None, Language::English).status, Status::Passed);
}

/// The models of a run that answer from a script, served as `openai`.
#[derive(Debug)]
struct Scripted(std::sync::Arc<graphrt_llm::mock::MockModel>);

impl crate::engine::ModelRegistrySource for Scripted {
    fn build_registry(
        &self,
        _credentials: &CredentialStore,
        _db: &Database,
    ) -> crate::error::AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new().with("openai", self.0.clone()))
    }
}

const READS_FILES: &str = r#"
version: "1"
name: invoices
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: invoices, type: file-list, required: true, label: Invoices } ] }
    - id: read
      type: agent
      title: Read the invoices
      model: { provider: openai, name: gpt-4o-mini }
      tools: [ "files/*" ]
      instruction: "Read the files below uploads/ and list them."
      query: "The files: {{#start.invoices#}}"
    - { id: end, type: end, outputs: [ { variable: text, value_selector: [read, text] } ] }
  edges:
    - { source: start, target: read }
    - { source: read, target: end }
"#;

/// Item 378's rerun 8 (uc06): the check against the request gave a run no `files` tools, so an agent step that reads the
/// invoices failed with "unknown tool provider `files`" while the saved agent ran to the end: "0 of 12 items met" for an
/// agent that worked. The run of the check has the agent's folder and its file tools as a real run has them.
#[tokio::test]
async fn a_run_of_the_check_has_the_file_tools_of_a_real_run() {
    let db = database();
    let trusted = no_hosts();
    let credentials = CredentialStore::in_memory();
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "fixture-key").unwrap();
    let examples = tempfile::tempdir().unwrap();
    let invoice = examples.path().join("faktur-1.pdf");
    std::fs::write(&invoice, b"%PDF-1.4 not really").unwrap();
    let models =
        Scripted(std::sync::Arc::new(graphrt_llm::mock::MockModel::new(vec![graphrt_llm::mock::MockModel::text(
            "Read faktur-1.pdf",
        )])));
    let plan = plan(READS_FILES, Mode::Real, &trusted, None).unwrap();
    let example_paths = vec![invoice.display().to_string()];
    let setup = Setup {
        db: &db,
        credentials: &credentials,
        mode: Mode::Real,
        trusted_hosts: &trusted,
        example_paths: &example_paths,
        agent_id: None,
        models: Some(&models),
        language: Language::English,
    };
    let execution = execute(&plan, &setup).await;
    assert_eq!(execution.ended, Ended::Succeeded, "{execution:?}");
}

// Item 378's rerun 9, uc06 and uc09: the check against the request said "no .xlsx file was written (the run wrote no file)"
// while the saved agent wrote its workbooks: the steps that write them were shown as what they would do.
const RERUN9_UC09: &str = include_str!("../brief_check/fixtures/item378-rerun9-uc09-flow.yaml");

#[test]
fn the_check_lets_the_steps_of_local_file_plugins_write_and_a_trial_still_only_shows_them() {
    let no_hosts = TrustedHosts::none();
    for step in ["write_workbook", "write_checks_sheet", "write_exceptions_sheet"] {
        let shown = plan(RERUN9_UC09, Mode::Real, &no_hosts, None).unwrap();
        assert_eq!(role(&shown, step), Role::DryRun, "a trial on real data shows `{step}`");
        let checked = rewrite::plan_for_check(RERUN9_UC09, &no_hosts, &[]).unwrap();
        assert_eq!(role(&checked, step), Role::Real, "the check lets `{step}` write below its work folder");
    }
}

#[test]
fn the_check_never_lets_a_step_that_reaches_outside_write_for_real() {
    let checked = rewrite::plan_for_check(REMINDERS, &no_hosts(), &[]).unwrap();
    assert_eq!(role(&checked, "post"), Role::DryRun);
}

#[test]
fn an_approval_that_starts_two_steps_starts_both() {
    let checked = rewrite::plan_for_check(RERUN9_UC09, &no_hosts(), &[]).unwrap();
    let edges = edges_of(&checked.yaml);
    for target in ["write_workbook", "approve_write_checks_sheet"] {
        assert!(
            edges.iter().any(|(source, to, _)| source == "approve_workbook" && to == target),
            "the approval leads to `{target}`: {edges:?}"
        );
    }
}

#[test]
fn only_the_folders_a_plugin_saves_to_are_the_work_folders_whatever_the_person_stored() {
    let output = Path::new("/work/agent/reports");
    let mut folders = crate::plugins::run_env::PluginEnv::new();
    folders.insert(
        "excel-csv".into(),
        [
            ("EXCEL_CSV_INPUT_DIRS".to_owned(), "/work/agent".to_owned()),
            ("EXCEL_CSV_OUTPUT_DIR".to_owned(), "/work/agent/reports".to_owned()),
        ]
        .into(),
    );
    folders.insert("duckdb".into(), [("DUCKDB_INPUT_DIRS".to_owned(), "/work/agent".to_owned())].into());
    let saving = super::runner::output_folders_only(&folders, output);
    assert_eq!(saving.len(), 1, "{saving:?}");
    assert_eq!(saving["excel-csv"].keys().collect::<Vec<_>>(), ["EXCEL_CSV_OUTPUT_DIR"]);
}

const RERUN11_UC07: &str = include_str!("../brief_check/fixtures/item378-rerun11-uc07-flow.yaml");

/// Item 378's rerun 11, uc07: the loop body is an approval, three page fetches one after the other (taken out of the test
/// run, replaced by samples), then the model step. Taken out one at a time in the order of their names, the fetches cut the
/// approval off the model step: the loop made `[null, null, null, null, null]` with no error and the step after it failed
/// on `null` ("cannot read property 'name' of null"), a failure the saved run never had.
#[test]
fn steps_taken_out_one_after_the_other_still_lead_the_way_on() {
    let checked = rewrite::plan_for_check(RERUN11_UC07, &no_hosts(), &[]).unwrap();
    let edges = edges_of(&checked.yaml);
    assert!(
        edges.iter().any(|(source, to, _)| source == "approve_fetch_tokotekno" && to == "extract_and_compare"),
        "the approval leads to the model step: {edges:?}"
    );
    for id in ["fetch_tokotekno", "fetch_gadgetbarat", "fetch_elektromart"] {
        assert!(
            edges.iter().all(|(source, to, _)| source != id && to != id),
            "`{id}` is taken out of the test run: {edges:?}"
        );
    }
}

/// Phase 4 of the agent harness audit: an agent step that asks before a tool no longer ends the test run "paused" with
/// nothing to check. The test says no (nothing is sent or changed), the agent answers from what it has, and the card shows
/// the call it wanted to make as something that would have been done.
#[tokio::test]
async fn a_test_run_says_no_to_an_agent_s_tool_that_asks_first_and_goes_on() {
    let db = database();
    let trusted = no_hosts();
    let credentials = CredentialStore::in_memory();
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "fixture-key").unwrap();
    let examples = tempfile::tempdir().unwrap();
    let invoice = examples.path().join("faktur-1.pdf");
    std::fs::write(&invoice, b"%PDF-1.4 not really").unwrap();
    let model = std::sync::Arc::new(graphrt_llm::mock::MockModel::new(vec![
        graphrt_llm::mock::MockModel::tool_calls(&[("c1", "list", "{}")]),
        graphrt_llm::mock::MockModel::text("Nothing listed: the test said no"),
    ]));
    let models = Scripted(std::sync::Arc::clone(&model));
    let asking = READS_FILES
        .replace("      tools: [ \"files/*\" ]\n", "      tools: [ \"files/*\" ]\n      require_approval: [\"*\"]\n");
    let plan = plan(&asking, Mode::Real, &trusted, None).unwrap();
    let example_paths = vec![invoice.display().to_string()];
    let setup = Setup {
        db: &db,
        credentials: &credentials,
        mode: Mode::Real,
        trusted_hosts: &trusted,
        example_paths: &example_paths,
        agent_id: None,
        models: Some(&models),
        language: Language::English,
    };
    let execution = execute(&plan, &setup).await;
    assert_eq!(execution.ended, Ended::Succeeded, "{execution:?}");
    assert_eq!(execution.denied_calls.len(), 1, "{execution:?}");
    assert_eq!(execution.denied_calls[0].0, "read");
    assert!(execution.denied_calls[0].1.starts_with("list"), "{:?}", execution.denied_calls);
    // The model was told no, with the reason, before it answered.
    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].messages.iter().any(|message| message.text().contains("test run")),
        "{:?}",
        requests[1].messages
    );
    let report = report_of(&plan, &execution, Mode::Real, None, Language::English);
    assert_eq!(report.status, Status::Passed);
    let wanted: Vec<&str> = report.would_send.iter().map(|sent| sent.preview.as_str()).collect();
    assert!(wanted.iter().any(|preview| preview.starts_with("Would use list")), "{wanted:?}");
    assert_eq!(
        report.would_send.iter().find(|sent| sent.step_id == "read").map(|sent| sent.title.as_str()),
        Some("Read the invoices")
    );
}

/// Item 773: the repair after a failed test is written by the app from the error of the run, which can quote a file
/// name, a column or a cell value. A real test run that fails and asks the builder to fix it (through a fake router,
/// no real model) posts nothing to the plugin search on the server.
#[tokio::test]
async fn the_repair_after_a_failed_test_posts_nothing_to_the_plugin_search() {
    use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
    use crate::credentials::{CredentialStore, ModelProvider};
    use crate::storage::models::{AgentKind, NewAgent};
    use crate::storage::Database;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let (fixture, service) = crate::plugins::tests::plugin_search::published_search_service();
    crate::plugins::active::publish_search(Some(service));
    let stream = |text: &str| {
        let chunk = serde_json::json!({"choices": [{"index": 0, "delta": {"content": text}, "finish_reason": "stop"}]});
        FakeResponse::bytes(200, "text/event-stream", format!("data: {chunk}\n\ndata: [DONE]\n\n").into_bytes())
    };
    let server =
        FakeServer::start(move |_request| stream("I looked at it, nothing in the steps needs to change.")).await;
    let db = Database::open_in_memory().unwrap();
    db.set_setting(crate::graphrt_credit::SETTING_ROUTER_URL, &format!("{}/v1", server.base_url)).unwrap();
    db.set_setting(crate::credentials::SETTING_OLLAMA_BASE_URL, "http://127.0.0.1:9").unwrap();
    let store = CredentialStore::in_memory();
    store.set_api_key(ModelProvider::Graphrt, "grt-item773-0123456789").unwrap();
    // A code step reads the payroll and fails with an error that quotes the file, a column and a value.
    let flow = r#"version: "1"
name: payroll
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: question, type: paragraph, required: true, label: Your question }
    - id: payroll
      type: code
      title: Read the payroll
      code_language: javascript
      code: |
        function main({ question }) {
          throw new Error("column MARKcolumn not found in MARKgaji_2026.xlsx near MARKcell 4.250.000");
        }
      variables: [{ variable: question, value_selector: [start, question] }]
      outputs:
        total: { type: number }
    - id: end
      type: end
      outputs:
        - { variable: result, value_selector: [payroll, total], value_type: number }
  edges:
    - { source: start, target: payroll }
    - { source: payroll, target: end }
"#
    .to_owned();
    let agent = db
        .create_agent(NewAgent {
            name: "Payroll".into(),
            kind: AgentKind::Task,
            description: "Answer questions about the payroll file.".into(),
            flow_yaml: flow,
        })
        .unwrap();

    let report = test_agent(&db, &store, &agent.id, Mode::Fixture, &|_| {}, None).await.unwrap();
    crate::plugins::active::publish_search(None);

    let builder_asked = server
        .requests_to("/chat/completions")
        .iter()
        .any(|request| request.json().to_string().contains("MARKgaji_2026.xlsx"));
    assert!(builder_asked, "the failed test was sent to the builder to fix: {report:?}");
    let asked = crate::plugins::tests::plugin_search::asked_sentences(&fixture);
    assert!(asked.iter().all(|sentence| !sentence.contains("MARK") && !sentence.contains("test run")), "{asked:?}");
}
