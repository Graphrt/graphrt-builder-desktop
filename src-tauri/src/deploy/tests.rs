//! `DeployService` end to end with a fake `graphrt` binary (Unix shell script), the in-memory
//! keychain and a fake HTTP client.

use std::sync::{Arc, Mutex};

use super::http::tests::FakeHttp;
use super::*;
use crate::credentials::ModelProvider;
use crate::storage::models::{AgentKind, NewAgent};

#[derive(Debug, Default)]
struct RecordedEvents(Mutex<Vec<DeployEvent>>);

impl DeployEventSink for RecordedEvents {
    fn send(&self, event: DeployEvent) {
        self.0.lock().unwrap().push(event);
    }
}

const FLOW: &str = r#"
name: menu
graph:
  nodes:
    - id: start
      type: start
    - id: answer
      type: llm
      title: Answer
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: hello }
    - id: end
      type: end
  edges:
    - { source: start, target: answer }
    - { source: answer, target: end }
"#;

struct Harness {
    service: DeployService,
    db: Arc<Database>,
    credentials: Arc<CredentialStore>,
    http: Arc<FakeHttp>,
    /// Read only by the Unix-only fake-CLI tests.
    #[cfg(unix)]
    events: Arc<RecordedEvents>,
    agent: Agent,
    _temp: tempfile::TempDir,
}

/// Releases the agent's latest version: only a release goes online.
fn release_latest(db: &Database, agent_id: &str) {
    let version = db.get_agent(agent_id).unwrap().current_version;
    db.create_release(
        agent_id,
        crate::storage::quality::NewRelease {
            agent_version: version,
            notes: "Test release".into(),
            check_id: None,
            passed: None,
            total: None,
            required_percent: 80,
            override_reason: Some("tests of the deploy service".into()),
        },
    )
    .unwrap();
}

fn harness(flow_yaml: &str) -> Harness {
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    let http = Arc::new(FakeHttp::default());
    let events = Arc::new(RecordedEvents::default());
    let agent = db
        .create_agent(NewAgent {
            name: "Menu questions chatbot".into(),
            kind: AgentKind::Chatbot,
            description: "Answers menu questions".into(),
            flow_yaml: flow_yaml.into(),
        })
        .unwrap();
    release_latest(&db, &agent.id);
    let service = DeployService::new(DeployServiceConfig {
        app_data_dir: temp.path().to_path_buf(),
        db: db.clone(),
        credentials: credentials.clone(),
        downloader: None,
        http: http.clone(),
        events: events.clone(),
        server: None,
    });
    Harness {
        service,
        db,
        credentials,
        http,
        #[cfg(unix)]
        events,
        agent,
        _temp: temp,
    }
}

fn ready_report() -> CompatibilityReport {
    CompatibilityReport { ready: true, items: Vec::new() }
}

fn fly_options() -> DeployOptions {
    DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Fly,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features: OnlineFeatures::default(),
        cloud_place: None,
        region: None,
    }
}

#[cfg(unix)]
fn fake_cli(folder: &std::path::Path, body: &str) -> PathBuf {
    let path = folder.join("fake-graphrt");
    crate::test_support::write_executable_script(&path, body);
    path
}

#[test]
fn deployment_names_and_versions() {
    let harness = harness(FLOW);
    let name = deployment_name_for(&harness.agent);
    assert!(name.starts_with("menu-questions-chatbot-"), "{name}");
    assert!(name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'));
    assert_eq!(next_version_label(None), "v1");
    assert_eq!(next_version_label(Some("v9")), "v10");
    assert_eq!(highest_version_label(["v1", "v10", "v2", "custom"].into_iter()), Some("v10"));
    assert_eq!(highest_version_label(std::iter::empty()), None);
    assert_eq!(ServerArea::from_fly_region(ServerArea::Europe.fly_region()), Some(ServerArea::Europe));
}

#[test]
fn image_references_are_checked() {
    assert_eq!(checked_image_reference(None).unwrap(), None);
    assert_eq!(checked_image_reference(Some("  ")).unwrap(), None, "empty means graphrt's own image");
    assert_eq!(
        checked_image_reference(Some(" ghcr.io/acme/graphrt:0.6.0 ")).unwrap().as_deref(),
        Some("ghcr.io/acme/graphrt:0.6.0")
    );
    assert!(checked_image_reference(Some("registry.fly.io/app@sha256:abc123")).is_ok());
    for refused in ["--rotate-api-key", "acme/graphrt latest", "img;rm -rf", &"a".repeat(300)] {
        assert!(checked_image_reference(Some(refused)).is_err(), "{refused}");
    }
}

#[test]
fn the_cli_is_not_available_without_a_pinned_release() {
    let harness = harness(FLOW);
    if cli_release::GRAPHRT_CLI_VERSION.is_none() {
        assert_eq!(harness.service.cli_info().status, CliStatus::NotAvailable);
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let error = runtime.block_on(harness.service.install_cli()).unwrap_err();
        assert!(error.to_string().contains("not available yet"), "{error}");
        assert!(error.to_string().contains("server image"), "says what is missing: {error}");
    }
}

#[tokio::test]
async fn accounts_are_checked_stored_in_the_keychain_and_forgotten() {
    let harness = harness(FLOW);
    harness.http.answer(http::FLY_TOKEN_CHECK_URL, 200, "[]");
    let account = harness
        .service
        .connect_account(&DeployAccountInput::Fly { access_token: "FlyV1 test_token_0123456789abcdefghij".into() })
        .await
        .unwrap();
    assert!(account.connected && account.can_deploy);
    let stored = harness.credentials.read_deploy_secret("account:fly").unwrap().unwrap();
    assert!(stored.contains("test_token_0123456789abcdefghij"));
    let listed = harness.service.list_accounts().unwrap();
    assert_eq!(listed.len(), 5);
    assert!(listed.iter().all(|account| account.summary.as_deref() != Some(stored.as_str())), "never the key itself");

    harness.http.answer(http::FLY_TOKEN_CHECK_URL, 401, "");
    let refused = harness
        .service
        .connect_account(&DeployAccountInput::Fly { access_token: "FlyV1 test_token_wrongwrongwrong".into() })
        .await;
    assert!(refused.unwrap_err().to_string().contains("didn't accept"));

    harness.service.disconnect_account(DeployProvider::Fly).await.unwrap();
    assert_eq!(harness.credentials.read_deploy_secret("account:fly").unwrap(), None);
    assert!(!harness.service.list_accounts().unwrap()[0].connected);
}

#[test]
fn compatibility_and_the_model_fix_make_a_new_version() {
    let flow = FLOW.replace("provider: openai, name: gpt-4o-mini", "provider: ollama, name: llama3");
    let harness = harness(&flow);
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-test").unwrap();
    let report = harness.service.check_compatibility(&harness.agent, &[], false).unwrap();
    assert!(!report.ready);
    let fix = report.items[0].fix.clone().unwrap();
    let agent = harness.service.apply_model_fix(&harness.agent.id, &fix).unwrap();
    assert_eq!(agent.current_version, harness.agent.current_version + 1);
    assert!(agent.flow_yaml.contains("openai") && agent.flow_yaml.contains("gpt-5.4-mini"));
    let after = harness.service.check_compatibility(&agent, &[], false).unwrap();
    assert!(after.ready, "{:?}", after.items);
    assert!(harness.service.apply_model_fix(&agent.id, &CompatibilityFix::SwitchWhatsAppToCloud).is_err());
}

#[test]
fn release_numbers_are_compared_as_numbers() {
    assert!(release_at_least("0.6.4", (0, 6, 4)));
    assert!(release_at_least("v0.10.0-rc.1", (0, 6, 4)));
    assert!(!release_at_least("0.6.3", (0, 6, 4)));
    assert!(!release_at_least("unreleased", (0, 6, 4)));
}

#[cfg(unix)]
fn google_place(project: &str) -> CloudPlace {
    CloudPlace { project: project.into(), region: "asia-southeast2".into() }
}

#[cfg(unix)]
fn google_options(place: Option<CloudPlace>) -> DeployOptions {
    DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::GoogleCloud,
        cloud_place: place,
        ..fly_options()
    }
}

/// A fake `graphrt` that knows Cloud Run, records its calls and fails with `billing_disabled`
/// while `{folder}/no-billing` exists.
#[cfg(unix)]
fn cloud_run_script(folder: &std::path::Path) -> String {
    format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV TOKEN=$GOOGLE_OAUTH_ACCESS_TOKEN FLY=$FLY_API_TOKEN CREDS=$GOOGLE_APPLICATION_CREDENTIALS" >> "{record}"
case "$2" in
  --help) echo "  --project <PROJECT>  Direct, Cloud Run: Google Cloud project id [default: \$GOOGLE_CLOUD_PROJECT]" ;;
  pause) echo '{{"type":"result","action":"pause","app":"menu","url":"https://menu-abc-et.a.run.app","status":"paused","changed":true}}' ;;
  remove) echo '{{"type":"result","action":"remove","app":"menu","removed":true,"secrets_deleted":["menu-graphrt-api-key"],"bucket_deleted":true,"service_account_deleted":true}}' ;;
  list-versions) echo '{{"type":"result","action":"list-versions","app":"menu","url":"https://menu-abc-et.a.run.app","current_version":"v1","versions":[{{"label":"v1","deployed_at":"2026-11-28T10:00:00Z","current":true,"revision":"menu-00001-abc","mode":"scale-to-zero","workflow":"agent","state":"serving"}}],"project":"graphrt","region":"asia-southeast2"}}' ;;
  *)
    if [ -f "{no_billing}" ]; then
      echo '{{"type":"error","code":"billing_disabled","message":"could not create the bucket: project graphrt has no active billing account. Link one at https://console.cloud.google.com/billing/linkedaccount?project=graphrt, then deploy again"}}'
      exit 1
    fi
    echo '{{"type":"step","step":"preparing","status":"done","message":"Preparing"}}'
    echo '{{"type":"result","action":"deploy","url":"https://menu-abc-et.a.run.app","version":"v1","app":"menu","workflow":"agent","api_key":"grk_once","serve":{{}},"store":null,"project":"graphrt","region":"asia-southeast2","image":"ghcr.io/graphrt/graphrt:0.6.4"}}'
    ;;
esac"#,
        record = folder.join("calls.txt").display(),
        no_billing = folder.join("no-billing").display(),
    )
}

#[cfg(unix)]
#[tokio::test]
async fn puts_an_agent_on_cloud_run_with_the_signed_in_google_account() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &cloud_run_script(folder.path())));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    let agent_id = harness.agent.id.clone();

    let not_signed_in =
        harness.service.deploy(&agent_id, google_options(Some(google_place("graphrt"))), &[], &ready_report()).await;
    assert!(
        matches!(not_signed_in, Err(AppError::DeployFailed(ref problem)) if problem.fix == Some(google_cloud::DeployFix::SignInAgain))
    );
    harness.service.sign_in_google_for_test("ana@example.com", "ya29.test-token").await;
    let accounts = harness.service.list_accounts().unwrap();
    let google = accounts.iter().find(|account| account.provider == DeployProvider::GoogleCloud).unwrap();
    assert!(google.connected && google.can_deploy, "{google:?}");
    assert_eq!(google.summary.as_deref(), Some("Signed in as ana@example.com"));
    let no_place = harness.service.deploy(&agent_id, google_options(None), &[], &ready_report()).await.unwrap_err();
    assert!(no_place.to_string().contains("Pick a Google Cloud project"), "{no_place}");

    std::fs::write(folder.path().join("no-billing"), "").unwrap();
    let refused = harness
        .service
        .deploy(&agent_id, google_options(Some(google_place("graphrt"))), &[], &ready_report())
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "deploy_failed");
    let details = refused.details().unwrap();
    assert_eq!(details["kind"], "billing_disabled");
    assert_eq!(details["fix"]["url"], "https://console.cloud.google.com/billing/linkedaccount?project=graphrt");
    assert!(refused.to_string().contains("no billing account"), "{refused}");
    std::fs::remove_file(folder.path().join("no-billing")).unwrap();

    let outcome = harness
        .service
        .deploy(&agent_id, google_options(Some(google_place("graphrt"))), &[], &ready_report())
        .await
        .unwrap();
    assert_eq!(outcome.api_key.as_deref(), Some("grk_once"));
    assert_eq!(outcome.view.deployment.url.as_deref(), Some("https://menu-abc-et.a.run.app"));
    assert_eq!(outcome.view.place, Some(google_place("graphrt")));
    assert_eq!(outcome.view.area, None, "Fly.io areas say nothing about Cloud Run");
    let calls = std::fs::read_to_string(folder.path().join("calls.txt")).unwrap();
    let deploy_line = calls.lines().rfind(|line| line.starts_with("ARGS deploy --target")).unwrap();
    assert!(deploy_line.contains("--target cloud-run --direct"), "{deploy_line}");
    assert!(deploy_line.contains("--project graphrt --region asia-southeast2"), "{deploy_line}");
    assert!(deploy_line.contains("--secret OPENAI_API_KEY"));
    assert!(calls.contains("ENV TOKEN=ya29.test-token FLY= CREDS="), "only the access token: {calls}");
    assert!(!calls.lines().filter(|line| line.starts_with("ARGS")).any(|line| line.contains("ya29")));

    let review = harness.service.review(&harness.agent, &[], DeployProvider::GoogleCloud).unwrap();
    assert_eq!(review.cloud_place, Some(google_place("graphrt")));
    let moved = harness
        .service
        .deploy(&agent_id, google_options(Some(google_place("other-project"))), &[], &ready_report())
        .await
        .unwrap_err();
    assert!(matches!(moved, AppError::Conflict(ref message) if message.contains("Take it offline first")), "{moved}");
    let to_fly = harness.service.deploy(&agent_id, fly_options(), &[], &ready_report()).await.unwrap_err();
    assert!(to_fly.to_string().contains("online with Google Cloud"), "{to_fly}");

    let paused = harness.service.manage(&agent_id, ManageAction::Pause).await.unwrap().unwrap();
    assert_eq!(paused.deployment.status, DeploymentStatus::Paused);
    let versions = harness.service.list_versions(&agent_id).await.unwrap();
    assert_eq!(versions.iter().map(|version| version.label.as_str()).collect::<Vec<_>>(), ["v1"]);
    let calls = std::fs::read_to_string(folder.path().join("calls.txt")).unwrap();
    let pause_line = calls.lines().find(|line| line.starts_with("ARGS deploy pause")).unwrap();
    assert!(pause_line.contains("--project graphrt --region asia-southeast2 --json"), "{pause_line}");

    assert_eq!(harness.service.manage(&agent_id, ManageAction::Remove).await.unwrap(), None);
    let project = harness.db.get_agent_setting(&agent_id, DEPLOY_PROJECT_KEY).unwrap();
    assert!(project.is_none_or(|value| value.is_null()), "the project is forgotten with the deployment");
}

/// A fake `graphrt` that knows Lambda (without a store), records its calls and refuses with
/// `permission_denied` while `{folder}/denied` exists.
#[cfg(unix)]
fn lambda_script(folder: &std::path::Path) -> String {
    format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV ID=$AWS_ACCESS_KEY_ID SECRET=$AWS_SECRET_ACCESS_KEY TOKEN=$AWS_SESSION_TOKEN PROFILE=$AWS_PROFILE" >> "{record}"
case "$2" in
  --help) echo "  --profile <PROFILE>  Direct, Lambda: AWS profile of ~/.aws/credentials / ~/.aws/config --chat-access --monitor --push --expire-approvals --drop-store" ;;
  capabilities) exit 2 ;;
  pause) echo '{{"type":"result","action":"pause","app":"graphrt-menu","url":"https://abc.lambda-url.ap-southeast-3.on.aws/","status":"paused","changed":true,"region":"ap-southeast-3"}}' ;;
  remove) echo '{{"type":"result","action":"remove","app":"graphrt-menu","removed":true,"region":"ap-southeast-3"}}' ;;
  *)
    if [ -f "{denied}" ]; then
      echo '{{"type":"error","code":"permission_denied","message":"could not create the function: User: arn:aws:iam::1:user/x is not authorized to perform: lambda:CreateFunction on resource: graphrt-menu"}}'
      exit 1
    fi
    echo '{{"type":"result","action":"deploy","url":"https://abc.lambda-url.ap-southeast-3.on.aws/","version":"v1","app":"graphrt-menu","workflow":"agent","api_key":"grk_lambda","region":"ap-southeast-3"}}'
    ;;
esac"#,
        record = folder.join("calls.txt").display(),
        denied = folder.join("denied").display(),
    )
}

#[cfg(unix)]
#[tokio::test]
async fn puts_an_agent_on_aws_lambda_with_the_saved_access_key() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &lambda_script(folder.path())));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    let agent_id = harness.agent.id.clone();
    let aws_options = |region: Option<&str>, features: OnlineFeatures| DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Aws,
        mode: DeployMode::AlwaysOn,
        region: region.map(str::to_owned),
        features,
        ..fly_options()
    };

    let review = harness.service.review(&harness.agent, &[], DeployProvider::Aws).unwrap();
    assert!(review.can_deploy && !review.store_features, "Lambda without a store: {review:?}");
    let not_connected = harness
        .service
        .deploy(&agent_id, aws_options(Some("ap-southeast-3"), OnlineFeatures::default()), &[], &ready_report())
        .await;
    assert!(
        matches!(not_connected, Err(AppError::DeployFailed(ref problem)) if problem.fix == Some(google_cloud::DeployFix::ConnectAgain { provider: DeployProvider::Aws })),
        "{not_connected:?}"
    );
    harness
        .credentials
        .set_deploy_secret(
            "account:aws",
            r#"{"accessKeyId":"AKIATESTTESTTEST1234","secretAccessKey":"test-secret-not-real","sessionToken":null}"#,
        )
        .unwrap();
    let no_region =
        harness.service.deploy(&agent_id, aws_options(None, OnlineFeatures::default()), &[], &ready_report()).await;
    assert!(no_region.unwrap_err().to_string().contains("Pick an AWS region"));
    let phone = OnlineFeatures { phone: true, ..OnlineFeatures::default() };
    let needs_store =
        harness.service.deploy(&agent_id, aws_options(Some("ap-southeast-3"), phone), &[], &ready_report()).await;
    assert!(needs_store.unwrap_err().to_string().contains("storage space"));

    std::fs::write(folder.path().join("denied"), "").unwrap();
    let denied = harness
        .service
        .deploy(&agent_id, aws_options(Some("ap-southeast-3"), OnlineFeatures::default()), &[], &ready_report())
        .await
        .unwrap_err();
    let details = denied.details().unwrap();
    assert_eq!((details["provider"].as_str(), details["kind"].as_str()), (Some("aws"), Some("permission_denied")));
    assert_eq!(details["role"], "lambda:CreateFunction");
    std::fs::remove_file(folder.path().join("denied")).unwrap();

    let chat = OnlineFeatures { chat: true, ..OnlineFeatures::default() };
    let outcome = harness
        .service
        .deploy(
            &agent_id,
            DeployOptions {
                environment: Default::default(),
                image: Some("123456789012.dkr.ecr.ap-southeast-3.amazonaws.com/graphrt:test".into()),
                ..aws_options(Some("ap-southeast-3"), chat)
            },
            &[],
            &ready_report(),
        )
        .await
        .unwrap();
    assert_eq!(outcome.view.deployment.url.as_deref(), Some("https://abc.lambda-url.ap-southeast-3.on.aws/"));
    assert_eq!(outcome.view.deployment.region.as_deref(), Some("ap-southeast-3"));
    assert_eq!(outcome.view.deployment.mode, DeployMode::ScaleToZero, "Lambda only scales to zero");
    let calls = std::fs::read_to_string(folder.path().join("calls.txt")).unwrap();
    let deploy_line = calls.lines().rfind(|line| line.starts_with("ARGS deploy --target")).unwrap();
    assert!(deploy_line.contains("--target lambda --direct"), "{deploy_line}");
    assert!(deploy_line.contains("--region ap-southeast-3 --mode scale-to-zero"), "{deploy_line}");
    assert!(deploy_line.contains("--chat") && !deploy_line.contains("--drop-store"), "{deploy_line}");
    assert!(!deploy_line.contains("--project"));
    assert!(calls.contains("ENV ID=AKIATESTTESTTEST1234 SECRET=test-secret-not-real TOKEN= PROFILE="), "{calls}");
    assert!(!calls.lines().filter(|line| line.starts_with("ARGS")).any(|line| line.contains("test-secret-not-real")));

    let moved = harness
        .service
        .deploy(&agent_id, aws_options(Some("us-east-1"), OnlineFeatures::default()), &[], &ready_report())
        .await
        .unwrap_err();
    assert!(moved.to_string().contains("Take it offline first"), "{moved}");
    assert_eq!(
        harness.service.review(&harness.agent, &[], DeployProvider::Aws).unwrap().region.as_deref(),
        Some("ap-southeast-3")
    );

    harness.service.manage(&agent_id, ManageAction::Pause).await.unwrap();
    let calls = std::fs::read_to_string(folder.path().join("calls.txt")).unwrap();
    let pause_line = calls.lines().find(|line| line.starts_with("ARGS deploy pause")).unwrap();
    assert!(
        pause_line.contains("--target lambda --direct") && pause_line.contains("--region ap-southeast-3 --json"),
        "{pause_line}"
    );
    assert!(harness.service.review(&harness.agent, &[], DeployProvider::Aws).unwrap().image.is_some());
    assert_eq!(harness.service.manage(&agent_id, ManageAction::Remove).await.unwrap(), None);
    let after = harness.service.review(&harness.agent, &[], DeployProvider::Aws).unwrap();
    assert_eq!(after.image, None, "a next deploy starts from graphrt's own image");
}

#[tokio::test]
async fn deploying_needs_fly_the_tools_and_saved_keys() {
    let harness = harness(FLOW);
    let not_fly = DeployOptions { environment: Default::default(), provider: DeployProvider::Azure, ..fly_options() };
    let error = harness.service.deploy(&harness.agent.id, not_fly, &[], &ready_report()).await.unwrap_err();
    assert!(error.to_string().contains("coming soon"), "{error}");
    let blocked = CompatibilityReport { ready: false, items: Vec::new() };
    assert!(harness.service.deploy(&harness.agent.id, fly_options(), &[], &blocked).await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn deploys_with_secrets_in_the_environment_then_updates_and_takes_offline() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    let script = format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV OPENAI=$OPENAI_API_KEY FLY=$FLY_API_TOKEN" >> "{record}"
case "$2" in
  --help) ;;
  pause) echo '{{"type":"result","action":"pause","app":"menu","url":"https://menu.fly.dev","status":"paused","changed":true}}' ;;
  resume) echo '{{"type":"result","action":"resume","app":"menu","url":"https://menu.fly.dev","status":"online","version":"v2","changed":true}}' ;;
  remove) echo '{{"type":"result","action":"remove","app":"menu","removed":true}}' ;;
  rollback) echo '{{"type":"result","action":"rollback","app":"menu","url":"https://menu.fly.dev","version":"v1","workflow":"agent"}}' ;;
  list-versions) echo '{{"type":"result","action":"list-versions","app":"menu","url":"https://menu.fly.dev","current_version":"v2","versions":[{{"label":"v2","deployed_at":"2026-11-24T16:00:00.123Z","current":true,"role":"current","mode":"scale-to-zero","workflow":"agent","state":"stopped"}},{{"label":"v1","deployed_at":"2026-11-23T09:12:00.000Z","current":false,"role":"standby","mode":"scale-to-zero","workflow":"agent","state":"stopped"}}]}}' ;;
  *)
    for step in preparing secrets starting checking; do
      echo "{{\"type\":\"step\",\"step\":\"$step\",\"status\":\"running\",\"message\":\"$step\"}}"
      echo "{{\"type\":\"step\",\"step\":\"$step\",\"status\":\"done\",\"message\":\"$step\"}}"
    done
    version=$(echo "$*" | sed 's/.*--version \([^ ]*\).*/\1/')
    # The key only on the first deploy, as graphrt does (null on later ones).
    if [ -f "{marker}" ]; then key=null; else key='"grk_shown_once"'; touch "{marker}"; fi
    echo "{{\"type\":\"result\",\"action\":\"deploy\",\"url\":\"https://menu.fly.dev\",\"version\":\"$version\",\"app\":\"menu\",\"workflow\":\"agent\",\"api_key\":$key}}"
    ;;
