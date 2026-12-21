import "./style.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";

// Keep in sync with --top / --tab / --body in style.css
const TOP = 62;
const TAB = 44;
const BODY = 350;

interface Settings { out_dir: string; format: string; convert_bitrate: string; block_ads: boolean }
interface JobEvent {
  id: number; kind: "dl" | "cv";
  state: "queued" | "running" | "processing" | "done" | "error" | "cancelled";
  pct?: number; speed?: string; eta?: string; index?: string; title?: string; fmt?: string; stage?: string;
  message?: string; path?: string; out_dir?: string;
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const urlInput = $<HTMLInputElement>("url");
const outputSel = $<HTMLSelectElement>("output");
const qualitySel = $<HTMLSelectElement>("quality");
const dlBtn = $<HTMLButtonElement>("download");
const panel = $("panel");
const prompt_ = $("prompt");

// Video is always downloaded first at the chosen quality; MP3 / M4A are then
// produced from it automatically by the built-in converter.
const QUALITIES: Record<string, [string, string][]> = {
  mp4: [["best", "Best"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["360", "360p"]],
  mp3: [["320k", "320 kbps"], ["256k", "256 kbps"], ["192k", "192 kbps"], ["128k", "128 kbps"]],
  m4a: [["best", "Original AAC"]],
};
function fillQualities(output: string, keep?: string) {
  const opts = QUALITIES[output] ?? QUALITIES.mp4;
  qualitySel.innerHTML = opts.map(([v, l]) => `<option value="${v}">${l}</option>`).join("");
  qualitySel.value = opts.some(([v]) => v === keep) ? keep! : output === "mp3" ? "192k" : opts[0][0];
  qualitySel.disabled = output === "m4a";
}

let settings: Settings = { out_dir: "", format: "mp3:192k", convert_bitrate: "192k", block_ads: true };
let currentUrl = "";

/* ---------- layout ---------- */
let collapsed = true;
function applyLayout() {
  panel.classList.toggle("collapsed", collapsed);
  invoke("set_layout", { top: TOP, bottom: collapsed ? TAB : TAB + BODY });
}
function expand() { if (collapsed) { collapsed = false; applyLayout(); } }
$("toggle").addEventListener("click", () => { collapsed = !collapsed; applyLayout(); });

function showTab(name: string) {
  document.querySelectorAll<HTMLElement>(".tab").forEach((b) => b.classList.toggle("active", b.dataset.tab === name));
  for (const t of ["downloads", "converter", "settings"]) $("tab-" + t).hidden = t !== name;
  expand();
}
document.querySelectorAll<HTMLElement>(".tab").forEach((b) => b.addEventListener("click", () => showTab(b.dataset.tab!)));

/* ---------- browser toolbar ---------- */
for (const a of ["back", "forward", "reload"]) $(a).addEventListener("click", () => invoke("yt_nav", { action: a }));
$("home").addEventListener("click", () => invoke("yt_go", { input: "" }));
urlInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") { invoke("yt_go", { input: urlInput.value }); urlInput.blur(); }
});
urlInput.addEventListener("focus", () => urlInput.select());

type Target = { video: boolean; list: string | null; playlistPage: boolean } | null;
function classify(raw: string): Target {
  let u: URL;
  try { u = new URL(raw); } catch { return null; }
  const host = u.hostname.replace(/^(www|m|music)\./, "");
  const list = u.searchParams.get("list");
  if (host === "youtu.be" && u.pathname.length > 1) return { video: true, list, playlistPage: false };
  if (host !== "youtube.com") return null;
  if (u.pathname === "/watch" && u.searchParams.get("v")) return { video: true, list, playlistPage: false };
  if (u.pathname.startsWith("/shorts/")) return { video: true, list: null, playlistPage: false };
  if (u.pathname === "/playlist" && list) return { video: false, list, playlistPage: true };
  return null;
}

