//! The outreach loop with the real plugins it is built with, as far as that goes without a
//! WhatsApp account. Skipped (they pass) unless `GRAPHRT_PLUGIN_SOURCES` names a checkout of
//! `Graphrt/graphrt-plugins` (with `npm ci` done in `whatsapp-web`) and Node.js is installed;
//! the workflow `fixtures.yml` runs them.
//!
//! - **Not twice across runs**: the real `state-store` plugin. The first run handles every
//!   contact, waits between two of them (`delay`) and marks each after it was "sent"; the second
//!   run, a new run of the same agent, leaves out the ones the first one sent to and handles
//!   only the new contact.
//! - **A picked file reaches `whatsapp-web.send_file`**: the real `whatsapp-web` plugin gets the
//!   path the builder writes (`{{#sys.run_dir#}}/uploads/{{#start.<input>#}}`). Its own check of
//!   the file (absolute, inside `WHATSAPP_WEB_ALLOWED_FILE_DIRS`, a regular file) comes before
//!   it opens WhatsApp, so a run that stops at "not logged in" (or at the browser, where none is
//!   installed) has passed it; the same file where the person keeps it is refused by that
//!   check. Nothing is sent: no account is linked in the profile folder the test gives it, and
//!   the test does not run on a computer that has a WhatsApp Web profile of its own.

use super::*;

/// The folder of plugin `name` in the checkout, or `None` (with a line saying why) when the
/// test cannot run here.
fn plugin_source(name: &str) -> Option<std::path::PathBuf> {
    let Some(sources) = std::env::var_os("GRAPHRT_PLUGIN_SOURCES") else {
        eprintln!("GRAPHRT_PLUGIN_SOURCES is not set: skipped");
        return None;
    };
    if std::process::Command::new("node").arg("--version").output().is_err() {
        eprintln!("node is not installed: skipped");
        return None;
    }
    let folder = std::path::PathBuf::from(sources).join(name);
    assert!(folder.join("graphrt-plugin.json").is_file(), "{} is not a plugin folder", folder.display());
    Some(folder)
}

/// A copy of the plugin's folder outside the checkout, so linking it never touches the checkout.
fn copied(source: &std::path::Path, into: &std::path::Path) -> std::path::PathBuf {
    let target = into.join(source.file_name().unwrap());
    let status = std::process::Command::new("cp").arg("-r").arg(source).arg(&target).status().unwrap();
    assert!(status.success(), "could not copy {}", source.display());
    target
}

/// The loop of the reference agent (`fixtures/flows/maps_whatsapp_outreach.yaml`) around the
/// send: ids, the ones not handled before, the loop, the mark after the send, the pause.
const NOT_TWICE: &str = r#"
version: "1"
name: not-twice
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: places, type: json, required: true }
        - { variable: shortest_pause, type: number, required: false, default: 0.05 }
        - { variable: longest_pause, type: number, required: false, default: 0.1 }
    - id: with_phone
      type: code
      code_language: javascript
      variables: [{ variable: places, value_selector: [start, places] }]
      code: |
        function main({ places }) {
          return { businesses: places, ids: places.map((place) => place.phone) };
        }
      outputs: { businesses: { type: any }, ids: { type: any } }
    - id: not_sent_before
      type: state-store.filter_unseen
      namespace: not-twice-sent
      ids: "{{#with_phone.ids#}}"
      mark: false
    - id: new_only
      type: code
      code_language: javascript
      variables:
        - { variable: businesses, value_selector: [with_phone, businesses] }
        - { variable: fresh, value_selector: [not_sent_before, data, new_ids] }
      code: |
        function main({ businesses, fresh }) {
          const unseen = new Set(Array.isArray(fresh) ? fresh : []);
          const kept = businesses.filter((business) => unseen.has(business.phone));
          return { businesses: kept, already_messaged: businesses.length - kept.length };
        }
      outputs: { businesses: { type: any }, already_messaged: { type: number } }
    - { id: each_place, type: iteration, iterator_selector: [new_only, businesses], output_selector: [pause, waited_ms], is_parallel: false }
    - { id: each_place_start, type: iteration-start, parent: each_place }
    - id: send_message
      type: template-transform
      parent: each_place
      template: "to {{ phone }}"
      variables: [{ variable: phone, value_selector: [each_place, item, phone] }]
    - id: remember_sent
      type: state-store.mark_seen
      parent: each_place
      namespace: not-twice-sent
      ids: ["{{#each_place.item.phone#}}"]
    - id: pause
      type: delay
      parent: each_place
      min_seconds: "{{#start.shortest_pause#}}"
      max_seconds: "{{#start.longest_pause#}}"
    - id: end
      type: end
      outputs:
        - { variable: handled, value_selector: [new_only, businesses] }
        - { variable: already_messaged, value_selector: [new_only, already_messaged] }
        - { variable: waits, value_selector: [each_place, output] }
  edges:
    - { source: start, target: with_phone }
    - { source: with_phone, target: not_sent_before }
    - { source: not_sent_before, target: new_only }
    - { source: new_only, target: each_place }
    - { source: each_place_start, target: send_message }
    - { source: send_message, target: remember_sent }
    - { source: remember_sent, target: pause }
    - { source: each_place, target: end }
