mod convert;
mod cookies;
mod download;
mod nav;
mod probe;
mod settings;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WindowEvent};

pub const HOME_URL: &str = "https://www.youtube.com";
const ADBLOCK_JS: &str = include_str!("adblock.js");
const DEFAULT_TOP: f64 = 62.0;
const DEFAULT_BOTTOM: f64 = 44.0;

/// Heights (logical px) of the UI strips around the embedded YouTube view.
pub struct Layout {
    pub top: f64,
    pub bottom: f64,
}

/// Resize the full-window UI webview and the YouTube webview that sits on top of its middle.
pub fn apply_layout(app: &AppHandle) {
    let Some(win) = app.get_window("main") else { return };
    let scale = win.scale_factor().unwrap_or(1.0);
    let Ok(size) = win.inner_size() else { return };
    let size = size.to_logical::<f64>(scale);
    let (top, bottom) = {
        let l = app.state::<Mutex<Layout>>();
        let l = l.lock().unwrap();
        (l.top, l.bottom)
    };
    if let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = ui.set_size(LogicalSize::new(size.width, size.height));
    }
    if let Some(yt) = app.get_webview("yt") {
        let _ = yt.set_position(LogicalPosition::new(0.0, top));
        let _ = yt.set_size(LogicalSize::new(
            size.width,
            (size.height - top - bottom).max(1.0),
        ));
    }
}

#[tauri::command]
fn set_layout(app: AppHandle, top: f64, bottom: f64) {
    {
        let l = app.state::<Mutex<Layout>>();
        let mut l = l.lock().unwrap();
        l.top = top;
        l.bottom = bottom;
    }
    apply_layout(&app);
}

/// Append a line to `<app data>/minetube.log` (yt-dlp / ffmpeg diagnostics).
pub fn log(app: &AppHandle, msg: &str) {
    use std::io::Write;
    let Ok(dir) = app.path().app_data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("minetube.log")) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{secs}] {msg}");
    }
}

/// The YouTube view is a native child webview and always paints above the UI webview,
/// so it is hidden (and its video paused) while a dialog is open.
#[tauri::command]
fn set_yt_visible(app: AppHandle, visible: bool) {
    if let Some(yt) = app.get_webview("yt") {
        if visible {
            let _ = yt.show();
        } else {
            let _ = yt.eval("document.querySelectorAll('video').forEach(v=>v.pause())");
            let _ = yt.hide();
        }
    }
}

#[tauri::command]
fn log_path(app: AppHandle) -> String {
    app.path()
        .app_data_dir()
        .map(|d| d.join("minetube.log").to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Location of a bundled sidecar. `yt-dlp` prefers a self-updated copy in the app data dir.
pub fn bin_path(app: &AppHandle, name: &str) -> PathBuf {
    if name == "yt-dlp" {
        if let Ok(dir) = app.path().app_data_dir() {
            let p = dir.join("yt-dlp.exe");
            if p.exists() {
                return p;
            }
        }
    }
    bundled_path(name)
}

pub fn bundled_path(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent()
        .map(|d| d.join(format!("{name}.exe")))
        .unwrap_or_else(|| PathBuf::from(format!("{name}.exe")))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(Layout {
            top: DEFAULT_TOP,
            bottom: DEFAULT_BOTTOM,
        }))
        .manage(download::Jobs::new())
        .invoke_handler(tauri::generate_handler![
            set_layout,
            log_path,
            set_yt_visible,
            probe::probe,
            probe::read_image_data_url,
            nav::yt_nav,
            nav::yt_go,
            nav::yt_url,
            settings::get_settings,
            settings::save_settings,
            settings::set_adblock,
            download::start_download,
            download::cancel_job,
            download::reveal,
            download::update_ytdlp,
            convert::convert_to_mp3,
        ])
        .setup(|app| {
            let window = WindowBuilder::new(app, "main")
                .title("MineTube")
                .inner_size(1200.0, 800.0)
                .min_inner_size(820.0, 520.0)
                .maximized(true)
                .build()?;
            let scale = window.scale_factor()?;
            let size = window.inner_size()?.to_logical::<f64>(scale);

            // Full-window UI webview first (bottom of the stack)...
            window.add_child(
                WebviewBuilder::new("ui", WebviewUrl::App("index.html".into())),
                LogicalPosition::new(0.0, 0.0),
                size,
            )?;
            // ...then YouTube on top of its middle region.
            let block_ads = settings::load(app.handle()).block_ads;
            let adblock = format!("window.__matAdblock = {block_ads};\n{ADBLOCK_JS}");
            window.add_child(
                WebviewBuilder::new("yt", WebviewUrl::External(HOME_URL.parse().unwrap()))
                    .initialization_script(adblock),
                LogicalPosition::new(0.0, DEFAULT_TOP),
                LogicalSize::new(size.width, (size.height - DEFAULT_TOP - DEFAULT_BOTTOM).max(1.0)),
            )?;

            let handle = app.handle().clone();
            window.on_window_event(move |e| {
                if let WindowEvent::Resized(_) = e {
                    apply_layout(&handle);
                }
            });

            // YouTube is a single-page app: poll the webview URL to follow in-page navigation.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut last = String::new();
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    if let Some(yt) = handle.get_webview("yt") {
                        if let Ok(u) = yt.url() {
                            let s = u.to_string();
                            if s != last {
                                last = s.clone();
                                let _ = handle.emit_to("ui", "url-changed", s);
                            }
                        }
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running MineTube");
}
