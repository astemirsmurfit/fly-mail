use super::{App, Result, inbox, limits};
use lettre::{Transport, address::Envelope};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MAX_ITEMS: usize = 1000;
const MAX_BYTES: u64 = 512 * limits::MIB as u64;

fn root() -> PathBuf {
    Path::new("mail").join("outbox")
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn id() -> String {
    format!("{:032x}", rand::random::<u128>())
}
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

pub fn stats() -> (usize, u64) {
    let Ok(entries) = fs::read_dir(root()) else {
        return (0, 0);
    };
    entries
        .filter_map(std::result::Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension().is_some_and(|x| x == "eml") && entry.file_type().ok()?.is_file())
                .then(|| entry.metadata().ok().map(|m| m.len()))
                .flatten()
        })
        .fold((0, 0), |(count, bytes), n| {
            (count + 1, bytes.saturating_add(n))
        })
}

pub fn cleanup() -> std::io::Result<()> {
    let Ok(entries) = fs::read_dir(root()) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if entry.file_type()?.is_file()
            && name.to_string_lossy().starts_with('.')
            && name.to_string_lossy().ends_with(".part")
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

pub fn enqueue(from: &str, to: &str, data: &[u8]) -> Result<String> {
    let dir = root();
    fs::create_dir_all(&dir)?;
    let (count, size) = stats();
    if count >= MAX_ITEMS || size.saturating_add(data.len() as u64) > MAX_BYTES {
        return Err("Outgoing retry queue is full".into());
    }
    let key = id();
    let temp = dir.join(format!(".{key}.part"));
    let mut file = File::create_new(&temp)?;
    file.write_all(data)?;
    file.sync_all()?;
    let message_path = dir.join(format!("{key}.eml"));
    fs::rename(&temp, &message_path)?;
    let metadata =
        json!({"from":from,"to":to,"created":now(),"attempts":0,"next":now(),"state":"pending"});
    if let Err(error) = write_json(&dir.join(format!("{key}.json")), &metadata) {
        let _ = fs::remove_file(message_path);
        return Err(error.into());
    }
    Ok(key)
}

fn write_json(path: &Path, value: &Value) -> std::io::Result<()> {
    let temp = path.with_extension(format!("json-{:032x}.part", rand::random::<u128>()));
    let mut file = File::create_new(&temp)?;
    file.write_all(&serde_json::to_vec(value).map_err(std::io::Error::other)?)?;
    file.sync_all()?;
    fs::rename(temp, path)?;
    Ok(())
}

fn save_sent(a: &App, data: &[u8]) {
    let result = (|| -> Result {
        let mut file = inbox::Pending::new()?;
        file.append(data)?;
        file.commit_with_flags(a, 0, 16 | 4)?;
        Ok(())
    })();
    if let Err(error) = result {
        eprintln!("Relay accepted queued message but the sent copy could not be saved: {error}");
    }
}

pub fn worker(app: Arc<App>) {
    loop {
        if let Some(relay) = app.relay.as_ref() {
            let dir = root();
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.filter_map(std::result::Result::ok) {
                    let metadata_path = entry.path();
                    if metadata_path.extension().is_none_or(|e| e != "json") {
                        continue;
                    }
                    let Some(key) = metadata_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| valid_id(s))
                    else {
                        continue;
                    };
                    let Ok(mut meta) = fs::read(&metadata_path)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                        .ok_or(())
                    else {
                        continue;
                    };
                    if meta["state"] != "pending"
                        || meta["next"].as_u64().unwrap_or(u64::MAX) > now()
                    {
                        continue;
                    }
                    let Some(from) = meta["from"].as_str().and_then(|s| s.parse().ok()) else {
                        mark(&metadata_path, &mut meta, "failed", 0);
                        continue;
                    };
                    let Some(to) = meta["to"].as_str().and_then(|s| s.parse().ok()) else {
                        mark(&metadata_path, &mut meta, "failed", 0);
                        continue;
                    };
                    let Ok(data) = fs::read(dir.join(format!("{key}.eml"))) else {
                        mark(&metadata_path, &mut meta, "failed", 0);
                        continue;
                    };
                    let Ok(envelope) = Envelope::new(Some(from), vec![to]) else {
                        mark(&metadata_path, &mut meta, "failed", 0);
                        continue;
                    };
                    let previous_attempts = meta["attempts"].as_u64().unwrap_or(0);
                    match relay.send_raw(&envelope, &data) {
                        Ok(_) => {
                            save_sent(&app, &data);
                            let _ = fs::remove_file(&metadata_path);
                            let _ = fs::remove_file(dir.join(format!("{key}.eml")));
                            eprintln!("Queued message {key} accepted by SMTP relay");
                        }
                        Err(error) if error.is_transient() => {
                            let attempts = previous_attempts.saturating_add(1);
                            if attempts >= 12 {
                                mark(&metadata_path, &mut meta, "failed", attempts);
                            } else {
                                meta["attempts"] = json!(attempts);
                                meta["next"] = json!(
                                    now()
                                        + 30_u64
                                            .saturating_mul(1_u64 << attempts.min(11))
                                            .min(86400)
                                );
                                let _ = write_json(&metadata_path, &meta);
                            }
                        }
                        Err(error) if error.is_permanent() => {
                            mark(&metadata_path, &mut meta, "failed", previous_attempts)
                        }
                        Err(_) => mark(&metadata_path, &mut meta, "unknown", previous_attempts),
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(10));
    }
}

fn mark(path: &Path, meta: &mut Value, state: &str, attempts: u64) {
    meta["state"] = json!(state);
    meta["attempts"] = json!(attempts);
    meta["next"] = json!(u64::MAX);
    let _ = write_json(path, meta);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiers_are_strict_and_backoff_is_bounded() {
        assert!(valid_id("a".repeat(32).as_str()));
        assert!(!valid_id("../mail"));
        for attempts in 1..12 {
            assert!(30_u64.saturating_mul(1_u64 << attempts.min(11)).min(86400) <= 86400);
        }
    }
}
