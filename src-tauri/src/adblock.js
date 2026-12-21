// MineTube built-in ad blocker. Injected into the embedded YouTube view at document start.
// Best effort: YouTube changes its page often, so selectors may need updating over time.
(() => {
  if (window.__matAdblockInstalled) return;
  if (!/(^|\.)youtube\.com$/.test(location.hostname)) return;
  window.__matAdblockInstalled = true;
  const on = () => window.__matAdblock !== false;

  /* 1. Remove ad data from YouTube's own player/next responses so no ad is ever scheduled. */
  const AD_KEYS = ["adPlacements", "playerAds", "adSlots", "adBreakHeartbeatParams"];
  const strip = (o) => {
    if (on() && o && typeof o === "object") {
      for (const k of AD_KEYS) if (k in o) delete o[k];
      if (o.playerResponse) strip(o.playerResponse);
    }
    return o;
  };
  try {
    let initial;
    Object.defineProperty(window, "ytInitialPlayerResponse", {
      configurable: true,
      get: () => initial,
      set: (v) => { initial = strip(v); },
    });
  } catch (_) {}
  const parse = JSON.parse;
  JSON.parse = function () {
    const r = parse.apply(this, arguments);
    try {
      if (r && typeof r === "object" && (r.adPlacements || r.playerAds || r.adSlots)) strip(r);
    } catch (_) {}
    return r;
  };
  const resJson = Response.prototype.json;
  Response.prototype.json = function () {
    return resJson.apply(this, arguments).then((d) => {
      try {
        if (d && typeof d === "object" && (d.adPlacements || d.playerAds || d.adSlots || d.playerResponse)) strip(d);
      } catch (_) {}
      return d;
    });
  };
  const nativeFetch = window.fetch;
  window.fetch = async function (input, init) {
    const res = await nativeFetch.apply(this, arguments);
    try {
      const url = typeof input === "string" ? input : input && input.url;
      if (on() && url && /\/youtubei\/v1\/(player|next)\b/.test(url)) {
        const data = await res.clone().json();
        strip(data);
        return new Response(JSON.stringify(data), { status: res.status, statusText: res.statusText, headers: res.headers });
      }
    } catch (_) {}
    return res;
  };

  /* 2. Hide ad containers (feed cards, banners, companions, "ad blocker" nag dialogs). */
  const css = `
    #masthead-ad, #player-ads, .video-ads, .ytp-ad-module, .ytp-ad-overlay-container,
    ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-banner-promo-renderer,
    ytd-statement-banner-renderer, ytd-display-ad-renderer, ytd-promoted-sparkles-web-renderer,
    ytd-promoted-video-renderer, ytd-companion-slot-renderer, ytd-action-companion-ad-renderer,
    ytd-player-legacy-desktop-watch-ads-renderer, ytd-brand-video-singleton-renderer,
    ytd-brand-video-shelf-renderer, ytd-merch-shelf-renderer, ytd-primetime-promo-renderer,
    ytd-rich-item-renderer:has(ytd-ad-slot-renderer), ytd-rich-section-renderer:has(ytd-statement-banner-renderer),
    ytd-rich-section-renderer:has(ytd-ad-slot-renderer),
    ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"],
    tp-yt-paper-dialog:has(ytd-enforcement-message-view-model), ytd-enforcement-message-view-model
    { display: none !important; }
    .ytp-ad-player-overlay, .ytp-ad-player-overlay-layout, .ytp-ad-image-overlay, .ytp-ad-text-overlay,
    .ytp-ad-preview-container, .ytp-ad-message-container, .ytp-ad-persistent-progress-bar-container,
    .ytp-ad-skip-button-container, .ytp-ad-survey, .ytp-ad-feedback-dialog-container
    { display: none !important; }
    .html5-video-player.ad-showing .html5-main-video,
    .html5-video-player.ad-interrupting .html5-main-video { opacity: 0 !important; }`;
  const style = document.createElement("style");
  style.textContent = css;
  const mount = () => (document.head || document.documentElement).appendChild(style);
  if (document.head || document.documentElement) mount();
  else document.addEventListener("DOMContentLoaded", mount, { once: true });

  /* 3. Skip any ad that still gets through, and put the player back as it was. */
  let saved = null; // user's own volume/speed while we fast-forward an ad
  const tick = () => {
    style.disabled = !on();
    if (!on()) return;
    const player = document.querySelector(".html5-video-player");
    const video = player && player.querySelector("video");
    if (player && video && player.classList.contains("ad-showing")) {
      if (!saved) saved = { muted: video.muted, rate: video.playbackRate };
      video.muted = true;
      video.playbackRate = 16;
      if (isFinite(video.duration) && video.duration > 0) video.currentTime = video.duration;
      document
        .querySelectorAll(".ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button__text")
        .forEach((b) => (b.closest("button") || b).click());
      document.querySelectorAll(".ytp-ad-overlay-close-button").forEach((b) => b.click());
    } else if (saved && video) {
      video.muted = saved.muted;
      video.playbackRate = saved.rate || 1;
      saved = null;
    }
    // "Ad blockers are not allowed" wall: close it and resume
    const wall = document.querySelector("ytd-enforcement-message-view-model");
    if (wall) {
      document.querySelectorAll("tp-yt-paper-dialog #dismiss-button, tp-yt-paper-dialog .yt-spec-button-shape-next").forEach((b) => b.click());
      if (video && video.paused && player && !player.classList.contains("ad-showing")) video.play().catch(() => {});
    }
  };
  setInterval(tick, 250);

  // React the moment an ad starts (class change on the player, or any media event) so nothing flashes.
  let queued = false;
  const kick = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => { queued = false; tick(); });
  };
  for (const ev of ["loadstart", "loadedmetadata", "durationchange", "play", "playing", "timeupdate", "canplay"]) {
    document.addEventListener(ev, tick, true);
  }
  const observe = () => {
    if (!document.documentElement) return setTimeout(observe, 20);
    new MutationObserver(kick).observe(document.documentElement, {
      attributes: true, attributeFilter: ["class"], subtree: true, childList: true,
    });
  };
  observe();
})();