esac"#,
        marker = folder.path().join("key-made").display(),
        record = record.display()
    );
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"fly-secret"}"#).unwrap();

    let outcome = harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    assert_eq!(outcome.api_key.as_deref(), Some("grk_shown_once"));
    assert_eq!(outcome.workflow.as_deref(), Some("agent"));
    assert_eq!(outcome.view.deployment.status, DeploymentStatus::Working);
    assert_eq!(outcome.view.deployment.deployed_version_label.as_deref(), Some("v1"));
    assert_eq!(outcome.view.deployment.region.as_deref(), Some("sin"));
    assert!(!outcome.view.has_changes);
    assert!(outcome.view.has_api_key);
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{}", harness.agent.id)).unwrap().as_deref(),
        Some("grk_shown_once")
    );
    let steps =
        harness.events.0.lock().unwrap().iter().filter(|event| matches!(event, DeployEvent::Step { .. })).count();
    assert_eq!(steps, 8);

    let calls = std::fs::read_to_string(&record).unwrap();
    let argument_line = calls.lines().find(|line| line.starts_with("ARGS deploy --target")).unwrap();
    assert!(argument_line.contains("--secret OPENAI_API_KEY") && argument_line.contains("--region sin"));
    assert!(!calls
        .lines()
        .filter(|line| line.starts_with("ARGS"))
        .any(|line| line.contains("sk-openai-secret") || line.contains("fly-secret")));
    assert!(calls.contains("ENV OPENAI=sk-openai-secret FLY=fly-secret"));

    // A change makes the online copy outdated; updating deploys v2 from the new version.
    harness.db.update_agent_flow(&harness.agent.id, &FLOW.replace("hello", "hi there"), "Friendlier").unwrap();
    assert!(
        !harness.service.view(&harness.agent.id).unwrap().unwrap().has_changes,
        "an unreleased draft stays offline"
    );
    release_latest(&harness.db, &harness.agent.id);
    assert!(harness.service.view(&harness.agent.id).unwrap().unwrap().has_changes);
    let updated = harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    assert_eq!(updated.view.deployment.deployed_version_label.as_deref(), Some("v2"));
    assert!(!updated.view.has_changes);
    assert_eq!(updated.api_key, None, "a redeploy reports no key");
    assert!(updated.view.has_api_key);
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{}", harness.agent.id)).unwrap().as_deref(),
        Some("grk_shown_once"),
        "the saved key is kept when a redeploy reports none"
    );

    let history = harness.service.list_versions(&harness.agent.id).await.unwrap();
    assert_eq!(history.iter().map(|entry| entry.label.as_str()).collect::<Vec<_>>(), ["v2", "v1"]);
    assert!(history[0].is_current);
    assert_eq!(history[0].change_summary, "Friendlier");

    let paused = harness.service.manage(&harness.agent.id, ManageAction::Pause).await.unwrap().unwrap();
    assert_eq!(paused.deployment.status, DeploymentStatus::Paused);
    let rolled_back = harness
        .service
        .manage(&harness.agent.id, ManageAction::Rollback { version: "v1".into() })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rolled_back.deployment.deployed_version_label.as_deref(), Some("v1"));
    assert!(!rolled_back.has_changes, "going back online puts the release of v1 in use too");
    assert_eq!(harness.db.release_in_use(&harness.agent.id).unwrap().map(|release| release.number), Some(1));
    let after_roll_back = harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    assert_eq!(
        after_roll_back.view.deployment.deployed_version_label.as_deref(),
        Some("v3"),
        "v2 still exists on the provider: the next label is v3"
    );

    let labels: Vec<String> =
        harness.service.history(&harness.agent.id).unwrap().into_iter().map(|entry| entry.label).collect();
    assert_eq!(labels, ["v1", "v2", "v3"], "the release 2 version stays one to go back to");

    assert_eq!(harness.service.manage(&harness.agent.id, ManageAction::Remove).await.unwrap(), None);
    assert_eq!(harness.db.get_deployment(&harness.agent.id).unwrap(), None);
    assert_eq!(harness.credentials.read_deploy_secret(&format!("key:{}", harness.agent.id)).unwrap(), None);
}

/// A fake `graphrt` that deploys, lists v2 (current) and v1 (standby), and fails its roll back
/// while `{folder}/rollback-fails` exists, the way a Machine that never starts does.
#[cfg(unix)]
fn rollback_script(folder: &std::path::Path) -> String {
    format!(
        r#"case "$2" in
  --help) ;;
  rollback)
    if [ -f "{fails}" ]; then
      echo '{{"type":"error","code":"provider","message":"Machine 8edd412fd70918 did not start within 120 s"}}'
      exit 1
    fi
    echo '{{"type":"result","action":"rollback","app":"menu","url":"https://menu.fly.dev","version":"v1","workflow":"agent"}}' ;;
  list-versions) echo '{{"type":"result","action":"list-versions","app":"menu","url":"https://menu.fly.dev","current_version":"v2","versions":[{{"label":"v2","deployed_at":"2026-11-24T16:00:00.123Z","current":true,"role":"current","mode":"scale-to-zero","workflow":"agent","state":"started"}},{{"label":"v1","deployed_at":"2026-11-23T09:12:00.000Z","current":false,"role":"standby","mode":"scale-to-zero","workflow":"agent","state":"stopped"}}]}}' ;;
  *)
    version=$(echo "$*" | sed 's/.*--version \([^ ]*\).*/\1/')
    echo "{{\"type\":\"result\",\"action\":\"deploy\",\"url\":\"https://menu.fly.dev\",\"version\":\"$version\",\"app\":\"menu\",\"workflow\":\"agent\",\"api_key\":null}}"
    ;;
esac"#,
        fails = folder.join("rollback-fails").display()
    )
}

#[cfg(unix)]
#[tokio::test]
async fn going_back_to_a_release_changes_nothing_when_the_online_copy_cannot_switch() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &rollback_script(folder.path())));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"fly-secret"}"#).unwrap();
    let agent_id = harness.agent.id.clone();
    harness.service.deploy(&agent_id, fly_options(), &[], &ready_report()).await.unwrap();
    harness.db.update_agent_flow(&agent_id, &FLOW.replace("hello", "hi there"), "Friendlier").unwrap();
    release_latest(&harness.db, &agent_id);
    harness.service.deploy(&agent_id, fly_options(), &[], &ready_report()).await.unwrap();
    let in_use = |db: &Database| db.release_in_use(&agent_id).unwrap().map(|release| release.number);
    assert_eq!(in_use(&harness.db), Some(2));

    std::fs::write(folder.path().join("rollback-fails"), "").unwrap();
    let error = harness.service.put_release_in_use(&agent_id, 1).await.unwrap_err();
    assert!(matches!(error, AppError::OnlineSwitchFailed { release_number: 1, in_use_number: Some(2) }), "{error:?}");
    assert_eq!(error.code(), "online_switch_failed");
    let message = error.to_string();
    assert!(message.contains("release 2 stays in use here and online"), "{message}");
    assert!(!message.contains("Machine"), "no provider jargon: {message}");
    assert_eq!(in_use(&harness.db), Some(2), "the release in use here stays the one online");
    let view = harness.service.view(&agent_id).unwrap().unwrap();
    assert_eq!(view.deployment.deployed_version_label.as_deref(), Some("v2"));

    std::fs::remove_file(folder.path().join("rollback-fails")).unwrap();
    let (release, online) = harness.service.put_release_in_use(&agent_id, 1).await.unwrap();
    assert_eq!(release.number, 1);
    assert_eq!(online, OnlineSwitch::Switched { label: "v1".into() });
    assert_eq!(in_use(&harness.db), Some(1));
    assert!(harness.service.put_release_in_use(&agent_id, 1).await.is_err(), "already in use");
}

#[tokio::test]
async fn going_back_to_a_release_of_an_agent_that_is_not_online_switches_here() {
    let harness = harness(FLOW);
    let agent_id = harness.agent.id.clone();
    harness.db.update_agent_flow(&agent_id, &FLOW.replace("hello", "hi there"), "Friendlier").unwrap();
    release_latest(&harness.db, &agent_id);
    let (release, online) = harness.service.put_release_in_use(&agent_id, 1).await.unwrap();
    assert_eq!((release.number, online), (1, OnlineSwitch::NotOnline));
    assert_eq!(harness.db.release_in_use(&agent_id).unwrap().map(|release| release.number), Some(1));
}

#[cfg(unix)]
#[tokio::test]
async fn a_deploy_that_failed_after_storing_its_key_keeps_the_key_and_says_it_exists() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let script = r#"echo '{"type":"step","step":"secrets","status":"done","message":"set GRAPHRT_API_KEY"}'
echo '{"type":"step","step":"checking","status":"failed","message":"readyz critical"}'
echo '{"type":"api_key","api_key":"grk_live_after_failure"}'
echo '{"type":"error","code":"health_check_failed","message":"GET /readyz did not pass within 120 s"}'
exit 1"#;
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();

    let error = harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap_err();
    let message = error.to_string();
    assert!(message.contains("was created on Fly.io") && message.contains("access key is saved"), "{message}");
    assert!(message.contains("GET /readyz did not pass"), "{message}");
    assert!(!message.contains("grk_live_after_failure"), "the key is never in a message");
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{}", harness.agent.id)).unwrap().as_deref(),
        Some("grk_live_after_failure")
    );
    let record = harness.db.get_deployment(&harness.agent.id).unwrap().unwrap();
    assert_eq!(record.status, DeploymentStatus::Failed);
    assert_eq!(record.status_message.as_deref(), Some(message.as_str()));
    let logged = harness.events.0.lock().unwrap().clone();
    assert!(!format!("{logged:?}").contains("grk_live_after_failure"), "nor in the technical log");
}

#[cfg(unix)]
#[tokio::test]
async fn making_a_new_key_redeploys_the_online_version_with_rotation() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let record_path = folder.path().join("calls.txt");
    let script = format!(
        r#"echo "ARGS $*" >> "{record}"
case "$*" in
  *--rotate-api-key*) echo '{{"type":"result","action":"deploy","url":"https://menu.fly.dev","version":"v1","app":"menu","workflow":"agent","api_key":"grk_rotated"}}' ;;
  *) echo '{{"type":"result","action":"deploy","url":"https://menu.fly.dev","version":"v1","app":"menu","workflow":"agent","api_key":"grk_first"}}' ;;
esac"#,
        record = record_path.display()
    );
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();

    assert!(harness.service.rotate_api_key(&harness.agent.id).await.is_err(), "not online yet");
    let custom = DeployOptions {
        environment: Default::default(),
        image: Some("ghcr.io/acme/graphrt:0.6.0".into()),
        ..fly_options()
    };
    harness.service.deploy(&harness.agent.id, custom, &[], &ready_report()).await.unwrap();
    // A later change is not shipped by a key rotation: it keeps the online version.
    harness.db.update_agent_flow(&harness.agent.id, &FLOW.replace("hello", "changed"), "Changed").unwrap();
    release_latest(&harness.db, &harness.agent.id);

    let rotated = harness.service.rotate_api_key(&harness.agent.id).await.unwrap();
    assert_eq!(rotated.api_key, "grk_rotated");
    assert_eq!(rotated.problem, None);
    assert!(rotated.view.has_changes, "the online copy still runs the older version");
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{}", harness.agent.id)).unwrap().as_deref(),
        Some("grk_rotated")
    );
    let calls = std::fs::read_to_string(&record_path).unwrap();
    let rotation = calls.lines().find(|line| line.contains("--rotate-api-key")).unwrap();
    assert!(rotation.contains("--version v1") && rotation.contains("--mode scale-to-zero"), "{rotation}");
    assert!(rotation.contains("--image ghcr.io/acme/graphrt:0.6.0"), "the same image: {rotation}");
    assert!(!rotation.contains("--secret"), "the other secrets stay on Fly.io: {rotation}");
    assert_eq!(
        harness.service.review(&harness.agent, &[], DeployProvider::Fly).unwrap().image.as_deref(),
        Some("ghcr.io/acme/graphrt:0.6.0")
    );
}

/// A fake `graphrt` that deploys under the `--deployment` it is given and says so in the key,
/// and records its arguments and the key it was given for OpenAI.
#[cfg(unix)]
fn environments_script(record: &std::path::Path) -> String {
    format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV OPENAI=$OPENAI_API_KEY" >> "{record}"
deployment=$(echo "$*" | sed 's/.*--deployment \([^ ]*\).*/\1/')
case "$2" in
  --help) echo "  --profile <PROFILE>  Direct, Lambda: AWS profile of ~/.aws/credentials / ~/.aws/config --chat-access --monitor --push --expire-approvals --drop-store" ;;
  rollback) echo "{{\"type\":\"result\",\"action\":\"rollback\",\"app\":\"$deployment\",\"url\":\"https://$deployment.example\",\"version\":\"$3\"}}" ;;
  *)
    version=$(echo "$*" | sed 's/.*--version \([^ ]*\).*/\1/')
    echo "{{\"type\":\"result\",\"action\":\"deploy\",\"url\":\"https://$deployment.example\",\"version\":\"$version\",\"app\":\"$deployment\",\"workflow\":\"agent\",\"api_key\":\"grk_$deployment\"}}"
    ;;
esac"#,
        record = record.display()
    )
}

#[cfg(unix)]
fn aws_dev_options() -> DeployOptions {
    DeployOptions {
        provider: DeployProvider::Aws,
        mode: DeployMode::ScaleToZero,
        area: ServerArea::Asia,
        image: None,
        features: OnlineFeatures::default(),
        cloud_place: None,
        region: Some("ap-southeast-1".into()),
        environment: DeployEnvironment::Dev,
    }
}

#[cfg(unix)]
#[tokio::test]
async fn publishing_goes_to_dev_and_promoting_puts_the_same_file_in_prod() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &environments_script(&record)));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-team").unwrap();
    harness
        .credentials
        .set_deploy_secret(
            "account:aws",
            r#"{"accessKeyId":"AKIATESTTESTTEST1234","secretAccessKey":"test-secret-not-real","sessionToken":null}"#,
        )
        .unwrap();
    let id = harness.agent.id.clone();

    let dev = harness.service.deploy(&id, aws_dev_options(), &[], &ready_report()).await.unwrap();
    assert_eq!(dev.view.deployment.environment, DeployEnvironment::Dev);
    assert!(dev.view.deployment.deployment_name.ends_with("-dev"), "{}", dev.view.deployment.deployment_name);
    assert_eq!(dev.view.deployment.deployed_version_label.as_deref(), Some("v1"));
    assert!(harness.service.view(&id).unwrap().is_none(), "nothing is in prod before a promotion");
    assert!(harness.db.list_deployments().unwrap().is_empty(), "the list of online agents is prod only");
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{id}:dev")).unwrap().as_deref(),
        Some(format!("grk_{}", dev.view.deployment.deployment_name).as_str())
    );
    assert_eq!(harness.credentials.read_deploy_secret(&format!("key:{id}")).unwrap(), None);

    // A change goes to dev first: prod still runs what it ran.
    let prod = harness.service.promote(&id, &[]).await.unwrap();
    assert_eq!(prod.view.deployment.environment, DeployEnvironment::Prod);
    let prod_name = prod.view.deployment.deployment_name.clone();
    assert!(!prod_name.ends_with("-dev") && dev.view.deployment.deployment_name == format!("{prod_name}-dev"));
    assert_eq!(prod.view.deployment.deployed_version_label.as_deref(), Some("v1"));
    assert_eq!(prod.view.deployment.deployed_agent_version, dev.view.deployment.deployed_agent_version);
    assert_eq!(prod.api_key.as_deref(), Some(format!("grk_{prod_name}").as_str()));
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{id}")).unwrap().as_deref(),
        Some(format!("grk_{prod_name}").as_str()),
        "prod has a key of its own"
    );

    // v2 in dev, promoted: prod has v2 and dev is untouched by what happens in prod.
    harness.db.update_agent_flow(&id, &FLOW.replace("hello", "hi there"), "Friendlier").unwrap();
    release_latest(&harness.db, &id);
    let dev_two = harness.service.deploy(&id, aws_dev_options(), &[], &ready_report()).await.unwrap();
    assert_eq!(dev_two.view.deployment.deployed_version_label.as_deref(), Some("v2"));
    let prod_two = harness.service.promote(&id, &[]).await.unwrap();
    assert_eq!(prod_two.view.deployment.deployed_version_label.as_deref(), Some("v2"));
    assert_eq!(harness.service.history_in(&id, DeployEnvironment::Prod).unwrap().len(), 2);

    // Going back in prod moves prod only.
    let back = harness
        .service
        .manage_in(&id, DeployEnvironment::Prod, ManageAction::Rollback { version: "v1".into() })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(back.deployment.deployed_version_label.as_deref(), Some("v1"));
    let dev_view = harness.service.view_in(&id, DeployEnvironment::Dev).unwrap().unwrap();
    assert_eq!(dev_view.deployment.deployed_version_label.as_deref(), Some("v2"));

    let calls = std::fs::read_to_string(&record).unwrap();
    let rollback = calls.lines().find(|line| line.starts_with("ARGS deploy rollback")).unwrap();
    assert!(rollback.contains(&format!("--deployment {prod_name} ")), "{rollback}");

    // Taking prod offline leaves dev, and the other way round.
    assert_eq!(harness.service.manage_in(&id, DeployEnvironment::Prod, ManageAction::Remove).await.unwrap(), None);
    assert!(harness.service.view_in(&id, DeployEnvironment::Dev).unwrap().is_some());
    assert_eq!(harness.credentials.read_deploy_secret(&format!("key:{id}")).unwrap(), None);
    assert!(harness.credentials.read_deploy_secret(&format!("key:{id}:dev")).unwrap().is_some());
}

#[cfg(unix)]
#[tokio::test]
async fn promoting_needs_something_in_dev_first() {
    let harness = harness(FLOW);
    let error = harness.service.promote(&harness.agent.id, &[]).await.unwrap_err();
    assert!(matches!(error, AppError::NotFound(_)), "{error:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn an_environment_can_use_a_key_of_its_own() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &environments_script(&record)));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-team").unwrap();
    harness
        .credentials
        .set_deploy_secret(
            "account:aws",
            r#"{"accessKeyId":"AKIATESTTESTTEST1234","secretAccessKey":"test-secret-not-real","sessionToken":null}"#,
        )
        .unwrap();
    let agent = harness.db.released_agent(&harness.agent.id).unwrap();

    let keys = harness.service.environment_keys(&agent, &[]).unwrap();
    let openai = keys.iter().find(|key| key.env_name == "OPENAI_API_KEY").unwrap();
    assert!(openai.shared_saved && !openai.dev_own && !openai.prod_own);
    assert!(harness
        .service
        .set_environment_secret(&agent, &[], DeployEnvironment::Dev, "NOT_A_KEY_OF_THIS_AGENT", "x")
        .is_err());
    assert!(harness
        .service
        .set_environment_secret(&agent, &[], DeployEnvironment::Dev, "OPENAI_API_KEY", "  ")
        .is_err());
    harness.service.set_environment_secret(&agent, &[], DeployEnvironment::Dev, "OPENAI_API_KEY", "sk-dev").unwrap();
    let keys = harness.service.environment_keys(&agent, &[]).unwrap();
    assert!(keys[0].dev_own && !keys[0].prod_own);

    harness.service.deploy(&agent.id, aws_dev_options(), &[], &ready_report()).await.unwrap();
    harness.service.promote(&agent.id, &[]).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    let envs: Vec<&str> = calls.lines().filter(|line| line.starts_with("ENV OPENAI=")).collect();
    assert!(envs.contains(&"ENV OPENAI=sk-dev"), "dev used its own key: {envs:?}");
    assert!(envs.contains(&"ENV OPENAI=sk-team"), "prod used the team's key: {envs:?}");
    assert!(
        !calls.lines().filter(|line| line.starts_with("ARGS")).any(|line| line.contains("sk-")),
        "never in arguments"
    );

    // Prod gets one of its own; clearing dev's goes back to the team's.
    harness.service.set_environment_secret(&agent, &[], DeployEnvironment::Prod, "OPENAI_API_KEY", "sk-prod").unwrap();
    harness.service.clear_environment_secret(&agent, &[], DeployEnvironment::Dev, "OPENAI_API_KEY").unwrap();
    let keys = harness.service.environment_keys(&agent, &[]).unwrap();
    assert!(!keys[0].dev_own && keys[0].prod_own);

    // A key that only an environment has is enough there, and missing in the other.
    harness.credentials.delete_api_key(ModelProvider::Openai).unwrap();
    harness.service.set_environment_secret(&agent, &[], DeployEnvironment::Dev, "OPENAI_API_KEY", "sk-dev").unwrap();
    assert!(harness.service.deploy(&agent.id, aws_dev_options(), &[], &ready_report()).await.is_ok());
    let prod_options = DeployOptions { environment: DeployEnvironment::Prod, ..aws_dev_options() };
    assert!(
        harness.service.deploy(&agent.id, prod_options, &[], &ready_report()).await.is_ok(),
        "prod has its own too"
    );
    harness.service.clear_environment_secret(&agent, &[], DeployEnvironment::Prod, "OPENAI_API_KEY").unwrap();
    let prod_options = DeployOptions { environment: DeployEnvironment::Prod, ..aws_dev_options() };
    assert!(matches!(
        harness.service.deploy(&agent.id, prod_options, &[], &ready_report()).await,
        Err(AppError::MissingCredentials(_))
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn a_rotation_that_failed_after_storing_the_key_still_shows_it() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let script = r#"case "$*" in
  *--rotate-api-key*)
    echo '{"type":"api_key","api_key":"grk_rotated_live"}'
    echo '{"type":"error","code":"start_timeout","message":"the Machine did not boot"}'
    exit 1 ;;
  *) echo '{"type":"result","action":"deploy","url":"https://menu.fly.dev","version":"v1","app":"menu","workflow":"agent","api_key":"grk_first"}' ;;
esac"#;
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();

    let rotated = harness.service.rotate_api_key(&harness.agent.id).await.unwrap();
    assert_eq!(rotated.api_key, "grk_rotated_live");
    assert!(rotated.problem.as_deref().is_some_and(|problem| problem.contains("did not boot")));
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{}", harness.agent.id)).unwrap().as_deref(),
        Some("grk_rotated_live")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn status_from_the_cli_explains_what_is_wrong() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let status = include_str!("contract/fixtures/status-offline.json").trim();
    let script = format!("echo '{status}'");
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &script));
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    harness.db.save_deployment(&online_record(&harness.agent.id)).unwrap();
    let view = harness.service.refresh_status(&harness.agent.id).await.unwrap().unwrap();
    assert_eq!(view.deployment.status, DeploymentStatus::NeedsAttention);
    assert!(view.deployment.status_message.as_deref().is_some_and(|message| message.starts_with("Nothing is online")));
}

