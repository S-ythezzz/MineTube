use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::convert::{convert_file, parse_bitrate, tag_video, unique_output, Meta, Target};
use crate::{bin_path, bundled_path, log, settings};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_PARALLEL: usize = 2;
/// Sub-folders of the save folder (`<Downloads>\MineTube` by default).
pub const AUDIO_DIR: &str = "Audio only (MP3)";
pub const VIDEO_DIR: &str = "Videos";

pub struct JobCtl {
    pub cancelled: AtomicBool,
    pub pid: AtomicU32,
}

/// Shared by downloads and conversions: id source, cancel handles, concurrency limit.
pub struct Jobs {
    next: AtomicU64,
    pub map: Mutex<HashMap<u64, Arc<JobCtl>>>,
    pub sem: Arc<Semaphore>,
}

impl Jobs {
    pub fn new() -> Self {
        Self {
            next: AtomicU64::new(1),
            map: Mutex::new(HashMap::new()),
            sem: Arc::new(Semaphore::new(MAX_PARALLEL)),
        }
    }
    pub fn register(&self) -> (u64, Arc<JobCtl>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let ctl = Arc::new(JobCtl {
            cancelled: AtomicBool::new(false),
            pid: AtomicU32::new(0),
        });
        self.map.lock().unwrap().insert(id, ctl.clone());
        (id, ctl)
    }
    pub fn finish(&self, id: u64) {
        self.map.lock().unwrap().remove(&id);
    }
}

/// One event shape for every job: the UI keys on `id`.
pub fn emit_job(app: &AppHandle, id: u64, kind: &str, state: &str, extra: serde_json::Value) {
    let mut v = json!({ "id": id, "kind": kind, "state": state });
    if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        for (k, val) in e {
            o.insert(k.clone(), val.clone());
        }
    }
    let _ = app.emit_to("ui", "job-update", v);
}

fn kill_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[tauri::command]
pub fn cancel_job(jobs: State<'_, Jobs>, id: u64) {
    if let Some(ctl) = jobs.map.lock().unwrap().get(&id) {
        ctl.cancelled.store(true, Ordering::SeqCst);
        let pid = ctl.pid.load(Ordering::SeqCst);
        if pid != 0 {
            kill_tree(pid);
        }
    }
}

#[derive(Deserialize)]
pub struct DownloadReq {
    pub url: String,
    /// What the user wants at the end: "mp4", "mp3" or "m4a".
    pub output: String,
    /// Video quality for the download: "360" | "480" | "720" | "1080" | "1440" | "2160" | "best".
    /// Ignored for audio outputs (audio quality does not depend on the video size).
    pub quality: String,
    /// MP3 bitrate: "128k" | "192k" | "256k" | "320k".
    pub bitrate: String,
    pub playlist: bool,
    pub out_dir: Option<String>,
    /// Tags from the pre-download dialog (empty fields keep the video's own).
    #[serde(default)]
    pub meta: Meta,
}

/// JS runtime for yt-dlp's YouTube signature solver: one shipped next to the app, else Node on PATH.
pub fn js_runtime_args() -> Vec<String> {
    for (exe, name) in [("deno", "deno"), ("qjs", "quickjs")] {
        let p = bundled_path(exe);
        if p.exists() {
            return vec!["--js-runtimes".into(), format!("{name}:{}", p.display())];
        }
    }
    let has_node = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).any(|d| d.join("node.exe").exists()))
        .unwrap_or(false);
    if has_node {
        vec!["--js-runtimes".into(), "node".into()]
    } else {
        vec![]
    }
}

