//! The check against the request (item 370) replayed, with no model, on the agents the router round of item 375 built for
//! the use-case set (`fixtures/use-cases`): the agent's final flow of each recording runs on the case's example files with
//! its real plugins and the test run's fixture model, and the check's note is what the round's own check said or left
//! unsaid. A fault the round found in a built agent that this replay does not find is a gap of the check; a fault it finds
//! that the round did not is a free finding. Needs the example files (`GRAPHRT_UC_DATA`, made by
//! `fixtures/use-cases/make_use_cases.py`), node and the network to the plugin catalog:
//! `GRAPHRT_UC_DATA=<folder> cargo test --lib agent_builder::live_eval::use_case_replay -- --ignored --nocapture`.
//! `GRAPHRT_REPLAY_ONLY=uc06` picks one case.

use std::sync::Arc;

use super::check_replay::{replay_with, Case};
use super::report::{plugin_service, shellexpand_home, APP_DATA};
use crate::credentials::CredentialStore;

const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");

/// The first turn of the case, as the person wrote it (the replay's request).
fn request_of(id: &str) -> &'static str {
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let turn = cases
        .as_array()
        .and_then(|list| list.iter().find(|case| case["id"] == id))
        .map(|case| case["turns"][0].as_str().unwrap_or_default().to_owned());
    Box::leak(turn.unwrap_or_default().into_boxed_str())
}

fn case(
    id: &'static str,
    flow: &'static str,
    checklist: &'static str,
    caught: &'static [&'static str],
    not_said: &'static [&'static str],
) -> Case {
    Case {
        name: id,
        request: request_of(id),
        flow,
        checklist,
        caught,
        passed: &[],
        not_sent: &[],
        not_said,
        cheap_breaks: false,
        cheap_needs_asking: false,
        agent_model_retry: true,
        max_fixes: 2,
        after: None,
        answered_before: false,
        before: None,
    }
}

