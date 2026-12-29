//! Following a run that is not stored (a replay a healing or a cheaper-model test makes): what
//! failed, whether it finished, and which calls the recording did not have.

use futures::StreamExt;
use graphrt_core::event::Event;
use serde::Serialize;

/// A step that failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepFailure {
    /// The frame the step ran in: empty for the top of the run, `<loop>[<n>]` for one item.
    pub frame: String,
    pub node_id: String,
    /// The machine readable category of the error (`http_status`, `code_error`...).
    pub kind: String,
    pub message: String,
    /// An error strategy of the step took care of it, so the run went on.
    pub handled: bool,
}

/// How a followed run ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Observation {
    /// The run reached its end without failing.
    pub succeeded: bool,
    /// The run stopped to wait for a person.
    pub paused: bool,
    /// The step that waits, when the run paused at one.
    pub paused_at: Option<String>,
    pub failures: Vec<StepFailure>,
    /// The error of the run itself when it failed.
    pub run_error: Option<String>,
    /// The answer of the run, as JSON, when it finished.
    pub outputs: Option<serde_json::Value>,
    /// Calls the replay asked for that the recording did not have.
    pub misses: Vec<String>,
}

impl Observation {
    /// The first failure nobody handled.
    pub fn first_unhandled(&self) -> Option<&StepFailure> {
        self.failures.iter().find(|failure| !failure.handled)
    }
}

/// Reads the stream to its end.
pub async fn follow(mut stream: graphrt_core::RunStream) -> Observation {
    let mut observation = Observation::default();
    while let Some(event) = stream.next().await {
        match event {
            Event::NodeFailed { frame, node_id, error, error_type, handled, .. } => {
                observation.failures.push(StepFailure {
                    frame: frame.to_string(),
                    node_id: node_id.to_string(),
                    kind: error_type,
                    message: error,
                    handled,
                });
            }
            Event::RunSucceeded { outputs, .. } => {
                observation.succeeded = true;
                observation.outputs = serde_json::to_value(&outputs).ok();
            }
            Event::RunFailed { error, .. } => observation.run_error = Some(error),
            Event::RunPaused { reasons, .. } => {
                observation.paused = true;
                observation.paused_at = reasons.iter().find_map(|reason| reason.node_id.clone());
            }
            Event::RunAborted { reason, .. } => observation.run_error = Some(reason),
            _ => {}
        }
    }
    observation
}
