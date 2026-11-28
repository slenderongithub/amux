//! The core's event stream with the TUI's reconnect behaviour (tui/cmd/niti/main.go): resume from
//! the last seq seen, back off 1s → 15s, and say when the link drops or comes back (the core never
//! sends those: a dead core otherwise looks exactly like an idle one). Runs on its own thread and
//! hands events to the UI through a channel; the UI drains everything waiting at once, so a burst
//! of streamed deltas costs one render, not hundreds.

use futures::channel::mpsc::UnboundedSender;
use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use super::types::{EventBody, ServerEvent};

pub struct Stream {
    closed: Arc<AtomicBool>,
    last: Arc<AtomicI64>,
}

impl Stream {
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }
    pub fn last_seq(&self) -> i64 {
        self.last.load(Ordering::SeqCst)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.close();
    }
}

/// `url(from)` builds the `/events` URL resuming after `from`.
pub fn open(url: impl Fn(i64) -> String + Send + 'static, from: i64, tx: UnboundedSender<ServerEvent>) -> Stream {
    let closed = Arc::new(AtomicBool::new(false));
    let last = Arc::new(AtomicI64::new(from));
    let (c, l) = (closed.clone(), last.clone());
    std::thread::Builder::new()
        .name("niti-events".into())
        .spawn(move || run(url, c, l, tx))
        .ok();
    Stream { closed, last }
}

fn run(url: impl Fn(i64) -> String, closed: Arc<AtomicBool>, last: Arc<AtomicI64>, tx: UnboundedSender<ServerEvent>) {
    // No body timeout: the stream is meant to stay open, and ureq's recv_body timeout bounds the
    // whole body, not one read, so it would cut a healthy stream every so often. A core that dies
    // is caught by the workspace's liveness check instead.
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut backoff = Duration::from_secs(1);
    let mut lost = false;
    while !closed.load(Ordering::SeqCst) {
        let from = last.load(Ordering::SeqCst);
        let ok = match agent.get(&url(from)).header("accept", "text/event-stream").call() {
            Ok(res) if res.status().as_u16() < 400 => {
                backoff = Duration::from_secs(1);
                if lost {
                    lost = false;
                    let _ = tx.unbounded_send(ServerEvent::connection("restored", from));
                }
                read_stream(res.into_body().into_reader(), &closed, &last, &tx)
            }
            _ => false,
        };
        if tx.is_closed() || closed.load(Ordering::SeqCst) {
            return;
        }
        if !ok && !lost {
            lost = true;
            let _ = tx.unbounded_send(ServerEvent::connection("lost", last.load(Ordering::SeqCst)));
        }
        std::thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_secs(15));
    }
}

/// Reads SSE frames until the stream ends. `false` means the link failed.
fn read_stream(reader: impl std::io::Read, closed: &AtomicBool, last: &AtomicI64, tx: &UnboundedSender<ServerEvent>) -> bool {
    let mut data = String::new();
    for line in BufReader::new(reader).lines() {
        if closed.load(Ordering::SeqCst) {
            return true;
        }
        let Ok(line) = line else { return false };
        if line.is_empty() {
            if !data.is_empty() {
                if let Some(e) = ServerEvent::parse(&data) {
                    // A replay overlapping what we already applied (reconnect races) is dropped by seq.
                    let keep = match (&e.body, e.seq) {
                        (EventBody::Resync { .. }, _) | (_, None) => true,
                        (_, Some(seq)) => {
                            if seq <= last.load(Ordering::SeqCst) {
                                false
                            } else {
                                last.store(seq, Ordering::SeqCst);
                                true
                            }
                        }
                    };
                    if keep && tx.unbounded_send(e).is_err() {
                        return true;
                    }
                }
                data.clear();
            }
            continue;
        }
        if let Some(d) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(d.strip_prefix(' ').unwrap_or(d));
        }
        // ": ping" comments, "event:" and "id:" lines carry nothing the client needs.
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[test]
    fn parses_frames_and_drops_replays() {
        let body = "data: {\"kind\":\"theme\",\"seq\":3,\"time\":1,\"theme\":\"x\"}\n\n: ping\n\ndata: {\"kind\":\"theme\",\"seq\":2,\"time\":1,\"theme\":\"y\"}\n\ndata: {\"kind\":\"theme\",\"seq\":4,\"time\":1,\"theme\":\"z\"}\n\n";
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let closed = AtomicBool::new(false);
        let last = AtomicI64::new(0);
        read_stream(body.as_bytes(), &closed, &last, &tx);
        drop(tx);
        let got: Vec<i64> = futures::executor::block_on(async {
            let mut v = vec![];
            while let Some(e) = rx.next().await {
                v.push(e.seq.unwrap_or(-1));
            }
            v
        });
        assert_eq!(got, vec![3, 4]);
        assert_eq!(last.load(Ordering::SeqCst), 4);
    }
}
