//! Native messaging host. Chrome starts it; it joins the extension to the app.

use ad150::{
    control, link,
    platform::{self, Stream},
};
use serde_json::Value;
use std::io::{Read, Write};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let (ask, questions) = mpsc::channel(64);
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        while let Some(question) = read_message(&mut stdin) {
            if ask.blocking_send(question).is_err() {
                break;
            }
        }
        // Chrome closes stdin when the extension disconnects or Chrome exits.
        std::process::exit(0);
    });

    let dir = control::default_dir();
    let (out, mut messages) = mpsc::channel(8);
    let connect = move || {
        let dir = dir.clone();
        async move { platform::connect(&dir).await }
    };
    tokio::spawn(link::supervise(connect, kill_app, questions, out));

    let mut stdout = std::io::stdout();
    while let Some(message) = messages.recv().await {
        let body = message.to_string();
        stdout.write_all(&(body.len() as u32).to_ne_bytes())?;
        stdout.write_all(body.as_bytes())?;
        stdout.flush()?;
    }
    Ok(())
}

fn read_message(from: &mut impl Read) -> Option<Value> {
    let mut length = [0; 4];
    from.read_exact(&mut length).ok()?;
    let mut body = vec![0; u32::from_ne_bytes(length) as usize];
    from.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn kill_app(app: &Stream) {
    if let Ok(Some(pid)) = platform::peer(app) {
        platform::kill(pid);
    }
}
