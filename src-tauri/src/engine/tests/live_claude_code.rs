//! Live, manual only: the Claude Code CLI of this computer reads pictures in a run, the way an
//! agent does it: get a picture over HTTP, an llm step with vision and structured output, twice
//! at the same time. Ignored, so `cargo test` and CI never run it. It spends a little of the
//! signed-in Claude plan.
//!
//! `GRAPHRT_LIVE_PICTURES` names JPEG files separated by commas, each with a word it must find:
//! `/tmp/a.jpg=KOPI SENJA,/tmp/b.jpg=APOTEK SEHAT`. `GRAPHRT_LIVE_USE_PLAN=1` is the
//! "Use my Claude plan" switch.
//!
//! ```sh
//! GRAPHRT_LIVE_PICTURES='/tmp/a.jpg=KOPI SENJA' GRAPHRT_LIVE_USE_PLAN=1 \
//!   cargo test --manifest-path src-tauri/Cargo.toml --lib live_claude_code -- --ignored --nocapture
//! ```

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::local_cli::detect::{detect, Locator};
use crate::local_cli::{LocalCli, LocalCliModel};

const LIVE_WAIT: Duration = Duration::from_secs(50);

/// Serves `picture` as `image/jpeg` on this computer and returns its address.
async fn serve_picture(picture: Vec<u8>) -> String {
    // A test build only: the run may reach this computer.
    crate::engine::harness_loopback::allow();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = [0_u8; 4096];
            let _request_bytes = socket.read(&mut request).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: image/jpeg\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                picture.len()
            );
            let _head_written = socket.write_all(head.as_bytes()).await;
            let _picture_written = socket.write_all(&picture).await;
        }
    });
    format!("http://{address}/picture.jpg")
}

fn read_signs_flow(picture_url: &str) -> String {
    format!(
        r#"
version: "1"
name: read-signs
graph:
  nodes:
    - id: start
      type: start
    - id: get_picture
      type: http-request
      method: get
      url: "{picture_url}"
    - id: read
      type: llm
      model: {{ provider: openai, name: sonnet }}
      vision: {{ enabled: true, variable_selector: [get_picture, files], detail: high }}
      prompt_template:
        - {{ role: user, text: "Read the shop signs: name, confidence 0-1, box as [x0, y0, x1, y1] fractions." }}
      structured_output:
        schema:
          type: object
          required: [shops]
          properties:
            shops:
              type: array
              items:
                type: object
                required: [name, confidence, box]
                properties:
                  name: {{ type: string }}
                  confidence: {{ type: number }}
                  box: {{ type: array, items: {{ type: number }} }}
    - id: end
      type: end
      outputs:
        - {{ variable: reading, value_selector: [read, structured_output] }}
        - {{ variable: usage, value_selector: [read, usage] }}
  edges:
    - {{ source: start, target: get_picture }}
    - {{ source: get_picture, target: read }}
    - {{ source: read, target: end }}
"#
    )
}

async fn read_picture(harness: &Harness, path: &str, expected: &str) {
    let url = serve_picture(std::fs::read(path).expect("the picture is readable")).await;
    let agent = create_agent(&harness.db, &read_signs_flow(&url));
    let started = std::time::Instant::now();
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({})).await.unwrap();
    let finished = loop {
        let current = harness.db.get_run(&run.id).unwrap();
        if !matches!(current.status, RunStatus::Running) {
            break current;
        }
        assert!(started.elapsed() < LIVE_WAIT, "the run did not finish");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    println!(
        "{path}: {:?} in {:.1} s {:?} {}",
        finished.status,
        started.elapsed().as_secs_f64(),
        finished.error_message,
        serde_json::to_string(&finished.outputs).unwrap_or_default()
    );
    assert_eq!(finished.status, RunStatus::Succeeded);
    assert!(finished.outputs.unwrap()["reading"].to_string().contains(expected));
}

#[tokio::test]
#[ignore = "live: asks the Claude Code CLI of this computer (GRAPHRT_LIVE_PICTURES)"]
async fn live_claude_code_reads_pictures() {
    let pictures = std::env::var("GRAPHRT_LIVE_PICTURES").expect("set GRAPHRT_LIVE_PICTURES");
    let uses_own_plan = std::env::var("GRAPHRT_LIVE_USE_PLAN").is_ok_and(|value| value == "1");
    let detection = detect(LocalCli::ClaudeCode, &Locator::from_environment());
    println!("plan behind a gateway: {}, plan switch on: {uses_own_plan}", detection.plan_behind_gateway);
    let model = LocalCliModel::new(LocalCli::ClaudeCode, Arc::new(detection)).with_own_plan(uses_own_plan);
    let harness = harness_with_model(Arc::new(model));
    let readings = pictures.split(',').map(|entry| {
        let (path, expected) = entry.split_once('=').expect("path=expected word");
        read_picture(&harness, path, expected)
    });
    futures::future::join_all(readings).await;
}
