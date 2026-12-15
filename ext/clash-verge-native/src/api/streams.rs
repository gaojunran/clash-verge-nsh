//! The numbers the shell follows without asking: how fast traffic moves
//! (`ws /traffic`), the live connections and their count (`ws /connections`) and
//! how much memory the core holds (`ws /memory`).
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

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use nsh_core::prelude::{Signal, global, spawn};
use tokio::sync::mpsc;

use super::{ConnectionRow, ConnectionsSnapshot, Memory, Traffic};
use crate::mihomo::{self, models};

/// `/connections` as the stream needs it. The fork's `models::Connections`
/// defaults every field, so an error object such as `{"message":"..."}` would
/// parse as an empty list and wipe the page; requiring the `connections` key
/// keeps a non-frame from becoming a snapshot. `null` is the core's empty list.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionsFrame {
    #[serde(default)]
    upload_total: u64,
    #[serde(default)]
    download_total: u64,
    connections: ConnectionsList,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum ConnectionsList {
    List(Vec<models::Connection>),
    /// `null`: mihomo marshals an empty Go slice that way.
    Empty(()),
}

/// Compares consecutive frames: a connection's rates are its byte growth over
/// the seconds between the two frames (zero on its first frame).
#[derive(Default)]
struct ConnectionsTracker {
    at: Option<Instant>,
    totals: HashMap<String, (u64, u64)>,
}

impl ConnectionsTracker {
    fn track(&mut self, frame: ConnectionsFrame, now: Instant) -> ConnectionsSnapshot {
        let dt = self
            .at
            .map(|at| now.saturating_duration_since(at).as_secs_f64())
            .unwrap_or(0.0);
        let mut totals = HashMap::new();
        let connections = match frame.connections {
            ConnectionsList::List(list) => list,
            ConnectionsList::Empty(()) => Vec::new(),
        };
        let active = connections
            .iter()
            .map(|connection| {
                let speed = if dt > 0.0 {
                    self.totals
                        .get(&connection.id)
                        .map(|&(upload, download)| {
                            (
                                (connection.upload.saturating_sub(upload) as f64 / dt).round()
                                    as u64,
                                (connection.download.saturating_sub(download) as f64 / dt).round()
                                    as u64,
                            )
                        })
                        .unwrap_or((0, 0))
                } else {
                    (0, 0)
                };
                totals.insert(
                    connection.id.clone(),
                    (connection.upload, connection.download),
                );
                ConnectionRow {
                    id: connection.id.clone(),
                    host: host_of(connection),
                    process: if connection.metadata.process.is_empty() {
                        connection.metadata.process_path.clone()
                    } else {
                        connection.metadata.process.clone()
                    },
                    network: connection.metadata.network.as_str().to_owned(),
                    kind: connection.metadata.connection_type.as_str().to_owned(),
                    source: format!(
                        "{}:{}",
                        connection.metadata.source_ip, connection.metadata.source_port
                    ),
                    destination: destination_of(connection),
                    chains: connection
                        .chains
                        .iter()
                        .rev()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(" / "),
                    rule: if connection.rule_payload.is_empty() {
                        connection.rule.clone()
                    } else {
                        format!("{}({})", connection.rule, connection.rule_payload)
                    },
                    start: connection.start.clone(),
                    upload: connection.upload,
                    download: connection.download,
                    upload_speed: speed.0,
                    download_speed: speed.1,
                }
            })
            .collect();
        self.at = Some(now);
        self.totals = totals;
        ConnectionsSnapshot {
            upload_total: frame.upload_total,
            download_total: frame.download_total,
            active,
        }
    }

    fn reset(&mut self) {
        self.at = None;
        self.totals.clear();
    }
}

fn host_of(connection: &models::Connection) -> String {
    let metadata = &connection.metadata;
    let host = if !metadata.host.is_empty() {
        metadata.host.as_str()
    } else if !metadata.destination_ip.is_empty() {
        metadata.destination_ip.as_str()
    } else {
        metadata.remote_destination.as_str()
    };
    format!("{host}:{}", metadata.destination_port)
}

fn destination_of(connection: &models::Connection) -> String {
    let metadata = &connection.metadata;
    let host = if metadata.destination_ip.is_empty() {
        metadata.remote_destination.as_str()
    } else {
        metadata.destination_ip.as_str()
    };
    format!("{host}:{}", metadata.destination_port)
}

fn parse_frame(text: &str) -> Option<ConnectionsFrame> {
    serde_json::from_str(text).ok()
}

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

/// Every live connection as the core pushes it, with per-row speeds from the
/// difference between consecutive frames. The connections page reads the
/// accessor this resolves to.
pub async fn connections() -> Signal<ConnectionsSnapshot> {
    connections_signals().0
}

/// How many connections the core holds, from the same frames `connections`
/// reads: one socket, one parse per frame.
pub async fn connections_count() -> Signal<u32> {
    connections_signals().1
}

fn connections_signals() -> (Signal<ConnectionsSnapshot>, Signal<u32>) {
    let snapshot = global::<ConnectionsSnapshot>();
    let count = global::<u32>();
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        spawn(connections_pump(snapshot, count));
    });
    (snapshot, count)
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
                let value = serde_json::from_str::<models::Traffic>(&text)
                    .ok()
                    .map(Traffic::from);
                if value.is_some() {
                    crate::perf::mark("stream-traffic");
                }
                value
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
                let value = serde_json::from_str::<models::Memory>(&text)
                    .ok()
                    .map(Memory::from);
                if value.is_some() {
                    crate::perf::mark("stream-memory");
                }
                value
            };
            if opened.is_ok() && !drain(signal, received, parsed).await {
                return;
            }
        }
        tokio::time::sleep(RETRY).await;
    }
}