/// yt-dlp arguments.
/// - MP4 output: the video at the chosen quality, tags and cover embedded by yt-dlp.
/// - MP3 / M4A output: the audio-only stream when YouTube offers one (it always does for
///   normal videos); only if it does not, the video is downloaded instead. Either way the
///   result is then turned into a real MP3 / M4A by the built-in converter
///   (`convert::convert_file`), which also writes the tags and cover.
fn build_args(app: &AppHandle, req: &DownloadReq, dl_dir: &Path) -> Vec<String> {
    let audio = req.output != "mp4";
    let fmt = if audio {
        // M4A wants AAC so it can be copied untouched; MP3 takes whatever audio is best.
        match req.output.as_str() {
            "m4a" => "ba[ext=m4a]/ba/b".to_string(),
            _ => "ba/b".to_string(),
        }
    } else {
        // Prefer H.264 + AAC: plays everywhere. AV1/VP9 only if nothing else fits.
        match req.quality.as_str() {
            h @ ("360" | "480" | "720" | "1080" | "1440" | "2160") => format!(
                "bv*[height<={h}][vcodec^=avc1]+ba[ext=m4a]/bv*[height<={h}][ext=mp4]+ba[ext=m4a]/bv*[height<={h}]+ba/b[height<={h}]/b"
            ),
            _ => "bv*[vcodec^=avc1]+ba[ext=m4a]/bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/b".to_string(),
        }
    };
    let template = if req.playlist {
        "%(playlist_title)s/%(playlist_index)02d - %(title)s.%(ext)s"
    } else {
        "%(title)s.%(ext)s"
    };
    let mut a: Vec<String> = [
        "--newline",
        "--progress",
        "--no-colors",
        "--no-warnings",
        "--windows-filenames",
        "--no-mtime",
        "--ffmpeg-location",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push(bin_path(app, "ffmpeg").to_string_lossy().into_owned());
    for s in [
        "-P",
        &dl_dir.to_string_lossy(),
        "-o",
        template,
        "-f",
        &fmt,
        "--convert-thumbnails",
        "jpg",
        "--embed-metadata",
        "--progress-template",
        "download:TGP|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s|%(info.playlist_index)s|%(info.title)s",
        "--progress-template",
        "postprocess:TGQ|%(progress.status)s",
        "--print",
        "after_move:TGF|%(filepath)s",
        if req.playlist { "--yes-playlist" } else { "--no-playlist" },
    ] {
        a.push(s.to_string());
    }
    if audio {
        // Audio-only files (webm/opus) cannot carry a cover, so keep the thumbnail as a
        // separate .jpg; the converter embeds it into the final MP3 / M4A.
        a.push("--write-thumbnail".into());
    } else {
        for s in ["--merge-output-format", "mp4", "--embed-thumbnail"] {
            a.push(s.to_string());
        }
    }
    a.extend(js_runtime_args());
    a
}

#[tauri::command]
pub fn start_download(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    req: DownloadReq,
) -> Result<u64, String> {
    let target = match req.output.as_str() {
        "mp4" => None,
        "mp3" => Some(Target::Mp3(parse_bitrate(&req.bitrate))),
        "m4a" => Some(Target::M4a),
        o => return Err(format!("unknown output {o}")),
    };
    // <Downloads>\MineTube\ holds one sub-folder per kind of output.
    let base = PathBuf::from(
        req.out_dir
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| settings::load(&app).out_dir),
    );
    let out_dir = base.join(if target.is_some() { AUDIO_DIR } else { VIDEO_DIR });
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    let (id, ctl) = jobs.register();
    // Video-only: download straight into the target folder. Audio: stage in a temp folder.
    let dl_dir = if target.is_some() {
        out_dir.join(format!(".minetube-tmp-{id}"))
    } else {
        out_dir.clone()
    };
    let sem = jobs.sem.clone();
    emit_job(&app, id, "dl", "queued", json!({ "title": req.url, "fmt": req.output }));

    tauri::async_runtime::spawn(async move {
        let permit = sem.acquire_owned().await;
        let jobs = app.state::<Jobs>();
        if ctl.cancelled.load(Ordering::SeqCst) {
            emit_job(&app, id, "dl", "cancelled", json!({}));
            jobs.finish(id);
            return;
        }
        let dl_stage = if target.is_some() { "Downloading audio" } else { "Downloading video" };
        emit_job(&app, id, "dl", "running", json!({ "pct": 0.0, "stage": dl_stage }));

        let mut args = build_args(&app, &req, &dl_dir);
        let cookie_file = crate::cookies::export(&app, id);
        if let Some(p) = &cookie_file {
            args.push("--cookies".into());
            args.push(p.to_string_lossy().into_owned());
        }
        args.push("--".into());
        args.push(req.url.clone());
        log(&app, &format!("job {id}: yt-dlp {}", args.join(" ")));

        let res = run_ytdlp(&app, id, &ctl, args, dl_stage).await;
        crate::cookies::remove(&cookie_file);

        // A playlist has no single title: every video keeps its own.
        let mut meta = req.meta.clone();
        if req.playlist {
            meta.title.clear();
            meta.file_title.clear();
        }
        let outcome: Result<PathBuf, String> = match res {
            Err(e) => Err(e),
            Ok(files) => match &target {
                None => tag_videos(&app, id, &ctl, &files, &meta, &out_dir).await,
                Some(t) => convert_downloads(&app, id, &ctl, &files, &dl_dir, &out_dir, t, &meta).await,
            },
        };
        drop(permit);
        if target.is_some() {
            let _ = std::fs::remove_dir_all(&dl_dir);
        }
        if ctl.cancelled.load(Ordering::SeqCst) {
            emit_job(&app, id, "dl", "cancelled", json!({}));
        } else {
            match outcome {
                Ok(path) => {
                    log(&app, &format!("job {id}: done {}", path.display()));
                    emit_job(&app, id, "dl", "done", json!({ "pct": 100.0, "path": path.to_string_lossy(), "out_dir": out_dir.to_string_lossy() }))
                }
                Err(msg) => {
                    log(&app, &format!("job {id}: error {msg}"));
                    emit_job(&app, id, "dl", "error", json!({ "message": msg }))
                }
            }
        }
        jobs.finish(id);
    });
    Ok(id)
}

