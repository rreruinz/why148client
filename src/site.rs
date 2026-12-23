//! Talks to the Why148 website. The app behaves like one more browser:
//! it gets a one-time code, the user approves it (web page or /connect in Discord),
//! and the website hands back its normal 7 day session cookie.
//! No bot token, client secret or database key is ever in this program.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub const URL: &str = match option_env!("WHY148_SITE") {
    Some(url) => url,
    None => "https://zeehoodanticheatisasslmao-phi.vercel.app",
};

#[derive(Debug, PartialEq)]
pub enum Access {
    Ok,
    Denied,
    Maintenance,
    Offline,
}

/// What we show about the signed in Discord account.
#[derive(Clone, serde::Deserialize)]
pub struct Profile {
    pub id: String,
    pub username: String,
    pub display: String,
    pub avatar: Option<String>,
}

pub struct Pending {
    pub code: String,
    cookie: String,
}

fn http() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .user_agent("Why148Client/0.2")
        .build()
}

fn cookie(res: &ureq::Response, name: &str) -> Option<String> {
    res.all("set-cookie").iter().find_map(|h| {
        let value = h.split(';').next()?.strip_prefix(name)?.strip_prefix('=')?;
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// Step 1: ask the website for a code.
pub fn start() -> Result<Pending, String> {
    let res = http()
        .get(&format!("{URL}/api/auth?action=start"))
        .call()
        .map_err(|_| "Could not reach the Why148 website.".to_string())?;
    let cookie = cookie(&res, "fb_pending").ok_or("The website sent an unexpected answer.")?;
    let body: serde_json::Value = res.into_json().map_err(|e| e.to_string())?;
    let code = body["code"].as_str().ok_or("The website sent no code.")?;
    Ok(Pending { code: code.to_string(), cookie })
}

/// The browser page where the user approves this code with one click.
pub fn approve_url(code: &str) -> String {
    format!("{URL}/api/app?code={code}")
}

/// Step 2: wait for the approval. Returns the session token.
pub fn wait(pending: &Pending, cancel: &AtomicBool) -> Result<String, String> {
    let agent = http();
    let end = Instant::now() + Duration::from_secs(9 * 60);
    while Instant::now() < end {
        for _ in 0..30 {
            if cancel.load(Ordering::Relaxed) {
                return Err("Login cancelled.".into());
            }
            thread::sleep(Duration::from_millis(100));
        }
        let res = agent
            .get(&format!("{URL}/api/auth?action=poll"))
            .set("Cookie", &format!("fb_pending={}", pending.cookie))
            .call();
        let res = match res {
            Ok(r) => r,
            Err(ureq::Error::Status(401, _)) => break,
            Err(_) => continue, // short network hiccup: keep waiting
        };
        let session = cookie(&res, "fb_session");
        let body: serde_json::Value = res.into_json().map_err(|e| e.to_string())?;
        match body["status"].as_str() {
            Some("ok") => return session.ok_or_else(|| "The website sent no session.".into()),
            Some("denied") => return Err("That Discord account is not whitelisted.".into()),
            _ => {}
        }
    }
    Err("The code expired. Press Login again.".into())
}

/// Is this session still whitelisted?
pub fn check(session: &str) -> Access {
    let res = http()
        .get(&format!("{URL}/api/logs?api=pulse"))
        .set("Cookie", &format!("fb_session={session}"))
        .call();
    match res {
        Ok(_) => Access::Ok,
        Err(ureq::Error::Status(401 | 403, _)) => Access::Denied,
        Err(ureq::Error::Status(503, r)) => {
            let body: serde_json::Value = r.into_json().unwrap_or_default();
            if body["maintenance"] == true {
                Access::Maintenance
            } else {
                Access::Offline
            }
        }
        Err(_) => Access::Offline,
    }
}

/// Name and picture of the signed in account (the website asks Discord with its bot).
pub fn profile(session: &str) -> Option<Profile> {
    http()
        .get(&format!("{URL}/api/app?me=1"))
        .set("Cookie", &format!("fb_session={session}"))
        .call()
        .ok()?
        .into_json()
        .ok()
}

fn payload(session: &str) -> Option<serde_json::Value> {
    let bytes = URL_SAFE_NO_PAD.decode(session.split('.').next()?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The Discord ID inside the session. The website verifies the signature; we only display it.
pub fn user_id(session: &str) -> Option<String> {
    payload(session)?["u"].as_str().map(str::to_string)
}

/// Whole days until the login has to be renewed.
pub fn days_left(session: &str) -> Option<u64> {
    let end = payload(session)?["e"].as_u64()?;
    let now = std::time::UNIX_EPOCH.elapsed().ok()?.as_secs();
    Some(end.saturating_sub(now).div_ceil(86_400))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_id_from_session() {
        let token = format!("{}.sig", URL_SAFE_NO_PAD.encode(r#"{"u":"42"}"#));
        assert_eq!(user_id(&token).as_deref(), Some("42"));
        assert_eq!(user_id("junk"), None);
    }

    /// Full login against a local mock: WHY148_SITE=http://127.0.0.1:8148 cargo test -- --ignored
    #[test]
    #[ignore]
    fn login_against_mock() {
        let pending = start().unwrap();
        ureq::post(&format!("{URL}/api/app"))
            .set("Origin", URL)
            .set("Cookie", &std::env::var("MOCK_SESSION").unwrap())
            .send_form(&[("code", &pending.code)])
            .unwrap();
        let session = wait(&pending, &AtomicBool::new(false)).unwrap();
        assert_eq!(user_id(&session).as_deref(), Some("111111111111111111"));
        assert_eq!(check(&session), Access::Ok);
        assert_eq!(profile(&session).unwrap().display, "Why");
        assert_eq!(days_left(&session), Some(7));
        assert_eq!(check("bad.token"), Access::Denied);
    }
}