async fn connections_pump(snapshot: Signal<ConnectionsSnapshot>, count: Signal<u32>) {
    let mut tracker = ConnectionsTracker::default();
    loop {
        if let Ok(client) = mihomo::app() {
            let (frames, mut received) = mpsc::unbounded_channel::<String>();
            let opened = client
                .ws_connections(move |text: &str| {
                    let _ = frames.send(text.to_owned());
                })
                .await;
            if opened.is_ok() {
                tracker.reset();
                while let Some(text) = received.recv().await {
                    // A full frame is the core's whole connection list: parse it
                    // off the engine thread so a large list does not hold the UI.
                    let parsed = nsh_core::element::blocking(move || parse_frame(&text)).await;
                    let Ok(Some(frame)) = parsed else {
                        continue;
                    };
                    let next = tracker.track(frame, Instant::now());
                    let active = next.active.len() as u32;
                    crate::perf::mark("stream-connections");
                    if !snapshot.try_set(next) || !count.try_set(active) {
                        return;
                    }
                }
                // The stream ended because the core went away: its connections
                // are gone, so the page shows none rather than the last frame.
                tracker.reset();
                if !snapshot.try_set(ConnectionsSnapshot::default()) || !count.try_set(0) {
                    return;
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: &str = include_str!("../../tests/fixtures/connections.json");

    fn fixture() -> serde_json::Value {
        serde_json::from_str(FRAME).expect("the fixture is JSON")
    }

    #[test]
    fn a_frame_becomes_rows_with_the_fields_the_page_draws() {
        let parsed = parse_frame(FRAME).expect("the core's own shape");
        let mut tracker = ConnectionsTracker::default();
        let snapshot = tracker.track(parsed, Instant::now());

        assert_eq!(snapshot.upload_total, 79);
        assert_eq!(snapshot.download_total, 0);
        assert_eq!(snapshot.active.len(), 1);
        let row = &snapshot.active[0];
        assert_eq!(row.id, "100d6309-628e-43e2-8828-cda1e15f01af");
        assert_eq!(row.host, "127.0.0.1:18081");
        assert_eq!(row.process, "");
        assert_eq!(row.network, "tcp");
        assert_eq!(row.kind, "HTTPS");
        assert_eq!(row.source, "127.0.0.1:57180");
        assert_eq!(row.destination, "127.0.0.1:18081");
        assert_eq!(row.chains, "DIRECT");
        assert_eq!(row.rule, "Match");
        assert_eq!(row.start, "2026-12-14T17:56:34.135729016+08:00");
        assert_eq!((row.upload, row.download), (79, 0));
        assert_eq!((row.upload_speed, row.download_speed), (0, 0));
    }

    #[test]
    fn a_second_frame_measures_each_connection_s_speed_and_new_ones_start_at_zero() {
        let first = parse_frame(FRAME).expect("a frame");
        let mut second = fixture();
        let connections = second["connections"].as_array_mut().expect("connections");
        let connection = &mut connections[0];
        connection["upload"] = 2079.into();
        connection["download"] = 3000.into();
        connection["chains"] = serde_json::json!(["node-a", "Select"]);
        connection["rule"] = "Rule".into();
        connection["rulePayload"] = "DOMAIN-SUFFIX,example.com".into();
        connection["metadata"]["host"] = "example.com".into();
        connection["metadata"]["process"] = "curl".into();
        let mut fresh = connection.clone();
        fresh["id"] = "fresh".into();
        fresh["upload"] = 500.into();
        fresh["download"] = 500.into();
        connections.push(fresh);
        second["uploadTotal"] = 9999.into();
        let second = parse_frame(&second.to_string()).expect("a second frame");

        let start = Instant::now();
        let mut tracker = ConnectionsTracker::default();
        tracker.track(first, start);
        let snapshot = tracker.track(second, start + Duration::from_secs(2));

        assert_eq!(snapshot.upload_total, 9999);
        assert_eq!(snapshot.active.len(), 2);
        let row = &snapshot.active[0];
        assert_eq!(row.host, "example.com:18081");
        assert_eq!(row.process, "curl");
        assert_eq!(row.chains, "Select / node-a");
        assert_eq!(row.rule, "Rule(DOMAIN-SUFFIX,example.com)");
        assert_eq!((row.upload_speed, row.download_speed), (1000, 1500));
        let fresh = &snapshot.active[1];
        assert_eq!(fresh.id, "fresh");
        assert_eq!((fresh.upload_speed, fresh.download_speed), (0, 0));
        assert_eq!(snapshot.active.len() as u32, 2);
    }

    #[test]
    fn a_shape_that_is_not_a_connection_frame_is_ignored() {
        assert!(parse_frame("not json").is_none());
        assert!(parse_frame(r#"{"message":"Unauthorized"}"#).is_none());
        assert!(parse_frame("{}").is_none());
        let empty = parse_frame(r#"{"connections":null}"#).expect("a null list is empty");
        let mut tracker = ConnectionsTracker::default();
        let snapshot = tracker.track(empty, Instant::now());
        assert!(snapshot.active.is_empty());
        assert_eq!((snapshot.upload_total, snapshot.download_total), (0, 0));
    }
}
