use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use serde_json::Value;
use tauri::AppHandle;
use tokio::process::Command;

use crate::download::{js_runtime_args, CREATE_NO_WINDOW};
use crate::{bin_path, cookies, log};

#[derive(Serialize, Default)]
pub struct ProbeInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub thumbnail: String,
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

fn first_text(v: &Value, keys: &[&str]) -> String {
    keys.iter().map(|k| text(v, k)).find(|s| !s.is_empty()).unwrap_or_default()
}

fn thumb(v: &Value) -> String {
    let t = text(v, "thumbnail");
    if !t.is_empty() {
        return t;
    }
    v.get("thumbnails")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .map(|o| text(o, "url"))
        .unwrap_or_default()
}

/// Ask yt-dlp what it knows about the URL, to prefill the metadata dialog.
#[tauri::command]
pub async fn probe(app: AppHandle, url: String, playlist: bool) -> Result<ProbeInfo, String> {
    let uniq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let cookie_file = cookies::export(&app, 1_000_000_000_000 + uniq);

    let mut args: Vec<String> = ["--no-warnings", "--skip-download", "-J"].iter().map(|s| s.to_string()).collect();
    if playlist {
        args.extend(["--flat-playlist", "--playlist-items", "1"].iter().map(|s| s.to_string()));
    } else {
        args.push("--no-playlist".into());
    }
    args.extend(js_runtime_args());
    if let Some(p) = &cookie_file {
        args.push("--cookies".into());
        args.push(p.to_string_lossy().into_owned());
    }
    args.push("--".into());
    args.push(url);

    let run = Command::new(bin_path(&app, "yt-dlp"))
        .args(&args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(Duration::from_secs(45), run).await;
    cookies::remove(&cookie_file);
    let out = out
        .map_err(|_| "timed out".to_string())?
        .map_err(|e| format!("cannot start yt-dlp: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        log(&app, &format!("probe failed: {err}"));
        return Err(err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("yt-dlp failed").to_string());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;

    let strip_topic = |s: String| s.strip_suffix(" - Topic").map(str::to_string).unwrap_or(s);
    if playlist {
        let first = v.get("entries").and_then(Value::as_array).and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
        let mut thumbnail = thumb(&v);
        if thumbnail.is_empty() {
            thumbnail = thumb(&first);
        }
        Ok(ProbeInfo {
            title: String::new(),
            artist: strip_topic(first_text(&v, &["uploader", "channel"])),
            album: text(&v, "title"),
            thumbnail,
        })
    } else {
        Ok(ProbeInfo {
            title: first_text(&v, &["track", "title"]),
            artist: strip_topic(first_text(&v, &["artist", "creator", "uploader", "channel"])),
            album: text(&v, "album"),
            thumbnail: thumb(&v),
        })
    }
}

/// Read a chosen cover image so the dialog can preview it.
#[tauri::command]
pub fn read_image_data_url(path: String) -> Result<String, String> {
    let p = Path::new(&path);
    let mime = match p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("gif") => "image/gif",
        _ => return Err("unsupported image type".into()),
    };
    let meta = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if meta.len() > 15 * 1024 * 1024 {
        return Err("image is larger than 15 MB".into());
    }
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}