/// The document without the personal-data checks the app wrote (its own `*_personal_data_check` steps), reading the
/// sheets straight: the app writes them again, as it does for a draft of the model.
fn without_app_checks(flow: &str) -> String {
    let mut document: serde_json::Value = serde_saphyr::from_str(flow).expect("a document");
    let is_check = |id: &str| id.ends_with("_personal_data_check");
    let graph = document["graph"].as_object_mut().expect("a graph");
    let mut gone: Vec<String> = Vec::new();
    graph["nodes"].as_array_mut().expect("steps").retain(|node| {
        let id = node["id"].as_str().unwrap_or_default();
        if is_check(id) {
            gone.push(id.to_owned());
        }
        !is_check(id)
    });
    let edges = graph["edges"].as_array_mut().expect("edges");
    let sources: Vec<(String, String)> = edges
        .iter()
        .filter(|edge| is_check(edge["target"].as_str().unwrap_or_default()))
        .map(|edge| {
            (
                edge["source"].as_str().unwrap_or_default().to_owned(),
                edge["target"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let targets: Vec<(String, String)> = edges
        .iter()
        .filter(|edge| is_check(edge["source"].as_str().unwrap_or_default()))
        .map(|edge| {
            (
                edge["source"].as_str().unwrap_or_default().to_owned(),
                edge["target"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    edges.retain(|edge| {
        !is_check(edge["source"].as_str().unwrap_or_default()) && !is_check(edge["target"].as_str().unwrap_or_default())
    });
    for (source, check) in &sources {
        for (from, target) in &targets {
            if from == check {
                edges.push(serde_json::json!({ "source": source, "target": target }));
            }
        }
    }
    serde_saphyr::to_string(&document).expect("a document")
}

fn example_paths(id: &str, root: &std::path::Path) -> Vec<String> {
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    cases
        .as_array()
        .and_then(|list| list.iter().find(|case| case["id"] == id))
        .and_then(|case| case["example_files"].as_array())
        .map(|files| {
            files.iter().filter_map(|name| name.as_str()).map(|name| root.join(name).display().to_string()).collect()
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the use-case example files, node and the plugin catalog; no model"]
async fn the_check_replays_the_agents_of_the_use_case_round() {
    let Ok(root) = std::env::var("GRAPHRT_UC_DATA") else {
        eprintln!("GRAPHRT_UC_DATA is not set: skipped");
        return;
    };
    let root = std::path::PathBuf::from(shellexpand_home(&root));
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let credentials = Arc::new(CredentialStore::in_memory());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases = [
        case(
            "uc03",
            include_str!("../brief_check/fixtures/item375-uc03-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc03-checklist-reply.json"),
            &[],
            &[],
        ),
        // Item 378's rerun: uc03's agent as the check saw it, whose number check refused "9,24%" (a fact of 0.0924). The
        // replay runs it as the app's own mends leave it (`ratios_as_percent`), so the trial must no longer fail on it.
        Case {
            name: "uc03 (item 378 rerun)",
            flow: Box::leak(
                crate::agent_builder::grounding_numbers::read_ratios_as_percent(
                    include_str!("../brief_check/fixtures/item378-uc03-flow.yaml").to_owned(),
                )
                .into_boxed_str(),
            ),
            ..case(
                "uc03",
                "",
                include_str!("../brief_check/fixtures/item375-uc03-checklist-reply.json"),
                &[],
                &["numbers_not_in_the_facts"],
            )
        },
        case(
            "uc04",
            include_str!("../brief_check/fixtures/item375-uc04-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc04-checklist-reply.json"),
            &[],
            &[],
        ),
        case(
            "uc05",
            include_str!("../brief_check/fixtures/item375-uc05-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc05-checklist-reply.json"),
            &[],
            &[],
        ),
        case(
            "uc06",
            include_str!("../brief_check/fixtures/item375-uc06-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc06-checklist-reply.json"),
            &[],
            &[],
        ),
        case(
            "uc07",
            include_str!("../brief_check/fixtures/item375-uc07-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc07-checklist-reply.json"),
            &[],
            &[],
        ),
        case(
            "uc08",
            include_str!("../brief_check/fixtures/item375-uc08-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc08-checklist-reply.json"),
            &[],
            &[],
        ),
        case(
            "uc09",
            include_str!("../brief_check/fixtures/item375-uc09-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc09-checklist-reply.json"),
            &["text check failed with 1 issue(s): cfo_email: contains an email address"],
            &[],
        ),
        // Item 378's rerun: uc09's agent whose trial said it made nothing (`approve_report_save` ahead of the workbook).
        Case {
            name: "uc09 (item 378 rerun)",
            ..case(
                "uc09",
                include_str!("../brief_check/fixtures/item378-rerun2-uc09-flow.yaml"),
                include_str!("../brief_check/fixtures/item375-uc09-checklist-reply.json"),
                &[],
                &["made nothing"],
            )
        },
        // Item 378: uc10's agent with its recipient and channel moved to `config/settings.csv`: the settings step must run
        // on the real duckdb plugin and the steps after it read the table.
        Case {
            name: "uc10 (item 378 settings)",
            flow: Box::leak(
                crate::agent_builder::settings_table::move_to_table(
                    &crate::agent_builder::block_checks::add_personal_data_checks(without_app_checks(include_str!(
                        "../brief_check/fixtures/item378-rerun3-uc10-flow.yaml"
                    ))),
                    request_of("uc10"),
                )
                .expect("uc10 has settings")
                .flow_yaml
                .into_boxed_str(),
            ),
            ..case("uc10", "", include_str!("../brief_check/fixtures/item375-uc10-checklist-reply.json"), &[], &[])
        },
        // Item 378's rerun 4 (round of 2026-12-12): the agents as the round left them, then as the app's own mends leave
        // them now. The saved run of uc03 and uc10 stopped on `pii_detected` (the model read the sheet's rows next to the
        // check that leaves contacts out), uc07 could not be tried (`crosses scopes`) and read a settings file nobody made.
        case(
            "uc03 (rerun 4 as built)",
            include_str!("../brief_check/fixtures/item378-rerun4-uc03-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc03-checklist-reply.json"),
            &[],
            &[],
        ),
        Case {
            name: "uc03 (rerun 4 mended)",
            flow: Box::leak(
                crate::agent_builder::block_checks::add_personal_data_checks(
                    include_str!("../brief_check/fixtures/item378-rerun4-uc03-flow.yaml").to_owned(),
                )
                .into_boxed_str(),
            ),
            ..case(
                "uc03",
                "",
                include_str!("../brief_check/fixtures/item375-uc03-checklist-reply.json"),
                &[],
                &["pii_detected"],
            )
        },
        case(
            "uc07 (rerun 4 as built)",
            include_str!("../brief_check/fixtures/item378-rerun4-uc07-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc07-checklist-reply.json"),
            &[],
            &[],
        ),
        Case {
            name: "uc07 (rerun 4 mended)",
            ..case(
                "uc07",
                include_str!("../brief_check/fixtures/item378-rerun4-uc07-flow.yaml"),
                include_str!("../brief_check/fixtures/item375-uc07-checklist-reply.json"),
                &[],
                &["crosses scopes", "not_found", "could not be tried"],
            )
        },
        case(
            "uc10 (rerun 4 as built)",
            include_str!("../brief_check/fixtures/item378-rerun4-uc10-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc10-checklist-reply.json"),
            &[],
            &[],
        ),
        Case {
            name: "uc10 (rerun 4 mended)",
            flow: Box::leak(
                crate::agent_builder::block_checks::add_personal_data_checks(
                    include_str!("../brief_check/fixtures/item378-rerun4-uc10-flow.yaml").to_owned(),
                )
                .into_boxed_str(),
            ),
            ..case(
                "uc10",
                "",
                include_str!("../brief_check/fixtures/item375-uc10-checklist-reply.json"),
                &[],
                &["pii_detected", "not_found", "could not be tried"],
            )
        },
        // Item 378's rerun 5: uc04's saved run stopped on `1 email (message 1 (system))`: the team's own mailbox was written
        // into the system prompt of a guarded step. The app now leaves such a literal out (`literal_contacts`).
        case(
            "uc04 (rerun 5 as built)",
            include_str!("../brief_check/fixtures/item378-rerun5-uc04-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc04-checklist-reply.json"),
            &[],
            &[],
        ),
        Case {
            name: "uc04 (rerun 5 mended)",
            flow: Box::leak(
                crate::agent_builder::literal_contacts::leave_literals_out(
                    include_str!("../brief_check/fixtures/item378-rerun5-uc04-flow.yaml").to_owned(),
                )
                .into_boxed_str(),
            ),
            ..case(
                "uc04",
                "",
                include_str!("../brief_check/fixtures/item375-uc04-checklist-reply.json"),
                &[],
                &["message 1 (system)"],
            )
        },
        // Item 378's rerun 11: uc07's agent whose check failed in `count_results` ("cannot read property 'name' of null") and
        // whose saved run succeeded.
        case(
            "uc07 (rerun 11 as built)",
            include_str!("../brief_check/fixtures/item378-rerun11-uc07-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc07-checklist-reply.json"),
            &[],
            &[],
        ),
        case(
            "uc10",
            include_str!("../brief_check/fixtures/item375-uc10-flow.yaml"),
            include_str!("../brief_check/fixtures/item375-uc10-checklist-reply.json"),
            &[],
            &[],
        ),
    ];
    let only = std::env::var("GRAPHRT_REPLAY_ONLY").unwrap_or_default();
    let mut failures = Vec::new();
    for case in cases.iter().filter(|case| case.name.contains(only.as_str())) {
        println!("== {}", case.name);
        let paths = example_paths(&case.name[..4], &root);
        if paths.is_empty() {
            // The build had no example file, so the app does no trial run and no check against the request.
            println!("  skipped: the case attaches no example file");
            continue;
        }
        let (result, requests) = replay_with(case, paths).await;
        println!("{}\n  fix requests: {}", result.summary, requests.len());
        for request in &requests {
            println!("  FIX REQUEST:\n{request}");
        }
        for line in case.caught {
            if !result.summary.contains(line) {
                failures.push(format!("{}: `{line}` not caught", case.name));
            }
        }
        for line in case.not_said {
            if result.summary.contains(line) {
                failures.push(format!("{}: the note says `{line}`", case.name));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