/// MP4 output: the downloaded file is final; only rewrite tags/cover if the user changed any.
async fn tag_videos(
    app: &AppHandle,
    id: u64,
    ctl: &Arc<JobCtl>,
    files: &[String],
    meta: &Meta,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let mut last = files.last().map(PathBuf::from).unwrap_or_else(|| out_dir.to_path_buf());
    for f in files {
        let path = PathBuf::from(f);
        if !meta.is_empty() {
            emit_job(app, id, "dl", "processing", json!({ "pct": 0.0, "stage": "Writing tags" }));
            tag_video(app, id, ctl, &path, meta, "Writing tags").await?;
        }
        // name the file "Album - Title by Artist"
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        if let (Some(name), Some(dir)) = (meta.file_stem(stem.as_deref()), path.parent()) {
            let new = unique_output(&path, dir, "mp4", Some(&name));
            if std::fs::rename(&path, &new).is_ok() {
                last = new;
                continue;
            }
        }
        last = path;
    }
    Ok(last)
}

/// All media files under `dir` (thumbnails, sidecars and partial files excluded).
fn scan_media(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            scan_media(&p, out);
        } else if let Some(ext) = p.extension().and_then(|x| x.to_str()).map(str::to_ascii_lowercase) {
            if !["jpg", "jpeg", "png", "webp", "json", "part", "ytdl", "txt", "vtt", "srt", "tmp"].contains(&ext.as_str()) {
                out.push(p);
            }
        }
    }
}

/// Auto-convert each downloaded video to the chosen audio type, keeping playlist sub-folders.
#[allow(clippy::too_many_arguments)]
async fn convert_downloads(
    app: &AppHandle,
    id: u64,
    ctl: &Arc<JobCtl>,
    files: &[String],
    dl_dir: &Path,
    out_dir: &Path,
    target: &Target,
    meta: &Meta,
) -> Result<PathBuf, String> {
    // Trust the paths yt-dlp printed only if they all exist; otherwise (odd characters in a
    // title can garble a printed path) take whatever media files landed in the temp folder.
    let mut inputs: Vec<PathBuf> = files.iter().map(PathBuf::from).filter(|p| p.is_file()).collect();
    if inputs.is_empty() || inputs.len() < files.len() {
        inputs.clear();
        scan_media(dl_dir, &mut inputs);
        inputs.sort();
        log(app, &format!("job {id}: printed paths unusable, scanned {} file(s)", inputs.len()));
    }
    if inputs.is_empty() {
        return Err("yt-dlp finished but no downloaded file was found".into());
    }
    let mut last = out_dir.to_path_buf();
    for (i, input) in inputs.iter().enumerate() {
        let input = input.clone();
        let files = &inputs;
        let rel_dir = input
            .parent()
            .and_then(|p| p.strip_prefix(dl_dir).ok())
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let dest_dir = out_dir.join(rel_dir);
        std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
        let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned());
        let name = meta.file_stem(stem.as_deref());
        let output = unique_output(&input, &dest_dir, target.ext(), name.as_deref());
        // cover: the user's own image wins, else the video's thumbnail saved by yt-dlp
        let mut meta = meta.clone();
        if meta.cover.is_none() {
            let jpg = input.with_extension("jpg");
            if jpg.is_file() {
                meta.cover = Some(jpg.to_string_lossy().into_owned());
            }
        }
        let meta = &meta;
        let stage = if files.len() > 1 {
            format!("Converting to {} ({}/{})", target.label(), i + 1, files.len())
        } else {
            format!("Converting to {}", target.label())
        };
        emit_job(app, id, "dl", "processing", json!({ "pct": 0.0, "stage": stage }));
        convert_file(app, id, "dl", ctl, &input, &output, target, meta, &stage).await?;
        let _ = std::fs::remove_file(&input);
        last = output;
    }
    Ok(last)
}

