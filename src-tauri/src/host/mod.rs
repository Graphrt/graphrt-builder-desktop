//! What the backend needs from the program hosting it, the same whether that is the
//! desktop app (Tauri) or Graphrt Studio (the `graphrt-studio` web server):
//!
//! - [`spawn`] / [`spawn_blocking`]: background tasks on the host's tokio runtime
//!   (Tauri's global runtime in the app, the server's own in Studio);
//! - [`EventHandle`]: events to the UI by name with a JSON payload (Tauri events to
//!   every window in the app, a broadcast every browser session reads as SSE in Studio);
//! - [`State`] / [`Channel`]: the argument types of commands. They are Tauri's in the
//!   app; in a build without Tauri they are small stand-ins with the same methods, so a
//!   command is written once for both hosts.

use std::fmt;
use std::sync::{Arc, OnceLock};

use serde::Serialize;
use serde_json::Value;

#[cfg(feature = "desktop")]
pub use tauri::{ipc::Channel, State};

#[cfg(not(feature = "desktop"))]
mod standalone;
#[cfg(not(feature = "desktop"))]
pub use standalone::{Channel, ChannelSink, State};

pub mod events;
#[cfg(all(feature = "studio", not(feature = "desktop")))]
pub mod rpc;

pub use events::{BroadcastEvents, EventHandle, HostEvent};
/// `#[command]`: a backend command for both hosts (see the `graphrt-command-macro` crate).
pub use graphrt_command_macro::command;

/// The runtime set by a host that runs its own (Studio); see [`set_runtime`].
static RUNTIME: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// Makes [`spawn`] use `handle` (the Studio server calls this once at start).
/// Later calls keep the first handle.
pub fn set_runtime(handle: tokio::runtime::Handle) {
    let _already_set = RUNTIME.set(handle);
}

/// The tokio runtime background work runs on.
pub fn runtime() -> tokio::runtime::Handle {
    if let Some(handle) = RUNTIME.get() {
        return handle.clone();
    }
    #[cfg(feature = "desktop")]
    {
        tauri::async_runtime::handle().inner().clone()
    }
    #[cfg(not(feature = "desktop"))]
    {
        standalone::fallback_runtime()
    }
}

/// Runs `future` in the background on the host runtime (also from threads outside it).
///
/// The task keeps the Graphrt Credit member of the request that started it
/// ([`crate::graphrt_credit::carry_actor`]): in Graphrt Studio a run started by Test goes on in
/// its own task, and its model steps must still name the member who pressed the button.
pub fn spawn<F>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(crate::graphrt_credit::carry_actor(future))
}

/// Runs blocking `work` on the host runtime's blocking pool.
pub fn spawn_blocking<F, R>(work: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    runtime().spawn_blocking(work)
}

/// Receives the events the backend sends to the UI.
pub trait EventEmitter: Send + Sync + fmt::Debug {
    /// Sends `payload` as the event `event` to every UI of this host.
    ///
    /// @throws String - when the host could not deliver it (logged by the caller)
    fn emit_value(&self, event: &str, payload: Value) -> Result<(), String>;
}

/// The desktop app: Tauri events to every window.
#[cfg(feature = "desktop")]
#[derive(Debug, Clone)]
pub struct TauriEvents(pub tauri::AppHandle);

#[cfg(feature = "desktop")]
impl EventEmitter for TauriEvents {
    fn emit_value(&self, event: &str, payload: Value) -> Result<(), String> {
        use tauri::Emitter as _;
        self.0.emit(event, payload).map_err(|error| error.to_string())
    }
}

/// Serializes `payload` the way the UI receives it.
pub(crate) fn to_payload<T: Serialize + ?Sized>(payload: &T) -> Result<Value, String> {
    serde_json::to_value(payload).map_err(|error| format!("could not serialize the event: {error}"))
}

/// An emitter shared by the services of one host.
pub type SharedEmitter = Arc<dyn EventEmitter>;
