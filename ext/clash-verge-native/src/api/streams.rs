//! The numbers the shell follows without asking: how fast traffic moves
//! (`ws /traffic`), how many connections are open (`ws /connections`) and how
//! much memory the core holds (`ws /memory`).
//!
//! A page cannot poll these without being wrong between polls, and the core
//! pushes a sample about once a second anyway. So each lives in a `Signal` of
//! this Rust side, which TSX reads as an `Accessor` its reactive graph tracks: a
//! write updates the text that shows the number, not the page.
//!
//! The one thing that shapes this file is where a signal may be written. It is
//! the engine thread's (§1.6: a `Signal` is an `Rc<RefCell>`), while the web
//! socket's reader is a `tokio` task. So the reader only forwards frames into a
//! channel, and a task of the engine — an `async fn` here, which runs there —
//! is the one that writes the signal. The channel is the single hop across
//! threads; nothing else crosses.

use std::time::Duration;

use nsh_core::prelude::{Signal, global, spawn};
use tokio::sync::mpsc;

use super::{Memory, Traffic};
use crate::mihomo::{self, models};

/// How long to wait before dialling again. The usual reason a stream ended is a
/// core that is not running yet, or one that was just restarted: a second is
/// short enough to look live and long enough not to spin while nothing is there.
const RETRY: Duration = Duration::from_secs(1);

/// Traffic as it moves, in bytes per second, with the totals since the core
/// started. TSX calls this once and reads the accessor it resolves to.
pub async fn traffic() -> Signal<Traffic> {
    let signal = global::<Traffic>();
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        spawn(traffic_pump(signal));
    });
    signal
}

/// How many connections the core holds, from the same stream the connections
/// page will read in full: only the number leaves the frame, because a page
/// showing a count does not need every connection parsed once a second.
pub async fn connections_count() -> Signal<u32> {
    let signal = global::<u32>();
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        spawn(connections_pump(signal));
    });
    signal
}

/// The memory the core holds, which the sidebar's footer shows under the traffic.
pub async fn memory() -> Signal<Memory> {
    let signal = global::<Memory>();
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        spawn(memory_pump(signal));
    });
    signal
}

async fn traffic_pump(signal: Signal<Traffic>) {
    loop {
        if let Ok(client) = mihomo::app() {
            let (frames, received) = mpsc::unbounded_channel::<String>();
            let opened = client
                .ws_traffic(move |text: &str| {
                    let _ = frames.send(text.to_owned());
                })
                .await;
            let parsed = |text: String| {
                serde_json::from_str::<models::Traffic>(&text)
                    .ok()
                    .map(Traffic::from)
            };
            if opened.is_ok() && !drain(signal, received, parsed).await {
                return;
            }
        }
        tokio::time::sleep(RETRY).await;
    }
}

async fn memory_pump(signal: Signal<Memory>) {
    loop {
        if let Ok(client) = mihomo::app() {
            let (frames, received) = mpsc::unbounded_channel::<String>();
            let opened = client
                .ws_memory(move |text: &str| {
                    let _ = frames.send(text.to_owned());
                })
                .await;
            let parsed = |text: String| {
                serde_json::from_str::<models::Memory>(&text)
                    .ok()
                    .map(Memory::from)
            };
            if opened.is_ok() && !drain(signal, received, parsed).await {
                return;
            }
        }
        tokio::time::sleep(RETRY).await;
    }
}

async fn connections_pump(signal: Signal<u32>) {
    loop {
        if let Ok(client) = mihomo::app() {
            let (frames, received) = mpsc::unbounded_channel::<usize>();
            let opened = client
                .ws_connections_count(move |count| {
                    let _ = frames.send(count);
                })
                .await;
            if opened.is_ok() && !drain(signal, received, |count| Some(count as u32)).await {
                return;
            }
        }
        tokio::time::sleep(RETRY).await;
    }
}

/// Writes what the frames say until the connection ends; `false` once the
/// signal's owner is gone, which is the surface itself.
async fn drain<T: PartialEq + 'static, M>(
    signal: Signal<T>,
    mut frames: mpsc::UnboundedReceiver<M>,
    read: impl Fn(M) -> Option<T>,
) -> bool {
    while let Some(frame) = frames.recv().await {
        // A frame this side does not understand (an error, a shape a newer core
        // sends) changes nothing rather than clearing what the page shows.
        if let Some(value) = read(frame)
            && !signal.try_set(value)
        {
            return false;
        }
    }
    true
}
