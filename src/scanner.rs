use rand::{seq::SliceRandom, Rng};
use std::{collections::HashSet, sync::mpsc::Sender, thread, time::Duration};

#[derive(Clone)]
pub struct Options {
    pub min: usize,
    pub max: usize,
    pub letters: bool,
    pub numbers: bool,
    pub underscore: bool,
    pub delay_ms: u64,
}

pub enum Event {
    Result(String, i64),
    Status(String),
}

fn generate(o: &Options) -> String {
    let mut pool = Vec::new();
    if o.letters { pool.extend(b'a'..=b'z'); }
    if o.numbers { pool.extend(b'0'..=b'9'); }
    let mut rng = rand::thread_rng();
    let len = rng.gen_range(o.min..=o.max);
    let mut name: Vec<u8> = (0..len).map(|_| *pool.choose(&mut rng).unwrap()).collect();
    // Roblox rejects an underscore at the start or end
    if o.underscore && len > 2 && rng.gen_bool(0.5) {
        name[rng.gen_range(1..len - 1)] = b'_';
    }
    String::from_utf8(name).unwrap()
}

/// Ok(code) from Roblox, or Err(seconds to wait, message)
fn check(name: &str) -> Result<i64, (u64, String)> {
    let res = ureq::get("https://auth.roblox.com/v1/usernames/validate")
        .query("Username", name)
        .query("Birthday", "2000-01-01")
        .timeout(Duration::from_secs(10))
        .call();
    match res {
        Ok(r) => {
            let text = r.into_string().map_err(|e| (3, e.to_string()))?;
            let json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| (3, e.to_string()))?;
            json["code"].as_i64().ok_or((3, "Unexpected reply".into()))
        }
        Err(ureq::Error::Status(429, _)) => Err((15, "Rate limited, waiting 15s".into())),
        Err(e) => Err((5, format!("Network problem: {e}"))),
    }
}

pub fn run(o: Options, tx: Sender<Event>, wake: impl Fn()) {
    let mut seen = HashSet::new();
    let mut misses = 0;
    while misses < 5000 {
        let name = generate(&o);
        if !seen.insert(name.clone()) {
            misses += 1;
            continue;
        }
        misses = 0;
        loop {
            // send fails once the app drops the receiver (Stop pressed)
            match check(&name) {
                Ok(code) => {
                    if tx.send(Event::Result(name, code)).is_err() { return; }
                    wake();
                    break;
                }
                Err((wait, msg)) => {
                    if tx.send(Event::Status(msg)).is_err() { return; }
                    wake();
                    thread::sleep(Duration::from_secs(wait));
                }
            }
        }
        thread::sleep(Duration::from_millis(o.delay_ms));
    }
}