function setUrl(u: string) {
  currentUrl = u;
  if (document.activeElement !== urlInput) urlInput.value = u;
  dlBtn.disabled = classify(u) === null;
  prompt_.hidden = true;
}
listen<string>("url-changed", (e) => setUrl(e.payload));
invoke<string>("yt_url").then(setUrl).catch(() => {});

/* ---------- downloads ---------- */
interface Meta {
  title: string; artist: string; album: string; cover: string | null;
  // full dialog values, used for the file name "Album - Title by Artist"
  file_title: string; file_artist: string; file_album: string;
}
interface Probe { title: string; artist: string; album: string; thumbnail: string }

async function startDownload(url: string, playlist: boolean, meta: Meta) {
  const output = outputSel.value;
  const q = qualitySel.value;
  prompt_.hidden = true;
  showTab("downloads");
  try {
    await invoke("start_download", {
      req: {
        url, output, playlist, out_dir: settings.out_dir, meta,
        quality: output === "mp4" ? q : "best",
        bitrate: output === "mp3" ? q : "192k",
      },
    });
  } catch (err) {
    alert(String(err));
  }
}

/* ---------- file details dialog (title / artist / album / cover) ---------- */
const modal = $("modal");
const mTitle = $<HTMLInputElement>("m-title");
const mArtist = $<HTMLInputElement>("m-artist");
const mAlbum = $<HTMLInputElement>("m-album");
const coverImg = $<HTMLImageElement>("cover-img");
const metaNote = $("meta-note");

let pending: { url: string; playlist: boolean } | null = null;
let orig: Probe = { title: "", artist: "", album: "", thumbnail: "" };
let coverPath: string | null = null;
let dirty = { title: false, artist: false, album: false };

for (const [key, el] of [["title", mTitle], ["artist", mArtist], ["album", mAlbum]] as const) {
  el.addEventListener("input", () => { dirty[key] = true; });
}

function closeMeta() {
  pending = null;
  modal.hidden = true;
  invoke("set_yt_visible", { visible: true });
}

