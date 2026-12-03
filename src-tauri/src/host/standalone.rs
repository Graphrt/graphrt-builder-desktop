//! Stand-ins for Tauri's command argument types in builds without Tauri (Studio).

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use serde::Serialize;
use serde_json::Value;

/// A command's view of shared state, like `tauri::State`.
pub struct State<'r, T: Send + Sync + 'static>(&'r T);

impl<'r, T: Send + Sync + 'static> State<'r, T> {
    pub fn new(value: &'r T) -> Self {
        Self(value)
    }

    /// The state itself, for as long as the command runs.
    pub fn inner(&self) -> &'r T {
        self.0
    }
}

impl<T: Send + Sync + 'static> Deref for State<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0
    }
}

impl<T: Send + Sync + 'static> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Send + Sync + 'static> Copy for State<'_, T> {}

impl<T: Send + Sync + 'static + fmt::Debug> fmt::Debug for State<'_, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("State").field(self.0).finish()
    }
}

/// Where the messages of a [`Channel`] go (the Studio server streams them to the browser).
pub type ChannelSink = Arc<dyn Fn(Value) -> Result<(), String> + Send + Sync>;

/// Progress messages of one command call, like `tauri::ipc::Channel`.
pub struct Channel<T> {
    sink: ChannelSink,
    _message: PhantomData<fn(T)>,
}

impl<T> Clone for Channel<T> {
    fn clone(&self) -> Self {
        Self { sink: self.sink.clone(), _message: PhantomData }
    }
}

impl<T> fmt::Debug for Channel<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Channel")
    }
}

impl<T: Serialize> Channel<T> {
    pub fn new(sink: ChannelSink) -> Self {
        Self { sink, _message: PhantomData }
    }

    /// Sends one message; fails when the receiver is gone.
    ///
    /// @throws String - when the message cannot be serialized or the receiver left
    pub fn send(&self, message: T) -> Result<(), String> {
        let value = super::to_payload(&message)?;
        (self.sink)(value)
    }
}

/// The runtime used when no host set one and no runtime is current (tools and tests).
static FALLBACK: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

pub(super) fn fallback_runtime() -> tokio::runtime::Handle {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        return handle;
    }
    FALLBACK
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap_or_else(|error| {
                log::error!("could not start the background runtime: {error}");
                std::process::abort()
            })
        })
        .handle()
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn channel_sends_json() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink_seen = seen.clone();
        let channel: Channel<u32> = Channel::new(Arc::new(move |value| {
            sink_seen.lock().map_err(|_| "lock".to_owned())?.push(value);
            Ok(())
        }));
        channel.clone().send(7).unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![serde_json::json!(7)]);
    }

    #[test]
    fn state_derefs() {
        let value = String::from("x");
        let state = State::new(&value);
        assert_eq!(state.len(), 1);
        assert_eq!(state.inner(), "x");
    }
}