#[cfg(unix)]
#[tokio::test]
async fn removing_with_an_app_token_says_an_org_token_is_needed() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let script = r#"echo '{"type":"error","code":"unauthorized","message":"Fly refused the token (403)"}'
exit 1"#;
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), script));
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    harness.db.save_deployment(&online_record(&harness.agent.id)).unwrap();
    let error = harness.service.manage(&harness.agent.id, ManageAction::Remove).await.unwrap_err();
    assert!(error.to_string().contains("fly tokens create org"), "{error}");
    assert!(harness.db.get_deployment(&harness.agent.id).unwrap().is_some(), "nothing is forgotten");
}

fn online_record(agent_id: &str) -> DeploymentRecord {
    DeploymentRecord {
        environment: Default::default(),
        agent_id: agent_id.to_owned(),
        provider: DeployProvider::Fly,
        deployment_name: "menu".into(),
        app: Some("menu".into()),
        url: Some("https://menu.fly.dev".into()),
        region: Some("iad".into()),
        mode: DeployMode::AlwaysOn,
        deployed_version_label: Some("v1".into()),
        deployed_agent_version: Some(1),
        runtime_image: None,
        runtime_version: None,
        status: DeploymentStatus::Working,
        status_message: None,
        status_checked_at: None,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_first_deploy_is_recorded_with_its_plain_message() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let script = r#"echo '{"type":"step","step":"preparing","status":"failed"}'
echo '{"type":"error","code":"quota","message":"Fly.io needs a payment method on your account first"}'
exit 1"#;
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    let error = harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap_err();
    assert_eq!(error.to_string(), "Fly.io needs a payment method on your account first");
    let record = harness.db.get_deployment(&harness.agent.id).unwrap().unwrap();
    assert_eq!(record.status, DeploymentStatus::Failed);
}

#[tokio::test]
async fn health_checks_update_the_status_and_online_runs_are_listed() {
    let harness = harness(FLOW);
    harness.db.save_deployment(&online_record(&harness.agent.id)).unwrap();
    let view = harness.service.refresh_status(&harness.agent.id).await.unwrap().unwrap();
    assert_eq!(view.deployment.status, DeploymentStatus::NeedsAttention);
    harness.http.answer("https://menu.fly.dev/healthz", 200, "ok");
    let view = harness.service.refresh_status(&harness.agent.id).await.unwrap().unwrap();
    assert_eq!(view.deployment.status, DeploymentStatus::Working);

    harness.credentials.set_deploy_secret(&format!("key:{}", harness.agent.id), "grt_key").unwrap();
    harness.http.answer(
        "https://menu.fly.dev/v1/runs?limit=10",
        200,
        r#"[{"id":"r1","status":"succeeded","started_at":"2026-11-24T10:00:00Z"}]"#,
    );
    let runs = harness.service.online_runs(10).await.unwrap();
    assert_eq!(runs.runs.len(), 1);
    assert_eq!(runs.runs[0].source_name, "Menu questions chatbot");
    assert_eq!(runs.runs[0].place, "Fly.io");
    assert!(runs.problems.is_empty());
}

#[tokio::test]
async fn own_servers_are_tested_before_they_are_saved() {
    let harness = harness(FLOW);
    let refused = harness.service.connect_own_server("home-nas", "http://192.168.1.20:8080", "k").await;
    assert!(refused.unwrap_err().to_string().contains("didn't answer"));
    harness.http.answer("http://192.168.1.20:8080/healthz", 200, "ok");
    harness.http.answer("http://192.168.1.20:8080/v1/runs?limit=1", 401, "");
    let wrong_key = harness.service.connect_own_server("home-nas", "http://192.168.1.20:8080", "k").await;
    assert!(wrong_key.unwrap_err().to_string().contains("access key"));
    harness.http.answer("http://192.168.1.20:8080/v1/runs?limit=1", 200, "[]");
    let view = harness.service.connect_own_server("home-nas", "http://192.168.1.20:8080/", "server-key").await.unwrap();
    assert_eq!(view.server.url, "http://192.168.1.20:8080");
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("server:{}", view.server.id)).unwrap().as_deref(),
        Some("server-key")
    );
    harness.service.remove_own_server(&view.server.id).unwrap();
    assert!(harness.db.list_own_servers().unwrap().is_empty());
    assert_eq!(harness.credentials.read_deploy_secret(&format!("server:{}", view.server.id)).unwrap(), None);
}

#[test]
fn exports_a_bundle_or_yaml_without_keys() {
    let harness = harness(FLOW);
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-never-exported").unwrap();
    let folder = tempfile::tempdir().unwrap();
    let bundle_path = harness.service.export_agent_file(&harness.agent.id, &folder.path().join("menu.grt")).unwrap();
    let bytes = std::fs::read(&bundle_path).unwrap();
    let bundle = graphrt_bundle::Bundle::open(&bytes, &graphrt_bundle::OpenOptions::default()).unwrap();
    assert!(bundle.workflow(None).is_ok());
    assert!(!String::from_utf8_lossy(&bytes).contains("sk-never-exported"));
    let yaml_path = harness.service.export_agent_file(&harness.agent.id, &folder.path().join("menu.yaml")).unwrap();
    assert_eq!(std::fs::read_to_string(yaml_path).unwrap(), FLOW);
}

#[test]
fn only_the_release_in_use_is_exported() {
    let harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let draft = FLOW.replace("hello", "not released yet");
    harness.db.update_agent_flow(&harness.agent.id, &draft, "Draft").unwrap();
    let yaml_path = harness.service.export_agent_file(&harness.agent.id, &folder.path().join("menu.yaml")).unwrap();
    assert_eq!(std::fs::read_to_string(&yaml_path).unwrap(), FLOW, "the draft is not exported");

    let unreleased = harness
        .db
        .create_agent(NewAgent {
            name: "Never released".into(),
            kind: AgentKind::Chatbot,
            description: String::new(),
            flow_yaml: FLOW.into(),
        })
        .unwrap();
    let refused = harness.service.export_agent_file(&unreleased.id, &folder.path().join("other.yaml"));
    assert!(matches!(refused, Err(AppError::NeedsRelease)));
}

#[test]
fn a_released_chatbot_setup_goes_into_the_agent_file_and_going_back_takes_it_out() {
    let harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let agent_id = harness.agent.id.clone();
    let mut settings =
        crate::chatbot_setup::get_chatbot_setup(&harness.db, &agent_id, &|_| Default::default()).unwrap().settings;
    settings.persona.instructions = "Delivery is free within Bandung.".into();
    crate::chatbot_setup::save_chatbot_settings(&harness.db, &agent_id, settings, &|_| Default::default()).unwrap();
    let path = folder.path().join("menu.yaml");
    let exported = |harness: &Harness| {
        harness.service.export_agent_file(&agent_id, &path).unwrap();
        std::fs::read_to_string(&path).unwrap()
    };
    assert_eq!(exported(&harness), FLOW, "an unreleased setup stays out, like any draft");

    release_latest(&harness.db, &agent_id);
    let with_setup = exported(&harness);
    assert!(with_setup.contains("{{#env.chatbot_brief#}}"), "{with_setup}");
    assert!(with_setup.contains("Delivery is free within Bandung."), "{with_setup}");

    harness.db.switch_release(&agent_id, 1, SwitchReason::RolledBack).unwrap();
    assert_eq!(exported(&harness), FLOW, "release 1 had no setup");
}

// ---- the chat page, the phone page and paired phones ----

#[test]
fn the_chat_page_shows_the_name_customers_see() {
    let harness = harness(FLOW);
    assert_eq!(harness.service.chat_title(&harness.agent).unwrap().as_deref(), Some("Menu questions chatbot"));
    let mut settings = crate::chatbot_setup::get_chatbot_setup(&harness.db, &harness.agent.id, &|_| Default::default())
        .unwrap()
        .settings;
    settings.persona.display_name = "Admin Toko Kue".into();
    crate::chatbot_setup::save_chatbot_settings(&harness.db, &harness.agent.id, settings, &|_| Default::default())
        .unwrap();
    assert_eq!(harness.service.chat_title(&harness.agent).unwrap().as_deref(), Some("Admin Toko Kue"));
}

fn chat_and_phone() -> OnlineFeatures {
    OnlineFeatures {
        chat: true,
        chat_audience: online::ChatAudience::Guests,
        embed_site: Some("www.toko-kue.example/menu".into()),
        phone: true,
        notifications: true,
        notify_email: Some("ana@example.com".into()),
        answer_when_time_runs_out: true,
        whatsapp: false,
        teams: false,
        telegram: false,
        slack: false,
        schedules: Vec::new(),
    }
}

/// A fake `graphrt` whose `deploy --help` lists the chat and phone flags when `knows_features`,
/// and which records the arguments of every other call in `record`.
#[cfg(unix)]
fn feature_cli(folder: &std::path::Path, record: &std::path::Path, knows_features: bool) -> PathBuf {
    let help = if knows_features {
        "--chat --chat-access <WHO> --cors-origin <ORIGIN> --monitor --push <CONTACT> --expire-approvals --drop-store"
    } else {
        "--rotate-api-key --json"
    };
    let script = format!(
        r#"if [ "$1 $2" = "deploy --help" ]; then echo "{help}"; exit 0; fi
echo "ARGS $*" >> "{record}"
case "$2" in
  remove) echo '{{"type":"result","action":"remove","app":"menu","removed":true}}' ;;
  *) echo '{{"type":"result","action":"deploy","url":"https://menu.fly.dev","version":"v1","app":"menu","workflow":"agent","api_key":"grk_shown_once_0123456789"}}' ;;
esac"#,
        record = record.display()
    );
    fake_cli(folder, &script)
}

#[cfg(unix)]
fn ready_to_deploy(knows_features: bool) -> (Harness, tempfile::TempDir, PathBuf) {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    harness.service = harness.service.with_cli_executable(feature_cli(folder.path(), &record, knows_features));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"fly-secret"}"#).unwrap();
    (harness, folder, record)
}

#[cfg(unix)]
#[tokio::test]
async fn tools_older_than_the_chat_and_phone_pages_refuse_them_in_plain_words_and_still_deploy_without() {
    let (harness, _folder, record) = ready_to_deploy(false);
    assert!(!harness.service.cli_info().online_features);

    let options = DeployOptions { environment: Default::default(), features: chat_and_phone(), ..fly_options() };
    let refused = harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap_err();

    assert_eq!(refused.code(), "invalid_input");
    assert!(refused.to_string().ends_with(ONLINE_FEATURES_NEED_NEWER_TOOLS), "{refused}");
    assert!(!record.exists(), "nothing was sent to the provider");
    assert!(harness.service.view(&harness.agent.id).unwrap().is_none());

    // Without them the deploy goes through, and no flag the old tools do not know is sent.
    harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    assert!(!calls.contains("--drop-store") && !calls.contains("--chat"), "{calls}");
}

#[cfg(unix)]
#[tokio::test]
async fn the_chat_and_phone_choices_become_flags_are_remembered_and_survive_a_new_key() {
    let (harness, _folder, record) = ready_to_deploy(true);
    assert!(harness.service.cli_info().online_features);
    assert_eq!(
        harness.service.review(&harness.agent, &[], DeployProvider::Fly).unwrap().features,
        OnlineFeatures::default()
    );

    let options = DeployOptions { environment: Default::default(), features: chat_and_phone(), ..fly_options() };
    let outcome = harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap();

    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy_line = calls.lines().next().unwrap();
    assert!(
        deploy_line.contains(
            "--chat --chat-access guests --chat-title Menu questions chatbot --cors-origin \
             https://www.toko-kue.example --monitor --push mailto:ana@example.com --expire-approvals --json"
        ),
        "{deploy_line}"
    );
    assert!(!deploy_line.contains("--drop-store"), "the storage with the paired phones is kept");
    let saved = outcome.view.features;
    assert!(saved.chat && saved.phone && saved.notifications && saved.answer_when_time_runs_out);
    assert_eq!(saved.embed_site.as_deref(), Some("https://www.toko-kue.example"), "saved as the site's origin");
    assert_eq!(harness.service.review(&harness.agent, &[], DeployProvider::Fly).unwrap().features, saved);

    // "Make a new key" is a deploy too: it must name what is on, or it would turn it off.
    harness.service.rotate_api_key(&harness.agent.id).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    let rotation = calls.lines().nth(1).unwrap();
    assert!(rotation.contains("--rotate-api-key") && rotation.contains("--monitor"), "{rotation}");
    assert!(rotation.contains("--chat --chat-access guests"), "{rotation}");

    // Turning everything off removes the storage volume, so its cost ends.
    let off = harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    assert_eq!(off.view.features, OnlineFeatures::default());
    let calls = std::fs::read_to_string(&record).unwrap();
    let last = calls.lines().last().unwrap();
    assert!(last.contains("--drop-store") && !last.contains("--monitor") && !last.contains("--chat"), "{last}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_website_or_email_that_cannot_work_stops_the_deploy_before_anything_runs() {
    let (harness, _folder, record) = ready_to_deploy(true);
    let no_email = OnlineFeatures { notify_email: None, ..chat_and_phone() };
    let bad_site = OnlineFeatures { embed_site: Some("not a site".into()), ..chat_and_phone() };
    for features in [no_email, bad_site] {
        let options = DeployOptions { environment: Default::default(), features, ..fly_options() };
        let refused = harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap_err();
        assert_eq!(refused.code(), "invalid_input", "{refused}");
    }
    assert!(!record.exists());
}

const PAIRED: &str = r#"{"device":{"id":"dev-5c1f","name":"Ana's phone","scopes":["runs:read","approvals:resolve"],"created_ms":1795750000000},"token":"grd1.dev-5c1f.TOKENSECRET","pairing":{"v":1,"url":"https://menu.fly.dev","token":"grd1.dev-5c1f.TOKENSECRET"},"link":"https://menu.fly.dev/monitor/#pair=grd1.dev-5c1f.TOKENSECRET"}"#;

fn online_with_key(harness: &Harness) -> phone::OnlineTarget {
    harness.db.save_deployment(&online_record(&harness.agent.id)).unwrap();
    harness.credentials.set_deploy_secret(&format!("key:{}", harness.agent.id), "grk_access_key").unwrap();
    phone::OnlineTarget::Agent { agent_id: harness.agent.id.clone() }
}

#[tokio::test]
async fn what_is_on_is_asked_from_the_online_agent_itself() {
    let harness = harness(FLOW);
    let target = online_with_key(&harness);
    harness.http.answer(
        "https://menu.fly.dev/v1/chat/config",
        200,
        r#"{"title":"agent","workflows":[{"name":"agent","input":null}],"access":"guests","conversations":false}"#,
    );
    harness.http.answer(
        "https://menu.fly.dev/v1/monitor/config",
        404,
        r#"{"error":"this server has no monitoring page"}"#,
    );

    let live = harness.service.live_features(&target).await.unwrap();

    assert!(live.reachable);
    let chat = live.chat.unwrap();
    assert_eq!(chat.link, "https://menu.fly.dev/chat/agent");
    assert_eq!(
        chat.widget_snippet,
        r#"<script src="https://menu.fly.dev/chat/embed.js" data-workflow="agent" async></script>"#
    );
    assert!(live.phone.is_none(), "an agent without the phone page says so");
    let asked = harness.http.requests.lock().unwrap().clone();
    assert!(asked.iter().all(|(_, bearer)| bearer.is_none()), "both pages' settings are public: no key is sent");

    // An agent that does not answer is reported as such, not as "everything is off".
    let unreachable = super::tests::harness(FLOW);
    let target = online_with_key(&unreachable);
    let live = unreachable.service.live_features(&target).await.unwrap();
    assert!(!live.reachable && live.problem.is_some() && live.chat.is_none());
}

#[tokio::test]
async fn pairing_keeps_the_code_in_the_keychain_only_and_revoking_forgets_it() {
    let harness = harness(FLOW);
    let target = online_with_key(&harness);
    harness.http.answer("POST https://menu.fly.dev/v1/devices", 201, PAIRED);
    harness.http.answer("DELETE https://menu.fly.dev/v1/devices/dev-5c1f", 204, "");

    for bad_name in ["", "   ", "a\nb", &"x".repeat(101)] {
        assert_eq!(harness.service.pair_device(&target, bad_name).await.unwrap_err().code(), "invalid_input");
    }
    let pairing = harness.service.pair_device(&target, " Ana's phone ").await.unwrap();

    assert_eq!(pairing.link, "https://menu.fly.dev/monitor/#pair=grd1.dev-5c1f.TOKENSECRET");
    let (_, body) = harness.http.bodies.lock().unwrap()[0].clone();
    assert_eq!(body, serde_json::json!({ "name": "Ana's phone", "url": "https://menu.fly.dev" }));
    let sent = harness.http.requests.lock().unwrap().clone();
    assert_eq!(sent.last().unwrap().1.as_deref(), Some("grk_access_key"), "paired with the access key");
    assert!(sent.iter().all(|(url, _)| !url.contains("grk_access_key")), "the key is never in an address");
    let secret_name = format!("device:agent:{}:dev-5c1f", harness.agent.id);
    assert!(harness.credentials.read_deploy_secret(&secret_name).unwrap().unwrap().contains("TOKENSECRET"));
    {
        let settings = harness.db.lock().unwrap();
        let stored: Vec<String> = settings
            .prepare("SELECT value FROM settings")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(stored.iter().all(|value| !value.contains("TOKENSECRET") && !value.contains("grd1.")), "{stored:?}");
        assert!(stored.iter().any(|value| value.contains("dev-5c1f")), "only the phone's id is remembered");
    }

    // The code can be shown again, on request, for that phone only.
    assert_eq!(harness.service.device_pairing(&target, "dev-5c1f").unwrap().link, pairing.link);
    assert_eq!(harness.service.device_pairing(&target, "dev-other").unwrap_err().code(), "not_found");
    assert_eq!(harness.service.device_pairing(&target, "../key").unwrap_err().code(), "not_found");

    harness.http.answer(
        "https://menu.fly.dev/v1/devices",
        200,
        r#"{"devices":[{"id":"dev-5c1f","name":"Ana's phone","created_ms":1795750000000,"last_used_ms":1795750060000},{"id":"dev-9a9a","name":"Wall display","created_ms":1795740000000}]}"#,
    );
    let devices = harness.service.list_devices(&target).await.unwrap();
    assert_eq!(devices.iter().map(|device| device.name.as_str()).collect::<Vec<_>>(), ["Ana's phone", "Wall display"]);
    assert!(devices[0].can_show_code && !devices[1].can_show_code, "a phone paired elsewhere has no code here");

    harness.service.revoke_device(&target, "dev-5c1f").await.unwrap();
    assert!(harness.credentials.read_deploy_secret(&secret_name).unwrap().is_none());
    assert_eq!(harness.service.device_pairing(&target, "dev-5c1f").unwrap_err().code(), "not_found");
    assert_eq!(harness.service.revoke_device(&target, "../../v1/runs").await.unwrap_err().code(), "invalid_input");
}

#[tokio::test]
async fn a_refused_revoke_keeps_the_phone_and_codes_of_phones_removed_elsewhere_are_forgotten() {
    let harness = harness(FLOW);
    let target = online_with_key(&harness);
    harness.http.answer("POST https://menu.fly.dev/v1/devices", 201, PAIRED);
    harness.service.pair_device(&target, "Ana's phone").await.unwrap();
    let secret_name = format!("device:agent:{}:dev-5c1f", harness.agent.id);

    harness.http.answer("DELETE https://menu.fly.dev/v1/devices/dev-5c1f", 401, "");
    assert_eq!(harness.service.revoke_device(&target, "dev-5c1f").await.unwrap_err().code(), "credentials");
    assert!(harness.credentials.read_deploy_secret(&secret_name).unwrap().is_some(), "it is still paired");

    // The phone unpaired itself in the phone page: its code here is of no use.
    harness.http.answer("https://menu.fly.dev/v1/devices", 200, r#"{"devices":[]}"#);
    assert!(harness.service.list_devices(&target).await.unwrap().is_empty());
    assert!(harness.credentials.read_deploy_secret(&secret_name).unwrap().is_none());

    harness.http.answer("https://menu.fly.dev/v1/devices", 404, r#"{"error":"not found"}"#);
    let off = harness.service.list_devices(&target).await.unwrap_err();
    assert!(off.to_string().contains("Follow it from your phone"), "{off}");
}

#[tokio::test]
async fn a_connected_server_pairs_phones_with_its_own_key_and_forgets_them_when_removed() {
    let harness = harness(FLOW);
    harness.http.answer("https://agents.example.com/healthz", 200, "ok");
    harness.http.answer("https://agents.example.com/v1/runs?limit=1", 200, "[]");
    let server =
        harness.service.connect_own_server("Office server", "https://agents.example.com", "srv_key").await.unwrap();
    let target = phone::OnlineTarget::Server { server_id: server.server.id.clone() };
    harness.http.answer(
        "POST https://agents.example.com/v1/devices",
        201,
        &PAIRED.replace("menu.fly.dev", "agents.example.com"),
    );

    let pairing = harness.service.pair_device(&target, "Ana's phone").await.unwrap();

    assert!(pairing.link.starts_with("https://agents.example.com/monitor/#pair="));
    assert_eq!(harness.http.requests.lock().unwrap().last().unwrap().1.as_deref(), Some("srv_key"));
    let secret_name = format!("device:server:{}:dev-5c1f", server.server.id);
    assert!(harness.credentials.read_deploy_secret(&secret_name).unwrap().is_some());

    harness.service.remove_own_server(&server.server.id).unwrap();
    assert!(harness.credentials.read_deploy_secret(&secret_name).unwrap().is_none());
    assert_eq!(harness.service.pair_device(&target, "Ana's phone").await.unwrap_err().code(), "not_found");
}

#[test]
fn own_server_instructions_name_the_agents_keys_and_the_chosen_pages() {
    let harness = harness(FLOW);
    let instructions = harness.service.own_server_instructions(&harness.agent, &[], &chat_and_phone()).unwrap();
    // The agent file is saved as menu-questions-chatbot.grt, and graphrt serves it under that name.
    let name = "menu-questions-chatbot";
    assert!(instructions.command.contains("-e OPENAI_API_KEY=<your key>"), "{}", instructions.command);
    assert!(instructions.command.contains(&format!("-e GRAPHRT_CHAT={name}")));
    assert!(instructions.command.contains("-e GRAPHRT_MONITOR=1"));
    assert_eq!(instructions.chat_address.unwrap(), format!("https://<the address of this server>/chat/{name}"));
    let bad = OnlineFeatures { embed_site: Some("nope".into()), ..chat_and_phone() };
    assert_eq!(harness.service.own_server_instructions(&harness.agent, &[], &bad).unwrap_err().code(), "invalid_input");
}

/// A released task agent whose workflow names a knowledge base indexed from `file`
/// with passages of 60 tokens. Returns the agent and the knowledge base id.
async fn agent_with_knowledge(harness: &Harness, file: &Path) -> (Agent, String) {
    use crate::knowledge::models::{ChunkingSettings, SourceKind};
    let knowledge = Arc::new(crate::knowledge::KnowledgeService::new(
        harness.db.clone(),
        harness.credentials.clone(),
        harness._temp.path().join("knowledge"),
        Arc::new(crate::knowledge::events::DiscardKnowledgeEvents),
    ));
    let knowledge_base = knowledge.create_knowledge_base("Catering FAQ", "").unwrap();
    knowledge.add_source(&knowledge_base.id, SourceKind::File, &file.display().to_string()).unwrap();
    let chunking = ChunkingSettings { max_tokens: 60, overlap_tokens: 0, ..ChunkingSettings::default() };
    let settings = crate::knowledge::models::KnowledgeSettings { chunking, ..knowledge_base.settings.clone() };
    knowledge.update_settings(&knowledge_base.id, settings).await.unwrap();
    knowledge.sync_knowledge_base(&knowledge_base.id).await.unwrap();
    let flow = format!("{FLOW}\n# knowledge: {}\n", knowledge_base.id);
    let agent = harness
        .db
        .create_agent(NewAgent {
            name: "Uses FAQ".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: flow,
        })
        .unwrap();
    release_latest(&harness.db, &agent.id);
    (harness.db.get_agent(&agent.id).unwrap(), knowledge_base.id)
}

fn faq_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/knowledge/catering-faq.md")
}

/// The knowledge config inside a `.grt` bundle.
fn bundle_knowledge(bytes: &[u8]) -> (graphrt_bundle::Bundle, serde_json::Value) {
    let bundle = graphrt_bundle::Bundle::open(bytes, &graphrt_bundle::OpenOptions::default()).unwrap();
    let (_, config_text) = bundle.knowledge_config().expect("the bundle has a knowledge config");
    let config = serde_json::from_str(config_text).unwrap();
    (bundle, config)
}

#[tokio::test]
async fn bundles_carry_the_knowledge_the_agent_uses_with_its_chunking() {
    let harness = harness(FLOW);
    let (agent, knowledge_base_id) = agent_with_knowledge(&harness, &faq_fixture()).await;
    let knowledge_base = crate::knowledge::records::get_knowledge_base(&harness.db, &knowledge_base_id).unwrap();

    let folder = tempfile::tempdir().unwrap();
    let bytes =
        std::fs::read(harness.service.export_agent_file(&agent.id, &folder.path().join("faq.grt")).unwrap()).unwrap();
    let (bundle, config) = bundle_knowledge(&bytes);
    assert_eq!(config["datasets"][0]["id"], knowledge_base.id.as_str());
    assert_eq!(config["datasets"][0]["chunking"]["max_chars"], 240);
    let store_path = config["stores"][knowledge_base.id.as_str()]["path"].as_str().unwrap();
    assert!(bundle.file(store_path).is_some_and(|store| !store.is_empty()), "the passages ship with it");

    // The agent without knowledge gets no knowledge config.
    let plain = harness.service.export_agent_file(&harness.agent.id, &folder.path().join("menu.grt")).unwrap();
    let plain =
        graphrt_bundle::Bundle::open(&std::fs::read(plain).unwrap(), &graphrt_bundle::OpenOptions::default()).unwrap();
    assert!(plain.knowledge_config().is_none());
}

/// An agent file saved before the graphrt tools are downloaded is made for the pinned release:
/// from 0.6.5 on, its OpenAI embedder names no endpoint and no key variable, so a server whose
/// own OpenAI endpoint is another one (a proxy, a company gateway) does not refuse it.
#[tokio::test]
async fn an_agent_file_saved_before_the_tools_are_downloaded_lets_the_server_fill_openai() {
    let Some(version) = cli_release::GRAPHRT_CLI_VERSION else { return };
    let harness = harness(FLOW);
    let (agent, knowledge_base_id) = agent_with_knowledge(&harness, &faq_fixture()).await;
    let stored = crate::knowledge::records::get_knowledge_base(&harness.db, &knowledge_base_id).unwrap();
    let settings = crate::knowledge::models::KnowledgeSettings {
        embedding: crate::knowledge::models::EmbeddingChoice::Openai,
        ..stored.settings
    };
    crate::knowledge::records::update_settings(&harness.db, &knowledge_base_id, &settings).unwrap();

    let folder = tempfile::tempdir().unwrap();
    let bytes =
        std::fs::read(harness.service.export_agent_file(&agent.id, &folder.path().join("faq.grt")).unwrap()).unwrap();
    let (_, config) = bundle_knowledge(&bytes);
    let openai = &config["embedders"]["openai"];
    assert_eq!(openai["type"], "openai");
    let host_form = release_at_least(version, FIRST_HOST_EMBEDDERS_RELEASE);
    assert_eq!(openai.get("base_url").is_none() && openai.get("api_key_env").is_none(), host_form, "{openai}");
}

#[tokio::test]
async fn a_chatbot_whose_flow_has_no_retrieval_step_ships_its_attached_knowledge_and_looks_it_up() {
    let harness = harness(FLOW);
    let (_, knowledge_base_id) = agent_with_knowledge(&harness, &faq_fixture()).await;
    let chatbot_id = harness.agent.id.clone();
    crate::chatbot_setup::attach_knowledge_base(&harness.db, &chatbot_id, &knowledge_base_id, &|_| Default::default())
        .unwrap();
    release_latest(&harness.db, &chatbot_id);

    let folder = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(harness.service.export_agent_file(&chatbot_id, &folder.path().join("menu.grt")).unwrap())
        .unwrap();
    let (bundle, config) = bundle_knowledge(&bytes);
    assert_eq!(config["datasets"][0]["id"], knowledge_base_id.as_str(), "the attached knowledge ships with it");
    let workflow = String::from_utf8(bundle.file("workflow.yaml").unwrap().to_vec()).unwrap();
    assert!(workflow.contains(crate::chatbot_setup::overlay::ONLINE_KNOWLEDGE_STEP), "{workflow}");
    assert!(workflow.contains("{{#context#}}"), "{workflow}");
}

#[cfg(unix)]
#[tokio::test]
async fn going_online_ships_the_knowledge_bundle_and_refuses_knowledge_too_large() {
    let mut harness = harness(FLOW);
    let (agent, knowledge_base_id) = agent_with_knowledge(&harness, &faq_fixture()).await;
    // Indexed (with local embeddings) before any key exists.
    let big = harness._temp.path().join("big.md");
    let mut seed = 7u64;
    let words: Vec<String> = (0..300_000)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            format!("w{:x}", seed >> 40)
        })
        .collect();
    std::fs::write(&big, words.join(" ")).unwrap();
    let (big_agent, big_id) = agent_with_knowledge(&harness, &big).await;
    let big_sources = crate::knowledge::records::list_sources(&harness.db, &big_id).unwrap();
    assert!(big_sources[0].passage_count > 1000, "{big_sources:?}");
    let folder = tempfile::tempdir().unwrap();
    let shipped = folder.path().join("shipped");
    let script = format!(
        r#"for last in "$@"; do :; done
case "$2" in
  --help) ;;
  *)
    cp "$last" "{shipped}"
    echo "$last" > "{shipped}.name"
    echo '{{"type":"result","action":"deploy","url":"https://faq.fly.dev","version":"v1","app":"faq","workflow":"agent","api_key":"grk_once"}}'
    ;;
