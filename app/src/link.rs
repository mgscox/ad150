//! Messaging-host side of the control link. Carries the extension's questions to
//! the app and the answers back, and reports the app as `up` or `down`. It lives outside Chrome
//! because an extension's service worker cannot be relied on to keep a timer.

use serde_json::{Value, json};
use std::{io, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    sync::mpsc::{Receiver, Sender},
    time::{Instant, sleep, sleep_until},
};

pub const PROTOCOL: u64 = 4;
pub const PING_EVERY: Duration = Duration::from_millis(500);
pub const REPLY_WITHIN: Duration = Duration::from_millis(1500);
pub const RETRY_EVERY: Duration = Duration::from_millis(500);

/// Runs one connection to the app. Returns why it ended and whether it came up.
async fn session<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    questions: &mut Receiver<Value>,
    out: &Sender<Value>,
) -> (&'static str, bool) {
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    let mut greeted = false;
    // A frozen app still accepts connections, because the kernel does that for
    // it. Only a reply proves it is alive, so its first word is awaited too.
    let mut waiting = true;
    let mut due = Instant::now() + REPLY_WITHIN;
    loop {
        let send = tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { return ("stopped", greeted) };
                let Ok(mut message) = serde_json::from_str::<Value>(&line) else { return ("incompatible", greeted) };
                if waiting {
                    waiting = false;
                    due = Instant::now() + PING_EVERY;
                }
                if !greeted {
                    if message["protocol"] != PROTOCOL {
                        return ("incompatible", greeted);
                    }
                    message["type"] = json!("up");
                    greeted = true;
                } else if message["type"] != "answer" {
                    continue;
                }
                let _ = out.send(message).await;
                continue;
            }
            Some(question) = questions.recv(), if greeted => question,
            _ = sleep_until(due) => {
                if waiting {
                    return ("hung", greeted);
                }
                waiting = true;
                due = Instant::now() + REPLY_WITHIN;
                json!({"type": "ping"})
            }
        };
        if write.write_all(format!("{send}\n").as_bytes()).await.is_err() {
            return ("stopped", greeted);
        }
    }
}

