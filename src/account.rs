//! The local Why148 account. Only public profile data is saved, never a token.

use crate::auth::User;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub user: User,
    /// true only when Discord's web login proved who this is.
    pub verified: bool,
}

fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Why148Client").join("account.json")
}

pub fn load() -> Option<Account> {
    serde_json::from_slice(&fs::read(path()).ok()?).ok()
}

pub fn save(account: &Account) -> io::Result<()> {
    let p = path();
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(p, serde_json::to_vec_pretty(account)?)
}

pub fn delete() {
    let _ = fs::remove_file(path());
}