/* ---- tag guessing: "Artist - Title (Official Video)" -> artist + clean title ---- */
const NOISE = /\s*[(\[{]\s*(official|lyric|lyrics|audio|video|music video|mv|hd|hq|4k|visuali[sz]er|remaster|live|explicit|full album)[^)\]}]*[)\]}]/gi;
function cleanTitle(t: string) {
  return t.replace(NOISE, "").replace(/\s*\|.*$/, "").replace(/\s{2,}/g, " ").trim();
}
function guessTags(p: Probe): { title: string; artist: string } {
  const channel = p.artist.replace(/\s*-\s*Topic$/i, "").replace(/VEVO$/i, "").trim();
  // '… "Song" by Artist (Lyrics)' -> song + artist
  const by = p.title.match(/["“”'‘’]([^"“”'‘’]{2,80})["“”'‘’]\s+by\s+(.+?)(?:\s*[(\[|]|$)/i);
  if (by) return { artist: by[2].trim(), title: by[1].trim() };
  const m = p.title.match(/^(.{1,80}?)\s+[-–—]\s+(.+)$/);
  if (m) return { artist: m[1].trim(), title: cleanTitle(m[2]) };
  return { artist: channel, title: cleanTitle(p.title) };
}

const norm = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/** iTunes Search API (public, no key). Sends only the artist + title text. */
async function lookupAlbum(artist: string, title: string, rawTitle: string) {
  if (!title) return null;
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 7000);
  try {
    const q = new URLSearchParams({ term: `${artist} ${title}`.trim(), entity: "song", limit: "6" });
    const res = await fetch(`https://itunes.apple.com/search?${q}`, { signal: ctrl.signal });
    const data = (await res.json()) as { results: { trackName: string; artistName: string; collectionName: string }[] };
    const nt = norm(title), na = norm(artist), nr = norm(rawTitle);
    for (const r of data.results ?? []) {
      const t = norm(r.trackName), a = norm(r.artistName);
      const titleOk = t === nt || (nt.length >= 4 && (t.includes(nt) || nt.includes(t)));
      const artistOk = !na || a.includes(na) || na.includes(a) || nr.includes(a);
      if (titleOk && artistOk && r.collectionName) {
        return {
          title: r.trackName,
          artist: r.artistName,
          album: r.collectionName.replace(/\s+-\s+(Single|EP)$/i, ""),
        };
      }
    }
  } catch { /* offline or timed out: leave the fields as they are */ }
  finally { clearTimeout(timer); }
  return null;
}

async function openMeta(url: string, playlist: boolean) {
  pending = { url, playlist };
  orig = { title: "", artist: "", album: "", thumbnail: "" };
  coverPath = null;
  dirty = { title: false, artist: false, album: false };
  for (const el of [mTitle, mArtist, mAlbum]) { el.value = ""; el.placeholder = "Loading…"; }
  mTitle.disabled = playlist;
  if (playlist) mTitle.placeholder = "Each video keeps its own title";
  coverImg.removeAttribute("src");
  metaNote.textContent = playlist
    ? "Playlist: artist, album and cover apply to every file. Leave a field empty to keep the original."
    : "Leave a field empty to keep the original.";
  modal.hidden = false;
  await invoke("set_yt_visible", { visible: false });
  mArtist.focus();

  try {
    const p = await invoke<Probe>("probe", { url, playlist });
    if (pending?.url !== url) return;
    orig = p; // what the video already carries; only differences are written back
    const g = playlist ? { title: "", artist: p.artist } : guessTags(p);
    if (!dirty.title && !playlist) mTitle.value = g.title;
    if (!dirty.artist) mArtist.value = g.artist;
    if (!dirty.album) mAlbum.value = p.album;
    if (!coverPath) coverImg.src = p.thumbnail;
    for (const el of [mTitle, mArtist, mAlbum]) el.placeholder = "";
    // Singles usually have no album on YouTube: look it up when it is missing.
    if (!playlist && !p.album) {
      metaNote.textContent = "Looking up album…";
      const hit = await lookupAlbum(g.artist, g.title, p.title);
      if (pending?.url !== url) return;
      if (hit) {
        if (!dirty.album) mAlbum.value = hit.album;
        if (!dirty.artist) mArtist.value = hit.artist;
        if (!dirty.title) mTitle.value = hit.title;
        metaNote.textContent = "Title, artist and album matched automatically. Check them before downloading.";
      } else {
        metaNote.textContent = "No album found for this video. Type one in, or leave it empty.";
      }
    }
  } catch (err) {
    if (pending?.url !== url) return;
    metaNote.textContent = `Could not read the video's details (${String(err)}). You can still type them in, or leave empty.`;
  } finally {
    if (pending?.url === url) {
      for (const el of [mTitle, mArtist, mAlbum]) el.placeholder = "";
      if (playlist) mTitle.placeholder = "Each video keeps its own title";
    }
  }
}

$("cover-pick").addEventListener("click", async () => {
  const sel = await open({
    multiple: false,
    filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "webp", "bmp", "gif"] }],
  });
  if (typeof sel !== "string") return;
  try {
    coverImg.src = await invoke<string>("read_image_data_url", { path: sel });
    coverPath = sel;
  } catch (err) {
    metaNote.textContent = String(err);
  }
});
$("cover-orig").addEventListener("click", () => {
  coverPath = null;
  if (orig.thumbnail) coverImg.src = orig.thumbnail; else coverImg.removeAttribute("src");
});

