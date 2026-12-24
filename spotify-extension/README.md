# VRCOSC Spotify Bridge (Chrome extension)

Reads the song playing in the Spotify Web Player (open.spotify.com) and sends it to the
[vrcosc app](../vrcosc/README.md), which fills in `{{CurrentSong}}`, `{{SongBar}}` and the other song variables.

## Install

1. Open `chrome://extensions` and turn on **Developer mode**.
2. Click **Load unpacked** and pick this `spotify-extension` folder.
3. Start the vrcosc app, then open (or reload) open.spotify.com and play something.
4. Click the extension's icon to check it: both dots should be green and the song should show.

After editing the extension, click the reload icon on its card in `chrome://extensions`, then reload the Spotify tab.

## How it works

| File | Purpose |
|---|---|
| `content.js` | Runs in the Spotify tab. Once a second it reads the title, artists, position and length from the player bar, and the album and play state from `page-bridge.js` |
| `page-bridge.js` | Runs in the page's own JS world, where `navigator.mediaSession` holds Spotify's metadata (the extension's isolated script sees an empty one), and copies it to a `data-vrcosc-media` attribute on `<html>` |
| `background.js` | Service worker. Forwards each update to `POST http://127.0.0.1:9123/v1/spotify`, and sends `DELETE` when the Spotify tab closes, nothing is playing, or the bridge is switched off |
| `popup.html`, `popup.js` | Status: whether the app is reachable, whether a Spotify tab is reporting, the current song and the raw data sent |

During an ad the extension clears the song, so `{{CurrentSong}}` and the other song variables are empty until music resumes. It spots ads by the `context-item-info-ad-title`, `context-item-info-ad-subtitle` and `ad-countdown-timer` markers Spotify puts in the player bar.

While a song plays the tab sends an update every second. While paused it sends one on any change and every 10 seconds; Chrome may slow that down to about once a minute for a hidden tab, so the app keeps a paused song for 90 seconds.

## Limits

- Only the Spotify **Web Player** in Chrome (or another Chromium browser). The desktop Spotify app isn't covered.
- Spotify changes its page from time to time. If the song stops showing, open the popup's "Data sent to the app" section to see what's missing; the selectors are in `WIDGET`, `BYLINE`, `readSong` and `readTiming` in `content.js`. As of December 2026 the player bar uses `now-playing-widget-v2`, `now-playing-widget-v2-byline` (one link per artist), `context-item-link`, `playback-position`, `playback-duration` and `playback-progressbar`.
- The app's port is fixed at 9123.
