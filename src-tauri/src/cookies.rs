use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

/// Export the embedded YouTube view's cookies to a Netscape-format file for yt-dlp.
///
/// Without them YouTube often answers yt-dlp with "Sign in to confirm you're not a bot".
/// The file may hold the user's signed-in session, so callers delete it after the job
/// (see `remove`). It lives in the app's own data dir and is never sent anywhere but
/// back to YouTube by yt-dlp.
pub fn export(app: &AppHandle, job_id: u64) -> Option<PathBuf> {
    let yt = app.get_webview("yt")?;
    let url = "https://www.youtube.com/".parse().ok()?;
    let cookies = match yt.cookies_for_url(url) {
        Ok(c) => c,
        Err(e) => {
            crate::log(app, &format!("job {job_id}: cookie export failed: {e}"));
            return None;
        }
    };
    crate::log(app, &format!("job {job_id}: {} youtube cookies exported", cookies.len()));
    if cookies.is_empty() {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for c in cookies {
        let Some(domain) = c.domain() else { continue };
        let expiry = c.expires_datetime().map(|d| d.unix_timestamp()).unwrap_or(now + 7 * 86_400);
        out.push_str(&format!(
            "{}{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            if c.http_only().unwrap_or(false) { "#HttpOnly_" } else { "" },
            domain,
            if domain.starts_with('.') { "TRUE" } else { "FALSE" },
            c.path().unwrap_or("/"),
            if c.secure().unwrap_or(false) { "TRUE" } else { "FALSE" },
            expiry,
            c.name(),
            c.value(),
        ));
    }
    let dir = app.path().app_data_dir().ok()?.join("tmp");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("cookies-{job_id}.txt"));
    std::fs::write(&path, out).ok()?;
    Some(path)
}

pub fn remove(path: &Option<PathBuf>) {
    if let Some(p) = path {
        let _ = std::fs::remove_file(p);
    }
}
