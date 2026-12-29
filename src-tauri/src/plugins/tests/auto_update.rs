//! Automatic plugin updates: only updates asking for nothing more, never while
//! runs are active, only when switched on, and remembered for Home.

use super::*;
use crate::desktop::app_settings::AppSettings;
use crate::plugins::auto_update::{
    first_time_stale, has_active_runs_at, pause_holds_updates, plan_updates, record_auto_updates, AutoUpdateOutcome,
    PluginVersionChange, HISTORY_LIMIT, RETRY_INTERVAL, STALE_PAUSE,
};
use crate::storage::models::{NewAgent, RunTrigger};

const EXTRA_SETTING: &str = "FIXTURE_ECHO_EXTRA";

/// The fixture tarball at `version`, optionally asking for one more setting.
fn tarball_at(version: &str, asks_for_extra_setting: bool) -> Vec<u8> {
    let mut files = fixture_files();
    let manifest = String::from_utf8(files[0].1.clone()).unwrap();
    let mut manifest = manifest.replace("\"version\": \"1.0.0\"", &format!("\"version\": \"{version}\""));
    if asks_for_extra_setting {
        manifest = manifest.replace(
            "\"env\": [\"FIXTURE_ECHO_TOKEN\"]",
            &format!("\"env\": [\"FIXTURE_ECHO_TOKEN\", \"{EXTRA_SETTING}\"]"),
        );
    }
    files[0].1 = manifest.into_bytes();
    tarball(&files, &[])
}

impl Fixture {
    /// Serves `tarball` with a catalog whose entry says it asks for `catalog_env`.
    fn publish_with_env(&self, version: &str, tarball: Vec<u8>, catalog_env: &[&str]) {
        let sha = super::super::archive::sha256_hex(&tarball);
        let mut catalog: serde_json::Value =
            serde_json::from_slice(&catalog_json(version, TARBALL_URL, &sha, tarball.len())).unwrap();
        catalog["plugins"][0]["permissions"]["env"] = serde_json::json!(catalog_env);
        self.downloader.serve(CATALOG_URL, serde_json::to_vec(&catalog).unwrap());
        self.downloader.serve(TARBALL_URL, tarball);
    }

    /// Like [`Fixture::publish_with_env`] for a `source: community` catalog entry.
    fn publish_community(&self, version: &str, tarball: Vec<u8>) {
        let sha = super::super::archive::sha256_hex(&tarball);
        let mut catalog: serde_json::Value =
            serde_json::from_slice(&catalog_json(version, TARBALL_URL, &sha, tarball.len())).unwrap();
        catalog["plugins"][0]["source"] = "community".into();
        self.downloader.serve(CATALOG_URL, serde_json::to_vec(&catalog).unwrap());
        self.downloader.serve(TARBALL_URL, tarball);
    }

    fn set_auto_update(&self, enabled: bool) {
        AppSettings { auto_update_plugins: enabled, ..AppSettings::default() }.save(&self.db).unwrap();
    }

    fn start_a_run(&self) -> String {
        let agent = self
            .db
            .create_agent(NewAgent {
                name: "Echo".into(),
                kind: crate::storage::models::AgentKind::Task,
                description: "Echo".into(),
                flow_yaml: "nodes: []".into(),
            })
            .unwrap();
        self.db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap().id
    }

    /// A run paused at `paused_at` (its `run_paused` event says when).
    fn pause_a_run_at(&self, paused_at: &str) -> String {
        let run_id = self.start_a_run();
        self.db.append_run_event_at(&run_id, &serde_json::json!({"type": "run_paused"}), paused_at).unwrap();
        self.db.mark_run_paused(&run_id, "{}", &serde_json::json!([])).unwrap();
        run_id
    }

    fn progress_event_count(&self) -> usize {
        self.events
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches!(event, PluginEvent::InstallProgress { .. }))
            .count()
    }

    fn plugins_changed_count(&self) -> usize {
        self.events.0.lock().unwrap().iter().filter(|event| matches!(event, PluginEvent::PluginsChanged)).count()
    }
}

