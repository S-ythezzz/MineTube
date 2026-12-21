<p align="center">
  <img src="app-icon.png" alt="MineTube logo: a pickaxe cracking the YouTube play button" width="160" />
</p>

<h1 align="center">MineTube</h1>

<p align="center">
  A lightweight Windows desktop app for downloading YouTube videos and music.<br />
  Browse YouTube inside the app, press <b>Download</b>, and get an MP4, MP3 or M4A file with proper tags and cover art.<br />
  The MP3 converter and an ad blocker are built in, so there is no second app to install.
</p>

---

## Features

- **Built-in YouTube browser.** Search, sign in and watch inside the app. The Download button follows whatever you have open.
- **Three outputs:** Video (MP4), Audio (MP3) and Audio (M4A).
- **Real audio files.** For audio, MineTube downloads the audio stream and converts it with the built-in ffmpeg converter. You get a true MP3 (128, 192, 256 or 320 kbps) or M4A, not a renamed video.
- **File details before every download.** Edit the Title, Artist, Album and Album Cover. MineTube fills them in automatically from the video and the iTunes catalogue, and you can correct anything.
- **Tidy file names.** Files are saved as `Album - Title by Artist`.
- **Playlists.** Download a whole playlist; each video keeps its own title and shares the artist, album and cover you choose.
- **Standalone MP3 converter.** Drop any audio or video file from your computer to convert it to MP3.
- **Ad blocker.** Removes YouTube ads while you browse, so videos start straight away. It can be switched off in Settings.
- **Organised folders.** Everything is saved under `Downloads\MineTube`, with audio and video kept apart.
- **Small and fast.** Built with Tauri (Rust + TypeScript), not Electron. `yt-dlp` and `ffmpeg` ship inside the installer.

## Install

**Requirements:** Windows 10 or 11 (64-bit). The Microsoft Edge WebView2 runtime is needed; it is already part of Windows 11 and most up-to-date Windows 10 installs.

1. Download `MineTube_0.1.0_x64-setup.exe` from the [Releases](../../releases) page of this repository.
2. Run it and follow the installer.
3. Start **MineTube** from the Start menu.

> **Windows SmartScreen:** the installer is not code-signed, so Windows may show "Windows protected your PC". Click **More info**, then **Run anyway**.

**Recommended: install [Node.js](https://nodejs.org).** Recent YouTube versions need a small JavaScript runtime so `yt-dlp` can read all available formats. MineTube uses Node.js if it is installed. Without it, some videos may offer fewer qualities or fail to download.

To uninstall, remove **MineTube** from *Settings > Apps > Installed apps*.

## How to use

### Download a video or song

1. Open MineTube. It starts maximised on the YouTube home page.
2. Find a video using the YouTube page, or paste a link or search text into the address bar at the top.
3. Pick what you want at the top right:
   - **Output:** `Video (MP4)`, `Audio (MP3)` or `Audio (M4A)`.
   - **Quality:** the video resolution, or the MP3 bitrate. M4A keeps the original AAC audio.
4. Press **Download**.
5. In the **File details** window, check the Title, Artist and Album. Change them or the cover image if you like, then press **Download**.
6. Follow progress in the **Downloads** tab at the bottom. When it says *Done*, press **Show** to open the folder with the file.

### Download a playlist

Open a playlist page and press **Download**. If you are on a video that belongs to a playlist, MineTube asks whether you want **This video** or the **Whole playlist**. Then fill in the artist, album and cover that should apply to every file. Each file keeps its own title.

### Convert a file to MP3

1. Open the **MP3 Converter** tab.
2. Drop audio or video files onto the box, or press **Choose files...**.
3. Pick a **Bitrate** and wait for the conversion to finish. The MP3 is saved in the `Audio only (MP3)` folder.

### Where files are saved

```
Downloads\MineTube\
  Audio only (MP3)\   MP3 and M4A files
  Videos\             MP4 files
```

Playlists get their own sub-folder. Files are named `Album - Title by Artist`; if the album or artist is empty, that part is left out.

### Settings

| Setting | What it does |
|---|---|
| **Save Location** | Changes the base folder. The `Audio only (MP3)` and `Videos` folders are created inside it. |
| **YouTube Ads** | Turns the ad blocker on or off. Reload the page after changing it. |
| **Downloader** | **Update yt-dlp** fetches the newest downloader. Press it if downloads suddenly start failing, because YouTube changes often. |

## Troubleshooting

| Problem | Fix |
|---|---|
| "Sign in to confirm you're not a bot" | Sign in to YouTube inside MineTube once. Downloads reuse that session. |
| Fewer qualities than expected, or a download fails straight away | Install [Node.js](https://nodejs.org), restart MineTube, then try **Settings > Update yt-dlp**. |
| An ad still shows | The blocker is best-effort and YouTube changes its page often. Reload the page, or report the video. |
| Something else went wrong | Open `%APPDATA%\com.minetube.app\minetube.log`; it records the `yt-dlp` and `ffmpeg` output for each job. |

## Build from source

You need [Node.js](https://nodejs.org) 18 or newer and the [Rust toolchain](https://rustup.rs) with the MSVC build tools (see the [Tauri prerequisites](https://tauri.app/start/prerequisites/)).

```powershell
git clone <this repository>
cd MineTube
npm install
npm run binaries        # downloads yt-dlp and ffmpeg into src-tauri\binaries (about 120 MB)
npm run tauri dev       # run the app with hot reload
npm run tauri build     # produce the exe and installer
```

The build creates:

- `src-tauri\target\release\minetube.exe`
- `src-tauri\target\release\bundle\nsis\MineTube_0.1.0_x64-setup.exe`

### Project layout

| Path | Contents |
|---|---|
| `src/` | The app interface (TypeScript and CSS). |
| `index.html` | The interface layout. |
| `src-tauri/src/` | The Rust backend: downloads (`download.rs`), conversion (`convert.rs`), metadata lookup (`probe.rs`), the embedded YouTube view (`nav.rs`, `lib.rs`) and the ad blocker script (`adblock.js`). |
| `src-tauri/binaries/` | `yt-dlp` and `ffmpeg`, fetched by `npm run binaries`. Not stored in git. |
| `src-tauri/icons/` | App icons generated from `app-icon.png`. |
| `scripts/` | `fetch-binaries.ps1` and `make-icon.ps1` (draws the logo, then run `npx tauri icon app-icon.png`). |

## Legal

MineTube is a front end for [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [ffmpeg](https://ffmpeg.org), which keep their own licences. Only download content you own or have permission to download. Downloading from YouTube can break its Terms of Service, and you are responsible for how you use this app. MineTube is not affiliated with or endorsed by YouTube or Google.
