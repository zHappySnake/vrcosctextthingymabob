// Reads "now playing" from the Spotify Web Player and hands it to the service worker,
// which forwards it to the VRCOSC app. Runs once a second.
//
// Sources, most reliable first:
//   - the player bar (data-testid attributes): title, one link per artist, position, length
//   - navigator.mediaSession, relayed by page-bridge.js: album, play state, and a fallback
//     for title/artist

(() => {
  const TICK_MS = 1000;
  const PAUSED_HEARTBEAT_MS = 10000;

  const $ = (sel) => document.querySelector(sel);
  const text = (el) => (el?.textContent || "").trim();

  // "1:23" or "1:02:03" (optionally "-2:22") -> ms
  function parseClock(s) {
    const m = /^(-)?(\d+(?::\d{1,2}){1,2})$/.exec((s || "").trim());
    if (!m) return null;
    const ms = m[2].split(":").reduce((acc, p) => acc * 60 + Number(p), 0) * 1000;
    return { ms, negative: !!m[1] };
  }

  // mediaSession as seen by page-bridge.js (this isolated script gets an empty one).
  function readMedia() {
    try {
      return JSON.parse(document.documentElement.dataset.vrcoscMedia || "null");
    } catch {
      return null;
    }
  }

  function readPlayState() {
    const ms = readMedia()?.state;
    if (ms === "playing") return true;
    if (ms === "paused") return false;
    // Fallback: the play/pause button is labelled with the action it will take.
    const label = $('[data-testid="control-button-playpause"]')?.getAttribute("aria-label") || "";
    return /pause/i.test(label);
  }

  function readTiming() {
    // The position label has 1 s precision; the slider's value only moves in 5 s steps,
    // but its max is the exact length in ms.
    const range = $('[data-testid="playback-progressbar"] input[type="range"]');
    const rangeMax = range && Number(range.max) > 0 ? Math.round(Number(range.max)) : null;
    const pos = parseClock(text($('[data-testid="playback-position"]')));
    const dur = parseClock(text($('[data-testid="playback-duration"]')));

    let position_ms = pos ? pos.ms : range ? Math.round(Number(range.value)) : null;
    let duration_ms = rangeMax ?? (dur && !dur.negative ? dur.ms : null);
    // The length label can be toggled to show remaining time ("-2:22").
    if (duration_ms == null && pos && dur?.negative) duration_ms = pos.ms + dur.ms;
    return { position_ms, duration_ms };
  }

  // Spotify renames these now and then; list newer selectors first.
  const WIDGET = '[data-testid="now-playing-widget-v2"], [data-testid="now-playing-widget"]';
  const BYLINE = '[data-testid="now-playing-widget-v2-byline"], [data-testid="context-item-info-subtitles"]';

  // Ads use their own testids in the player bar instead of context-item-link and the artist
  // byline (found in Spotify's player bundle, December 2026).
  const AD_MARKERS = [
    '[data-testid="context-item-info-ad-title"]',
    '[data-testid="context-item-info-ad-subtitle"]',
    '[data-testid="ad-countdown-timer"]',
  ].join(", ");

  function isAdPlaying() {
    const bar = $('[data-testid="now-playing-bar"]') || document;
    return !!bar.querySelector(AD_MARKERS);
  }

  function readSong() {
    const meta = readMedia();
    const widget = $(WIDGET);
    const titleEl =
      widget?.querySelector('[data-testid="context-item-link"], [data-testid="context-item-info-title"]') ||
      $('[data-testid="now-playing-bar"] [data-testid="context-item-link"]');

    const title = text(titleEl) || (meta?.title || "").trim();
    if (!title) return null;

    const byline = $(BYLINE);
    let artists = byline ? [...byline.querySelectorAll('a[href*="/artist/"]')].map(text).filter(Boolean) : [];
    if (!artists.length) artists = [...document.querySelectorAll('[data-testid="context-item-info-artist"]')].map(text).filter(Boolean);
    if (!artists.length && text(byline)) artists = [text(byline)];
    if (!artists.length && meta?.artist) artists = [meta.artist];

    const href = (titleEl?.closest("a") || titleEl?.querySelector("a"))?.getAttribute("href");

    return {
      title,
      artists: [...new Set(artists)],
      album: meta?.album || null,
      ...readTiming(),
      playing: readPlayState(),
      url: href ? new URL(href, location.origin).href : null,
    };
  }

  let lastKey = null;
  let lastSentAt = 0;
  let hadSong = false;

  function send(msg) {
    try {
      chrome.runtime.sendMessage(msg).catch(() => {});
    } catch {
      // The extension was reloaded or removed; this copy of the script is orphaned.
      clearInterval(timer);
    }
  }

  function tick() {
    if (isAdPlaying()) {
      // Hide the song during ads rather than showing the advertiser as "now playing".
      if (lastKey !== "ad") send({ type: "clear", reason: "ad" });
      hadSong = false;
      lastKey = "ad";
      return;
    }
    const song = readSong();
    if (!song) {
      if (hadSong) send({ type: "clear" });
      hadSong = false;
      lastKey = null;
      return;
    }
    hadSong = true;
    // While playing, position changes every tick, so send every tick. While paused,
    // send on any change plus an occasional heartbeat so the app knows we're alive.
    const key = JSON.stringify(song);
    const now = Date.now();
    if (song.playing || key !== lastKey || now - lastSentAt >= PAUSED_HEARTBEAT_MS) {
      send({ type: "song", song });
      lastKey = key;
      lastSentAt = now;
    }
  }

  const timer = setInterval(tick, TICK_MS);
  tick();
})();
