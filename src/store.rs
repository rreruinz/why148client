//! Remembers the login between launches (the website session, which expires after 7 days).

use std::{fs, path::PathBuf};

fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Why148Client").join("session")
}

pub fn load() -> Option<String> {
    let s = fs::read_to_string(path()).ok()?;
    (!s.trim().is_empty()).then(|| s.trim().to_string())
}

pub fn save(session: &str) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(p, session);
}

pub fn delete() {
    let _ = fs::remove_file(path());
}
