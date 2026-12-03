use crate::speech::{default_replacements, Replacement};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AppStatus {
    Idle,
    Recording,
    HandsFree,
    Transcribing,
    Cleaning,
    Success,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_auto_paste")]
    pub auto_paste: bool,
    #[serde(default = "default_show_mic_widget")]
    pub show_mic_widget: bool,
    #[serde(default)]
    pub output_device: Option<String>,
    #[serde(default = "default_whisper_model")]
    pub whisper_model: String,
    #[serde(default = "default_cleanup_model")]
    pub cleanup_model: String,
    /// Sentence capitals, spoken punctuation, and a terminal period.
    #[serde(default = "default_punctuation")]
    pub punctuation: bool,
    /// Spoken phrase → exact spelling. Longest phrase wins.
    #[serde(default = "default_replacements")]
    pub replacements: Vec<Replacement>,
    #[serde(default = "default_silence_timeout_ms")]
    pub silence_timeout_ms: u64,
    #[serde(default = "default_double_click_enabled")]
    pub double_click_enabled: bool,
    #[serde(default = "default_transcribe_shortcut")]
    pub transcribe_shortcut: String,
    #[serde(default = "default_push_to_talk")]
    pub push_to_talk: bool,
    #[serde(default)]
    pub microphone: Option<String>,
    #[serde(default)]
    pub mute_while_recording: bool,
    #[serde(default)]
    pub audio_feedback: bool,
    #[serde(default = "default_feedback_volume")]
    pub feedback_volume: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: default_language(),
            auto_paste: default_auto_paste(),
            show_mic_widget: default_show_mic_widget(),
            output_device: None,
            whisper_model: default_whisper_model(),
            cleanup_model: default_cleanup_model(),
            punctuation: default_punctuation(),
            replacements: default_replacements(),
            silence_timeout_ms: default_silence_timeout_ms(),
            double_click_enabled: default_double_click_enabled(),
            transcribe_shortcut: default_transcribe_shortcut(),
            push_to_talk: default_push_to_talk(),
            microphone: None,
            mute_while_recording: false,
            audio_feedback: false,
            feedback_volume: default_feedback_volume(),
        }
    }
}

fn default_transcribe_shortcut() -> String {
    "Left Option + Space".to_string()
}
fn default_push_to_talk() -> bool {
    true
}
fn default_feedback_volume() -> u32 {
    100
}

fn default_language() -> String {
    "en".to_string()
}
fn default_auto_paste() -> bool {
    true
}
fn default_show_mic_widget() -> bool {
    true
}
fn default_whisper_model() -> String {
    "base".to_string()
}
fn default_cleanup_model() -> String {
    "off".to_string()
}
fn default_punctuation() -> bool {
    true
}
fn default_silence_timeout_ms() -> u64 {
    2000
}
fn default_double_click_enabled() -> bool {
    true
}

pub fn has_saved_settings() -> bool {
    settings_file().map(|path| path.is_file()).unwrap_or(false)
}

fn settings_file() -> Option<std::path::PathBuf> {
    let dir = match std::env::consts::OS {
        "macos" => dirs::home_dir()?.join("Library/Application Support/VoiceFlow"),
        "windows" => dirs::config_dir()?.join("VoiceFlow"),
        "linux" => dirs::data_dir()?.join("voiceflow"),
        _ => dirs::home_dir()?.join(".voiceflow"),
    };
    Some(dir.join("settings.json"))
}

impl AppSettings {
    pub fn load() -> Self {
        let Some(path) = settings_file() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = settings_file()
            .ok_or_else(|| "Could not determine settings file path".to_string())?;
        self.save_to_path(&path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create settings directory: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                    .map_err(|e| format!("Failed to set settings directory permissions: {e}"))?;
            }
        }
        let raw = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        std::fs::write(path, raw)
            .map_err(|e| format!("Failed to write settings file: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("Failed to set settings file permissions: {e}"))?;
        }
        Ok(())
    }
}

pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub status: Mutex<AppStatus>,
}

static APP_STATE: Lazy<Mutex<AppState>> = Lazy::new(|| {
    Mutex::new(AppState {
        settings: Mutex::new(AppSettings::default()),
        status: Mutex::new(AppStatus::Idle),
    })
});

pub fn with_state<F, R>(f: F) -> R
where
    F: FnOnce(&AppState) -> R,
{
    let state = APP_STATE.lock().unwrap_or_else(|poisoned| {
        log::warn!("APP_STATE mutex was poisoned; recovering inner state");
        poisoned.into_inner()
    });
    f(&state)
}

#[cfg(test)]
mod tests {
    use super::AppSettings;

    #[test]
    #[cfg(unix)]
    fn save_to_path_sets_restrictive_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let base = std::env::temp_dir().join(format!(
            "voiceflow_settings_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = base.join("nested");
        let file = dir.join("settings.json");

        let settings = AppSettings::default();
        settings.save_to_path(&file).expect("save_to_path should succeed");

        let dir_mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        let file_mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);

        let _ = std::fs::remove_dir_all(&base);
    }
}