/// The echo plugin installed at 1.0.0 and trusted.
async fn trusted_fixture() -> Fixture {
    let fixture = installed_fixture().await;
    trust(&fixture.service, PLUGIN).await.unwrap();
    fixture
}

#[tokio::test]
async fn the_plan_holds_back_updates_asking_for_more_permissions() {
    let fixture = installed_fixture().await;
    let installed = fixture.service.snapshot().plugins.clone();

    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", false), &["FIXTURE_ECHO_TOKEN"]);
    let same_permissions = fixture.service.catalog(true).await.unwrap();
    assert!(!same_permissions.plugins[0].update_needs_approval);
    let plan = plan_updates(&fixture.service.cached_catalog().unwrap(), &installed, APP_VERSION);
    assert_eq!(plan.ready.len(), 1);
    assert_eq!(plan.ready[0].change.from_version, "1.0.0");
    assert_eq!(plan.ready[0].change.to_version, "1.1.0");
    assert!(plan.needs_approval.is_empty());

    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", true), &["FIXTURE_ECHO_TOKEN", EXTRA_SETTING]);
    let more_permissions = fixture.service.catalog(true).await.unwrap();
    assert!(more_permissions.plugins[0].update_available && more_permissions.plugins[0].update_needs_approval);
    let plan = plan_updates(&fixture.service.cached_catalog().unwrap(), &installed, APP_VERSION);
    assert!(plan.ready.is_empty());
    assert_eq!(plan.needs_approval, vec![PLUGIN.to_owned()]);

    fixture.publish_with_env("1.0.0", good_tarball(), &["FIXTURE_ECHO_TOKEN"]);
    fixture.service.catalog(true).await.unwrap();
    assert_eq!(plan_updates(&fixture.service.cached_catalog().unwrap(), &installed, APP_VERSION), Default::default());
}

#[tokio::test]
async fn an_update_asking_for_nothing_more_installs_keeps_trust_and_is_remembered() {
    let fixture = trusted_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", false), &["FIXTURE_ECHO_TOKEN"]);
    let progress_before = fixture.progress_event_count();
    let changed_before = fixture.plugins_changed_count();

    let outcome = fixture.service.run_auto_update_cycle().await;

    let AutoUpdateOutcome::Checked { summary, stopped_for_runs: false } = outcome else { panic!("{outcome:?}") };
    let expected =
        PluginVersionChange { name: PLUGIN.into(), from_version: "1.0.0".into(), to_version: "1.1.0".into() };
    assert_eq!(summary.updated, vec![expected]);
    let installed = fixture.service.installed(PLUGIN).unwrap();
    assert_eq!(installed.version, "1.1.0");
    assert!(installed.trusted);
    let history = fixture.service.recent_auto_updates().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!((history[0].from_version.as_str(), history[0].to_version.as_str()), ("1.0.0", "1.1.0"));
    assert_eq!(fixture.progress_event_count(), progress_before, "background updates send no install progress");
    assert_eq!(fixture.plugins_changed_count(), changed_before + 1, "the UI is told to refresh");
}

#[tokio::test]
async fn an_update_asking_for_more_permissions_waits_for_the_user() {
    let fixture = trusted_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", true), &["FIXTURE_ECHO_TOKEN", EXTRA_SETTING]);

    let outcome = fixture.service.run_auto_update_cycle().await;

    let AutoUpdateOutcome::Checked { summary, .. } = outcome else { panic!("{outcome:?}") };
    assert!(summary.updated.is_empty());
    assert_eq!(summary.needs_approval, vec![PLUGIN.to_owned()]);
    let installed = fixture.service.installed(PLUGIN).unwrap();
    assert_eq!(installed.version, "1.0.0");
    assert!(installed.trusted);
    assert!(fixture.service.recent_auto_updates().unwrap().is_empty());
}