/// Keeps a session going for ever, reporting each change once.
///
/// Calls `kill` on an app that stops answering. Going direct only helps pages
/// opened from then on; those already waiting on the app need it gone.
pub async fn supervise<S, F>(
    mut connect: impl FnMut() -> F,
    kill: impl Fn(&S),
    mut questions: Receiver<Value>,
    out: Sender<Value>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
    F: Future<Output = io::Result<S>>,
{
    let mut reported = "";
    while !out.is_closed() {
        let reason = match connect().await {
            Ok(mut stream) => {
                let (reason, came_up) = session(&mut stream, &mut questions, &out).await;
                // Still connected, so the process at the other end is still the app.
                if reason == "hung" {
                    kill(&stream);
                }
                if came_up {
                    reported = "";
                }
                reason
            }
            Err(_) => "stopped",
        };
        if reported != reason {
            reported = reason;
            let _ = out.send(json!({"type": "down", "reason": reason})).await;
        }
        sleep(RETRY_EVERY).await;
        // Whoever asked these has been told the app is down.
        while questions.try_recv().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    //! The clock is paused: it jumps forward only when every task is waiting.

    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    };
    use tokio::{
        io::{DuplexStream, duplex},
        sync::mpsc,
    };

    fn start() -> (mpsc::Sender<DuplexStream>, Receiver<Value>, Arc<AtomicUsize>, mpsc::Sender<Value>) {
        let (give, take) = mpsc::channel::<DuplexStream>(8);
        let take = Arc::new(tokio::sync::Mutex::new(take));
        let (out, messages) = mpsc::channel(8);
        let (ask, questions) = mpsc::channel(8);
        let kills = Arc::new(AtomicUsize::new(0));
        let count = kills.clone();
        tokio::spawn(supervise(
            move || {
                let take = take.clone();
                async move { take.lock().await.recv().await.ok_or(io::ErrorKind::NotFound.into()) }
            },
            move |_| {
                count.fetch_add(1, Relaxed);
            },
            questions,
            out,
        ));
        (give, messages, kills, ask)
    }

    async fn app(connections: &mpsc::Sender<DuplexStream>, protocol: u64) -> DuplexStream {
        let (mut ours, theirs) = duplex(1024);
        connections.send(theirs).await.unwrap();
        ours.write_all(format!("{{\"type\":\"hello\",\"protocol\":{protocol}}}\n").as_bytes()).await.unwrap();
        ours
    }

    #[tokio::test(start_paused = true)]
    async fn reports_up_then_stopped_then_up_again() {
        let (connections, mut messages, kills, _ask) = start();
        let running = app(&connections, PROTOCOL).await;
        assert_eq!(messages.recv().await.unwrap()["type"], "up");
        drop(running);
        assert_eq!(messages.recv().await.unwrap()["reason"], "stopped");
        let _again = app(&connections, PROTOCOL).await;
        assert_eq!(messages.recv().await.unwrap()["type"], "up");
        assert_eq!(kills.load(Relaxed), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_that_stops_answering_is_killed_at_the_deadline() {
        let (connections, mut messages, kills, _ask) = start();
        let _frozen = app(&connections, PROTOCOL).await;
        assert_eq!(messages.recv().await.unwrap()["type"], "up");
        let frozen_at = tokio::time::Instant::now();
        assert_eq!(messages.recv().await.unwrap()["reason"], "hung");
        assert_eq!(frozen_at.elapsed(), PING_EVERY + REPLY_WITHIN);
        assert_eq!(kills.load(Relaxed), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_frozen_before_its_first_word_is_killed_too() {
        let (connections, mut messages, kills, _ask) = start();
        let (_silent, theirs) = duplex(1024);
        connections.send(theirs).await.unwrap();
        assert_eq!(messages.recv().await.unwrap()["reason"], "hung");
        assert_eq!(kills.load(Relaxed), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_that_answers_stays_up() {
        let (connections, mut messages, kills, _ask) = start();
        let running = app(&connections, PROTOCOL).await;
        assert_eq!(messages.recv().await.unwrap()["type"], "up");
        let (read, mut write) = tokio::io::split(running);
        let mut pings = BufReader::new(read).lines();
        for _ in 0..100 {
            pings.next_line().await.unwrap().unwrap();
            write.write_all(b"{}\n").await.unwrap();
        }
        // The next message is the stop, so nothing was reported in between.
        drop((pings, write));
        assert_eq!(messages.recv().await.unwrap()["reason"], "stopped");
        assert_eq!(kills.load(Relaxed), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_another_protocol_version() {
        let (connections, mut messages, kills, _ask) = start();
        let _app = app(&connections, PROTOCOL + 1).await;
        assert_eq!(messages.recv().await.unwrap()["reason"], "incompatible");
        assert_eq!(kills.load(Relaxed), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn carries_a_question_there_and_the_answer_back() {
        let (connections, mut messages, _, ask) = start();
        let running = app(&connections, PROTOCOL).await;
        assert_eq!(messages.recv().await.unwrap()["type"], "up");
        let question = json!({"type": "ask", "id": 7, "ask": "page"});
        ask.send(question.clone()).await.unwrap();
        let (read, mut write) = tokio::io::split(running);
        let mut heard = BufReader::new(read).lines();
        loop {
            let line: Value = serde_json::from_str(&heard.next_line().await.unwrap().unwrap()).unwrap();
            if line == question {
                break;
            }
            write.write_all(b"{\"type\":\"pong\"}\n").await.unwrap();
        }
        let answer = json!({"type": "answer", "id": 7, "answer": {}});
        write.write_all(format!("{answer}\n").as_bytes()).await.unwrap();
        assert_eq!(messages.recv().await.unwrap(), answer);
    }
}
