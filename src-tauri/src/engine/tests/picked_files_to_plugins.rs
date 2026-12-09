//! A file picked on the run form reaches a plugin that sends files from folders its own setting
//! lists (`whatsapp-web.send_file` and `WHATSAPP_WEB_ALLOWED_FILE_DIRS`): the app copies it to
//! `uploads/` of the agent's folder, gives the plugin that folder as its setting for the run
//! unless the person set it, and the step reads the absolute path of the copy
//! (`{{#sys.run_dir#}}/uploads/{{#start.<input>#}}`). A stand-in plugin
//! (`fixtures/plugins/local-file-fakes/file-sender`) takes a file the way whatsapp-web does: an
//! absolute path, inside the allowed folders. Nothing is sent.

use super::*;

const FAKE_PLUGIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/local-file-fakes/file-sender");

/// As the builder writes it now (`exact_work::picked_files_for_other_plugins`).
const SEND_A_PICTURE: &str = r#"
version: "1"
name: send-a-picture
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: promo_image, type: file, required: true, label: Promo picture }
    - id: send_image
      type: file-sender.send_file
      title: Send the promo picture
      file: "{{#sys.run_dir#}}/uploads/{{#start.promo_image#}}"
    - id: end
      type: end
      outputs:
        - { variable: given, value_selector: [send_image, data] }
  edges:
    - { source: start, target: send_image }
    - { source: send_image, target: end }
"#;

fn python_is_missing() -> bool {
    let missing = std::process::Command::new("python3").arg("--version").output().is_err();
    if missing {
        eprintln!("python3 is not installed: skipped");
    }
    missing
}

/// A PNG the app accepts as a picture (the 1x1 image of the attachment tests would do; this is
/// a valid header and one pixel).
fn tiny_png() -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap()
}

#[tokio::test]
async fn a_picked_picture_reaches_a_plugin_that_sends_files_from_its_own_folders() {
    if python_is_missing() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let plugin_folder = home.path().join("plugin-source").join("file-sender");
    std::fs::create_dir_all(&plugin_folder).unwrap();
    for file in ["graphrt-plugin.json", "plugin.py"] {
        std::fs::copy(std::path::Path::new(FAKE_PLUGIN).join(file), plugin_folder.join(file)).unwrap();
    }
    let files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    let mut harness = harness_with_answers(&[]);
    harness.runs = harness.runs.with_agent_files(files.clone());
    let plugins = crate::plugins::tests::Fixture::new();
    plugins.service.link_project_plugin(&plugin_folder).await.unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    plugins.service.activate();
    let agent = create_agent(&harness.db, SEND_A_PICTURE);
    // The person's picture is somewhere the plugin may not read.
    let picture = home.path().join("Pictures").join("promo desember.png");
    std::fs::create_dir_all(picture.parent().unwrap()).unwrap();
    std::fs::write(&picture, tiny_png()).unwrap();

    let run = harness
        .runs
        .start_run_with_chosen_files(&agent.id, RunTrigger::Test, json!({ "promo_image": picture }))
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    crate::plugins::active::publish(None);

    let folder = files.agent_folder(&agent.id).unwrap();
    let given = &outputs["given"];
    // The plugin was given the agent's folder, and only that, to read from.
    assert_eq!(given["allowed_dirs"], json!([folder.display().to_string()]), "{given}");
    // What it read is the copy in the agent's folder, by its absolute path.
    let copy = std::fs::canonicalize(folder.join("uploads").join("promo desember.png")).unwrap();
    assert_eq!(given["path"], json!(copy.display().to_string()), "{given}");
    assert_eq!(given["sent"], json!("promo desember.png"));
    assert!(given["bytes"].as_u64().unwrap_or(0) > 0, "{given}");
}