$("m-cancel").addEventListener("click", closeMeta);
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !modal.hidden) closeMeta(); });
$("meta-form").addEventListener("submit", (e) => {
  e.preventDefault();
  if (!pending) return;
  const { url, playlist } = pending;
  // Only send what the user actually changed or added; the rest keeps the video's own tags.
  const pick = (v: string, o: string) => (v.trim() && v.trim() !== o ? v.trim() : "");
  const meta: Meta = {
    title: playlist ? "" : pick(mTitle.value, orig.title),
    artist: pick(mArtist.value, orig.artist),
    album: pick(mAlbum.value, orig.album),
    cover: coverPath,
    file_title: playlist ? "" : mTitle.value.trim(),
    file_artist: mArtist.value.trim(),
    file_album: mAlbum.value.trim(),
  };
  closeMeta();
  startDownload(url, playlist, meta);
});

dlBtn.addEventListener("click", () => {
  const t = classify(currentUrl);
  if (!t) return;
  const plUrl = t.list ? `https://www.youtube.com/playlist?list=${t.list}` : "";
  if (t.playlistPage) return openMeta(plUrl, true);
  if (t.video && t.list) {
    showTab("downloads");
    prompt_.hidden = false;
    prompt_.innerHTML = `<span class="grow">This video is part of a playlist.</span>
      <button id="p-one" class="primary">This video</button><button id="p-all">Whole playlist</button><button id="p-no">Cancel</button>`;
    $("p-one").onclick = () => { prompt_.hidden = true; openMeta(currentUrl, false); };
    $("p-all").onclick = () => { prompt_.hidden = true; openMeta(plUrl, true); };
    $("p-no").onclick = () => (prompt_.hidden = true);
    return;
  }
  openMeta(currentUrl, false);
});

function saveFormat() { settings.format = `${outputSel.value}:${qualitySel.value}`; saveSettings(); }
outputSel.addEventListener("change", () => { fillQualities(outputSel.value); saveFormat(); });
qualitySel.addEventListener("change", saveFormat);

/* ---------- job list (downloads + conversions) ---------- */
const items = new Map<number, HTMLElement>();
const active = new Set<number>();

function renderJob(e: JobEvent) {
  const listEl = $(e.kind === "dl" ? "dl-list" : "cv-list");
  if (e.kind === "dl") document.querySelector("#dl-list .empty")?.remove();
  let el = items.get(e.id);
  if (!el) {
    el = document.createElement("div");
    el.className = "item";
    el.innerHTML = `<div class="title"></div><div class="actions"></div><div class="meta"></div><div class="bar"><i></i></div>`;
    listEl.prepend(el);
    items.set(e.id, el);
  }
  const live = e.state === "queued" || e.state === "running" || e.state === "processing";
  if (live) active.add(e.id); else active.delete(e.id);
  const badge = $("dl-count");
  badge.hidden = active.size === 0;
  badge.textContent = String(active.size);

  el.className = "item " + e.state;
  const titleEl = el.querySelector<HTMLElement>(".title")!;
  if (e.title) titleEl.textContent = (e.index && e.index !== "NA" ? `#${e.index} · ` : "") + e.title;
  if (e.fmt) el.dataset.fmt = e.fmt;

  const meta = el.querySelector<HTMLElement>(".meta")!;
  meta.className = "meta";
  switch (e.state) {
    case "queued": meta.textContent = "Queued…"; break;
    case "running": {
      const bits = [`${e.stage ? e.stage + " · " : ""}${Math.round(e.pct ?? 0)}%`];
      if (e.speed && e.speed !== "NA" && e.speed !== "Unknown B/s") bits.push(e.speed);
      if (e.eta && e.eta !== "NA" && e.eta !== "Unknown") bits.push(`ETA ${e.eta}`);
      meta.textContent = bits.join(" · ");
      break;
    }
    case "processing": meta.textContent = `${e.stage ?? "Converting"}${e.pct !== undefined && e.pct < 100 ? " · " + Math.round(e.pct) + "%" : "…"}`; break;
    case "done": meta.textContent = "Done · " + (e.path ?? e.out_dir ?? ""); meta.classList.add("ok"); break;
    case "error": meta.textContent = e.message ?? "Failed"; meta.classList.add("error"); break;
    case "cancelled": meta.textContent = "Cancelled"; break;
  }
  el.querySelector<HTMLElement>(".bar > i")!.style.width = (e.state === "done" ? 100 : e.state === "processing" ? 100 : (e.pct ?? 0)) + "%";

  const actions = el.querySelector<HTMLElement>(".actions")!;
  actions.innerHTML = "";
  const btn = (label: string, fn: () => void) => {
    const b = document.createElement("button");
    b.textContent = label;
    b.onclick = fn;
    actions.append(b);
  };
  if (live) btn("Cancel", () => invoke("cancel_job", { id: e.id }));
  else {
    if (e.state === "done") {
      const target = e.path ?? e.out_dir;
      if (target) btn("Show", () => invoke("reveal", { path: target }));
    }
    btn("✕", () => { el!.remove(); items.delete(e.id); });
  }
}
listen<JobEvent>("job-update", (e) => renderJob(e.payload));