esac"#,
        shipped = shipped.display()
    );
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();

    harness.service.deploy(&agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    let name = std::fs::read_to_string(folder.path().join("shipped.name")).unwrap();
    assert!(name.trim().ends_with("agent.grt"), "{name}");
    let (bundle, config) = bundle_knowledge(&std::fs::read(&shipped).unwrap());
    assert_eq!(config["datasets"][0]["id"], knowledge_base_id.as_str());
    assert_eq!(config["datasets"][0]["chunking"]["max_chars"], 240);
    let store = config["stores"][knowledge_base_id.as_str()]["path"].as_str().unwrap();
    assert!(bundle.file(store).is_some_and(|bytes| !bytes.is_empty()));

    // "Make a new key" redeploys the same package.
    std::fs::remove_file(&shipped).unwrap();
    harness.service.rotate_api_key(&agent.id).await.unwrap();
    bundle_knowledge(&std::fs::read(&shipped).unwrap());

    // An agent without knowledge still ships plain YAML.
    release_latest(&harness.db, &harness.agent.id);
    harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    let name = std::fs::read_to_string(folder.path().join("shipped.name")).unwrap();
    assert!(name.trim().ends_with("agent.yaml"), "{name}");

    // graphrt tools that predate large agents: knowledge above 1 MB is refused before anything is sent.
    std::fs::remove_file(folder.path().join("shipped.name")).unwrap();
    let error = harness.service.deploy(&big_agent.id, fly_options(), &[], &ready_report()).await.unwrap_err();
    assert!(
        matches!(&error, AppError::InvalidInput(message) if message.contains("at most 1 MB") && message.contains("Update the graphrt tools")),
        "{error}"
    );
    assert!(!folder.path().join("shipped.name").exists(), "nothing was sent");

    // Tools that upload large agents onto the store volume get the whole knowledge, whatever its size.
    let newer = tempfile::tempdir().unwrap();
    let newer_script = script.replacen(
        "  --help) ;;",
        "  --help) echo 'Workflow file; with --direct also a bundle (.grt) of any size: above 1 MiB it is uploaded onto the store volume.' ;;",
        1,
    );
    harness.service = harness.service.with_cli_executable(fake_cli(newer.path(), &newer_script));
    harness.service.deploy(&big_agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    let shipped_big = std::fs::read(&shipped).unwrap();
    assert!(shipped_big.len() > MAX_DEPLOY_FILE_BYTES, "{} bytes", shipped_big.len());
    let (bundle, config) = bundle_knowledge(&shipped_big);
    let store = config["datasets"][0]["store"].as_str().unwrap();
    let path = config["stores"][store]["path"].as_str().unwrap();
    assert!(bundle.file(path).is_some_and(|bytes| bytes.len() > 1024 * 1024), "every passage goes along");
}

#[test]
fn the_online_check_sees_each_ability_the_agent_uses() {
    use crate::agent_graph::abilities::{set_ability, AbilityChange, ContextMode};
    use crate::agent_graph::GraphContext;
    use crate::engine::spending::{self, SpendingLimit};
    let db = crate::storage::Database::open_in_memory().unwrap();
    let flow_yaml = r#"
version: "1"
name: support
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: question, type: paragraph, required: true }] }
    - { id: helper, type: agent, model: { provider: openai, name: gpt-4o-mini }, query: "{{#start.question#}}" }
    - { id: end, type: end, outputs: [{ variable: result, value_selector: [helper, text], value_type: string }] }
  edges:
    - { source: start, target: helper }
    - { source: helper, target: end }
"#;
    let new_agent = |name: &str| crate::storage::models::NewAgent {
        name: name.into(),
        kind: crate::storage::models::AgentKind::Task,
        description: String::new(),
        flow_yaml: flow_yaml.into(),
    };
    let agent_id = db.create_agent(new_agent("Support")).unwrap().id;
    let other = db.create_agent(new_agent("Stock")).unwrap().id;
    assert_eq!(abilities_in_use(&db, &agent_id, flow_yaml, false).unwrap(), compatibility::AbilitiesInUse::default());

    let registry = crate::flow::draft_node_registry();
    let context = GraphContext::new(&registry);
    // Automatic trimming with a token budget is not the standard handling.
    set_ability(
        &db,
        &agent_id,
        &AbilityChange::Context { mode: ContextMode::Auto, max_tokens: Some(60_000) },
        &context,
    )
    .unwrap();
    set_ability(&db, &agent_id, &AbilityChange::Memory { enabled: true, graph: false }, &context).unwrap();
    set_ability(
        &db,
        &agent_id,
        &AbilityChange::Helpers { agent_ids: vec![other], max_parallel: 4, max_calls: 16 },
        &context,
    )
    .unwrap();
    spending::save(&db, &agent_id, SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: None }).unwrap();

    let online_flow = db.get_agent(&agent_id).unwrap().flow_yaml;
    let in_use = abilities_in_use(&db, &agent_id, &online_flow, true).unwrap();
    assert_eq!(
        in_use,
        compatibility::AbilitiesInUse {
            memory: true,
            helpers: true,
            custom_long_conversations: true,
            spending_limit: true,
            spending_unreadable: false,
            money_limit: false,
            token_limit: true,
        }
    );
}

/// A lead whose agent step may ask `helper_id` and remembers people.
fn lead_asking(helper_id: &str) -> String {
    format!(
        r#"
name: shop
graph:
  nodes:
    - {{ id: start, type: start, variables: [{{ variable: question, type: paragraph, required: true }}] }}
    - id: assistant
      type: agent
      model: {{ provider: openai, name: gpt-4o-mini }}
      query: "{{{{#start.question#}}}}"
      long_term_memory: auto
      subagents: [{{ workflow: {helper_id}, description: "Stock checker: checks stock" }}]
    - {{ id: end, type: end, outputs: [{{ variable: answer, value_selector: [assistant, text], value_type: string }}] }}
  edges:
    - {{ source: start, target: assistant }}
    - {{ source: assistant, target: end }}
"#
    )
}

const HELPER_FLOW: &str = r#"
name: stock
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: question, type: paragraph, required: true }] }
    - { id: checker, type: agent, model: { provider: anthropic, name: claude-haiku-5-5 }, query: "{{#start.question#}}" }
    - { id: end, type: end, outputs: [{ variable: answer, value_selector: [checker, text], value_type: string }] }
  edges:
    - { source: start, target: checker }
    - { source: checker, target: end }
"#;

/// `graphrt deploy capabilities --json` of tools from graphrt#188 on (memory per target,
/// helpers, limits and prices alone carried in a bundle).
#[cfg(unix)]
const CAPABILITIES_188: &str = r#"{"type":"result","action":"capabilities","schema_version":1,"targets":[{"target":"fly","available":true,"memory":{"kept":true,"dir":"/data/memory"}},{"target":"cloud-run","available":true,"memory":{"kept":true,"dir":"/data/memory"}},{"target":"lambda","available":true,"memory":{"kept":false,"refused":"no file outlives a request"}}],"agent_file":{"subagents":{"in":"bundle","manifest_field":"workflows"},"limits":{"in":"bundle","manifest_field":"limits","combine":"lower"},"prices":{"in":"bundle","prices_only":true}}}"#;

/// The same tools before prices could go alone: a providers file would replace the server's
/// own providers, so only the token limit goes.
#[cfg(unix)]
const CAPABILITIES_WITHOUT_PRICES_ONLY: &str = r#"{"type":"result","action":"capabilities","schema_version":1,"targets":[{"target":"fly","available":true,"memory":{"kept":true,"dir":"/data/memory"}}],"agent_file":{"subagents":{"in":"bundle","manifest_field":"workflows"},"limits":{"in":"bundle","manifest_field":"limits","combine":"lower"},"prices":{"in":"bundle","file":"providers"}}}"#;

#[cfg(unix)]
#[tokio::test]
async fn without_prices_alone_the_money_limit_stays_here_and_no_providers_go() {
    let mut harness = harness(FLOW);
    let lead = create_task(&harness.db, "Shop", FLOW);
    release_latest(&harness.db, &lead.id);
    crate::engine::spending::save(
        &harness.db,
        &lead.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: Some(50_000) },
    )
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let shipped = folder.path().join("shipped");
    let script = format!(
        r#"for last in "$@"; do :; done
case "$2" in
  --help) echo 'capabilities  What each target offers --chat-access --monitor --push --expire-approvals --drop-store' ;;
  capabilities) echo '{capabilities}' ;;
  *)
    cp "$last" "{shipped}"
    echo '{{"type":"result","action":"deploy","url":"https://shop.fly.dev","version":"v1","app":"shop","workflow":"agent","api_key":"grk_once","serve":{{"chat":null,"cors_origins":[],"conversations":false,"monitor":false,"devices":false,"approvals":false,"expire_approvals":false,"push":false,"memory":false}},"store":null}}'
    ;;
esac"#,
        capabilities = CAPABILITIES_WITHOUT_PRICES_ONLY,
        shipped = shipped.display()
    );
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();

    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();
    assert!(report.ready, "{:?}", report.items);
    assert!(report.items.iter().any(|item| item.id == "ability:spending-money"), "{:?}", report.items);
    let goes_with = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().goes_with;
    assert!(goes_with.money_limit_stays, "{goes_with:?}");
    assert_eq!(goes_with.spending.and_then(|limit| limit.max_total_tokens), Some(20_000));

    harness.service.deploy(&lead.id, fly_options(), &[], &ready_report()).await.unwrap();

    let bundle =
        graphrt_bundle::Bundle::open(&std::fs::read(&shipped).unwrap(), &graphrt_bundle::OpenOptions::default())
            .unwrap();
    let limits = bundle.manifest().limits.unwrap();
    assert_eq!((limits.max_total_tokens, limits.max_cost_micros), (Some(20_000), None));
    assert!(bundle.providers_config().is_none(), "a providers entry would replace the server's own");

    // A new key whose file was not kept makes it again as a deploy would, and says so.
    harness.service.forget_shipped_files(&lead.id);
    let rotated = harness.service.rotate_api_key(&lead.id).await.unwrap();
    let note = rotated.problem.expect("what stays here is said");
    assert!(note.contains("money limit applies on this computer only"), "{note}");
}

#[cfg(unix)]
#[tokio::test]
async fn an_agent_with_helpers_and_a_limit_ships_a_bundle_that_carries_them() {
    let mut harness = harness(FLOW);
    let helper = harness
        .db
        .create_agent(NewAgent {
            name: "Stock checker".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: HELPER_FLOW.into(),
        })
        .unwrap();
    let lead = harness
        .db
        .create_agent(NewAgent {
            name: "Shop".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: lead_asking(&helper.id),
        })
        .unwrap();
    release_latest(&harness.db, &lead.id);
    crate::engine::spending::save(
        &harness.db,
        &lead.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: Some(50_000) },
    )
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let shipped = folder.path().join("shipped");
    let script = format!(
        r#"for last in "$@"; do :; done
case "$2" in
  --help) echo 'capabilities  What each target offers --chat-access --monitor --push --expire-approvals --drop-store' ;;
  capabilities) echo '{capabilities}' ;;
  *)
    cp "$last" "{shipped}"
    echo "$@" > "{shipped}.args"
    echo '{{"type":"result","action":"deploy","url":"https://shop.fly.dev","version":"v1","app":"shop","workflow":"agent","api_key":"grk_once","serve":{{"chat":null,"cors_origins":[],"conversations":false,"monitor":false,"devices":false,"approvals":false,"expire_approvals":false,"push":false,"memory":true}},"store":null}}'
    ;;
esac"#,
        capabilities = CAPABILITIES_188,
        shipped = shipped.display()
    );
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();

    // The check no longer blocks helpers, and says where memory is kept.
    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();
    assert!(report.ready, "{:?}", report.items);
    let memory = report.items.iter().find(|item| item.id == "ability:memory").unwrap();
    assert_eq!(memory.title, "AWS Lambda can't keep what it remembers");
    assert!(!report.items.iter().any(|item| item.id == "ability:spending" || item.id == "ability:helpers"));

    let outcome = harness.service.deploy(&lead.id, fly_options(), &[], &ready_report()).await.unwrap();

    assert_eq!(outcome.memory_kept, Some(true));
    let args = std::fs::read_to_string(folder.path().join("shipped.args")).unwrap();
    assert!(args.trim().ends_with("agent.grt"), "{args}");
    // Its notes live on the store, so the store is never dropped (graphrt refuses that).
    assert!(!args.contains("--drop-store"), "{args}");
    // The helper's model key goes along: it runs in the same online copy.
    assert!(args.contains("--secret ANTHROPIC_API_KEY") && args.contains("--secret OPENAI_API_KEY"), "{args}");
    let bundle =
        graphrt_bundle::Bundle::open(&std::fs::read(&shipped).unwrap(), &graphrt_bundle::OpenOptions::default())
            .unwrap();
    let manifest = bundle.manifest();
    let helper_path = agent_file::helper_path(&helper.id);
    assert_eq!(manifest.workflows, ["workflow.yaml".to_owned(), helper_path.clone()]);
    assert_eq!(
        manifest.subagent_workflows().map(|(name, _)| name.to_owned()).collect::<Vec<_>>(),
        std::slice::from_ref(&helper.id)
    );
    assert_eq!(manifest.format_version, 2);
    let limits = manifest.limits.unwrap();
    assert_eq!((limits.max_total_tokens, limits.max_cost_micros), (Some(20_000), Some(50_000)));
    let (_, providers) = bundle.providers_config().expect("prices go with a money limit");
    assert!(
        providers.contains("claude-haiku-5-5") && providers.contains("gpt-4o-mini") && !providers.contains("sk-"),
        "{providers}"
    );
    // Prices only: no provider entry replaces the server's own (its address and key).
    let providers: serde_json::Value = serde_json::from_str(providers).unwrap();
    assert_eq!(providers["providers"], serde_json::json!([]), "{providers}");
}

#[cfg(unix)]
#[tokio::test]
async fn older_tools_keep_helpers_blocked_and_ship_no_limits() {
    let mut harness = harness(FLOW);
    let helper = harness
        .db
        .create_agent(NewAgent {
            name: "Stock checker".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: HELPER_FLOW.into(),
        })
        .unwrap();
    let lead = harness
        .db
        .create_agent(NewAgent {
            name: "Shop".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: lead_asking(&helper.id),
        })
        .unwrap();
    crate::engine::spending::save(
        &harness.db,
        &lead.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: None },
    )
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    harness.service =
        harness.service.with_cli_executable(fake_cli(folder.path(), "[ \"$2\" = --help ] && echo 'deploy'; true"));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();

    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();

    assert!(!report.ready);
    let ids: Vec<&str> = report.items.iter().map(|item| item.id.as_str()).collect();
    assert!(
        ids.contains(&"ability:helpers") && ids.contains(&"ability:spending") && ids.contains(&"ability:memory"),
        "{ids:?}"
    );

    // A helper that was deleted is named before anything goes online.
    harness.db.delete_agent(&helper.id).unwrap();
    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();
    assert!(report.items.iter().any(|item| item.id == "ability:helpers-file"), "{:?}", report.items);
}

#[test]
fn the_own_server_file_carries_helpers_and_limits_and_yaml_is_refused_for_helpers() {
    let harness = harness(FLOW);
    let helper = harness
        .db
        .create_agent(NewAgent {
            name: "Stock checker".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: HELPER_FLOW.into(),
        })
        .unwrap();
    let lead = harness
        .db
        .create_agent(NewAgent {
            name: "Shop".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: lead_asking(&helper.id),
        })
        .unwrap();
    release_latest(&harness.db, &lead.id);
    crate::engine::spending::save(
        &harness.db,
        &lead.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: Some(30_000), max_cost_micros: None },
    )
    .unwrap();
    let folder = tempfile::tempdir().unwrap();

    let path = harness.service.export_agent_file(&lead.id, &folder.path().join("shop.grt")).unwrap();

    let bundle =
        graphrt_bundle::Bundle::open(&std::fs::read(path).unwrap(), &graphrt_bundle::OpenOptions::default()).unwrap();
    assert_eq!(bundle.manifest().workflows.len(), 2);
    assert_eq!(bundle.manifest().limits.map(|limits| limits.max_total_tokens), Some(Some(30_000)));
    assert!(bundle.providers_config().is_none(), "no money limit, no prices");
    let yaml = harness.service.export_agent_file(&lead.id, &folder.path().join("shop.yaml"));
    assert!(matches!(yaml, Err(AppError::InvalidInput(message)) if message.contains(".grt")));
}

