//! What a run paused before a plugin update does when it resumes. A paused run keeps nothing
//! of its plugins: resuming compiles its workflow again with the plugins installed then, in
//! the same process and after a restart alike, so the steps still to run use the new version
//! (`plugins::auto_update` lets a run that waited long no longer hold updates).

use super::*;

/// A question, then a step of the stand-in `fixture-echo` plugin.
const APPROVE_THEN_ECHO: &str = r#"
version: "1"
name: approve-then-echo
graph:
  nodes:
    - id: start
      type: start
    - id: approve
      type: human-input
      prompt: "Send it?"
      actions:
        - { id: approve, title: Approve }
    - id: say
      type: fixture-echo.echo
      title: Echo
      text: hello
    - id: end
      type: end
      outputs:
        - { variable: said, value_selector: [say, data] }
  edges:
    - { source: start, target: approve }
    - { source: approve, target: say, handle: approve }
    - { source: say, target: end }
"#;

/// How long a resumed run may take to end. Unlike the other engine tests, the step after the
/// question starts a real Node process for the plugin, on the runtime every test's runs share.
/// That takes well under a second, also on Windows, but a busy Windows CI runner once took
/// longer than `WAIT_TIMEOUT` before the step answered. graphrt gives a plugin process 15 seconds to
/// start before it fails the step, so a start that really hangs still ends the run (as
/// failed) well within this limit, and the test then shows the step's error.
const PLUGIN_RUN_WAIT: Duration = Duration::from_secs(60);

/// Waits until the resumed run ends and checks that it succeeded.
async fn wait_for_success(sink: &CollectingSink, run_id: &str) {
    let deadline = tokio::time::Instant::now() + PLUGIN_RUN_WAIT;
    loop {
        let payloads = sink.payloads_for(run_id);
        let ended = payloads.iter().rev().find(|payload| {
            payload.event["type"] == "status_changed"
                && matches!(payload.status, RunStatus::Succeeded | RunStatus::Failed | RunStatus::Aborted)
        });
        let events = || payloads.iter().map(|payload| (payload.status, payload.event.clone())).collect::<Vec<_>>();
        if let Some(ended) = ended {
            assert_eq!(ended.status, RunStatus::Succeeded, "run {run_id} did not succeed: {:?}", events());
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "run {run_id} did not end: {:?}", events());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

const APPROVE: &str = r#"{"approve": {"action": "approve"}}"#;

/// The stand-in plugin at 1.0.0, a run of `APPROVE_THEN_ECHO` paused at its question.
async fn paused_run(harness: &Harness) -> (crate::plugins::tests::Fixture, Run) {
    let plugins = crate::plugins::tests::installed_fixture().await;
    plugins.service.activate();
    let agent = create_agent(&harness.db, APPROVE_THEN_ECHO);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Paused).await;
    (plugins, run)
}

/// Updates the stand-in plugin to 1.1.0, whose echo step also says its version.
async fn update_to_1_1_0(plugins: &crate::plugins::tests::Fixture, edit_manifest: impl FnOnce(&mut serde_json::Value)) {
    plugins.publish_echo_version("1.1.0", edit_manifest, |script| {
        script.replace("echo: config.text ?? null,", "echo: config.text ?? null, version: \"1.1.0\",")
    });
    plugins.service.catalog(true).await.unwrap();
    let summary = plugins.service.update_all_ready().await.unwrap();
    assert_eq!(summary.updated.len(), 1, "{summary:?}");
}

#[tokio::test]
async fn a_run_paused_before_a_plugin_update_resumes_on_the_new_version() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let harness = harness_with_answers(&[]);
    let (plugins, run) = paused_run(&harness).await;
    update_to_1_1_0(&plugins, |_| {}).await;

    harness.runs.resume_run(&run.id, serde_json::from_str(APPROVE).unwrap()).await.unwrap();
    wait_for_success(&harness.sink, &run.id).await;
    crate::plugins::active::publish(None);

    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    assert_eq!(outputs["said"]["echo"], "hello");
    assert_eq!(outputs["said"]["version"], "1.1.0", "the step ran on the new version: {outputs}");
}

/// After a restart (a new run manager over the same database) it is the same.
#[tokio::test]
async fn after_a_restart_too() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let harness = harness_with_answers(&[]);
    let (plugins, run) = paused_run(&harness).await;
    update_to_1_1_0(&plugins, |_| {}).await;
    let sink = Arc::new(CollectingSink::default());
    let restarted = RunManager::new(harness.db.clone(), harness.credentials.clone(), sink.clone())
        .with_model_registry_source(Arc::new(FixedModelSource { model: Arc::new(MockModel::new(Vec::new())) }));

    restarted.resume_run(&run.id, serde_json::from_str(APPROVE).unwrap()).await.unwrap();
    wait_for_success(&sink, &run.id).await;
    crate::plugins::active::publish(None);

    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    assert_eq!(outputs["said"]["version"], "1.1.0", "{outputs}");
}

/// A new version without the kind of a step the run uses: the resume is refused with what is
/// wrong and what to do, never "not installed" (the plugin is installed), and the run stays
/// paused.
#[tokio::test]
async fn an_update_that_drops_a_step_kind_refuses_the_resume_and_says_why() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let harness = harness_with_answers(&[]);
    let (plugins, run) = paused_run(&harness).await;
    update_to_1_1_0(&plugins, |manifest| {
        let nodes = manifest["nodes"].as_array_mut().unwrap();
        nodes.retain(|node| node["kind"] != "fixture-echo.echo");
    })
    .await;

    let refused = harness.runs.resume_run(&run.id, serde_json::from_str(APPROVE).unwrap()).await;
    crate::plugins::active::publish(None);

    let error = refused.unwrap_err();
    assert_eq!(error.code(), "plugin_steps_gone");
    assert_eq!(
        error.to_string(),
        "Fixture Echo 1.1.0 no longer has the step \"Echo\" this run uses. The run stays paused: stop it, or \
         install a version of Fixture Echo that has this step."
    );
    assert_eq!(
        error.details(),
        Some(json!({"plugins": [{"plugin": "Fixture Echo", "version": "1.1.0", "steps": ["Echo"]}]}))
    );
    assert_eq!(harness.db.get_run(&run.id).unwrap().status, RunStatus::Paused);
}

/// A plugin that really is not installed any more keeps today's message, at a resume too.
#[tokio::test]
async fn a_removed_plugin_still_says_it_is_not_installed() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let harness = harness_with_answers(&[]);
    let (plugins, run) = paused_run(&harness).await;
    plugins.service.remove("fixture-echo").await.unwrap();

    let refused = harness.runs.resume_run(&run.id, serde_json::from_str(APPROVE).unwrap()).await;
    crate::plugins::active::publish(None);

    let error = refused.unwrap_err();
    assert_eq!(error.code(), "missing_plugins");
    assert_eq!(error.to_string(), "this agent needs plugins that are not installed: Fixture Echo");
    assert_eq!(harness.db.get_run(&run.id).unwrap().status, RunStatus::Paused);
}