#[tokio::test]
async fn a_tarball_asking_for_more_than_its_catalog_entry_is_refused_without_touching_trust() {
    let fixture = trusted_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", true), &["FIXTURE_ECHO_TOKEN"]);

    let outcome = fixture.service.run_auto_update_cycle().await;

    let AutoUpdateOutcome::Checked { summary, .. } = outcome else { panic!("{outcome:?}") };
    assert!(summary.updated.is_empty());
    assert_eq!(summary.failed.len(), 1);
    assert!(summary.failed[0].message.contains("asks for more permissions"), "{}", summary.failed[0].message);
    let installed = fixture.service.installed(PLUGIN).unwrap();
    assert_eq!(installed.version, "1.0.0");
    assert!(installed.trusted);
    assert_eq!(fixture.plugin_folder_entries(), vec![PLUGIN.to_owned()]);
}

#[tokio::test]
async fn nothing_updates_while_a_run_is_running_or_paused() {
    let fixture = trusted_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", false), &["FIXTURE_ECHO_TOKEN"]);
    let run_id = fixture.start_a_run();

    let running = fixture.service.run_auto_update_cycle().await;
    assert_eq!(running, AutoUpdateOutcome::RunsActive);
    assert_eq!(running.next_check_in(), RETRY_INTERVAL);
    fixture.db.mark_run_paused(&run_id, "{}", &serde_json::json!([])).unwrap();
    assert_eq!(fixture.service.run_auto_update_cycle().await, AutoUpdateOutcome::RunsActive);
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.0.0");

    fixture.db.finish_run(&run_id, crate::storage::models::RunStatus::Aborted, None, None).unwrap();
    assert!(matches!(fixture.service.run_auto_update_cycle().await, AutoUpdateOutcome::Checked { .. }));
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.1.0");
}

#[tokio::test]
async fn switched_off_nothing_updates() {
    let fixture = trusted_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", false), &["FIXTURE_ECHO_TOKEN"]);
    fixture.set_auto_update(false);

    assert_eq!(fixture.service.run_auto_update_cycle().await, AutoUpdateOutcome::Disabled);
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.0.0");

    fixture.set_auto_update(true);
    assert!(matches!(fixture.service.run_auto_update_cycle().await, AutoUpdateOutcome::Checked { .. }));
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.1.0");
}

#[tokio::test]
async fn update_all_installs_ready_updates_without_recording_them() {
    let fixture = trusted_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", false), &["FIXTURE_ECHO_TOKEN"]);
    fixture.service.catalog(true).await.unwrap();
    fixture.start_a_run();

    let summary = fixture.service.update_all_ready().await.unwrap();

    assert_eq!(summary.updated.len(), 1);
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.1.0");
    assert!(fixture.service.recent_auto_updates().unwrap().is_empty());
}

#[test]
fn history_keeps_the_newest_updates_first() {
    let database = Database::open_in_memory().unwrap();
    for index in 0..HISTORY_LIMIT + 3 {
        let change = PluginVersionChange {
            name: format!("plugin-{index}"),
            from_version: "1.0.0".into(),
            to_version: "1.0.1".into(),
        };
        record_auto_updates(&database, &[change], &format!("2026-11-20T00:00:{index:02}Z")).unwrap();
    }
    record_auto_updates(&database, &[], "2026-11-21T00:00:00Z").unwrap();
    let history = super::super::auto_update::read_history(&database).unwrap();
    assert_eq!(history.len(), HISTORY_LIMIT);
    assert_eq!(history[0].name, format!("plugin-{}", HISTORY_LIMIT + 2));
    let json = serde_json::to_value(&history[0]).unwrap();
    assert!(json.get("fromVersion").is_some() && json.get("updatedAt").is_some());
}

#[tokio::test]
async fn community_updates_wait_for_the_user_and_update_all_still_offers_them() {
    let fixture = Fixture::new();
    fixture.publish_community("1.0.0", good_tarball());
    fixture.service.install(PLUGIN, &echo_catalog_permissions()).await.unwrap();
    trust(&fixture.service, PLUGIN).await.unwrap();
    // Same permissions as the installed version: an official plugin would update by itself.
    fixture.publish_community("1.1.0", tarball_at("1.1.0", false));

    let outcome = fixture.service.run_auto_update_cycle().await;

    let AutoUpdateOutcome::Checked { summary, .. } = outcome else { panic!("{outcome:?}") };
    assert!(summary.updated.is_empty() && summary.failed.is_empty(), "{summary:?}");
    assert_eq!(summary.needs_approval, vec![PLUGIN.to_owned()]);
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.0.0");
    assert!(fixture.service.recent_auto_updates().unwrap().is_empty());
    let entry = fixture.service.catalog(false).await.unwrap().plugins.remove(0);
    assert!(entry.update_available, "listed as an available update");

    let summary = fixture.service.update_all_ready().await.unwrap();

    assert_eq!(summary.updated.len(), 1, "{summary:?}");
    let installed = fixture.service.installed(PLUGIN).unwrap();
    assert_eq!(installed.version, "1.1.0");
    assert!(installed.trusted, "asked for nothing more, so trust stays");
}

