use tauri::{AppHandle, Manager};
use url::Url;

fn yt(app: &AppHandle) -> Result<tauri::Webview, String> {
    app.get_webview("yt").ok_or_else(|| "YouTube view not ready".to_string())
}

#[tauri::command]
pub fn yt_nav(app: AppHandle, action: String) -> Result<(), String> {
    let wv = yt(&app)?;
    let js = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        _ => return Err(format!("unknown action {action}")),
    };
    wv.eval(js).map_err(|e| e.to_string())
}

/// Turn URL-bar text into a URL: full URL, bare domain, or a YouTube search.
fn normalize(input: &str) -> Result<Url, String> {
    let s = input.trim();
    if s.is_empty() {
        return Url::parse(crate::HOME_URL).map_err(|e| e.to_string());
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        return Url::parse(s).map_err(|e| e.to_string());
    }
    if !s.contains(' ') && s.contains('.') {
        if let Ok(u) = Url::parse(&format!("https://{s}")) {
            return Ok(u);
        }
    }
    Url::parse_with_params("https://www.youtube.com/results", [("search_query", s)])
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn yt_go(app: AppHandle, input: String) -> Result<(), String> {
    let url = normalize(&input)?;
    yt(&app)?.navigate(url).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn yt_url(app: AppHandle) -> Result<String, String> {
    yt(&app)?.url().map(|u| u.to_string()).map_err(|e| e.to_string())
}
