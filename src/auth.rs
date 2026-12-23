//! Two official ways to find out who the user is:
//! 1. Discord's local IPC pipe (the same one Rich Presence uses).
//! 2. OAuth2 + PKCE in the web browser (no client secret needed).

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// Application ID from https://discord.com/developers/applications
/// Set it here, or as the DISCORD_CLIENT_ID repository variable on GitHub.
pub const CLIENT_ID: &str = match option_env!("DISCORD_CLIENT_ID") {
    Some(id) => id,
    None => "",
};

const PORT: u16 = 53148;
const AGENT: &str = "Why148Client (https://github.com, 0.1)";

#[derive(Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub global_name: Option<String>,
}

impl User {
    pub fn display_name(&self) -> &str {
        self.global_name.as_deref().unwrap_or(&self.username)
    }
}

pub fn client_id_ok() -> bool {
    CLIENT_ID.len() >= 17 && CLIENT_ID.bytes().all(|b| b.is_ascii_digit())
}

// ---------- Method 1: the running Discord app ----------

/// Ask the running Discord app who is logged in. Gives up after 3 seconds.
pub fn from_discord_app() -> Option<User> {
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
    let body = serde_json::json!({ "v": 1, "client_id": CLIENT_ID }).to_string();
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

// ---------- Method 2: web login ----------

fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| e.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn from_browser(cancel: &AtomicBool) -> Result<User, String> {
    let listener = TcpListener::bind(("127.0.0.1", PORT))
        .map_err(|_| format!("Port {PORT} is busy. Close other Why148 windows."))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;

    let verifier = random_token()?;
    let state = random_token()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let redirect = format!("http://127.0.0.1:{PORT}/callback");
    let url = format!(
        "https://discord.com/oauth2/authorize?response_type=code&client_id={CLIENT_ID}\
         &scope=identify&state={state}&code_challenge={challenge}&code_challenge_method=S256\
         &redirect_uri=http%3A%2F%2F127.0.0.1%3A{PORT}%2Fcallback"
    );
    open::that(url).map_err(|_| "Could not open your web browser.".to_string())?;

    let code = wait_for_code(&listener, &state, cancel)?;
    fetch_user(&code, &verifier, &redirect)
}

fn wait_for_code(l: &TcpListener, state: &str, cancel: &AtomicBool) -> Result<String, String> {
    let end = Instant::now() + Duration::from_secs(180);
    while Instant::now() < end {
        if cancel.load(Ordering::Relaxed) {
            return Err("Login cancelled.".into());
        }
        match l.accept() {
            Ok((stream, _)) => {
                if let Some(result) = handle_callback(stream, state) {
                    return result;
                }
            }
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
    Err("Login timed out. Try again.".into())
}

/// Returns None for unrelated requests (favicon, wrong state) so we keep waiting.
fn handle_callback(mut s: TcpStream, state: &str) -> Option<Result<String, String>> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut buf = [0u8; 4096];
    let n = s.read(&mut buf).ok()?;
    let request = String::from_utf8_lossy(&buf[..n]);
    let query = request.split_whitespace().nth(1)?.strip_prefix("/callback?")?;
    let get = |key: &str| {
        query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_string())
    };
    if get("state").as_deref() != Some(state) {
        return None;
    }
    let result = get("code").ok_or_else(|| "Discord login was denied.".to_string());
    let msg = if result.is_ok() { "You're logged in" } else { "Login cancelled" };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Why148</title>\
         <body style='background:#141417;color:#fff;font:600 24px Segoe UI,sans-serif;\
         display:grid;place-items:center;height:90vh'><div>{msg}. Go back to Why148 Client.</div>"
    );
    let _ = write!(
        s,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    Some(result)
}

fn fetch_user(code: &str, verifier: &str, redirect: &str) -> Result<User, String> {
    let http = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent(AGENT)
        .build();
    let token: serde_json::Value = http
        .post("https://discord.com/api/oauth2/token")
        .send_form(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect),
            ("code_verifier", verifier),
        ])
        .map_err(|_| "Discord refused the login. Is 'Public Client' turned on?".to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let access = token["access_token"].as_str().ok_or("Discord sent no token.")?;
    http.get("https://discord.com/api/users/@me")
        .set("Authorization", &format!("Bearer {access}"))
        .call()
        .map_err(|_| "Could not read your Discord profile.".to_string())?
        .into_json()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Fake(Cursor<Vec<u8>>);
    impl Read for Fake {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Write for Fake {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn reads_user_from_ready_frame() {
        let body = br#"{"evt":"READY","data":{"user":{"id":"42","username":"a","global_name":null}}}"#;
        let mut frame = 1u32.to_le_bytes().to_vec();
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body);
        assert_eq!(handshake(Fake(Cursor::new(frame))).unwrap().id, "42");
    }

    #[test]
    fn callback_checks_state() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        for (state, expected) in [("bad", None), ("good", Some("abc"))] {
            let mut c = TcpStream::connect(addr).unwrap();
            write!(c, "GET /callback?code=abc&state={state} HTTP/1.1\r\n\r\n").unwrap();
            let got = handle_callback(l.accept().unwrap().0, "good").map(|r| r.unwrap());
            assert_eq!(got.as_deref(), expected);
        }
    }
}
