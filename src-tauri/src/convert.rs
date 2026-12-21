use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use serde_json::json;
use tauri::{AppHandle, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::bin_path;
use crate::download::{emit_job, JobCtl, Jobs, CREATE_NO_WINDOW};

#[derive(Clone)]
pub enum Target {
    /// bitrate like "192k"
    Mp3(String),
    M4a,
}

impl Target {
    pub fn ext(&self) -> &'static str {
        match self {
            Target::Mp3(_) => "mp3",
            Target::M4a => "m4a",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Target::Mp3(_) => "MP3",
            Target::M4a => "M4A",
        }
    }
}

/// Tags chosen by the user in the pre-download dialog. Empty field = keep the original.
#[derive(Deserialize, Clone, Default, Debug)]
pub struct Meta {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    /// Path of a user-chosen cover image; None keeps the video's own thumbnail.
    #[serde(default)]
    pub cover: Option<String>,
}

impl Meta {
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty()
            && self.artist.trim().is_empty()
            && self.album.trim().is_empty()
            && self.cover.is_none()
    }
    fn tag_args(&self) -> Vec<String> {
        let mut a = Vec::new();
        for (k, v) in [("title", &self.title), ("artist", &self.artist), ("album", &self.album)] {
            let v = v.trim();
            if !v.is_empty() {
                a.push("-metadata".into());
                a.push(format!("{k}={v}"));
            }
        }
        a
    }
    fn cover_path(&self) -> Option<PathBuf> {
        self.cover.as_ref().map(PathBuf::from).filter(|p| p.is_file())
    }
}

pub fn parse_bitrate(b: &str) -> String {
    match b.to_ascii_lowercase().as_str() {
        "128k" | "192k" | "256k" | "320k" => b.to_ascii_lowercase(),
        _ => "192k".into(),
    }
}

/// "00:03:25.12" -> seconds
fn parse_duration(s: &str) -> Option<f64> {
    let mut it = s.trim().split(':');
    let h: f64 = it.next()?.parse().ok()?;
    let m: f64 = it.next()?.parse().ok()?;
    let sec: f64 = it.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// Make a user-typed title safe as a Windows file name.
pub fn sanitize_filename(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    cleaned.trim().trim_end_matches('.').chars().take(150).collect()
}

/// `name`: file stem to use instead of the input's own (e.g. the title the user typed).
pub fn unique_output(input: &Path, out_dir: &Path, ext: &str, name: Option<&str>) -> PathBuf {
    let stem = name
        .map(sanitize_filename)
        .filter(|s| !s.is_empty())
        .or_else(|| input.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "audio".into());
    let mut out = out_dir.join(format!("{stem}.{ext}"));
    let mut n = 1;
    while out.exists() || out == input {
        out = out_dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    out
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Cover-art mapping. `custom`: the user's image is ffmpeg input #1 (re-encoded to JPEG so
/// any format works); otherwise reuse the thumbnail yt-dlp already embedded in input #0.
fn cover_args(custom: bool) -> Vec<String> {
    if custom {
        s(&["-map", "1:v:0", "-c:v", "mjpeg", "-q:v", "2", "-disposition:v:0", "attached_pic"])
    } else {
        s(&["-map", "0:disp:attached_pic?", "-c:v", "copy", "-disposition:v:0", "attached_pic"])
    }
}

/// ffmpeg argument sets to try in order (best first). The cover-art mapping and the
/// stream copy can fail on odd inputs, so each target has plain fallbacks.
fn attempts(target: &Target, meta: &Meta, custom_cover: bool) -> Vec<Vec<String>> {
    let tags = meta.tag_args();
    match target {
        Target::Mp3(br) => {
            let base = |with_cover: bool| {
                let mut a = s(&["-map", "0:a:0"]);
                if with_cover {
                    a.extend(cover_args(custom_cover));
                }
                a.extend(s(&["-map_metadata", "0", "-codec:a", "libmp3lame", "-b:a", br, "-id3v2_version", "3"]));
                a.extend(tags.clone());
                a
            };
            vec![base(true), base(false)]
        }
        Target::M4a => {
            let base = |with_cover: bool, audio: &[&str]| {
                let mut a = s(&["-map", "0:a:0"]);
                if with_cover {
                    a.extend(cover_args(custom_cover));
                }
                a.extend(s(&["-map_metadata", "0"]));
                a.extend(s(audio));
                a.extend(tags.clone());
                a
            };
            vec![
                base(true, &["-c:a", "copy"]),
                base(true, &["-c:a", "aac", "-b:a", "256k"]),
                base(false, &["-c:a", "aac", "-b:a", "256k"]),
            ]
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_attempt(
    app: &AppHandle,
    id: u64,
    job_kind: &str,
    ctl: &Arc<JobCtl>,
    input: &Path,
    cover: Option<&Path>,
    output: &Path,
    extra: &[String],
    stage: &str,
) -> Result<(), String> {
    let mut cmd = Command::new(bin_path(app, "ffmpeg"));
    cmd.args(["-y", "-hide_banner", "-nostats", "-progress", "pipe:1", "-i"]).arg(input);
    if let Some(c) = cover {
        cmd.arg("-i").arg(c);
    }
    let mut child = cmd
        .args(extra)
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
    ctl.pid.store(child.id().unwrap_or(0), Ordering::SeqCst);

    let total = Arc::new(Mutex::new(0.0f64));
    let total2 = total.clone();
    let stderr = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut last = String::new();
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            if let Some(rest) = l.trim().strip_prefix("Duration:") {
                if let Some(d) = rest.split(',').next().and_then(parse_duration) {
                    *total2.lock().unwrap() = d;
                }
            } else if !l.trim().is_empty() {
                last = l;
            }
        }
        last
    });

    let stdout = child.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(l)) = lines.next_line().await {
        if let Some(us) = l.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            let t = *total.lock().unwrap();
            if t > 0.0 {
                let pct = (us / 1e6 / t * 100.0).clamp(0.0, 99.0);
                emit_job(app, id, job_kind, "processing", json!({ "pct": pct, "stage": stage }));
            }
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let err = err_task.await.unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(if err.is_empty() { format!("ffmpeg exited with {status}") } else { err })
    }
}

/// Convert one file to MP3 or M4A, applying the user's tags. Used by the Converter tab
/// and by the download pipeline.
#[allow(clippy::too_many_arguments)]
pub async fn convert_file(
    app: &AppHandle,
    id: u64,
    job_kind: &str,
    ctl: &Arc<JobCtl>,
    input: &Path,
    output: &Path,
    target: &Target,
    meta: &Meta,
    stage: &str,
) -> Result<(), String> {
    let cover = meta.cover_path();
    let mut last_err = String::new();
    for extra in attempts(target, meta, cover.is_some()) {
        if ctl.cancelled.load(Ordering::SeqCst) {
            return Err("cancelled".into());
        }
        match run_attempt(app, id, job_kind, ctl, input, cover.as_deref(), output, &extra, stage).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                crate::log(app, &format!("ffmpeg attempt failed for {}: {e}", input.display()));
                last_err = e;
            }
        }
    }
    let _ = std::fs::remove_file(output);
    Err(last_err)
}

