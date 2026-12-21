use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    pub out_dir: String,
    /// "mp3:192K", "m4a", "mp4:720", "mp4:best" ...
    pub format: String,
    pub convert_bitrate: String,
    /// Built-in YouTube ad blocker.
    #[serde(default = "yes")]
    pub block_ads: bool,
}

fn yes() -> bool {
    true
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("settings.json"))
}

fn default_dir(app: &AppHandle) -> String {
    app.path()
        .download_dir()
        .map(|d| d.join("MineTube"))
        .unwrap_or_else(|_| PathBuf::from("MineTube"))
        .to_string_lossy()
        .into_owned()
}

pub fn load(app: &AppHandle) -> Settings {
    let fallback = Settings {
        out_dir: default_dir(app),
        format: "mp3:192K".into(),
        convert_bitrate: "192k".into(),
        block_ads: true,
    };
    let mut s: Settings = file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(fallback);
    // folder saved under an earlier app name: move to the new default
    if PathBuf::from(&s.out_dir).file_name().is_some_and(|n| n == "TubeGrab" || n == "Mine-a-Tube") {
        s.out_dir = default_dir(app);
    }
    s
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    load(&app)
}

/// Turn the ad blocker on/off for the open YouTube view and remember the choice.
#[tauri::command]
pub fn set_adblock(app: AppHandle, enabled: bool) -> Result<(), String> {
    if let Some(yt) = app.get_webview("yt") {
        let _ = yt.eval(format!("window.__matAdblock = {enabled}"));
    }
    let mut s = load(&app);
    s.block_ads = enabled;
    save_settings(app, s)
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    let f = file(&app).ok_or("no app data dir")?;
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(f, text).map_err(|e| e.to_string())
}
