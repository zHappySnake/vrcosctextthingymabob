const API = "http://127.0.0.1:9123/v1";
const $ = (id) => document.getElementById(id);

function clock(ms) {
  if (ms == null) return "?";
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

function setStatus(dot, textEl, state, msg) {
  dot.className = `dot ${state}`;
  textEl.textContent = msg;
}

async function checkApp() {
  try {
    const res = await fetch(`${API}/status`, { cache: "no-store" });
    const info = await res.json();
    setStatus($("appDot"), $("appText"), "ok", `VRCOSC app connected (v${info.version})`);
  } catch {
    setStatus($("appDot"), $("appText"), "bad", "VRCOSC app not reachable on port 9123. Is it running?");
  }
}

async function render() {
  const s = await chrome.storage.session.get(null);
  const { enabled = true } = await chrome.storage.local.get("enabled");
  $("enabled").checked = enabled;

  const fresh = s.updatedAt && Date.now() - s.updatedAt < 15000;
  if (!s.spotifyTabId) {
    setStatus($("tabDot"), $("tabText"), "warn", "No Spotify tab yet. Open open.spotify.com (reload it if it was already open).");
  } else if (s.ad) {
    setStatus($("tabDot"), $("tabText"), "warn", "Ad playing. The song is hidden in the chatbox until it ends.");
  } else if (!s.song) {
    setStatus($("tabDot"), $("tabText"), "warn", "Spotify tab found, nothing playing.");
  } else {
    setStatus($("tabDot"), $("tabText"), fresh ? "ok" : "warn",
      fresh ? "Reading the Spotify tab." : "Spotify tab hasn't reported in a while (paused in background?).");
  }

  const song = s.song;
  $("song").hidden = !song;
  if (song) {
    $("songTitle").textContent = `${song.playing ? "▶" : "⏸"} ${song.title}`;
    $("songArtist").textContent = song.artists.join(", ") + (song.album ? ` · ${song.album}` : "");
    $("songTime").textContent = `${clock(song.position_ms)} / ${clock(song.duration_ms)}`;
  }

  $("error").hidden = !(s.error && enabled);
  $("error").textContent = s.error ? `Last send failed: ${s.error}` : "";
  $("raw").textContent = song ? JSON.stringify(song, null, 2) : "nothing yet";
}

$("enabled").addEventListener("change", (e) => chrome.storage.local.set({ enabled: e.target.checked }));
chrome.storage.onChanged.addListener(render);

checkApp();
render();
setInterval(checkApp, 3000);