#[tokio::test]
async fn a_plugin_installed_as_community_waits_even_if_the_catalog_stops_saying_so() {
    let fixture = Fixture::new();
    fixture.publish_community("1.0.0", good_tarball());
    fixture.service.install(PLUGIN, &echo_catalog_permissions()).await.unwrap();
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", false), &["FIXTURE_ECHO_TOKEN"]);

    let outcome = fixture.service.run_auto_update_cycle().await;

    let AutoUpdateOutcome::Checked { summary, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!(summary.needs_approval, vec![PLUGIN.to_owned()]);
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.0.0");
}

#[tokio::test]
async fn update_all_keeps_the_permission_check_for_community_plugins() {
    let fixture = Fixture::new();
    fixture.publish_community("1.0.0", good_tarball());
    fixture.service.install(PLUGIN, &echo_catalog_permissions()).await.unwrap();
    // The entry understates its tarball: Update all must refuse it like any other update.
    let tarball = tarball_at("1.1.0", true);
    fixture.publish_community("1.1.0", tarball);
    fixture.service.catalog(true).await.unwrap();

    let summary = fixture.service.update_all_ready().await.unwrap();

    assert!(summary.updated.is_empty());
    assert_eq!(summary.failed.len(), 1, "{summary:?}");
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.0.0");
}

#[tokio::test]
async fn an_update_says_what_it_adds_and_is_refused_when_less_is_approved() {
    let fixture = installed_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", true), &["FIXTURE_ECHO_TOKEN", EXTRA_SETTING]);
    let catalog = fixture.service.catalog(true).await.unwrap();

    // The catalog tells what is new before anyone approves it.
    let entry = &catalog.plugins[0];
    assert!(entry.update_needs_approval);
    let changes = entry.permission_changes.as_ref().expect("the update says what it adds");
    assert_eq!(changes.added.env, [EXTRA_SETTING]);
    assert!(changes.removed.is_empty());

    let still_the_old = super::echo_catalog_permissions();
    let refused = fixture.service.update(PLUGIN, Some(&still_the_old)).await.unwrap_err();
    assert!(
        matches!(&refused, AppError::PluginAsksForMore(_)) && refused.to_string().contains("more than you approved"),
        "{refused}"
    );
    let without_approval = fixture.service.update(PLUGIN, None).await.unwrap_err();
    assert!(
        matches!(&without_approval, AppError::PluginAsksForMore(_))
            && without_approval.to_string().contains(EXTRA_SETTING),
        "{without_approval}"
    );
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.0.0");
}

fn at(text: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&chrono::Utc)
}

/// A paused run holds updates for [`STALE_PAUSE`] (7 days) after it paused, not one second more.
#[test]
fn a_pause_holds_updates_for_seven_days() {
    let paused_at = "2026-12-19T10:00:00+00:00";
    let seven_days = chrono::Duration::from_std(STALE_PAUSE).unwrap();
    assert_eq!(seven_days, chrono::Duration::days(7));
    let second = chrono::Duration::seconds(1);
    assert!(pause_holds_updates(paused_at, at(paused_at) + seven_days - second), "just under");
    assert!(!pause_holds_updates(paused_at, at(paused_at) + seven_days), "seven days");
    assert!(!pause_holds_updates(paused_at, at(paused_at) + seven_days + second), "just over");
    // Another offset is the same moment; a pause ahead of the clock still holds.
    assert!(pause_holds_updates("2026-12-19T17:00:00+07:00", at(paused_at) + seven_days - second));
    assert!(pause_holds_updates(paused_at, at(paused_at) - chrono::Duration::hours(1)));
    // A time that cannot be read does not hold: it could never stop holding.
    for broken in ["", "yesterday", "2026-13-40T99:00:00Z", "1735000000"] {
        assert!(!pause_holds_updates(broken, at(paused_at)), "{broken:?}");
    }
}

