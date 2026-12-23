//! Asks the running Discord desktop app who is signed in (local RPC pipe, no tokens).
use serde_json::{json, Value};
use std::io::{Read, Write};

pub struct User {
    pub id: String,
    pub name: String,
    pub avatar: Option<image::RgbaImage>,
}

pub fn detect(app_id: &str) -> Result<User, String> {
    if app_id.is_empty() {
        return Err("Add your Discord application ID in main.rs".into());
    }
    let mut pipe = (0..10)
        .find_map(|i| {
            std::fs::OpenOptions::new().read(true).write(true)
                .open(format!(r"\\.\pipe\discord-ipc-{i}")).ok()
        })
        .ok_or("Open the Discord desktop app, then retry")?;
    let body = json!({ "v": 1, "client_id": app_id }).to_string();
    let mut frame = 0u32.to_le_bytes().to_vec();
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body.as_bytes());
    pipe.write_all(&frame).map_err(|e| e.to_string())?;
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head).map_err(|e| e.to_string())?;
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 65536 {
        return Err("Unexpected reply from Discord".into());
    }
    let mut buf = vec![0; len];
    pipe.read_exact(&mut buf).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
    let u = &v["data"]["user"];
    let id = u["id"].as_str().ok_or("Discord refused the application ID")?.to_string();
    let name = u["username"].as_str().unwrap_or("unknown").to_string();
    let avatar = u["avatar"].as_str().and_then(|hash| {
        let url = format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=128");
        let mut bytes = Vec::new();
        ureq::get(&url).call().ok()?.into_reader().take(2_000_000).read_to_end(&mut bytes).ok()?;
        Some(image::load_from_memory(&bytes).ok()?.to_rgba8())
    });
    Ok(User { id, name, avatar })
}
