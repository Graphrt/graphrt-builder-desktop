//! Events to the UI: [`EventHandle`] is what services keep, [`BroadcastEvents`] the
//! emitter of hosts whose UIs subscribe (the Studio server streams it to every browser).

use std::fmt;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use tokio::sync::broadcast;

use super::{to_payload, EventEmitter, SharedEmitter};

/// Where a service sends its UI events. Cheap to clone.
#[derive(Clone)]
pub struct EventHandle {
    emitter: SharedEmitter,
}

impl fmt::Debug for EventHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("EventHandle").field("emitter", &self.emitter).finish()
    }
}

impl EventHandle {
    pub fn new(emitter: SharedEmitter) -> Self {
        Self { emitter }
    }

    /// The desktop app's Tauri events.
    #[cfg(feature = "desktop")]
    pub fn tauri(app_handle: tauri::AppHandle) -> Self {
        Self::new(Arc::new(super::TauriEvents(app_handle)))
    }

    /// Sends `payload` as `event` to every UI.
    ///
    /// @throws String - when it cannot be serialized or delivered
    pub fn emit<T: Serialize>(&self, event: &str, payload: T) -> Result<(), String> {
        self.emitter.emit_value(event, to_payload(&payload)?)
    }
}

/// One event as subscribers receive it: the name and the payload already in JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEvent {
    pub name: Arc<str>,
    pub data: Arc<str>,
    /// A subscriber that does not get it (in Studio: the browser session that made the change).
    pub except: Option<Arc<str>>,
}

/// How many events a slow subscriber may fall behind before it misses some.
const BROADCAST_CAPACITY: usize = 1024;

/// Every event goes to every subscriber (none subscribed: it is dropped).
#[derive(Debug, Clone)]
pub struct BroadcastEvents {
    sender: broadcast::Sender<HostEvent>,
}

impl Default for BroadcastEvents {
    fn default() -> Self {
        Self::new()
    }
}

impl BroadcastEvents {
    pub fn new() -> Self {
        let (sender, _receiver) = broadcast::channel(BROADCAST_CAPACITY);
        Self { sender }
    }

    /// A new subscriber: it receives the events sent from now on.
    pub fn subscribe(&self) -> broadcast::Receiver<HostEvent> {
        self.sender.subscribe()
    }

    /// Sends an event that is already JSON (`data`), to everyone but `except`.
    pub fn send_raw(&self, name: &str, data: String, except: Option<&str>) {
        // No subscriber is not an error: nobody has the UI open.
        let _receivers =
            self.sender.send(HostEvent { name: Arc::from(name), data: Arc::from(data), except: except.map(Arc::from) });
    }
}

impl EventEmitter for BroadcastEvents {
    fn emit_value(&self, event: &str, payload: Value) -> Result<(), String> {
        self.send_raw(event, payload.to_string(), None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn broadcast_reaches_every_subscriber_as_json() {
        let broadcast = BroadcastEvents::new();
        let mut first = broadcast.subscribe();
        let mut second = broadcast.subscribe();
        let handle = EventHandle::new(Arc::new(broadcast.clone()));
        handle.emit("run-event", serde_json::json!({ "runId": "r1" })).unwrap();
        for receiver in [&mut first, &mut second] {
            let event = receiver.recv().await.unwrap();
            assert_eq!(&*event.name, "run-event");
            assert_eq!(&*event.data, r#"{"runId":"r1"}"#);
        }
    }

    #[test]
    fn emitting_without_subscribers_is_fine() {
        let handle = EventHandle::new(Arc::new(BroadcastEvents::new()));
        assert!(handle.emit("plugin-event", 1).is_ok());
    }
}