/// From the database: the time of the run's last pause counts, else its start; a running run
/// holds whatever its age; a broken time holds nothing.
#[tokio::test]
async fn which_runs_hold_updates() {
    let fixture = Fixture::new();
    let paused_at = "2026-12-19T10:00:00+00:00";
    let seven_days = chrono::Duration::days(7);
    let second = chrono::Duration::seconds(1);
    let paused = fixture.pause_a_run_at("2026-12-01T10:00:00+00:00");
    fixture.db.mark_run_resumed(&paused).unwrap();
    fixture.db.append_run_event_at(&paused, &serde_json::json!({"type": "run_paused"}), paused_at).unwrap();
    fixture.db.mark_run_paused(&paused, "{}", &serde_json::json!([])).unwrap();
    assert!(has_active_runs_at(&fixture.db, at(paused_at) + seven_days - second), "the last pause counts");
    assert!(!has_active_runs_at(&fixture.db, at(paused_at) + seven_days + second));

    // Paused without a `run_paused` event: its start counts (it started now).
    let without_event = fixture.start_a_run();
    fixture.db.mark_run_paused(&without_event, "{}", &serde_json::json!([])).unwrap();
    let now = chrono::Utc::now();
    assert!(has_active_runs_at(&fixture.db, now));
    assert!(!has_active_runs_at(&fixture.db, now + seven_days + chrono::Duration::minutes(1)));
    fixture.db.finish_run(&without_event, crate::storage::models::RunStatus::Aborted, None, None).unwrap();

    // A broken pause time does not hold.
    fixture.pause_a_run_at("not a time");
    assert!(!has_active_runs_at(&fixture.db, at(paused_at) + seven_days + second));

    // A run that is working holds, however long ago it started.
    let running = fixture.start_a_run();
    assert!(has_active_runs_at(&fixture.db, now + chrono::Duration::days(365)));
    fixture.db.finish_run(&running, crate::storage::models::RunStatus::Succeeded, None, None).unwrap();
    assert!(!has_active_runs_at(&fixture.db, now + chrono::Duration::days(365)));
}

/// Runs left waiting at a question since long ago no longer hold the updates; one paused
/// recently still does.
#[tokio::test]
async fn runs_left_waiting_for_long_no_longer_hold_updates() {
    let fixture = trusted_fixture().await;
    fixture.publish_with_env("1.1.0", tarball_at("1.1.0", false), &["FIXTURE_ECHO_TOKEN"]);
    let now = chrono::Utc::now();
    let recent = fixture.pause_a_run_at(&(now - chrono::Duration::days(6)).to_rfc3339());
    fixture.pause_a_run_at(&(now - chrono::Duration::days(10)).to_rfc3339());
    fixture.pause_a_run_at(&(now - chrono::Duration::days(10)).to_rfc3339());

    assert_eq!(fixture.service.run_auto_update_cycle().await, AutoUpdateOutcome::RunsActive);
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.0.0");

    fixture.db.finish_run(&recent, crate::storage::models::RunStatus::Aborted, None, None).unwrap();
    let outcome = fixture.service.run_auto_update_cycle().await;
    assert!(matches!(outcome, AutoUpdateOutcome::Checked { stopped_for_runs: false, .. }), "{outcome:?}");
    assert_eq!(fixture.service.installed(PLUGIN).unwrap().version, "1.1.0");
}

/// The log says a run no longer holds updates once, not at every try every 15 minutes.
#[test]
fn a_stale_run_is_told_once() {
    assert!(first_time_stale("test-only-stale-run-a"));
    assert!(!first_time_stale("test-only-stale-run-a"));
    assert!(!first_time_stale("test-only-stale-run-a"));
    assert!(first_time_stale("test-only-stale-run-b"));
}
