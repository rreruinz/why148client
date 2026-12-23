//! Asks the running Discord app who is logged in, over its local IPC pipe.
//! Used only to greet the user. It is NOT proof of identity: the website does that.

use serde::Deserialize;
use std::{
    io::{Read, Write},
    sync::mpsc,
    thread,
    time::Duration,
};

/// Public Application ID (not a secret).
const APP_ID: &str = "1583983525684842640";

#[derive(Clone, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub global_name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
}

pub fn current_user() -> Option<User> {
    let (tx, rx) = mpsc::channel();
    // Pipe reads can block forever, so they get their own thread.
    thread::spawn(move || {
        let _ = tx.send((0..10).find_map(|n| handshake(open_pipe(n)?)));
    });
    rx.recv_timeout(Duration::from_secs(3)).ok().flatten()
}

#[cfg(windows)]
fn open_pipe(n: u8) -> Option<std::fs::File> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\discord-ipc-{n}"))
        .ok()
}

#[cfg(unix)]
fn open_pipe(n: u8) -> Option<std::os::unix::net::UnixStream> {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    std::os::unix::net::UnixStream::connect(format!("{dir}/discord-ipc-{n}")).ok()
}

/// Frame format: u32 opcode, u32 length (little endian), then JSON.
fn handshake(mut pipe: impl Read + Write) -> Option<User> {
    let body = serde_json::json!({ "v": 1, "client_id": APP_ID }).to_string();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&0u32.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body.as_bytes());
    pipe.write_all(&frame).ok()?;

    let mut head = [0u8; 8];
    pipe.read_exact(&mut head).ok()?;
    let opcode = u32::from_le_bytes(head[..4].try_into().ok()?);
    let len = u32::from_le_bytes(head[4..].try_into().ok()?) as usize;
    if opcode != 1 || len > 64 * 1024 {
        return None;
    }
    let mut data = vec![0; len];
    pipe.read_exact(&mut data).ok()?;
    let reply: serde_json::Value = serde_json::from_slice(&data).ok()?;
    if reply["evt"] != "READY" {
        return None;
    }
    serde_json::from_value(reply["data"]["user"].clone()).ok()
}
