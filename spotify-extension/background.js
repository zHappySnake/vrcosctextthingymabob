// Forwards songs from the Spotify tab to the VRCOSC app's local API.
// Content scripts on https pages can't reliably reach http://127.0.0.1, but the
// service worker can thanks to host_permissions.

const API = "http://127.0.0.1:9123/v1";

// Tab that last reported a song, so closing it clears the chatbox.
let spotifyTabId = null;

async function isEnabled() {
  const { enabled = true } = await chrome.storage.local.get("enabled");
  return enabled;
}

async function report(patch) {
  await chrome.storage.session.set({ ...patch, updatedAt: Date.now() });
}

async function call(method, body) {
  try {
    const res = await fetch(`${API}/spotify`, {
      method,
      headers: body ? { "Content-Type": "application/json" } : undefined,
      body: body ? JSON.stringify(body) : undefined,
    });
    if (!res.ok) throw new Error(`HTTP ${res.status}: ${await res.text()}`);
    await report({ ok: true, error: null, lastOkAt: Date.now() });
  } catch (e) {
    await report({ ok: false, error: String(e?.message || e) });
  }
}

chrome.runtime.onMessage.addListener((msg, sender) => {
  if (sender.id !== chrome.runtime.id || !sender.tab) return;
  (async () => {
    spotifyTabId = sender.tab.id;
    await chrome.storage.session.set({ spotifyTabId });
    if (msg.type === "song") {
      await report({ song: msg.song, ad: false });
      if (await isEnabled()) await call("POST", msg.song);
    } else if (msg.type === "clear") {
      await report({ song: null, ad: msg.reason === "ad" });
      if (await isEnabled()) await call("DELETE");
    }
  })();
});

chrome.tabs.onRemoved.addListener(async (tabId) => {
  // The worker may have restarted since the last message, so check storage too.
  const stored = (await chrome.storage.session.get("spotifyTabId")).spotifyTabId;
  if (tabId !== spotifyTabId && tabId !== stored) return;
  spotifyTabId = null;
  await chrome.storage.session.remove("spotifyTabId");
  await report({ song: null, ad: false });
  await call("DELETE");
});

// Turning the bridge off clears the song in the app right away.
chrome.storage.onChanged.addListener((changes, area) => {
  if (area === "local" && changes.enabled && changes.enabled.newValue === false) call("DELETE");
});