"#;

async fn run_to_the_end(harness: &Harness, agent: &Agent, inputs: serde_json::Value) -> serde_json::Value {
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, inputs).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    harness.db.get_run(&run.id).unwrap().outputs.unwrap()
}

fn phones(outputs: &serde_json::Value) -> Vec<&str> {
    outputs["handled"].as_array().unwrap().iter().map(|business| business["phone"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn real_plugins_a_contact_sent_to_in_one_run_is_left_out_of_the_next() {
    let Some(source) = plugin_source("state-store") else { return };
    let home = tempfile::tempdir().unwrap();
    let plugin_folder = copied(&source, home.path());
    let harness = harness_with_answers(&[]);
    let plugins = crate::plugins::tests::Fixture::new();
    let linked = plugins.service.link_project_plugin(&plugin_folder).await.unwrap();
    // The person's own store (`~/.graphrt/state-store`) is not touched by a test. A setting only
    // reaches a plugin the person trusts.
    let store = home.path().join("store");
    plugins.service.set_trusted("state-store", true, Some(&linked.permissions)).await.unwrap();
    plugins.service.set_config("state-store", "STATE_STORE_DIR", &store.display().to_string()).await.unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    plugins.service.activate();
    let agent = create_agent(&harness.db, NOT_TWICE);
    let first_places = json!([
        { "name": "Kopi Satu", "phone": "+62811" },
        { "name": "Kopi Dua", "phone": "+62812" },
    ]);
    let later_places = json!([
        { "name": "Kopi Satu", "phone": "+62811" },
        { "name": "Kopi Dua", "phone": "+62812" },
        { "name": "Kopi Tiga", "phone": "+62813" },
    ]);

    let first = run_to_the_end(&harness, &agent, json!({ "places": first_places })).await;
    let second = run_to_the_end(&harness, &agent, json!({ "places": later_places.clone() })).await;
    let third = run_to_the_end(&harness, &agent, json!({ "places": later_places })).await;
    crate::plugins::active::publish(None);

    assert_eq!(phones(&first), ["+62811", "+62812"], "{first}");
    assert_eq!(first["already_messaged"], json!(0), "{first}");
    // Each of the two waited between the bounds the run gave (50 to 100 ms).
    let waits: Vec<i64> = first["waits"].as_array().unwrap().iter().map(|wait| wait.as_i64().unwrap()).collect();
    assert!(waits.len() == 2 && waits.iter().all(|wait| (50..=100).contains(wait)), "{first}");
    // A new run of the same agent: the two of the first run are left out, the new one is handled.
    assert_eq!(phones(&second), ["+62813"], "{second}");
    assert_eq!(second["already_messaged"], json!(2), "{second}");
    assert!(phones(&third).is_empty(), "{third}");
    assert_eq!(third["already_messaged"], json!(3), "{third}");
    assert!(store.join("not-twice-sent.json").is_file(), "the plugin keeps the ids in the folder it was given");
}

/// As the builder writes a picked file for `whatsapp-web.send_file`, and the bare input a draft
/// used to pass (`exact_work::picked_files_for_other_plugins` sends that one back).
fn send_a_file(file: &str) -> String {
    format!(
        r#"
version: "1"
name: send-a-file
graph:
  nodes:
    - id: start
      type: start
      variables:
        - {{ variable: promo_file, type: file, required: true, label: Promo file }}
    - id: send_file
      type: whatsapp-web.send_file
      phone: "+62 811 0000 000"
      file: "{file}"
      caption: "Promo"
    - id: end
      type: end
      outputs:
        - {{ variable: sent, value_selector: [send_file, data] }}
  edges:
    - {{ source: start, target: send_file }}
    - {{ source: send_file, target: end }}
"#
    )
}

fn own_profile_exists() -> bool {
    crate::local_cli::detect::home_dir().is_some_and(|home| home.join(".graphrt").join("whatsapp-web").exists())
}

/// The error a run of `flow_yaml` with the picked `file` stops with.
async fn error_of_a_send(harness: &Harness, flow_yaml: &str, file: &std::path::Path) -> String {
    let agent = create_agent(&harness.db, flow_yaml);
    let run = harness
        .runs
        .start_run_with_chosen_files(&agent.id, RunTrigger::Test, json!({ "promo_file": file }))
        .await
        .unwrap();
    // The plugin starts a browser and opens WhatsApp Web before it can say that no account is
    // linked: that takes far longer than a step of the other tests, most of all on a busy machine.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(240);
    loop {
        let stored = harness.db.get_run(&run.id).unwrap();
        if matches!(stored.status, RunStatus::Failed | RunStatus::Succeeded) {
            assert_eq!(stored.status, RunStatus::Failed, "nothing can be sent without a linked account");
            return stored.error_message.unwrap_or_default();
        }
        assert!(tokio::time::Instant::now() < deadline, "the send did not end in four minutes");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

#[tokio::test]
async fn real_plugins_a_picked_file_passes_the_file_check_of_whatsapp_web() {
    let Some(source) = plugin_source("whatsapp-web") else { return };
    // Never on a computer where the plugin's own profile folder exists: should the test's
    // profile setting ever fail to reach the plugin, a linked account could really send.
    if own_profile_exists() {
        eprintln!("this computer has a WhatsApp Web profile of its own: skipped");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let plugin_folder = copied(&source, home.path());
    let files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    let mut harness = harness_with_answers(&[]);
    harness.runs = harness.runs.with_agent_files(files);
    let plugins = crate::plugins::tests::Fixture::new();
    let linked = plugins.service.link_project_plugin(&plugin_folder).await.unwrap();
    // An empty profile: no account is linked, so nothing can be sent.
    let profile = home.path().join("profile");
    plugins.service.set_trusted("whatsapp-web", true, Some(&linked.permissions)).await.unwrap();
    plugins
        .service
        .set_config("whatsapp-web", "WHATSAPP_WEB_PROFILE_DIR", &profile.display().to_string())
        .await
        .unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    plugins.service.activate();
    // The person's file is somewhere the plugin may not read.
    let picked = home.path().join("Documents").join("promo desember.pdf");
    std::fs::create_dir_all(picked.parent().unwrap()).unwrap();
    std::fs::write(&picked, b"%PDF-1.4\n%%EOF\n").unwrap();

    let by_copy = "{{#sys.run_dir#}}/uploads/{{#start.promo_file#}}";
    let reached = error_of_a_send(&harness, &send_a_file(by_copy), &picked).await;
    // The same file where the person keeps it, which is not a folder the plugin was given.
    let outside = error_of_a_send(&harness, &send_a_file(&picked.display().to_string()), &picked).await;
    crate::plugins::active::publish(None);
    eprintln!("whatsapp-web stopped at: {reached}");

    // Past the plugin's file check: it stopped at WhatsApp itself (no account linked here), or
    // at the browser on a machine without one.
    assert!(
        reached.contains("WhatsApp Web is not logged in") || reached.contains("WhatsApp Web step"),
        "the run did not get to WhatsApp: {reached}"
    );
    for refusal in ["ALLOWED_FILE_DIRS", "absolute path", "File not found", "not a regular file"] {
        assert!(!reached.contains(refusal), "the plugin refused the file: {reached}");
    }
    // The check is real: the file where the person keeps it is refused by it.
    assert!(outside.contains("is outside WHATSAPP_WEB_ALLOWED_FILE_DIRS"), "{outside}");
    assert!(!own_profile_exists(), "the plugin's own profile folder was not made: it used the test's");
}
