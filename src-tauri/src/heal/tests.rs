//! The parts of healing that need no engine: samples, how a replay is judged, and approving.
//! (The whole healing, with the engine, is in `engine::tests::heal`.)

use super::*;

const FLOW: &str = "version: \"1\"\nname: price\ngraph:\n  nodes:\n    - { id: start, type: start, variables: [] }\n    - { id: format, type: code, code_language: javascript, code: \"amount.value\" }\n  edges:\n    - { source: start, target: format }\n";

#[test]
fn a_sample_of_data_is_what_earlier_steps_handed_on_and_never_the_failed_step() {
    let text = concat!(
        "{\"graphrt_recording\":1}\n",
        "{\"seq\":1,\"kind\":\"node\",\"node\":\"fetch\",\"target\":\"http-request\",\"input\":{},\"output\":{\"outputs\":{\"body\":\"{\\\"price\\\": 5}\"}}}\n",
        "{\"seq\":2,\"kind\":\"node\",\"node\":\"format\",\"target\":\"code\",\"input\":{},\"error\":{\"kind\":\"code_error\",\"message\":\"x\"}}\n"
    );
    let recording = Recording::parse(text).unwrap();
    let samples = samples_of(&recording, "format");
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].node, "fetch");
    assert!(samples[0].data.contains("price"));
}

#[test]
fn a_replay_that_missed_a_call_proves_nothing() {
    let observation = Observation {
        succeeded: true,
        misses: vec!["replay: no recorded model call\nmore".into()],
        ..Observation::default()
    };
    assert!(
        matches!(status_of(&observation), Status::Unproven { reason } if reason == "replay: no recorded model call")
    );
    let paused = Observation { paused: true, ..Observation::default() };
    assert!(matches!(status_of(&paused), Status::Unproven { .. }));
    assert_eq!(status_of(&Observation { succeeded: true, ..Observation::default() }), Status::Passed);
    assert!(matches!(status_of(&Observation::default()), Status::Failed { .. }));
}

#[test]
fn a_proposal_is_applied_once_on_the_version_it_was_proved_for() {
    let db = crate::storage::Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "a".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: String::new(),
            flow_yaml: FLOW.into(),
        })
        .unwrap();
    let proposals = super::proposals::HealProposals::default();
    let fixed = FLOW.replace("amount.value", "amount");
    let id = proposals.keep(&agent.id, agent.current_version, fixed.clone(), "Fixed format".into());
    let saved = proposals.approve(&db, &id).unwrap();
    assert_eq!(saved.flow_yaml, fixed);
    assert_eq!(saved.current_version, agent.current_version + 1);
    assert!(matches!(proposals.approve(&db, &id), Err(AppError::NotFound(_))), "approved only once");

    let stale = proposals.keep(&agent.id, agent.current_version, fixed, "Fixed format".into());
    assert!(matches!(proposals.approve(&db, &stale), Err(AppError::VersionConflict { .. })));
    let refused = proposals.keep(&agent.id, saved.current_version, "x".into(), "y".into());
    proposals.refuse(&refused).unwrap();
    assert!(proposals.refuse(&refused).is_err());
}
