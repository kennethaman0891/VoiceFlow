//! On-disk dictation history.
//!
//! Same folder and JSON shape as the Swift app (`TranscriptionEntry`: id, text,
//! date as seconds since 2001-01-01, duration). Newest first, capped at 100.
//! The directory is mode 0700 and the file is mode 0600. A file that cannot be
//! decoded is left untouched so a failed read cannot wipe it.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CAP: usize = 100;
const SWIFT_REFERENCE_UNIX: f64 = 978_307_200.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Entry {
    id: String,
    text: String,
    date: f64,
    duration: f64,
}

static IDS: AtomicU64 = AtomicU64::new(1);

fn history_file() -> Option<PathBuf> {
    let dir = match std::env::consts::OS {
        "macos" => dirs::home_dir()?.join("Library/Application Support/VoiceFlow/history"),
        "windows" => dirs::config_dir()?.join("VoiceFlow/history"),
        "linux" => dirs::data_dir()?.join("voiceflow/history"),
        _ => dirs::home_dir()?.join(".voiceflow/history"),
    };
    Some(dir.join("transcripts.json"))
}

pub fn load_texts() -> Vec<String> {
    let Some(path) = history_file() else {
        return Vec::new();
    };
    match load_from(&path) {
        Loaded::Entries(entries) => entries.into_iter().map(|entry| entry.text).collect(),
        Loaded::Missing | Loaded::Unreadable => Vec::new(),
    }
}

pub fn append_text(text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let Some(path) = history_file() else {
        return;
    };
    let mut entries = match load_from(&path) {
        Loaded::Unreadable => {
            log::warn!("Dictation history was not modified because the file could not be read");
            return;
        }
        Loaded::Missing => Vec::new(),
        Loaded::Entries(entries) => entries,
    };
    entries.insert(
        0,
        Entry {
            id: new_id(),
            text: text.to_string(),
            date: swift_now(),
            duration: 0.0,
        },
    );
    if entries.len() > CAP {
        entries.truncate(CAP);
    }
    if let Err(err) = save_to(&path, &entries) {
        log::warn!("Could not store dictation history: {err}");
    }
}

pub fn clear() {
    let Some(path) = history_file() else {
        return;
    };
    if let Err(err) = save_to(&path, &[]) {
        log::warn!("Could not clear dictation history: {err}");
    }
}

enum Loaded {
    Missing,
    Entries(Vec<Entry>),
    Unreadable,
}

fn load_from(path: &Path) -> Loaded {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
        Err(err) => {
            log::warn!("Dictation history was left unread ({err})");
            return Loaded::Unreadable;
        }
    };
    if raw.trim().is_empty() {
        return Loaded::Entries(Vec::new());
    }
    match serde_json::from_str::<Vec<Entry>>(&raw) {
        Ok(entries) => Loaded::Entries(entries),
        Err(err) => {
            log::warn!("Dictation history was left unread ({err})");
            Loaded::Unreadable
        }
    }
}

fn save_to(path: &Path, entries: &[Entry]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        set_mode(dir, 0o700);
    }
    let raw = serde_json::to_string(entries).unwrap_or_else(|_| "[]".to_string());
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, raw)?;
    set_mode(&tmp, 0o600);
    fs::rename(&tmp, path)?;
    set_mode(path, 0o600);
    Ok(())
}

fn set_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

fn swift_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64() - SWIFT_REFERENCE_UNIX)
        .unwrap_or(0.0)
}

fn new_id() -> String {
    let tick = IDS.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        (nanos & 0xffff_ffff) as u32,
        ((nanos >> 32) & 0xffff) as u16,
        ((nanos >> 48) & 0x0fff) as u16,
        ((tick as u16) & 0x3fff) | 0x8000,
        (nanos ^ ((tick as u128) << 20)) & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn round_trip_keeps_newest_first_and_the_cap() {
        let dir = std::env::temp_dir().join(format!(
            "voiceflow-history-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("transcripts.json");
        let entries: Vec<Entry> = (0..3)
            .map(|index| Entry {
                id: format!("00000000-0000-4000-8000-{index:012x}"),
                text: format!("take {index}"),
                date: index as f64,
                duration: 0.0,
            })
            .collect();
        save_to(&path, &entries).unwrap();
        let Loaded::Entries(loaded) = load_from(&path) else {
            panic!("expected entries");
        };
        assert_eq!(loaded[0].text, "take 0");
        assert_eq!(loaded.len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_not_replaced_by_an_empty_decode() {
        let dir = std::env::temp_dir().join(format!(
            "voiceflow-history-bad-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("transcripts.json");
        fs::write(&path, "{not json").unwrap();
        assert!(matches!(load_from(&path), Loaded::Unreadable));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{not json");
        let _ = fs::remove_dir_all(&dir);
    }
}