async fn run_ytdlp(
    app: &AppHandle,
    id: u64,
    ctl: &Arc<JobCtl>,
    args: Vec<String>,
    dl_stage: &str,
) -> Result<Vec<String>, String> {
    let mut child = Command::new(bin_path(app, "yt-dlp"))
        .args(&args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("cannot start yt-dlp: {e}"))?;
    ctl.pid.store(child.id().unwrap_or(0), Ordering::SeqCst);
    // cancel may have arrived between permit and spawn
    if ctl.cancelled.load(Ordering::SeqCst) {
        kill_tree(ctl.pid.load(Ordering::SeqCst));
    }

    let stderr = child.stderr.take().unwrap();
    let app2 = app.clone();
    let err_task = tokio::spawn(async move {
        let mut last = String::new();
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            log(&app2, &format!("job {id} yt-dlp: {l}"));
            if l.contains("ERROR") || last.is_empty() {
                last = l;
            }
        }
        last
    });

    let stdout = child.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    let mut files: Vec<String> = Vec::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("TGP|") {
            let p: Vec<&str> = rest.splitn(5, '|').collect();
            if p.len() == 5 {
                let pct = p[0].trim().trim_end_matches('%').trim().parse::<f64>().unwrap_or(0.0);
                emit_job(
                    app, id, "dl", "running",
                    json!({
                        "pct": pct, "speed": p[1].trim(), "eta": p[2].trim(),
                        "index": p[3].trim(), "title": p[4].trim(), "stage": dl_stage,
                    }),
                );
            }
        } else if let Some(rest) = line.strip_prefix("TGQ|") {
            if rest.starts_with("started") {
                emit_job(app, id, "dl", "processing", json!({ "pct": 100.0, "stage": "Merging / tagging" }));
            }
        } else if let Some(path) = line.strip_prefix("TGF|") {
            files.push(path.to_string());
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let err = err_task.await.unwrap_or_default();
    if status.success() {
        Ok(files)
    } else {
        Err(if err.is_empty() { format!("yt-dlp exited with {status}") } else { err })
    }
}

/// Open the folder (selecting the file when it is known).
#[tauri::command]
pub fn reveal(path: String) {
    let p = PathBuf::from(&path);
    let mut cmd = std::process::Command::new("explorer.exe");
    if p.is_file() {
        cmd.arg(format!("/select,{}", p.display()));
    } else {
        cmd.arg(&p);
    }
    let _ = cmd.spawn();
}

/// yt-dlp breaks when YouTube changes. Self-update a copy kept in the app data dir.
#[tauri::command]
pub async fn update_ytdlp(app: AppHandle) -> Result<String, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let local = dir.join("yt-dlp.exe");
    if !local.exists() {
        std::fs::copy(bundled_path("yt-dlp"), &local).map_err(|e| e.to_string())?;
    }
    let out = Command::new(&local)
        .args(["-U", "--no-colors"])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let ver = Command::new(&local)
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    if out.status.success() {
        Ok(format!("yt-dlp {ver}. {}", text.lines().last().unwrap_or("").trim()))
    } else {
        Err(text.trim().to_string())
    }
}