/// Rewrite an MP4's tags / cover in place (stream copy, no re-encode).
pub async fn tag_video(
    app: &AppHandle,
    id: u64,
    ctl: &Arc<JobCtl>,
    file: &Path,
    meta: &Meta,
    stage: &str,
) -> Result<(), String> {
    let tmp = file.with_extension("tagged.mp4");
    let cover = meta.cover_path();
    let mut extra = if cover.is_some() {
        // main video + first audio + the user's cover as the only picture
        s(&[
            "-map", "0:v:0", "-map", "0:a:0", "-map", "1:v:0", "-c:v:0", "copy", "-c:a", "copy",
            "-c:v:1", "mjpeg", "-q:v", "2", "-disposition:v:1", "attached_pic", "-map_metadata", "0",
        ])
    } else {
        s(&["-map", "0", "-c", "copy", "-map_metadata", "0"])
    };
    extra.extend(meta.tag_args());
    let res = run_attempt(app, id, "dl", ctl, file, cover.as_deref(), &tmp, &extra, stage).await;
    match res {
        Ok(()) => std::fs::rename(&tmp, file).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Converter tab: convert any audio/video file to MP3.
#[tauri::command]
pub fn convert_to_mp3(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    input: String,
    bitrate: String,
    out_dir: Option<String>,
) -> Result<u64, String> {
    let input_path = PathBuf::from(&input);
    if !input_path.is_file() {
        return Err(format!("not a file: {input}"));
    }
    let target = Target::Mp3(parse_bitrate(&bitrate));
    let dir = out_dir
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| input_path.parent().map(|p| p.to_path_buf()))
        .ok_or("no output folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let output = unique_output(&input_path, &dir, target.ext(), None);
    let name = input_path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();

    let (id, ctl) = jobs.register();
    let sem = jobs.sem.clone();
    emit_job(&app, id, "cv", "queued", json!({ "title": name }));

    tauri::async_runtime::spawn(async move {
        let permit = sem.acquire_owned().await;
        let jobs = app.state::<Jobs>();
        if ctl.cancelled.load(Ordering::SeqCst) {
            emit_job(&app, id, "cv", "cancelled", json!({}));
            jobs.finish(id);
            return;
        }
        emit_job(&app, id, "cv", "processing", json!({ "pct": 0.0, "title": name, "stage": "Converting to MP3" }));
        let res = convert_file(&app, id, "cv", &ctl, &input_path, &output, &target, &Meta::default(), "Converting to MP3").await;
        drop(permit);
        if ctl.cancelled.load(Ordering::SeqCst) {
            let _ = std::fs::remove_file(&output);
            emit_job(&app, id, "cv", "cancelled", json!({}));
        } else {
            match res {
                Ok(()) => emit_job(&app, id, "cv", "done", json!({ "pct": 100.0, "path": output.to_string_lossy() })),
                Err(msg) => emit_job(&app, id, "cv", "error", json!({ "message": msg })),
            }
        }
        jobs.finish(id);
    });
    Ok(id)
}