fn create_task(db: &Database, name: &str, flow_yaml: &str) -> Agent {
    db.create_agent(NewAgent {
        name: name.into(),
        kind: AgentKind::Task,
        description: String::new(),
        flow_yaml: flow_yaml.into(),
    })
    .unwrap()
}

/// Fake graphrt tools that answer `capabilities` as graphrt#188 does and deploy with
/// `result` (a JSON line).
#[cfg(unix)]
fn tools_188(folder: &std::path::Path, result: &str) -> PathBuf {
    let script = format!(
        r#"case "$2" in
  --help) echo 'capabilities  What each target offers --chat-access --monitor --push --expire-approvals --drop-store' ;;
  capabilities) echo '{CAPABILITIES_188}' ;;
  *) echo '{result}' ;;
esac"#
    );
    fake_cli(folder, &script)
}

#[test]
fn a_helper_goes_in_its_release_in_use_and_a_paused_helper_is_refused() {
    let harness = harness(FLOW);
    let helper = create_task(&harness.db, "Stock checker", HELPER_FLOW);
    release_latest(&harness.db, &helper.id);
    let edited = HELPER_FLOW.replace("claude-haiku-5-5", "claude-sonnet-5-5");
    harness.db.update_agent_flow_from_version(&helper.id, 1, &edited, "work in progress").unwrap();
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id));
    release_latest(&harness.db, &lead.id);
    let folder = tempfile::tempdir().unwrap();

    let path = harness.service.export_agent_file(&lead.id, &folder.path().join("shop.grt")).unwrap();

    let bundle =
        graphrt_bundle::Bundle::open(&std::fs::read(path).unwrap(), &graphrt_bundle::OpenOptions::default()).unwrap();
    let carried = String::from_utf8(bundle.file(&agent_file::helper_path(&helper.id)).unwrap().to_vec()).unwrap();
    assert!(carried.contains("claude-haiku-5-5") && !carried.contains("claude-sonnet-5-5"), "{carried}");

    // A helper never released goes as it runs here.
    let unreleased = create_task(&harness.db, "Unreleased", HELPER_FLOW);
    let other = create_task(&harness.db, "Other shop", &lead_asking(&unreleased.id));
    release_latest(&harness.db, &other.id);
    harness.service.export_agent_file(&other.id, &folder.path().join("other.grt")).unwrap();

    harness.db.set_agent_status(&helper.id, crate::storage::models::AgentStatus::Paused).unwrap();
    let refused = harness.service.export_agent_file(&lead.id, &folder.path().join("again.grt"));
    assert!(matches!(refused, Err(AppError::InvalidInput(message)) if message.contains("Stock checker is paused")));
}

#[cfg(unix)]
#[test]
fn the_check_names_what_helpers_bring_that_cannot_go_online() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    harness.service = harness.service.with_cli_executable(tools_188(folder.path(), "{}"));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    let local = create_task(
        &harness.db,
        "Stock checker",
        &HELPER_FLOW.replace("provider: anthropic, name: claude-haiku-5-5", "provider: ollama, name: llama3.2"),
    );
    let lead = create_task(&harness.db, "Shop", &lead_asking(&local.id));

    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();

    assert!(!report.ready);
    let item = report.items.iter().find(|item| item.id == "ability:helper-model:0").expect("named");
    assert_eq!(item.title, "Stock checker writes with Ollama, which only works on this computer");
    assert!(item.fix.is_none(), "the lead's model switch would not change the helper");
    assert!(!report.items.iter().any(|item| item.id.starts_with("model:")), "the lead's own model is fine");

    // A money limit cannot count a model without a price.
    let unpriced = create_task(&harness.db, "Pricing", &HELPER_FLOW.replace("claude-haiku-5-5", "claude-unknown-1"));
    let priced_lead = create_task(&harness.db, "Priced shop", &lead_asking(&unpriced.id));
    harness.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant").unwrap();
    crate::engine::spending::save(
        &harness.db,
        &priced_lead.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: None, max_cost_micros: Some(50_000) },
    )
    .unwrap();
    let report = harness.service.check_compatibility(&priced_lead, &[], false).unwrap();
    assert!(report.ready, "{:?}", report.items);
    let item = report.items.iter().find(|item| item.id == "ability:spending-unpriced").expect("named");
    assert_eq!(item.title, "The money limit can't count anthropic/claude-unknown-1");

    // A paused helper cannot go, as it cannot help here.
    harness.db.set_agent_status(&unpriced.id, crate::storage::models::AgentStatus::Paused).unwrap();
    let report = harness.service.check_compatibility(&priced_lead, &[], false).unwrap();
    let item = report.items.iter().find(|item| item.id == "ability:helpers-file").expect("named");
    assert!(item.detail.starts_with("Pricing is paused"), "{}", item.detail);
}

#[cfg(unix)]
#[test]
fn the_review_says_what_goes_online_only_with_tools_that_carry_it() {
    let mut harness = harness(FLOW);
    let helper = create_task(&harness.db, "Stock checker", HELPER_FLOW);
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id));
    let limit = crate::engine::spending::SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: None };
    crate::engine::spending::save(&harness.db, &lead.id, limit).unwrap();
    let folder = tempfile::tempdir().unwrap();
    harness.service =
        harness.service.with_cli_executable(fake_cli(folder.path(), "[ \"$2\" = --help ] && echo 'deploy'; true"));

    let older = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().goes_with;

    assert!(older.helpers.is_empty() && older.spending.is_none() && older.memory_kept.is_none(), "{older:?}");
    assert!(older.remembers);

    let newer_folder = tempfile::tempdir().unwrap();
    harness.service = harness.service.with_cli_executable(tools_188(newer_folder.path(), "{}"));
    let fly = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().goes_with;
    assert_eq!(fly.helpers, ["Stock checker".to_owned()]);
    assert_eq!((fly.spending, fly.memory_kept), (Some(limit), Some(true)));
    assert!(!fly.money_limit_stays, "a token limit goes in full");
    let lambda = harness.service.review(&lead, &[], DeployProvider::Aws).unwrap().goes_with;
    assert_eq!(lambda.memory_kept, Some(false));
}

#[cfg(unix)]
#[tokio::test]
async fn an_agent_that_does_not_remember_gets_no_memory_answer_and_its_helpers_secrets_go_along() {
    let mut harness = harness(FLOW);
    let helper_flow =
        HELPER_FLOW.replace("name: stock\n", "name: stock\nenv:\n  - { name: STOCK_API_TOKEN, type: secret }\n");
    let helper = create_task(&harness.db, "Stock checker", &helper_flow);
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id).replace("      long_term_memory: auto\n", ""));
    release_latest(&harness.db, &lead.id);
    let folder = tempfile::tempdir().unwrap();
    let result = r#"{"type":"result","action":"deploy","url":"https://shop.fly.dev","version":"v1","app":"shop","workflow":"agent","api_key":"grk_once","serve":{"chat":null,"cors_origins":[],"conversations":false,"monitor":false,"devices":false,"approvals":false,"expire_approvals":false,"push":false,"memory":true},"store":null}"#;
    harness.service = harness.service.with_cli_executable(tools_188(folder.path(), result));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    harness.credentials.set_workflow_secret("STOCK_API_TOKEN", "stock-token").unwrap();

    let keys = harness.service.keys_for(&lead, &[]).unwrap();
    assert!(keys.iter().any(|key| key.env_name == "STOCK_API_TOKEN"), "{keys:?}");

    let outcome = harness.service.deploy(&lead.id, fly_options(), &[], &ready_report()).await.unwrap();
    assert_eq!(outcome.memory_kept, None, "it remembers nobody");
}

/// Fake #188 tools that keep a copy of each shipped agent file (`shipped-N`) and its
/// arguments (`args-N`) in `calls`, and answer every deploy with `result`.
#[cfg(unix)]
fn recording_tools_188(folder: &std::path::Path, calls: &std::path::Path, result: &str) -> PathBuf {
    std::fs::create_dir_all(calls).unwrap();
    let script = format!(
        r#"case "$2" in
  --help) echo 'capabilities  What each target offers --chat-access --monitor --push --expire-approvals --drop-store' ;;
  capabilities) echo '{CAPABILITIES_188}' ;;
  *)
    for last in "$@"; do :; done
    n=$(ls "{calls}" | grep -c '^args-')
    cp "$last" "{calls}/shipped-$n"
    echo "$@" > "{calls}/args-$n"
    echo '{result}' ;;
esac"#,
        calls = calls.display()
    );
    fake_cli(folder, &script)
}

#[cfg(unix)]
const RESULT_KEEPS_MEMORY: &str = r#"{"type":"result","action":"deploy","url":"https://shop.fly.dev","version":"v1","app":"shop","workflow":"agent","api_key":"grk_once","serve":{"memory":true},"store":null}"#;

#[cfg(unix)]
#[tokio::test]
async fn a_limit_alone_goes_in_a_bundle_only_with_tools_that_carry_it() {
    let mut harness = harness(FLOW);
    crate::engine::spending::save(
        &harness.db,
        &harness.agent.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: Some(9_000), max_cost_micros: None },
    )
    .unwrap();
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let calls = folder.path().join("calls");
    harness.service =
        harness.service.with_cli_executable(recording_tools_188(folder.path(), &calls, RESULT_KEEPS_MEMORY));

    harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();

    assert!(std::fs::read_to_string(calls.join("args-0")).unwrap().trim().ends_with("agent.grt"));
    let bundle = graphrt_bundle::Bundle::open(
        &std::fs::read(calls.join("shipped-0")).unwrap(),
        &graphrt_bundle::OpenOptions::default(),
    )
    .unwrap();
    assert_eq!(bundle.manifest().format_version, 2);
    assert_eq!(bundle.manifest().limits.map(|limits| limits.max_total_tokens), Some(Some(9_000)));

    // Older tools refuse a format 2 bundle: the agent goes as plain YAML, and the check said
    // the limit stays on this computer.
    let older_folder = tempfile::tempdir().unwrap();
    let older = format!(
        r#"case "$2" in
  --help) echo 'deploy' ;;
  *) for last in "$@"; do :; done; echo "$last" > "{shipped}"; echo '{RESULT_KEEPS_MEMORY}' ;;
esac"#,
        shipped = older_folder.path().join("shipped-name").display()
    );
    harness.service = harness.service.with_cli_executable(fake_cli(older_folder.path(), &older));
    harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    let name = std::fs::read_to_string(older_folder.path().join("shipped-name")).unwrap();
    assert!(name.trim().ends_with("agent.yaml"), "{name}");
}

#[cfg(unix)]
#[tokio::test]
async fn memory_follows_the_helper_release_that_goes_online_and_a_new_key_ships_what_is_online() {
    let mut harness = harness(FLOW);
    // Released with memory on; the draft turns it off and is not released.
    let remembering = HELPER_FLOW
        .replace("query: \"{{#start.question#}}\" }", "query: \"{{#start.question#}}\", long_term_memory: auto }");
    let helper = create_task(&harness.db, "Stock checker", &remembering);
    release_latest(&harness.db, &helper.id);
    harness.db.update_agent_flow_from_version(&helper.id, 1, HELPER_FLOW, "memory off, not released").unwrap();
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id).replace("      long_term_memory: auto\n", ""));
    release_latest(&harness.db, &lead.id);
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let calls = folder.path().join("calls");
    let result = RESULT_KEEPS_MEMORY.replace(r#""memory":true"#, r#""memory":false"#);
    harness.service = harness.service.with_cli_executable(recording_tools_188(folder.path(), &calls, &result));

    let goes_with = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().goes_with;
    assert!(goes_with.remembers, "the released helper remembers");
    let outcome = harness.service.deploy(&lead.id, fly_options(), &[], &ready_report()).await.unwrap();

    assert_eq!((outcome.memory_kept, outcome.memory_unconfirmed), (Some(false), false));
    assert!(!std::fs::read_to_string(calls.join("args-0")).unwrap().contains("--drop-store"));

    // A helper released since without memory, then paused, does not keep a leaked key online
    // nor drop the store: the new key redeploys the file that went online, which remembers.
    release_latest(&harness.db, &helper.id);
    harness.db.set_agent_status(&helper.id, crate::storage::models::AgentStatus::Paused).unwrap();
    let rotated = harness.service.rotate_api_key(&lead.id).await.unwrap();
    assert_eq!(rotated.problem, None);
    let rotate_args = std::fs::read_to_string(calls.join("args-1")).unwrap();
    assert!(rotate_args.contains("--rotate-api-key") && !rotate_args.contains("--drop-store"), "{rotate_args}");
    assert_eq!(std::fs::read(calls.join("shipped-1")).unwrap(), std::fs::read(calls.join("shipped-0")).unwrap());

    // Taken offline, its agent files go. Until then only this user reads them.
    let shipped = harness.service.shipped_file(&lead.id, DeployEnvironment::Prod, "v1");
    assert!(shipped.is_some());
    {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = harness.service.shipped_files_of(&lead.id, DeployEnvironment::Prod).unwrap().join("v1");
        assert_eq!(std::fs::metadata(folder).unwrap().permissions().mode() & 0o077, 0);
    }
    harness.service.forget_shipped_files(&lead.id);
    assert!(harness.service.shipped_file(&lead.id, DeployEnvironment::Prod, "v1").is_none());
}

#[cfg(unix)]
#[test]
fn tools_whose_answer_cannot_be_read_block_instead_of_passing_as_older_tools() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let script = r#"case "$2" in
  --help) echo 'capabilities  What each target offers' ;;
  capabilities) echo 'not json' ;;
esac"#;
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    let helper = create_task(&harness.db, "Stock checker", HELPER_FLOW);
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id));

    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();

    let ids: Vec<&str> = report.items.iter().map(|item| item.id.as_str()).collect();
    assert!(ids.contains(&"ability:tools-unread"), "{ids:?}");
    assert!(!ids.contains(&"ability:helpers") && !ids.contains(&"ability:memory"), "{ids:?}");
}

#[test]
fn an_unreadable_limit_blocks_and_a_yaml_file_cannot_carry_a_limit() {
    let harness = harness(FLOW);
    harness
        .db
        .set_agent_setting(&harness.agent.id, "spending_limit", &serde_json::json!({"max_total_tokens": "lots"}))
        .unwrap();
    let report = harness.service.check_compatibility(&harness.agent, &[], false).unwrap();
    assert!(report.items.iter().any(|item| item.id == "ability:spending-unreadable"), "{:?}", report.items);
    assert!(!report.ready);

    crate::engine::spending::save(
        &harness.db,
        &harness.agent.id,
        crate::engine::spending::SpendingLimit { max_total_tokens: Some(9_000), max_cost_micros: None },
    )
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let yaml = harness.service.export_agent_file(&harness.agent.id, &folder.path().join("menu.yaml"));
    assert!(matches!(yaml, Err(AppError::InvalidInput(message)) if message.contains("spending limit")));
}

#[cfg(unix)]
#[tokio::test]
async fn a_deploy_refuses_helpers_and_lambda_memory_the_tools_cannot_take_before_anything_is_saved() {
    let mut harness = harness(FLOW);
    let helper = create_task(&harness.db, "Stock checker", HELPER_FLOW);
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id));
    release_latest(&harness.db, &lead.id);
    let folder = tempfile::tempdir().unwrap();
    let called = folder.path().join("deployed");
    // Older tools: help only, and any deploy leaves a mark.
    let script = format!("[ \"$2\" = --help ] && {{ echo 'deploy'; exit 0; }}; touch '{}'", called.display());
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();

    // A report made before the tools were downloaded said ready.
    let refused = harness.service.deploy(&lead.id, fly_options(), &[], &ready_report()).await;

    assert!(
        matches!(&refused, Err(AppError::InvalidInput(message)) if message.contains("helper agents online")),
        "{refused:?}"
    );
    assert!(harness.db.get_deployment(&lead.id).unwrap().is_none(), "nothing waits in Deploying");
    assert!(!called.exists(), "the tools were not asked to deploy");

    // Newer tools take helpers, but AWS Lambda keeps no memory.
    let newer = tempfile::tempdir().unwrap();
    harness.service = harness.service.with_cli_executable(tools_188(newer.path(), "{}"));
    let released = harness.db.released_agent(&lead.id).unwrap();
    harness.service.refuse_what_cannot_go(&released, DeployProvider::Fly).unwrap();
    let refused = harness.service.refuse_what_cannot_go(&released, DeployProvider::Aws);
    assert!(
        matches!(&refused, Err(AppError::InvalidInput(message)) if message.starts_with("AWS Lambda can't keep")),
        "{refused:?}"
    );
}

#[test]
fn an_own_server_file_keeps_the_money_limit_with_prices_alone_and_refuses_unpriced_models() {
    let harness = harness(FLOW);
    let lead = create_task(&harness.db, "Shop", FLOW);
    release_latest(&harness.db, &lead.id);
    let money = crate::engine::spending::SpendingLimit { max_total_tokens: None, max_cost_micros: Some(50_000) };
    crate::engine::spending::save(&harness.db, &lead.id, money).unwrap();
    let folder = tempfile::tempdir().unwrap();

    // No graphrt tools here: what an own server runs is not theirs to say.
    let path = harness.service.export_agent_file(&lead.id, &folder.path().join("shop.grt")).unwrap();

    let bundle =
        graphrt_bundle::Bundle::open(&std::fs::read(path).unwrap(), &graphrt_bundle::OpenOptions::default()).unwrap();
    assert_eq!(bundle.manifest().limits.map(|limits| limits.max_cost_micros), Some(Some(50_000)));
    let (_, prices) = bundle.providers_config().expect("prices go with a money limit");
    let prices: serde_json::Value = serde_json::from_str(prices).unwrap();
    assert_eq!(prices["providers"], serde_json::json!([]), "{prices}");
    assert!(prices["prices"]["openai"]["gpt-4o-mini"].is_object(), "{prices}");

    // A dated name goes with its own price: graphrt looks prices up by the exact name.
    let dated_flow =
        FLOW.replace("provider: openai, name: gpt-4o-mini", "provider: anthropic, name: claude-haiku-4-5-20251001");
    let dated = create_task(&harness.db, "Dated", &dated_flow);
    release_latest(&harness.db, &dated.id);
    crate::engine::spending::save(&harness.db, &dated.id, money).unwrap();
    let path = harness.service.export_agent_file(&dated.id, &folder.path().join("dated.grt")).unwrap();
    let bundle =
        graphrt_bundle::Bundle::open(&std::fs::read(path).unwrap(), &graphrt_bundle::OpenOptions::default()).unwrap();
    assert_eq!(bundle.manifest().limits.map(|limits| limits.max_cost_micros), Some(Some(50_000)));
    let (_, prices) = bundle.providers_config().expect("prices go with a money limit");
    let prices: serde_json::Value = serde_json::from_str(prices).unwrap();
    assert!(prices["prices"]["anthropic"]["claude-haiku-4-5-20251001"].is_object(), "{prices}");

    let unpriced = create_task(&harness.db, "Unpriced", &FLOW.replace("gpt-4o-mini", "gpt-9"));
    release_latest(&harness.db, &unpriced.id);
    crate::engine::spending::save(&harness.db, &unpriced.id, money).unwrap();
    let refused = harness.service.export_agent_file(&unpriced.id, &folder.path().join("unpriced.grt"));
    assert!(
        matches!(&refused, Err(AppError::InvalidInput(message)) if message.contains("openai/gpt-9")),
        "{refused:?}"
    );
}

#[test]
fn a_kept_file_says_whether_it_remembers_whatever_the_helpers_do_today() {
    let harness = harness(FLOW);
    let helper = create_task(&harness.db, "Stock checker", HELPER_FLOW);
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id));
    release_latest(&harness.db, &lead.id);
    let folder = tempfile::tempdir().unwrap();
    let path = harness.service.export_agent_file(&lead.id, &folder.path().join("shop.grt")).unwrap();
    assert!(agent_file::file_remembers(&path).unwrap());
    let plain = folder.path().join("plain.yaml");
    std::fs::write(&plain, FLOW).unwrap();
    assert!(!agent_file::file_remembers(&plain).unwrap());
    assert!(agent_file::file_remembers(&folder.path().join("missing.grt")).is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn a_money_limit_never_counts_a_model_without_a_price_online() {
    let mut harness = harness(FLOW);
    let unpriced_flow = FLOW.replace("gpt-4o-mini", "gpt-9");
    let lead = create_task(&harness.db, "Shop", &unpriced_flow);
    release_latest(&harness.db, &lead.id);
    let both = crate::engine::spending::SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: Some(50_000) };
    crate::engine::spending::save(&harness.db, &lead.id, both).unwrap();
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let calls = folder.path().join("calls");
    harness.service =
        harness.service.with_cli_executable(recording_tools_188(folder.path(), &calls, RESULT_KEEPS_MEMORY));

    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();
    let ids: Vec<&str> = report.items.iter().map(|item| item.id.as_str()).collect();
    assert!(ids.contains(&"ability:spending-unpriced") && !ids.contains(&"ability:spending-money"), "{ids:?}");
    let goes_with = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().goes_with;
    assert!(goes_with.money_limit_stays && !goes_with.limit_stays_here, "{goes_with:?}");

    harness.service.deploy(&lead.id, fly_options(), &[], &ready_report()).await.unwrap();

    let bundle = graphrt_bundle::Bundle::open(
        &std::fs::read(calls.join("shipped-0")).unwrap(),
        &graphrt_bundle::OpenOptions::default(),
    )
    .unwrap();
    let limits = bundle.manifest().limits.unwrap();
    assert_eq!((limits.max_total_tokens, limits.max_cost_micros), (Some(20_000), None));
    assert!(bundle.providers_config().is_none(), "no money limit, no prices");

    // A money limit alone: nothing of it goes, and the Review says so.
    let money = crate::engine::spending::SpendingLimit { max_total_tokens: None, max_cost_micros: Some(50_000) };
    crate::engine::spending::save(&harness.db, &lead.id, money).unwrap();
    let goes_with = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().goes_with;
    assert!(
        goes_with.limit_stays_here && !goes_with.money_limit_stays && goes_with.spending.is_none(),
        "{goes_with:?}"
    );
}

#[test]
fn a_classifier_on_a_model_without_a_price_is_named_and_local_models_count_for_agent_files() {
    let yaml = r#"
version: "1"
name: sort
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: question, type: paragraph, required: true }] }
    - id: sort
      type: question-classifier
      model: { provider: openai, name: gpt-9 }
      query_variable_selector: [start, question]
      classes: [{ id: a, name: A }]
    - { id: local, type: llm, model: { provider: ollama, name: llama3.2 }, prompt_template: [{ role: user, text: hi }] }
    - { id: end, type: end, outputs: [] }
  edges:
    - { source: start, target: sort }
    - { source: sort, target: local }
    - { source: local, target: end }
"#;
    let found = crate::agent_graph::abilities::models_without_price_in(yaml).unwrap();
    assert_eq!(found, ["openai/gpt-9", "ollama/llama3.2"]);
}

#[test]
fn before_the_tools_download_the_review_does_not_say_the_limit_stays_here() {
    let harness = harness(FLOW);
    let lead = create_task(&harness.db, "Shop", FLOW);
    let limit = crate::engine::spending::SpendingLimit { max_total_tokens: Some(20_000), max_cost_micros: None };
    crate::engine::spending::save(&harness.db, &lead.id, limit).unwrap();

    let goes_with = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().goes_with;

    assert!(
        !goes_with.limit_stays_here && !goes_with.money_limit_stays && goes_with.spending.is_none(),
        "{goes_with:?}"
    );
}