/* ---------- converter ---------- */
const bitrateSel = $<HTMLSelectElement>("cv-bitrate");
bitrateSel.addEventListener("change", () => { settings.convert_bitrate = bitrateSel.value; saveSettings(); });

async function convertFiles(paths: string[]) {
  showTab("converter");
  for (const input of paths) {
    try {
      await invoke("convert_to_mp3", { input, bitrate: bitrateSel.value, outDir: null });
    } catch (err) {
      alert(String(err));
    }
  }
}
$("pick-files").addEventListener("click", async () => {
  const sel = await open({
    multiple: true,
    filters: [{ name: "Audio / video", extensions: ["m4a", "mp4", "webm", "wav", "flac", "ogg", "opus", "aac", "mkv", "mov", "avi", "mp3", "wma"] }],
  });
  if (sel) convertFiles(Array.isArray(sel) ? sel : [sel]);
});
const drop = $("drop");
getCurrentWebview().onDragDropEvent((ev) => {
  const p = ev.payload;
  if (p.type === "enter" || p.type === "over") drop.classList.add("over");
  else if (p.type === "leave") drop.classList.remove("over");
  else if (p.type === "drop") { drop.classList.remove("over"); if (p.paths.length) convertFiles(p.paths); }
});

/* ---------- settings ---------- */
function saveSettings() { invoke("save_settings", { settings }); }
$("pick-dir").addEventListener("click", async () => {
  const dir = await open({ directory: true, defaultPath: settings.out_dir || undefined });
  if (typeof dir === "string") { settings.out_dir = dir; $<HTMLInputElement>("out-dir").value = dir; saveSettings(); }
});
$("adblock").addEventListener("change", (e) => {
  settings.block_ads = (e.target as HTMLInputElement).checked;
  invoke("set_adblock", { enabled: settings.block_ads });
});
$("open-dir").addEventListener("click", () => invoke("reveal", { path: settings.out_dir }));
$("update").addEventListener("click", async () => {
  const msg = $("update-msg");
  const b = $<HTMLButtonElement>("update");
  b.disabled = true; msg.textContent = "Updating…";
  try { msg.textContent = await invoke<string>("update_ytdlp"); }
  catch (err) { msg.textContent = "Failed: " + String(err); }
  b.disabled = false;
});

(async () => {
  try {
    settings = await invoke<Settings>("get_settings");
  } catch { /* keep defaults */ }
  const [o, q] = settings.format.toLowerCase().split(":");
  outputSel.value = QUALITIES[o] ? o : "mp4";
  fillQualities(outputSel.value, q);
  bitrateSel.value = settings.convert_bitrate;
  $<HTMLInputElement>("adblock").checked = settings.block_ads !== false;
  $<HTMLInputElement>("out-dir").value = settings.out_dir;
  applyLayout();
})();