#[cfg(unix)]
#[test]
fn tools_newer_than_the_app_reads_ask_for_an_app_update() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let script = r#"case "$2" in
  --help) echo 'capabilities  What each target offers' ;;
  capabilities) echo '{"type":"result","action":"capabilities","schema_version":2,"targets":[]}' ;;
esac"#;
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    let helper = create_task(&harness.db, "Stock checker", HELPER_FLOW);
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id));

    let report = harness.service.check_compatibility(&lead, &[], false).unwrap();

    let unread = report.items.iter().find(|item| item.id == "ability:tools-unread").expect("blocks");
    assert!(unread.detail.contains("Update the app"), "{}", unread.detail);
}

#[test]
fn own_server_instructions_name_the_settings_of_the_agent_and_its_helpers_for_the_agent_file() {
    let harness = harness(FLOW);
    let helper_flow =
        HELPER_FLOW.replace("name: stock\n", "name: stock\nenv:\n  - { name: STOCK_API_TOKEN, type: secret }\n");
    let helper = create_task(&harness.db, "Stock checker", &helper_flow);
    let lead_flow =
        lead_asking(&helper.id).replacen("graph:\n", "env:\n  - { name: SHOP_REGION, type: string }\ngraph:\n", 1);
    let lead = create_task(&harness.db, "Shop", &lead_flow);
    release_latest(&harness.db, &lead.id);
    let agent = harness.db.released_agent(&lead.id).unwrap();

    let instructions = harness.service.own_server_instructions(&agent, &[], &OnlineFeatures::default()).unwrap();

    assert_eq!(instructions.bundle_env, ["SHOP_REGION".to_owned(), "STOCK_API_TOKEN".to_owned()]);
    assert!(
        instructions.command.contains("-e GRAPHRT_BUNDLE_ENV=SHOP_REGION,STOCK_API_TOKEN \\"),
        "{}",
        instructions.command
    );
    // Model keys are the server's own: never named for the agent file.
    assert!(!instructions.command.contains("GRAPHRT_BUNDLE_ENV=OPENAI"), "{}", instructions.command);

    let plain = harness.service.own_server_instructions(&harness.agent, &[], &OnlineFeatures::default()).unwrap();
    assert!(plain.bundle_env.is_empty() && !plain.command.contains("GRAPHRT_BUNDLE_ENV"), "{}", plain.command);
}

#[tokio::test]
async fn knowledge_embedded_with_openai_takes_the_openai_key_along() {
    let harness = harness(FLOW);
    let (_, knowledge_base_id) = agent_with_knowledge(&harness, &faq_fixture()).await;
    // Looks its question up and answers with the passages: no model of its own.
    let flow = format!(
        r#"
name: faq
graph:
  nodes:
    - {{ id: start, type: start, variables: [{{ variable: question, type: paragraph, required: true }}] }}
    - {{ id: look_up, type: knowledge-retrieval, query_variable_selector: [start, question], dataset_ids: ["{knowledge_base_id}"] }}
    - {{ id: end, type: end, outputs: [{{ variable: passages, value_selector: [look_up, result] }}] }}
  edges:
    - {{ source: start, target: look_up }}
    - {{ source: look_up, target: end }}
"#
    );
    let agent = create_task(&harness.db, "FAQ", &flow);
    release_latest(&harness.db, &agent.id);
    let agent = harness.db.released_agent(&agent.id).unwrap();
    let plain = harness.service.own_server_instructions(&agent, &[], &OnlineFeatures::default()).unwrap();
    assert!(!plain.command.contains("OPENAI_API_KEY"), "local embeddings need no key: {}", plain.command);

    let stored = crate::knowledge::records::get_knowledge_base(&harness.db, &knowledge_base_id).unwrap();
    let settings = crate::knowledge::models::KnowledgeSettings {
        embedding: crate::knowledge::models::EmbeddingChoice::Openai,
        ..stored.settings
    };
    crate::knowledge::records::update_settings(&harness.db, &knowledge_base_id, &settings).unwrap();

    let instructions = harness.service.own_server_instructions(&agent, &[], &OnlineFeatures::default()).unwrap();
    assert!(instructions.command.contains("-e OPENAI_API_KEY=<your key>"), "{}", instructions.command);
}

#[test]
fn a_server_image_tag_says_which_graphrt_it_runs() {
    assert_eq!(image_graphrt_version("ghcr.io/graphrt/graphrt:0.6.5").as_deref(), Some("0.6.5"));
    assert_eq!(image_graphrt_version("you/graphrt:v0.6.4-custom").as_deref(), Some("0.6.4"));
    assert_eq!(image_graphrt_version("localhost:5000/graphrt:0.7.0@sha256:abc").as_deref(), Some("0.7.0"));
    assert_eq!(image_graphrt_version("registry.fly.io/shop:e2e188"), None);
    assert_eq!(image_graphrt_version("localhost:5000/graphrt"), None, "a port is no tag");
    let needs = ImageNeeds { features: vec![ImageFeature::Helpers], version: Some("0.6.5".into()) };
    assert_eq!(image_support(None, &needs), ImageSupport::Fine);
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt:0.6.5"), &needs), ImageSupport::Fine);
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt:0.7.1"), &needs), ImageSupport::Fine);
    assert_eq!(
        image_support(Some("ghcr.io/graphrt/graphrt:0.6.4"), &needs),
        ImageSupport::TooOld { version: "0.6.4".into() }
    );
    assert_eq!(image_support(Some("registry.fly.io/shop:e2e188"), &needs), ImageSupport::Unknown);
    assert_eq!(
        image_support(Some("you/graphrt:0.6.4_custom"), &needs),
        ImageSupport::TooOld { version: "0.6.4".into() }
    );
    assert_eq!(image_support(Some("you/graphrt:v0.6.4rc1"), &needs), ImageSupport::TooOld { version: "0.6.4".into() });
    // A pre-release of the version needed may lack part of it.
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt:0.6.5-rc.1"), &needs), ImageSupport::Unknown);
    // A pre-release pin compares by its numbers.
    let rc_pin = ImageNeeds { features: vec![ImageFeature::Helpers], version: Some("0.7.0-rc.1".into()) };
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt:0.7.0"), &rc_pin), ImageSupport::Fine);
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt:0.7.0-rc.1"), &rc_pin), ImageSupport::Fine);
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt"), &needs), ImageSupport::Fine);
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt:latest"), &needs), ImageSupport::Fine);
    let nothing = ImageNeeds { features: Vec::new(), version: Some("0.6.5".into()) };
    assert_eq!(image_support(Some("ghcr.io/graphrt/graphrt:0.6.0"), &nothing), ImageSupport::Fine);
}

#[cfg(unix)]
#[tokio::test]
async fn a_server_image_too_old_for_the_agents_helpers_is_refused_before_anything_goes_online() {
    let mut harness = harness(FLOW);
    let helper = create_task(&harness.db, "Stock checker", HELPER_FLOW);
    let lead = create_task(&harness.db, "Shop", &lead_asking(&helper.id));
    release_latest(&harness.db, &lead.id);
    let folder = tempfile::tempdir().unwrap();
    let calls = folder.path().join("calls");
    harness.service =
        harness.service.with_cli_executable(recording_tools_188(folder.path(), &calls, RESULT_KEEPS_MEMORY));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();

    let needs = harness.service.review(&lead, &[], DeployProvider::Fly).unwrap().image_needs;
    assert!(
        needs.features.contains(&ImageFeature::Helpers) && needs.features.contains(&ImageFeature::Memory),
        "{needs:?}"
    );

    let old = DeployOptions {
        environment: Default::default(),
        image: Some("ghcr.io/graphrt/graphrt:0.6.4".into()),
        ..fly_options()
    };
    let refused = harness.service.deploy(&lead.id, old, &[], &ready_report()).await;

    assert!(
        matches!(&refused, Err(AppError::InvalidInput(message))
            if message.contains("graphrt 0.6.4") && message.contains("its helper agents") && message.contains("Leave Server image (Advanced) empty")),
        "{refused:?}"
    );
    assert!(harness.db.get_deployment(&lead.id).unwrap().is_none(), "nothing was put online");
    assert!(!calls.join("args-0").exists(), "the tools were not asked to deploy");
}

// ---- updating the graphrt of an online agent (`runtime_update`) ----

/// A fake `graphrt` whose version is the content of `{folder}/version` (`0.6.4` at first) and
/// whose deploys report graphrt's own image of it. The deploy of a label listed in
/// `{folder}/fails` fails its readiness check; `rollback` fails while `{folder}/rollback-fails`
/// exists. Every call is recorded in `{folder}/calls`.
#[cfg(unix)]
fn runtime_script(folder: &std::path::Path) -> String {
    std::fs::write(folder.join("version"), "0.6.4").unwrap();
    format!(
        r#"echo "ARGS $*" >> "{folder}/calls"
version=$(cat "{folder}/version")
case "$2" in
  --help) ;;
  rollback)
    if [ -f "{folder}/rollback-fails" ]; then
      echo '{{"type":"error","code":"provider","message":"Machine 8edd did not start within 120 s"}}'
      exit 1
    fi
    echo "{{\"type\":\"result\",\"action\":\"rollback\",\"app\":\"menu\",\"url\":\"https://menu.fly.dev\",\"version\":\"$3\",\"workflow\":\"agent\"}}" ;;
  status) echo '{{"type":"result","action":"status","app":"menu","url":"https://menu.fly.dev","status":"online","current_version":"v1","workflow":"agent","mode":"scale-to-zero","last_deployed_at":"2026-11-24T16:00:00.123Z","image":"ghcr.io/graphrt/graphrt:0.6.3","machines":[],"store":null}}' ;;
  list-versions) echo '{{"type":"result","action":"list-versions","app":"menu","url":"https://menu.fly.dev","current_version":"v1","versions":[]}}' ;;
  *)
    label=$(echo "$*" | sed 's/.*--version \([^ ]*\).*/\1/')
    if grep -qx "$label" "{folder}/fails" 2>/dev/null; then
      echo '{{"type":"step","step":"checking","status":"failed","message":"readyz critical"}}'
      echo '{{"type":"error","code":"health_check_failed","message":"GET /readyz did not pass within 120 s; the previous version keeps serving"}}'
      exit 1
    fi
    echo "{{\"type\":\"result\",\"action\":\"deploy\",\"url\":\"https://menu.fly.dev\",\"version\":\"$label\",\"app\":\"menu\",\"workflow\":\"agent\",\"api_key\":null,\"image\":\"ghcr.io/graphrt/graphrt:$version\"}}"
    ;;
esac"#,
        folder = folder.display()
    )
}

/// An agent put online (v1) with graphrt 0.6.4 tools, ready to be updated to the pinned ones.
#[cfg(unix)]
async fn online_with_old_tools(folder: &std::path::Path) -> Harness {
    let mut harness = harness(FLOW);
    harness.service = harness.service.with_cli_executable(fake_cli(folder, &runtime_script(folder)));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    // The app now pins newer tools: the next deploys run them.
    std::fs::write(folder.join("version"), cli_release::GRAPHRT_CLI_VERSION.unwrap()).unwrap();
    harness
}

#[cfg(unix)]
fn pinned() -> String {
    cli_release::GRAPHRT_CLI_VERSION.unwrap().to_owned()
}

#[cfg(unix)]
#[tokio::test]
async fn a_deploy_keeps_the_graphrt_it_put_online() {
    let folder = tempfile::tempdir().unwrap();
    let harness = online_with_old_tools(folder.path()).await;
    let record = harness.db.get_deployment(&harness.agent.id).unwrap().unwrap();
    assert_eq!(record.runtime_image.as_deref(), Some("ghcr.io/graphrt/graphrt:0.6.4"));
    assert_eq!(record.runtime_version.as_deref(), Some("0.6.4"));
    let history = harness.service.history(&harness.agent.id).unwrap();
    assert_eq!(history[0].runtime_version.as_deref(), Some("0.6.4"));
    let view = harness.service.view(&harness.agent.id).unwrap().unwrap();
    assert_eq!(
        view.runtime,
        runtime_update::RuntimeState::Older { online: "0.6.4".into(), available: pinned() },
        "the app pins newer tools than the ones it went online with"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn updating_redeploys_the_same_agent_file_under_a_new_label_on_the_new_image() {
    let folder = tempfile::tempdir().unwrap();
    let harness = online_with_old_tools(folder.path()).await;
    let agent_id = harness.agent.id.clone();
    harness.http.answer("https://menu.fly.dev/readyz", 200, "ready");
    // A later release is not shipped by an update: it moves what is online.
    harness.db.update_agent_flow(&agent_id, &FLOW.replace("hello", "changed"), "Changed").unwrap();
    release_latest(&harness.db, &agent_id);
    let shipped_v1 =
        std::fs::read(harness.service.shipped_file(&agent_id, DeployEnvironment::Prod, "v1").unwrap()).unwrap();

    let plan = harness.service.plan_runtime_update(&agent_id, &Default::default()).unwrap();
    assert_eq!(plan.version_label, "v2");
    assert!(plan.notices.is_empty(), "no tool sends or pays: {:?}", plan.notices);
    assert!(!plan.made_again);

    let result = harness.service.update_runtime(&agent_id).await.unwrap();
    assert_eq!(
        result.outcome,
        runtime_update::RuntimeUpdateOutcome::Updated { from: Some("0.6.4".into()), to: pinned() }
    );
    let record = result.view.deployment;
    assert_eq!(record.deployed_version_label.as_deref(), Some("v2"));
    assert_eq!(record.deployed_agent_version, Some(1), "still the agent version that was online");
    assert_eq!(record.runtime_version.as_deref(), Some(pinned().as_str()));
    assert_eq!(record.runtime_image, Some(format!("ghcr.io/graphrt/graphrt:{}", pinned())));
    assert_eq!(result.view.runtime, runtime_update::RuntimeState::Current { version: pinned() });
    assert!(result.view.has_changes, "the newer release is still not online");

    let calls = std::fs::read_to_string(folder.path().join("calls")).unwrap();
    let update = calls.lines().rev().find(|line| line.starts_with("ARGS deploy --target")).unwrap();
    assert!(update.contains("--version v2") && update.contains("--mode scale-to-zero"), "{update}");
    assert!(!update.contains("--image"), "graphrt's own image of the new tools: {update}");
    assert!(!update.contains("--secret") && !update.contains("--rotate-api-key"), "{update}");
    let shipped_v2 =
        std::fs::read(harness.service.shipped_file(&agent_id, DeployEnvironment::Prod, "v2").unwrap()).unwrap();
    assert_eq!(shipped_v2, shipped_v1, "the same agent file went online again");

    let history = harness.service.history(&agent_id).unwrap();
    let v2 = history.iter().find(|entry| entry.label == "v2").unwrap();
    assert_eq!(v2.agent_version, 1);
    assert_eq!(v2.change_summary, format!("Server updated to graphrt {}", pinned()));
    let refused = harness.service.update_runtime(&agent_id).await.unwrap_err();
    assert!(refused.to_string().contains("already runs the newest graphrt"), "{refused}");

    // Going back to v1 brings back the graphrt it ran.
    let back =
        harness.service.manage(&agent_id, ManageAction::Rollback { version: "v1".into() }).await.unwrap().unwrap();
    assert_eq!(back.deployment.runtime_version.as_deref(), Some("0.6.4"));
    assert!(back.runtime.can_update());
}

#[cfg(unix)]
#[tokio::test]
async fn an_update_that_never_gets_ready_leaves_the_old_version_serving() {
    let folder = tempfile::tempdir().unwrap();
    let harness = online_with_old_tools(folder.path()).await;
    let agent_id = harness.agent.id.clone();
    std::fs::write(folder.path().join("fails"), "v2\n").unwrap();

    let result = harness.service.update_runtime(&agent_id).await.unwrap();
    let runtime_update::RuntimeUpdateOutcome::KeptOld { message } = &result.outcome else {
        panic!("{:?}", result.outcome)
    };
    assert!(message.contains("readyz"), "{message}");
    let record = harness.db.get_deployment(&agent_id).unwrap().unwrap();
    assert_eq!(record.deployed_version_label.as_deref(), Some("v1"));
    assert_eq!(record.runtime_version.as_deref(), Some("0.6.4"));
    assert_eq!(record.status, DeploymentStatus::Working, "nothing changed online");
    let calls = std::fs::read_to_string(folder.path().join("calls")).unwrap();
    assert!(!calls.contains("ARGS deploy rollback"), "the provider already kept the old version");
}

#[cfg(unix)]
#[tokio::test]
async fn an_update_that_does_not_answer_goes_back_to_the_old_version() {
    let folder = tempfile::tempdir().unwrap();
    let harness = online_with_old_tools(folder.path()).await;
    let agent_id = harness.agent.id.clone();
    // No reply to /readyz: the new version took over but does not answer.

    let result = harness.service.update_runtime(&agent_id).await.unwrap();
    assert!(
        matches!(&result.outcome, runtime_update::RuntimeUpdateOutcome::RolledBack { message } if message.contains("v1 serves again")),
        "{:?}",
        result.outcome
    );
    let calls = std::fs::read_to_string(folder.path().join("calls")).unwrap();
    assert!(calls.contains("ARGS deploy rollback v1"), "{calls}");
    let record = harness.db.get_deployment(&agent_id).unwrap().unwrap();
    assert_eq!(record.deployed_version_label.as_deref(), Some("v1"));
    assert_eq!(record.runtime_version.as_deref(), Some("0.6.4"));
    assert!(result.view.runtime.can_update(), "it can be tried again");
    let labels: Vec<String> =
        harness.service.history(&agent_id).unwrap().into_iter().map(|entry| entry.label).collect();
    assert_eq!(labels, ["v1", "v2"], "v2 exists on the provider: the next try is v3");
    let v2 = harness.service.history(&agent_id).unwrap().into_iter().find(|entry| entry.label == "v2").unwrap();
    assert!(v2.change_summary.contains("did not answer"), "{}", v2.change_summary);
    assert_eq!(harness.service.plan_runtime_update(&agent_id, &Default::default()).unwrap().version_label, "v3");
}

#[cfg(unix)]
#[tokio::test]
async fn an_update_that_cannot_go_back_says_the_online_copy_needs_a_look() {
    let folder = tempfile::tempdir().unwrap();
    let harness = online_with_old_tools(folder.path()).await;
    let agent_id = harness.agent.id.clone();
    std::fs::write(folder.path().join("rollback-fails"), "").unwrap();

    let result = harness.service.update_runtime(&agent_id).await.unwrap();
    let runtime_update::RuntimeUpdateOutcome::RollBackFailed { message } = &result.outcome else {
        panic!("{:?}", result.outcome)
    };
    assert!(message.contains("going back failed"), "{message}");
    let record = result.view.deployment;
    assert_eq!(record.status, DeploymentStatus::NeedsAttention);
    assert_eq!(record.deployed_version_label.as_deref(), Some("v2"), "what the provider serves now");
    assert_eq!(record.runtime_version.as_deref(), Some(pinned().as_str()));
}

#[cfg(unix)]
#[tokio::test]
async fn an_image_chosen_under_advanced_or_a_paused_agent_is_not_updated() {
    let folder = tempfile::tempdir().unwrap();
    let mut harness = harness(FLOW);
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &runtime_script(folder.path())));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    let own = DeployOptions {
        environment: Default::default(),
        image: Some("ghcr.io/acme/graphrt:0.6.0".into()),
        ..fly_options()
    };
    let outcome = harness.service.deploy(&harness.agent.id, own, &[], &ready_report()).await.unwrap();
    assert!(
        matches!(outcome.view.runtime, runtime_update::RuntimeState::OwnImage { .. }),
        "{:?}",
        outcome.view.runtime
    );
    let refused = harness.service.update_runtime(&harness.agent.id).await.unwrap_err();
    assert!(refused.to_string().contains("your own server image"), "{refused}");

    let folder = tempfile::tempdir().unwrap();
    let harness = online_with_old_tools(folder.path()).await;
    harness.db.set_deployment_status(&harness.agent.id, DeploymentStatus::Paused, None).unwrap();
    let refused = harness.service.update_runtime(&harness.agent.id).await.unwrap_err();
    assert!(refused.to_string().contains("back on first"), "{refused}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_deployment_that_does_not_know_its_graphrt_learns_it_from_the_status() {
    let folder = tempfile::tempdir().unwrap();
    let mut harness = harness(FLOW);
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), &runtime_script(folder.path())));
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    harness.http.answer("https://menu.fly.dev/healthz", 200, "ok");
    // Put online before the graphrt was kept.
    harness.db.save_deployment(&online_record(&harness.agent.id)).unwrap();
    let before = harness.service.view(&harness.agent.id).unwrap().unwrap();
    assert_eq!(before.runtime, runtime_update::RuntimeState::Unknown { available: pinned() });

    let view = harness.service.refresh_status(&harness.agent.id).await.unwrap().unwrap();
    assert_eq!(view.deployment.runtime_version.as_deref(), Some("0.6.3"));
    assert_eq!(view.runtime, runtime_update::RuntimeState::Older { online: "0.6.3".into(), available: pinned() });
    harness.service.refresh_status(&harness.agent.id).await.unwrap();
    let calls = std::fs::read_to_string(folder.path().join("calls")).unwrap();
    assert_eq!(calls.matches("ARGS deploy status").count(), 1, "asked once");
}

#[cfg(unix)]
#[tokio::test]
async fn tools_that_will_wait_for_approval_are_said_before_the_update() {
    let flow = r#"
name: shop
graph:
  nodes:
    - { id: start, type: start }
    - id: seller
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "Tell the customer"
      tools: ["telegram-bot/send_message"]
    - { id: end, type: end }
  edges:
    - { source: start, target: seller }
    - { source: seller, target: end }
"#;
    let harness = harness(flow);
    // Put online before the graphrt or the agent file was kept.
    harness.db.save_deployment(&online_record(&harness.agent.id)).unwrap();
    let sending = crate::agent_graph::auto_approve::SendingTools::from([(
        "telegram-bot".to_owned(),
        std::collections::BTreeSet::from(["send_message".to_owned()]),
    )]);

    let plan = harness.service.plan_runtime_update(&harness.agent.id, &sending).unwrap();
    assert!(plan.made_again);
    assert_eq!(
        plan.notices,
        [
            runtime_update::UpgradeNotice::ToolsWillAsk {
                since: "0.7.0".into(),
                tools: vec!["telegram-bot/send_message".into()]
            },
            runtime_update::UpgradeNotice::SignedPausedRuns { since: "0.7.0".into() },
        ],
        "not known which graphrt it runs, so maybe one before 0.7"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_studio_server_publishes_with_its_role_and_rotates_under_a_new_label() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    let script = format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV ID=$AWS_ACCESS_KEY_ID REGION=$AWS_REGION" >> "{record}"
case "$2" in
  --help) echo "  --profile <PROFILE>  Direct, Lambda: AWS profile --chat-access --monitor --push --expire-approvals --drop-store (the store on Lambda is an S3 bucket)" ;;
  capabilities) exit 2 ;;
  *)
    case "$*" in
      *--rotate-api-key*) echo '{{"type":"result","action":"deploy","url":"https://abc.lambda-url.ap-southeast-1.on.aws/","version":"v2","app":"graphrt-team-menu","workflow":"agent","api_key":"grk_rotated","region":"ap-southeast-1"}}' ;;
      *) echo '{{"type":"result","action":"deploy","url":"https://abc.lambda-url.ap-southeast-1.on.aws/","version":"v1","app":"graphrt-team-menu","workflow":"agent","api_key":"grk_first","region":"ap-southeast-1"}}' ;;
    esac ;;
esac"#,
        record = record.display()
    );
    let server = super::server::ServerDeploy::new(
        "team",
        None,
        Some("arn:aws:iam::1:role/graphrt-team-lambda".into()),
        fake_cli(folder.path(), &script),
    )
    .unwrap();
    harness.service = harness.service.with_server_deploy(server.clone()).with_cli_executable(server.cli.clone());
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    let options = DeployOptions {
        environment: Default::default(),
        provider: DeployProvider::Aws,
        region: Some("us-east-1".into()),
        ..fly_options()
    };

    let outcome = harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap();
    assert_eq!(outcome.api_key.as_deref(), Some("grk_first"));
    assert!(outcome.view.deployment.deployment_name.starts_with("team-"), "{:?}", outcome.view.deployment);
    assert_eq!(outcome.view.deployment.region.as_deref(), Some("ap-southeast-1"), "the server's region only");
    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(deploy.contains("--set role_arn=arn:aws:iam::1:role/graphrt-team-lambda"), "{deploy}");
    assert!(deploy.contains("--monitor"), "runs through the API are kept: {deploy}");
    assert!(calls.contains("ENV ID= REGION=ap-southeast-1"), "no stored key, the server's region: {calls}");

    let rotated = harness.service.rotate_api_key(&harness.agent.id).await.unwrap();
    assert_eq!(rotated.api_key, "grk_rotated");
    assert_eq!(rotated.view.deployment.deployed_version_label.as_deref(), Some("v2"));
    let calls = std::fs::read_to_string(&record).unwrap();
    let rotation = calls.lines().find(|line| line.contains("--rotate-api-key")).unwrap();
    assert!(rotation.contains("--version v2"), "Lambda never takes a label twice: {rotation}");
    let labels: Vec<String> = harness
        .service
        .list_versions(&harness.agent.id)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|v| v.label)
        .collect();
    assert!(labels.is_empty() || labels.contains(&"v2".to_owned()), "{labels:?}");
}

/// The fake graphrt of the always-on tests: knows the online flags and `--channel`, and records what it is asked.
#[cfg(unix)]
fn always_on_cli_script(record: &std::path::Path) -> String {
    format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV TOKEN=$FLY_API_TOKEN TELEGRAM=$TELEGRAM_BOT_TOKEN SLACK=$SLACK_BOT_TOKEN:$SLACK_APP_TOKEN" >> "{record}"
case "$2" in
  --help) echo "  --profile <PROFILE>  Direct, Lambda: AWS profile  --channel <CHANNEL>  Direct: answer customers on telegram, whatsapp, slack or teams --chat-access --monitor --push --expire-approvals --drop-store" ;;
  capabilities) exit 2 ;;
  *) echo '{{"type":"result","action":"deploy","url":"https://team-menu.fly.dev/","version":"v1","app":"team-menu","workflow":"agent","api_key":"grk_first","region":"sin"}}' ;;
esac"#,
        record = record.display()
    )
}

#[cfg(unix)]
fn studio_fly_service(mut harness: Harness, folder: &std::path::Path, record: &std::path::Path) -> Harness {
    let server = super::server::ServerDeploy::new(
        "team",
        None,
        Some("arn:aws:iam::1:role/graphrt-team-lambda".into()),
        fake_cli(folder, &always_on_cli_script(record)),
    )
    .unwrap();
    harness.service = harness.service.with_server_deploy(server.clone()).with_cli_executable(server.cli.clone());
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"fly-secret"}"#).unwrap();
    harness
}

#[cfg(unix)]
#[tokio::test]
async fn a_studio_server_puts_an_agent_on_the_teams_fly_account_without_the_aws_role() {
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    let harness = studio_fly_service(harness(FLOW), folder.path(), &record);
    harness.db.set_setting("deploy_fly_org", "acme-team").unwrap();

    let outcome = harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();
    assert!(outcome.view.deployment.deployment_name.starts_with("team-"), "{:?}", outcome.view.deployment);
    assert_eq!(outcome.view.deployment.region.as_deref(), Some("sin"));
    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target fly")).unwrap();
    assert!(deploy.contains("--org acme-team"), "the team's organization: {deploy}");
    assert!(deploy.contains("--monitor"), "runs through the API are kept: {deploy}");
    assert!(!deploy.contains("role_arn"), "the Lambda role is for AWS only: {deploy}");
    assert!(calls.contains("TOKEN=fly-secret"), "the team's own Fly.io key is used: {calls}");
}

#[cfg(unix)]
#[tokio::test]
async fn telegram_and_slack_keep_the_online_copy_running_and_travel_as_secrets() {
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    let harness = studio_fly_service(harness(FLOW), folder.path(), &record);
    let input = crate::conversations::channels::chat_apps_online::ChatAppsInput {
        telegram_token: Some("123456:fakebottokenfakebottoken_1".into()),
        slack_bot_token: Some("xoxb-1111-2222-fakebottoken".into()),
        slack_app_token: Some("xapp-1-A111-2222-fakeapptoken".into()),
    };
    crate::conversations::channels::chat_apps_online::save(&harness.credentials, &harness.agent.id, &input).unwrap();
    // The person asked to sleep when idle, but a chat app cannot wait for a request.
    let options = DeployOptions {
        features: OnlineFeatures { telegram: true, slack: true, ..OnlineFeatures::default() },
        ..fly_options()
    };

    let outcome = harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap();
    assert_eq!(outcome.view.deployment.mode, DeployMode::AlwaysOn);
    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target fly")).unwrap();
    assert!(deploy.contains("--mode always-on"), "{deploy}");
    assert!(deploy.contains("--channel telegram") && deploy.contains("--channel slack"), "{deploy}");
    for name in ["TELEGRAM_BOT_TOKEN", "SLACK_BOT_TOKEN", "SLACK_APP_TOKEN"] {
        assert!(deploy.contains(&format!("--secret {name}")), "{name} is a secret of the copy: {deploy}");
    }
    assert!(calls.contains("TELEGRAM=123456:fakebottoken"), "{calls}");
    assert!(calls.contains("SLACK=xoxb-1111-2222-fakebottoken:xapp-1-A111-2222-fakeapptoken"), "{calls}");
    assert!(
        !deploy.contains("123456:fakebottoken") && !deploy.contains("xoxb-"),
        "a token is never an argument: {deploy}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn telegram_without_its_token_is_refused_and_lambda_never_takes_it() {
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    let harness = studio_fly_service(harness(FLOW), folder.path(), &record);
    let telegram = OnlineFeatures { telegram: true, ..OnlineFeatures::default() };

    let missing = harness
        .service
        .deploy(&harness.agent.id, DeployOptions { features: telegram.clone(), ..fly_options() }, &[], &ready_report())
        .await
        .unwrap_err();
    assert!(matches!(missing, AppError::MissingCredentials(ref what) if what.contains("Telegram")), "{missing:?}");

    // Tools that do not say Lambda takes Telegram (by webhook) do not put it there.
    let lambda = DeployOptions { provider: DeployProvider::Aws, features: telegram, ..fly_options() };
    let refused = harness.service.deploy(&harness.agent.id, lambda, &[], &ready_report()).await.unwrap_err();
    assert!(refused.to_string().contains("newer graphrt tools"), "{refused}");
    let calls = std::fs::read_to_string(&record).unwrap_or_default();
    assert!(!calls.contains("ARGS deploy --target"), "nothing went online: {calls}");
}

/// The fake graphrt of a Studio on AWS whose tools say Lambda takes Telegram by webhook.
#[cfg(unix)]
fn telegram_on_lambda_cli_script(record: &std::path::Path, registered: bool) -> String {
    let webhook = if registered {
        r#""telegram_webhook":{"registered":true,"url":"https://abc.lambda-url.ap-southeast-1.on.aws/v1/channels/telegram/webhook"}"#
    } else {
        r#""telegram_webhook":{"registered":false,"error":"Unauthorized"}"#
    };
    format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV TELEGRAM=$TELEGRAM_BOT_TOKEN WEBHOOK=$TELEGRAM_WEBHOOK_SECRET" >> "{record}"
case "$2" in
  --help) echo "  --profile <PROFILE>  Direct, Lambda: AWS profile  --channel <CHANNEL>  Direct: answer customers on telegram, whatsapp, slack or teams --chat-access --monitor --push --expire-approvals --drop-store capabilities (the store on Lambda is an S3 bucket)" ;;
  capabilities) echo '{{"type":"result","action":"capabilities","schema_version":1,"graphrt":"1.0.0","targets":[{{"target":"lambda","available":true,"channels":["telegram","whatsapp","slack","teams"],"store":{{"kind":"s3","available":true}}}}]}}' ;;
  *) echo '{{"type":"result","action":"deploy","url":"https://abc.lambda-url.ap-southeast-1.on.aws/","version":"v1","app":"graphrt-team-menu","workflow":"agent","api_key":"grk_first","region":"ap-southeast-1",{webhook}}}' ;;
esac"#,
        record = record.display(),
        webhook = webhook
    )
}

#[cfg(unix)]
fn studio_aws_telegram_service(
    mut harness: Harness,
    folder: &std::path::Path,
    record: &std::path::Path,
    registered: bool,
) -> Harness {
    let server = super::server::ServerDeploy::new(
        "team",
        None,
        Some("arn:aws:iam::1:role/graphrt-team-lambda".into()),
        fake_cli(folder, &telegram_on_lambda_cli_script(record, registered)),
    )
    .unwrap();
    harness.service = harness.service.with_server_deploy(server.clone()).with_cli_executable(server.cli.clone());
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    harness
}

#[cfg(unix)]
#[tokio::test]
async fn telegram_goes_to_lambda_by_webhook_with_a_secret_of_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    let harness = studio_aws_telegram_service(harness(FLOW), folder.path(), &record, true);
    let input = crate::conversations::channels::chat_apps_online::ChatAppsInput {
        telegram_token: Some("123456:fakebottokenfakebottoken_1".into()),
        ..Default::default()
    };
    crate::conversations::channels::chat_apps_online::save(&harness.credentials, &harness.agent.id, &input).unwrap();
    let options = DeployOptions {
        provider: DeployProvider::Aws,
        features: OnlineFeatures { telegram: true, ..OnlineFeatures::default() },
        ..fly_options()
    };

    let outcome = harness.service.deploy(&harness.agent.id, options.clone(), &[], &ready_report()).await.unwrap();
    assert_eq!(outcome.telegram_webhook_error, None);
    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(deploy.contains("--channel telegram"), "{deploy}");
    for name in ["TELEGRAM_BOT_TOKEN", "TELEGRAM_WEBHOOK_SECRET"] {
        assert!(deploy.contains(&format!("--secret {name}")), "{name} is a secret of the function: {deploy}");
    }
    assert!(calls.contains("TELEGRAM=123456:fakebottoken"), "{calls}");
    // The calls that do not deploy (help, capabilities) have no secrets in their environment.
    let secret = calls
        .lines()
        .filter_map(|line| line.split("WEBHOOK=").nth(1))
        .find(|value| !value.is_empty())
        .unwrap()
        .to_owned();
    assert_eq!(secret.len(), 48, "a made secret of 48 letters and digits: {secret}");
    assert!(!deploy.contains(&secret) && !deploy.contains("123456:fakebottoken"), "never an argument: {deploy}");

    // The next version keeps the secret the webhook was set with.
    harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    let secrets: Vec<&str> =
        calls.lines().filter_map(|line| line.split("WEBHOOK=").nth(1)).filter(|value| !value.is_empty()).collect();
    assert_eq!(secrets.len(), 2);
    assert_eq!(secrets[0], secrets[1]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_webhook_telegram_did_not_take_is_said_and_the_agent_stays_online() {
    let folder = tempfile::tempdir().unwrap();
    let record = folder.path().join("calls.txt");
    let harness = studio_aws_telegram_service(harness(FLOW), folder.path(), &record, false);
    let input = crate::conversations::channels::chat_apps_online::ChatAppsInput {
        telegram_token: Some("123456:fakebottokenfakebottoken_1".into()),
        ..Default::default()
    };
    crate::conversations::channels::chat_apps_online::save(&harness.credentials, &harness.agent.id, &input).unwrap();
    let options = DeployOptions {
        provider: DeployProvider::Aws,
        features: OnlineFeatures { telegram: true, ..OnlineFeatures::default() },
        ..fly_options()
    };
    let outcome = harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap();
    assert_eq!(outcome.telegram_webhook_error.as_deref(), Some("Unauthorized"));
}

#[test]
fn a_fly_organization_is_a_short_name_or_nothing() {
    assert_eq!(super::checked_fly_org(None).unwrap(), None);
    assert_eq!(super::checked_fly_org(Some("  ")).unwrap(), None);
    assert_eq!(super::checked_fly_org(Some(" acme-team ")).unwrap(), Some("acme-team".to_owned()));
    for bad in ["Acme Team", "acme_team", "-acme", "https://fly.io/dashboard/acme", &"a".repeat(64)] {
        assert!(super::checked_fly_org(Some(bad)).is_err(), "{bad}");
    }
}

#[test]
fn chat_apps_turn_into_channel_flags_and_need_storage() {
    let features = OnlineFeatures { telegram: true, slack: true, ..OnlineFeatures::default() };
    let arguments = features.deploy_arguments(None);
    assert!(arguments.windows(2).any(|pair| pair == ["--channel", "telegram"]), "{arguments:?}");
    assert!(arguments.windows(2).any(|pair| pair == ["--channel", "slack"]), "{arguments:?}");
    assert!(!arguments.contains(&"--drop-store".to_owned()), "channels keep the store: {arguments:?}");
    assert!(features.needs_always_on() && features.any() && features.needs_storage());
    assert!(!OnlineFeatures { whatsapp: true, ..OnlineFeatures::default() }.needs_always_on());
}

#[cfg(feature = "studio")]
#[tokio::test]
async fn a_service_account_key_signs_a_studio_server_in_to_google_cloud() {
    use super::google_service_account::test_key_file;
    let accepting = harness(FLOW);
    accepting.http.answer(
        &format!("POST {}", super::google_cloud::TOKEN_URL),
        200,
        r#"{"access_token":"ya29.studio","expires_in":3600}"#,
    );

    let account = accepting
        .service
        .connect_google_service_account(&test_key_file("graphrt@acme.iam.gserviceaccount.com"))
        .await
        .unwrap();
    assert_eq!(account.provider, DeployProvider::GoogleCloud);
    assert_eq!(account.summary.as_deref(), Some("Service account graphrt@acme.iam.gserviceaccount.com"));
    let environment = accepting.service.provider_environment(DeployProvider::GoogleCloud).await.unwrap();
    assert_eq!(environment, vec![("GOOGLE_OAUTH_ACCESS_TOKEN".to_owned(), "ya29.studio".to_owned())]);
    let stored = accepting.credentials.read_deploy_secret("account:google_cloud").unwrap().unwrap();
    assert!(stored.contains("google_service_account"), "kept as a service account, not a person's sign in");

    // A file Google refuses is not kept.
    let refusing = harness(FLOW);
    refusing.http.answer(&format!("POST {}", super::google_cloud::TOKEN_URL), 400, r#"{"error":"invalid_grant"}"#);
    let error = refusing
        .service
        .connect_google_service_account(&test_key_file("graphrt@acme.iam.gserviceaccount.com"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("no longer accepts"), "{error}");
    assert!(refusing.credentials.read_deploy_secret("account:google_cloud").unwrap().is_none(), "nothing kept");
}

#[cfg(unix)]
fn studio_with_schedules(
    mut harness: Harness,
    folder: &std::path::Path,
    scheduler_role: Option<&str>,
    tools_know_schedules: bool,
) -> (Harness, std::path::PathBuf) {
    let record = folder.join("calls.txt");
    let lists = if tools_know_schedules { "--schedule <JSON> --no-schedules" } else { "" };
    let script = format!(
        r#"echo "ARGS $*" >> "{record}"
case "$2" in
  --help) echo "  --profile <PROFILE>  Direct, Lambda: AWS profile --chat-access --monitor --push --expire-approvals --drop-store {lists} (the store on Lambda is an S3 bucket)" ;;
  capabilities) exit 2 ;;
  *) echo '{{"type":"result","action":"deploy","url":"https://abc.lambda-url.ap-southeast-1.on.aws/","version":"v1","app":"graphrt-team-menu","workflow":"agent","api_key":"grk_first","region":"ap-southeast-1"}}' ;;
esac"#,
        record = record.display()
    );
    let server = super::server::ServerDeploy::new(
        "team",
        None,
        Some("arn:aws:iam::1:role/graphrt-team-lambda".into()),
        fake_cli(folder, &script),
    )
    .unwrap()
    .with_scheduler_role(scheduler_role.map(str::to_owned));
    harness.service = harness.service.with_server_deploy(server.clone()).with_cli_executable(server.cli.clone());
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    (harness, record)
}

#[cfg(unix)]
fn weekday_morning() -> super::schedule::OnlineSchedule {
    super::schedule::OnlineSchedule {
        name: "morning".into(),
        cron: "0 0 9 * * Mon-Fri".into(),
        timezone: "Asia/Jakarta".into(),
        inputs: serde_json::Map::new(),
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_studio_publish_leaves_the_function_with_exactly_the_schedules_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let (harness, record) =
        studio_with_schedules(harness(FLOW), folder.path(), Some("arn:aws:iam::1:role/graphrt-team-scheduler"), true);
    let features = OnlineFeatures { schedules: vec![weekday_morning()], ..OnlineFeatures::default() };
    let options = DeployOptions { provider: DeployProvider::Aws, features, ..fly_options() };

    harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(deploy.contains("--set scheduler_role_arn=arn:aws:iam::1:role/graphrt-team-scheduler"), "{deploy}");
    assert!(deploy.contains("--schedule {\"name\":\"morning\",\"expression\":\"cron(0 9 ? * MON-FRI *)\""), "{deploy}");
    assert!(deploy.contains("\"timezone\":\"Asia/Jakarta\"") && !deploy.contains("--no-schedules"), "{deploy}");
    // What was published is what the next publish starts from.
    assert_eq!(harness.service.online_features(&harness.agent.id).unwrap().schedules, vec![weekday_morning()]);

    // A publish with no times deletes the ones the function has.
    let options = DeployOptions { provider: DeployProvider::Aws, ..fly_options() };
    harness.service.deploy(&harness.agent.id, options, &[], &ready_report()).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    let last_deploy = calls.lines().rev().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(last_deploy.contains("--no-schedules"), "{last_deploy}");
}

#[cfg(unix)]
#[tokio::test]
async fn dev_never_runs_by_itself_and_promoting_puts_the_times_in_prod() {
    let folder = tempfile::tempdir().unwrap();
    let (harness, record) =
        studio_with_schedules(harness(FLOW), folder.path(), Some("arn:aws:iam::1:role/graphrt-team-scheduler"), true);
    let features = OnlineFeatures { schedules: vec![weekday_morning()], ..OnlineFeatures::default() };
    let dev = DeployOptions {
        provider: DeployProvider::Aws,
        features: features.clone(),
        environment: DeployEnvironment::Dev,
        ..fly_options()
    };
    harness.service.deploy(&harness.agent.id, dev, &[], &ready_report()).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(deploy.contains("--no-schedules") && !deploy.contains("--schedule {"), "{deploy}");
    // What the person chose waits for the promotion, and prod does not have it yet.
    assert_eq!(harness.service.next_features(&harness.agent.id).unwrap().schedules, vec![weekday_morning()]);
    assert!(harness.service.online_features(&harness.agent.id).unwrap().schedules.is_empty());

    // Promoting puts the times in prod, and they are prod's from then on.
    harness.service.promote(&harness.agent.id, &[]).await.unwrap();
    let calls = std::fs::read_to_string(&record).unwrap();
    let promotion = calls.lines().rev().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(promotion.contains("--schedule {\"name\":\"morning\""), "{promotion}");
    assert_eq!(harness.service.online_features(&harness.agent.id).unwrap().schedules, vec![weekday_morning()]);
}

#[cfg(unix)]
#[tokio::test]
async fn schedules_are_refused_in_plain_words_before_anything_is_deployed() {
    let folder = tempfile::tempdir().unwrap();
    let features = OnlineFeatures { schedules: vec![weekday_morning()], ..OnlineFeatures::default() };
    let aws = DeployOptions { provider: DeployProvider::Aws, features: features.clone(), ..fly_options() };

    // The Studio has no role for them.
    let (harness, record) = studio_with_schedules(harness(FLOW), folder.path(), None, true);
    let refused = harness.service.deploy(&harness.agent.id, aws.clone(), &[], &ready_report()).await;
    assert!(
        matches!(&refused, Err(AppError::InvalidInput(message)) if message.contains("not set up on this Studio")),
        "{refused:?}"
    );
    assert!(!std::fs::read_to_string(&record).unwrap_or_default().contains("ARGS deploy --target lambda"));

    // The graphrt tools are too old to make them.
    let folder = tempfile::tempdir().unwrap();
    let (harness, _) = studio_with_schedules(self::harness(FLOW), folder.path(), Some("arn:aws:iam::1:role/s"), false);
    let refused = harness.service.deploy(&harness.agent.id, aws, &[], &ready_report()).await;
    assert!(
        matches!(&refused, Err(AppError::InvalidInput(message)) if message.contains("needs newer graphrt tools")),
        "{refused:?}"
    );

    // Another provider has none.
    let harness = self::harness(FLOW);
    let flags = harness.service.schedule_arguments(DeployProvider::Fly, DeployEnvironment::Prod, &features);
    assert!(
        matches!(&flags, Err(AppError::InvalidInput(message)) if message.contains("published to AWS")),
        "{flags:?}"
    );
    assert!(harness
        .service
        .schedule_arguments(DeployProvider::Fly, DeployEnvironment::Prod, &OnlineFeatures::default())
        .unwrap()
        .is_empty());
}

/// `duckdb.query` known as a catalog plugin (as the app knows it), for as long as the guard lives.
async fn duckdb_in_the_catalog() -> impl Drop {
    struct Unpublish(#[allow(dead_code)] tokio::sync::MutexGuard<'static, ()>);
    impl Drop for Unpublish {
        fn drop(&mut self) {
            crate::plugins::active::publish_catalog(None);
        }
    }
    let lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(std::sync::Arc::new(crate::plugins::tests::report_catalog())));
    Unpublish(lock)
}

/// A project agent: the SQL is in the saved workflow (it goes online), and `tables:` reads
/// `config/markets.csv` from the project folder (it cannot: `graphrt serve` does not unpack the
/// files of an agent file, checked with the v0.12.1 tools).
fn flow_with_duckdb(tables: &str) -> String {
    format!(
        "name: markets\ngraph:\n  nodes:\n    - id: start\n      type: start\n    - id: mix\n      type: duckdb.query\n      \
         tables: {tables}\n      sql: SELECT region, count(*) AS n FROM markets GROUP BY region\n    - id: end\n      type: end\n  \
         edges:\n    - {{ source: start, target: mix }}\n    - {{ source: mix, target: end }}\n"
    )
}

#[tokio::test]
async fn an_agent_with_a_lookup_table_file_is_told_it_cannot_go_online_and_the_deploy_refuses() {
    let _catalog = duckdb_in_the_catalog().await;
    let harness = harness(&flow_with_duckdb("{ markets: config/markets.csv }"));

    let report = harness.service.check_compatibility(&harness.agent, &[], false).unwrap();

    let item = report.items.iter().find(|item| item.id == "config-files").expect("the lookup table is named");
    assert_eq!(item.level, CompatibilityLevel::Blocker);
    assert!(item.detail.contains("config/markets.csv") && item.detail.contains("works as before on this computer"));
    assert!(!report.ready);
    // The deploy checks again when it goes (a report made earlier said ready), in the same words, before anything is written.
    let released = harness.db.released_agent(&harness.agent.id).unwrap();
    let refused = harness.service.refuse_what_cannot_go(&released, DeployProvider::Fly);
    assert!(
        matches!(&refused, Err(AppError::InvalidInput(message)) if message.contains("config/markets.csv") && message.contains("can't take such files")),
        "{refused:?}"
    );
    assert!(harness.db.get_deployment(&harness.agent.id).unwrap().is_none());
}

#[tokio::test]
async fn sql_in_the_workflow_and_rows_from_earlier_steps_go_online_unlike_lookup_table_files() {
    let _catalog = duckdb_in_the_catalog().await;
    for tables in ["{ markets: { rows: \"{{#start.rows#}}\" } }", "{ markets: data/sales.csv }"] {
        let harness = harness(&flow_with_duckdb(tables));
        let report = harness.service.check_compatibility(&harness.agent, &[], false).unwrap();
        assert!(report.items.iter().all(|item| item.id != "config-files"), "{tables}: {report:?}");
        let released = harness.db.released_agent(&harness.agent.id).unwrap();
        // Not refused for a lookup table (the tools may still be missing for other reasons).
        let refused = harness.service.refuse_what_cannot_go(&released, DeployProvider::Fly);
        assert!(
            !matches!(&refused, Err(AppError::InvalidInput(message)) if message.contains("lookup table")),
            "{refused:?}"
        );
    }
}

/// A live check of Always on with a real Fly.io account, a real Telegram bot and a run longer than 15 minutes.
/// It is ignored: it spends a little on Fly.io and needs `GRAPHRT_LIVE_FLY_TOKEN_FILE`, `GRAPHRT_LIVE_TELEGRAM_TOKEN_FILE`
/// (files, so no token is ever on a command line) and `GRAPHRT_LIVE_CLI` (the graphrt tools). It never calls a model.
/// The test app is removed at the end, whatever happened.
#[cfg(unix)]
#[tokio::test]
#[ignore = "live: needs a Fly.io token file and a Telegram bot token file"]
async fn live_always_on_on_fly_with_telegram_and_a_run_longer_than_fifteen_minutes() {
    let read = |name: &str| std::fs::read_to_string(std::env::var(name).unwrap()).unwrap().trim().to_owned();
    let (fly_token, telegram_token) = (read("GRAPHRT_LIVE_FLY_TOKEN_FILE"), read("GRAPHRT_LIVE_TELEGRAM_TOKEN_FILE"));
    let cli = PathBuf::from(std::env::var("GRAPHRT_LIVE_CLI").unwrap());
    let minutes: usize =
        std::env::var("GRAPHRT_LIVE_RUN_MINUTES").ok().and_then(|value| value.parse().ok()).unwrap_or(17);
    // Every node waits 9 seconds on a public echo service, so the run lasts `minutes` and no model is asked.
    let steps = minutes * 60 / 10;
    let mut nodes = String::from("    - { id: start, type: start }\n");
    let mut edges = String::new();
    let mut previous = "start".to_owned();
    for step in 0..steps {
        let id = format!("wait{step}");
        nodes.push_str(&format!(
            "    - {{ id: {id}, type: http-request, method: GET, url: \"https://httpbin.org/delay/9\" }}\n"
        ));
        edges.push_str(&format!("    - {{ source: {previous}, target: {id} }}\n"));
        previous = id;
    }
    nodes.push_str("    - { id: end, type: end }\n");
    edges.push_str(&format!("    - {{ source: {previous}, target: end }}\n"));
    let flow = format!("name: livetest\ngraph:\n  nodes:\n{nodes}  edges:\n{edges}");

    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    let agent = db
        .create_agent(NewAgent {
            name: "Studio livetest".into(),
            kind: AgentKind::Chatbot,
            description: "A test of Always on, removed after the test".into(),
            flow_yaml: flow,
        })
        .unwrap();
    release_latest(&db, &agent.id);
    let server = super::server::ServerDeploy::new("graphrt-studio-livetest", None, None, cli.clone()).unwrap();
    let service = DeployService::new(DeployServiceConfig {
        app_data_dir: temp.path().to_path_buf(),
        db: db.clone(),
        credentials: credentials.clone(),
        downloader: None,
        http: Arc::new(super::http::ReqwestDeployHttp::new().unwrap()),
        events: Arc::new(RecordedEvents::default()),
        server: None,
    })
    .with_server_deploy(server)
    .with_cli_executable(cli);

    let account = service.connect_fly(&fly_token, None).await.unwrap();
    println!("LIVE connected: {:?}", account.summary);
    let chat = crate::conversations::channels::chat_apps_online::ChatAppsInput {
        telegram_token: Some(telegram_token.clone()),
        ..Default::default()
    };
    crate::conversations::channels::chat_apps_online::save(&credentials, &agent.id, &chat).unwrap();
    let options = DeployOptions {
        features: OnlineFeatures { telegram: true, ..OnlineFeatures::default() },
        mode: DeployMode::ScaleToZero,
        ..fly_options()
    };

    let result = async {
        let outcome =
            service.deploy(&agent.id, options, &[], &ready_report()).await.map_err(|error| error.to_string())?;
        let record = &outcome.view.deployment;
        println!(
            "LIVE deployed: app={:?} url={:?} mode={:?} region={:?}",
            record.app, record.url, record.mode, record.region
        );
        if record.mode != DeployMode::AlwaysOn {
            return Err("a chat app must keep the copy running".to_owned());
        }
        let url = record.url.clone().ok_or("no url")?;
        let api_key = outcome.api_key.clone().ok_or("no api key")?;
        let http = reqwest::Client::new();

        // Telegram: with the copy polling, a second reader is refused (409 Conflict), which only happens while it runs.
        let mut polling = false;
        for _ in 0..12 {
            let reply = http
                .get(format!("https://api.telegram.org/bot{telegram_token}/getUpdates?timeout=0"))
                .send()
                .await
                .unwrap();
            if reply.status().as_u16() == 409 {
                polling = true;
                break;
            }
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
        println!("LIVE telegram polling by the copy (second reader refused with 409): {polling}");

        // A run longer than 15 minutes, asynchronous, then polled.
        let started = std::time::Instant::now();
        let run: serde_json::Value = http
            .post(format!(
                "{}/v1/workflows/{}/runs",
                url.trim_end_matches('/'),
                outcome.workflow.as_deref().unwrap_or("agent")
            ))
            .bearer_auth(&api_key)
            .json(&serde_json::json!({ "async": true, "inputs": {} }))
            .send()
            .await
            .map_err(|error| error.to_string())?
            .json()
            .await
            .map_err(|error| error.to_string())?;
        let run_id = run["run_id"].as_str().ok_or_else(|| format!("no run id: {run}"))?.to_owned();
        println!("LIVE run started: {run_id}");
        let status = loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let record: serde_json::Value = http
                .get(format!("{}/v1/runs/{run_id}", url.trim_end_matches('/')))
                .bearer_auth(&api_key)
                .send()
                .await
                .map_err(|error| error.to_string())?
                .json()
                .await
                .map_err(|error| error.to_string())?;
            let status = record["status"].as_str().unwrap_or("?").to_owned();
            if status != "running" && status != "queued" && status != "pending" {
                break status;
            }
            if started.elapsed() > Duration::from_secs(60 * (minutes as u64 + 12)) {
                break format!("timeout while {status}");
            }
        };
        println!("LIVE run finished: {status} after {} s", started.elapsed().as_secs());
        // Checked here and not with `assert!`: the test app must still be removed below.
        if !polling {
            return Err("telegram was not polled by the copy".to_owned());
        }
        if status != "succeeded" {
            return Err(format!("the long run ended as {status}"));
        }
        if started.elapsed() < Duration::from_secs(15 * 60) {
            return Err("the run was shorter than Lambda's limit".to_owned());
        }
        Ok::<(), String>(())
    }
    .await;

    // The test app and its volume go, whatever happened above.
    let removed = service.manage(&agent.id, super::cli::ManageAction::Remove).await;
    println!("LIVE removed: {:?}", removed.as_ref().map(|_| "ok").map_err(ToString::to_string));
    result.unwrap();
    removed.unwrap();
}

/// A fake Secrets Manager: records `(target, body)` and answers with an ARN, or `AccessDenied`.
#[cfg(all(unix, feature = "phone-access"))]
async fn fake_secrets_manager(deny: bool) -> (String, Arc<Mutex<Vec<(String, serde_json::Value)>>>) {
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};

    type Seen = Arc<Mutex<Vec<(String, serde_json::Value)>>>;
    async fn handler(
        State((seen, deny)): State<(Seen, bool)>,
        headers: HeaderMap,
        body: Bytes,
    ) -> (StatusCode, String) {
        let target = headers.get("x-amz-target").and_then(|value| value.to_str().ok()).unwrap_or_default().to_owned();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
        let name = body["Name"].as_str().or(body["SecretId"].as_str()).unwrap_or("x").to_owned();
        seen.lock().unwrap().push((target, body));
        if deny {
            return (
                StatusCode::BAD_REQUEST,
                r#"{"__type":"AccessDeniedException","message":"not authorized to perform: secretsmanager:CreateSecret"}"#
                    .into(),
            );
        }
        (
            StatusCode::OK,
            format!(r#"{{"ARN":"arn:aws:secretsmanager:ap-southeast-1:123456789012:secret:{name}-AbCdEf"}}"#),
        )
    }
    let seen: Seen = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new().route("/", axum::routing::post(handler)).with_state((seen.clone(), deny));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, seen)
}

/// The fake graphrt 0.13 of the Lambda tests of keys and secrets.
#[cfg(all(unix, feature = "phone-access"))]
fn lambda_keys_cli_script(record: &std::path::Path) -> String {
    format!(
        r#"echo "ARGS $*" >> "{record}"
echo "ENV OPENAI=$OPENAI_API_KEY" >> "{record}"
case "$2" in
  --help) echo "  --profile <PROFILE>  Direct, Lambda: AWS profile --chat-access --monitor --push --expire-approvals --drop-store capabilities" ;;
  capabilities) echo '{{"type":"result","action":"capabilities","schema_version":1,"graphrt":"0.13.1","targets":[{{"target":"lambda","available":true,"named_api_keys":{{"max_keys":20}},"secret_refs":{{"flag":"x"}}}}]}}' ;;
  list-api-keys) echo '{{"type":"result","action":"list-api-keys","app":"a","region":"ap-southeast-1","url":"https://abc.lambda-url.ap-southeast-1.on.aws","api_keys":[{{"name":"default","legacy":false}},{{"name":"ci","legacy":false}}]}}' ;;
  add-api-key) echo '{{"type":"result","action":"add-api-key","app":"a","region":"ap-southeast-1","url":"https://abc.lambda-url.ap-southeast-1.on.aws","version":"v1","name":"ci","api_key":"grk_ci_once"}}' ;;
  revoke-api-key) echo '{{"type":"result","action":"revoke-api-key","app":"a","region":"ap-southeast-1","url":"https://abc.lambda-url.ap-southeast-1.on.aws","version":"v1","name":"ci"}}' ;;
  remove) echo '{{"type":"result","action":"remove","app":"a","region":"ap-southeast-1","removed":true}}' ;;
  *) echo '{{"type":"result","action":"deploy","url":"https://abc.lambda-url.ap-southeast-1.on.aws","version":"v1","app":"graphrt-menu","workflow":"agent","api_key":"grk_first","region":"ap-southeast-1"}}' ;;
esac"#,
        record = record.display()
    )
}

#[cfg(all(unix, feature = "phone-access"))]
fn aws_harness(script_for: impl Fn(&std::path::Path) -> String) -> (Harness, PathBuf) {
    let mut harness = harness(FLOW);
    let folder = harness._temp.path().to_path_buf();
    let record = folder.join("calls.txt");
    harness.service = harness.service.with_cli_executable(fake_cli(&folder, &script_for(&record)));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk-openai-secret").unwrap();
    harness
        .credentials
        .set_deploy_secret(
            "account:aws",
            r#"{"accessKeyId":"AKIAFAKEFAKEFAKE","secretAccessKey":"fake-secret-access-key"}"#,
        )
        .unwrap();
    (harness, record)
}

#[cfg(all(unix, feature = "phone-access"))]
fn aws_options() -> DeployOptions {
    DeployOptions { provider: DeployProvider::Aws, region: Some("ap-southeast-1".into()), ..fly_options() }
}

#[cfg(all(unix, feature = "phone-access"))]
#[tokio::test]
async fn on_lambda_the_secrets_go_to_secrets_manager_and_the_deploy_gets_references() {
    let (harness, record) = aws_harness(lambda_keys_cli_script);
    let (endpoint, seen) = fake_secrets_manager(false).await;
    let service = harness.service.with_secrets_endpoint(endpoint);

    service.deploy(&harness.agent.id, aws_options(), &[], &ready_report()).await.unwrap();

    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(
        deploy.contains("--secret OPENAI_API_KEY=arn:aws:secretsmanager:ap-southeast-1:123456789012:secret:"),
        "{deploy}"
    );
    assert!(!calls.contains("sk-openai-secret"), "the value is not in the CLI's arguments or environment: {calls}");
    assert!(calls.lines().filter(|line| line.starts_with("ENV OPENAI=")).all(|line| line == "ENV OPENAI="), "{calls}");
    let created =
        seen.lock().unwrap().iter().find(|(target, _)| target == "secretsmanager.CreateSecret").cloned().unwrap();
    assert_eq!(created.1["SecretString"], "sk-openai-secret");
    let name = created.1["Name"].as_str().unwrap().to_owned();
    assert!(name.starts_with("graphrt/menu-questions-chatbot-") && name.ends_with("/OPENAI_API_KEY"), "{name}");

    // Taking the agent offline deletes its secrets.
    service.manage(&harness.agent.id, ManageAction::Remove).await.unwrap();
    let deleted =
        seen.lock().unwrap().iter().find(|(target, _)| target == "secretsmanager.DeleteSecret").cloned().unwrap();
    assert_eq!(deleted.1["SecretId"], name.as_str());
}

#[cfg(all(unix, feature = "phone-access"))]
#[tokio::test]
async fn where_secrets_manager_is_refused_the_value_goes_the_old_way() {
    let (harness, record) = aws_harness(lambda_keys_cli_script);
    let (endpoint, _seen) = fake_secrets_manager(true).await;
    let service = harness.service.with_secrets_endpoint(endpoint);

    service.deploy(&harness.agent.id, aws_options(), &[], &ready_report()).await.unwrap();

    let calls = std::fs::read_to_string(&record).unwrap();
    let deploy = calls.lines().find(|line| line.starts_with("ARGS deploy --target lambda")).unwrap();
    assert!(deploy.contains("--secret OPENAI_API_KEY "), "the name only, as before: {deploy}");
    assert!(!deploy.contains("--secret OPENAI_API_KEY="), "{deploy}");
    assert!(calls.contains("ENV OPENAI=sk-openai-secret"), "the value stays in the CLI's environment: {calls}");
}

#[cfg(all(unix, feature = "phone-access"))]
#[tokio::test]
async fn keys_with_names_are_listed_added_shown_once_and_turned_off() {
    let (harness, record) = aws_harness(lambda_keys_cli_script);
    let (endpoint, _seen) = fake_secrets_manager(false).await;
    let service = harness.service.with_secrets_endpoint(endpoint);
    assert!(service.list_named_api_keys(&harness.agent.id).await.is_err(), "needs an online agent first");
    service.deploy(&harness.agent.id, aws_options(), &[], &ready_report()).await.unwrap();

    let listed = service.list_named_api_keys(&harness.agent.id).await.unwrap();
    assert!(listed.supported);
    assert_eq!(listed.keys.iter().map(|key| key.name.as_str()).collect::<Vec<_>>(), ["default", "ci"]);

    assert!(service.add_named_api_key(&harness.agent.id, "Bad Name").await.is_err(), "refused before any CLI call");
    let added = service.add_named_api_key(&harness.agent.id, "ci").await.unwrap();
    assert_eq!(added.api_key, "grk_ci_once");
    assert!(added.keys.iter().any(|key| key.name == "ci" && key.saved), "kept encrypted: {:?}", added.keys);
    assert_eq!(
        harness.credentials.read_deploy_secret(&format!("key:{}:ci", harness.agent.id)).unwrap().as_deref(),
        Some("grk_ci_once")
    );

    let after = service.revoke_named_api_key(&harness.agent.id, "ci").await.unwrap();
    assert!(after.supported);
    assert_eq!(harness.credentials.read_deploy_secret(&format!("key:{}:ci", harness.agent.id)).unwrap(), None);
    let calls = std::fs::read_to_string(&record).unwrap();
    assert!(
        calls.contains("ARGS deploy add-api-key ci --target lambda --direct --deployment menu-questions-chatbot-"),
        "{calls}"
    );
    assert!(calls.contains("ARGS deploy revoke-api-key ci --target lambda"), "{calls}");
    assert!(!calls.contains("grk_ci_once"));
}

#[cfg(unix)]
#[tokio::test]
async fn keys_with_names_are_for_aws_with_tools_that_know_them() {
    let mut harness = harness(FLOW);
    let folder = tempfile::tempdir().unwrap();
    let script = r#"case "$2" in
  --help) echo "--chat-access --monitor --push --expire-approvals --drop-store" ;;
  capabilities) exit 2 ;;
  *) echo '{"type":"result","action":"deploy","url":"https://menu.fly.dev","version":"v1","app":"menu","workflow":"agent","api_key":"grk_first"}' ;;
esac"#;
    harness.service = harness.service.with_cli_executable(fake_cli(folder.path(), script));
    harness.credentials.set_api_key(ModelProvider::Openai, "sk").unwrap();
    harness.credentials.set_deploy_secret("account:fly", r#"{"token":"t"}"#).unwrap();
    harness.service.deploy(&harness.agent.id, fly_options(), &[], &ready_report()).await.unwrap();

    let listed = harness.service.list_named_api_keys(&harness.agent.id).await.unwrap();
    assert!(!listed.supported && listed.keys.is_empty(), "Fly.io has one key");
    let error = harness.service.add_named_api_key(&harness.agent.id, "ci").await.unwrap_err();
    assert!(error.to_string().contains("AWS"), "{error}");
}

/// The online copy goes with each step fitted to its model, and the check before it goes online says what changes
/// and what a model online refuses that nothing could fit.
#[test]
fn the_check_names_the_settings_the_online_copy_fits() {
    let flow = FLOW.replace(
        "model: { provider: openai, name: gpt-4o-mini }",
        "model: { provider: anthropic, name: claude-opus-5-5, completion_params: { temperature: 0.2 } }",
    );
    let harness = harness(&flow);
    let agent = create_task(&harness.db, "Fit", &flow);
    let report = harness.service.check_compatibility(&agent, &[], false).unwrap();
    let item = report.items.iter().find(|item| item.id == "model:settings").expect("the fitted settings are named");
    assert!(item.detail.contains("Answer (claude-opus-5-5): temperature is left out."), "{}", item.detail);
    assert_eq!(agent.flow_yaml, flow, "the saved agent keeps what was written");

    // A backup is never changed: the check says what it does not take.
    let backup = FLOW.replace(
        "model: { provider: openai, name: gpt-4o-mini }",
        "model: { provider: openai, name: gpt-5.4-mini, completion_params: { temperature: 0.3 }, fallbacks: [ { provider: anthropic, name: claude-haiku-5-5 } ] }",
    );
    let (_, changes) = crate::agent_graph::model_fit::fit_document(&backup);
    let lines: Vec<String> = changes.iter().map(|change| compatibility::describe_fit_change(None, change)).collect();
    assert_eq!(
        lines,
        ["Answer: the backup model claude-haiku-5-5 does not take temperature, so online it may refuse the call."]
    );
}

/// A step with a structured answer on DeepSeek: online DeepSeek refuses its JSON schema on every run (this computer
/// fits the request, nothing fits the online copy). The checklist blocks it, a deploy (also an update, which shows no
/// checklist) and the agent file for an own server are refused with what to do.
#[tokio::test]
async fn a_structured_step_on_deepseek_is_refused_online_and_in_the_file() {
    const STRUCTURED: &str = "name: menu\ngraph:\n  nodes:\n    - id: start\n      type: start\n    - id: answer\n      type: llm\n      title: Pick the dish\n      model: { provider: deepseek, name: deepseek-flash }\n      prompt_template:\n        - { role: user, text: hello }\n      structured_output:\n        schema: { type: object, properties: { dish: { type: string } } }\n    - id: end\n      type: end\n  edges:\n    - { source: start, target: answer }\n    - { source: answer, target: end }\n";
    let sentence =
        "Pick the dish asks deepseek-flash for a structured answer, and online deepseek-flash refuses its JSON \
                    schema. Pick another model for that step, or keep the agent on this computer.";
    let harness = harness(STRUCTURED);
    harness.credentials.set_api_key(ModelProvider::Deepseek, "sk-test").unwrap();
    let report = harness.service.check_compatibility(&harness.agent, &[], false).unwrap();
    assert!(!report.ready);
    let item = report.items.iter().find(|item| item.id == "model:fails-online").expect("its own item");
    assert_eq!(
        (item.level, item.title.as_str(), item.detail.as_str()),
        (CompatibilityLevel::Blocker, "A step can't run online on this model", sentence)
    );
    assert!(
        !report.items.iter().any(|item| item.id == "model:settings" && item.detail.contains("JSON schema")),
        "not also told as information: {:?}",
        report.items
    );
    // The first time it goes online.
    let refused = harness.service.deploy(&harness.agent.id, fly_options(), &[], &report).await.unwrap_err();
    assert!(refused.to_string().contains(sentence), "{refused}");
    // An update: an agent that was online on OpenAI gets the step moved to DeepSeek and released; the deploy command
    // checks again (`commands::deploy::deploy_agent`) and is refused the same way.
    let on_openai =
        STRUCTURED.replace("provider: deepseek, name: deepseek-flash", "provider: openai, name: gpt-5.4-mini");
    harness.db.update_agent_flow(&harness.agent.id, &on_openai, "OpenAI").unwrap();
    release_latest(&harness.db, &harness.agent.id);
    let agent = harness.db.released_agent(&harness.agent.id).unwrap();
    assert!(!harness
        .service
        .check_compatibility(&agent, &[], false)
        .unwrap()
        .items
        .iter()
        .any(|item| item.id == "model:fails-online"));
    harness.db.update_agent_flow(&harness.agent.id, STRUCTURED, "DeepSeek").unwrap();
    release_latest(&harness.db, &harness.agent.id);
    let agent = harness.db.released_agent(&harness.agent.id).unwrap();
    let report = harness.service.check_compatibility(&agent, &[], false).unwrap();
    let refused = harness.service.deploy(&agent.id, fly_options(), &[], &report).await.unwrap_err();
    assert!(refused.to_string().contains(sentence), "{refused}");
    // The file for an own server.
    let folder = tempfile::tempdir().unwrap();
    for name in ["menu.grt", "menu.yaml"] {
        let refused = harness.service.export_agent_file(&agent.id, &folder.path().join(name)).unwrap_err();
        assert!(refused.to_string().contains(sentence), "{refused}");
        assert!(!folder.path().join(name).exists());
    }
}
