# vrcosc: VRChat chatbox timeline

A small native app (Rust + egui) that drives the VRChat chatbox over OSC from a looping timeline.

## Run

```sh
cargo run --release
```

Turn on OSC in VRChat (Action Menu → Options → OSC → Enabled). The app sends to `127.0.0.1:9000` by default; you can change this under **OSC settings**.

## Using it

- **Double-click** empty timeline space to add a clip. **Drag** a clip to move it, or drag its **edges** to resize it.
- The timeline has two **layers**. The top one takes priority; wherever it's empty, the bottom one shows. A clip whose text comes out blank, for example because all its [optional text](#optional-text) is hidden, counts as empty too. Drag a clip up or down to change its layer.
- Drag the **ruler** to scrub. Drag the **yellow marker** to change the loop length.
- **Scroll** to pan, **Ctrl+scroll** to zoom, hold **Shift** while dragging to turn off 0.25 s snapping.
- Click **😀 Emoji** above the clip text to open the emoji picker. Search by name ("cat", "thumbsup") or browse by category; recently used emoji get their own tab. Emoji and variables are inserted at the text cursor. VRChat's chatbox font doesn't have every emoji, so some may show as boxes in game.
- **Space** plays or pauses, **Home** jumps to the start, **Delete** removes the selected clip.
- Pausing, unchecking *Send OSC*, or quitting clears the bubble in VRChat.

The project autosaves to `~/.config/vrcosc/project.json`.

## How sending works

- `/chatbox/input <text> True <notify>` goes out whenever the visible text changes. Messages are throttled to one every *Min interval* (default 1.5 s) because VRChat rate-limits the chatbox, so clips can't be shorter than 1.5 s.
- The current text is re-sent every *Keepalive* seconds so the bubble doesn't fade.
- Text is cut to VRChat's limits of 144 characters and 9 lines, after variables are filled in.
- Sending runs on a background thread, so it keeps working while the window is minimized.

## Variables

Write `{{Name}}` in a clip. Stats are sampled once a second in the background.

| Variable | Example | Notes |
|---|---|---|
| `{{Time}}`, `{{Time12}}` | `14:05`, `2:05 PM` | Add a zone for another time zone: `{{Time\|Europe/Berlin}}` |
| `{{Date}}`, `{{Weekday}}` | `2026-11-29`, `Sunday` | Also accept `\|Zone` |
| `{{Weather}}`, `{{WeatherIcon}}`, `{{Condition}}` | `Overcast, 7°C`, `☁️`, `Overcast` | Set a location under **Weather** in the side panel, or pick one per variable: `{{Temp\|Tokyo}}` |
| `{{Temp}}`, `{{FeelsLike}}`, `{{TempHigh}}`, `{{TempLow}}` | `7°C`, `4°C`, `7°C`, `1°C` | °C or °F, set in the Weather settings |
| `{{Humidity}}`, `{{Wind}}` | `86`, `6 km/h` | Humidity in % |
| `{{Sunrise}}`, `{{Sunset}}`, `{{WeatherPlace}}` | `07:57`, `15:54`, `Berlin, Germany` | Sun times are local to that place |
| `{{Heartbeat}}` | `72` | Heart rate in bpm. See [Heart rate](#heart-rate) |
| `{{TrackerBattery}}` | `78` | Average charge of your active SlimeVR trackers in %. See [SlimeVR trackers](#slimevr-trackers) |
| `{{TrackersActive}}`, `{{TrackersTotal}}` | `5`, `6` | SlimeVR trackers sending data, and all seen since the server started |
| `{{Uptime}}` | `3h 12m` | Time since boot |
| `{{CPU}}`, `{{CPUTemp}}`, `{{CPUName}}` | `23`, `54`, `AMD Ryzen 5 5600X…` | Usage in %, temperature in °C |
| `{{RAMUsed}}`, `{{RAMFree}}`, `{{RAMTotal}}`, `{{RAMPercent}}` | `12.3`, `19.0`, `31.3`, `39` | GB, except `Percent` |
| `{{SwapUsed}}`, `{{SwapTotal}}`, `{{SwapPercent}}` | `0.5`, `8.0`, `6` | GB, except `Percent` |
| `{{GPU}}`, `{{GPUName}}` | `87`, `NVIDIA GeForce RTX 3060 Ti` | Usage in % |
| `{{CurrentSong}}` | `Rick Astley – Never Gonna Give You Up` | Needs the [Spotify extension](../spotify-extension/README.md). Song variables are empty when nothing plays |
| `{{Song}}`, `{{Artist}}`, `{{Album}}` | | |
| `{{SongElapsed}}`, `{{SongLength}}`, `{{SongRemaining}}` | `1:23`, `3:45`, `2:22` | |
| `{{SongProgress}}`, `{{SongBar}}`, `{{SongStatus}}` | `37`, `━━━●──────`, `▶` | `{{SongBar\|20}}` for a longer bar (2 to 40) |
| `{{VRAMUsed}}`, `{{VRAMFree}}`, `{{VRAMTotal}}`, `{{VRAMPercent}}` | `5.1`, `2.9`, `8.0`, `64` | GB, except `Percent` |

Numbers have no units, to save chatbox characters. Write them yourself, for example `CPU {{CPU}}% · RAM {{RAMUsed}}/{{RAMTotal}} GB`.

- Time zones use IANA names such as `Europe/Berlin`, `America/New_York` or `UTC`. A misspelled zone stays as written so you can spot it.
- Weather comes from [Open-Meteo](https://open-meteo.com) (free, no key) and refreshes every 10 minutes. A location can be a city (`Berlin`), a city with a country or region to tell places apart (`Paris, US`, `Springfield, Illinois`), or coordinates (`52.52, 13.41`). Weather variables show `…` while loading and `N/A` if the place isn't found; the Weather panel says why.
- With more than one GPU, the GPU stats use the one with the most VRAM. NVIDIA needs the proprietary driver (NVML); AMD works out of the box.
- A stat your system doesn't report, like a missing temperature sensor, shows `N/A`.

To add a variable, add a `VarInfo` entry to `VARIABLES` in `src/template.rs` and a match arm in `lookup`, `song_var` or `live_stat`. An unknown variable is sent as written.

## Optional text

Put `[[` and `]]` around text to hide it while a variable inside has no data. `[[❤️ {{Heartbeat}} bpm]]` shows `❤️ 72 bpm`, or nothing at all without a heart rate. The **[[ ]] Optional** button above the clip text wraps the selected text.

- No data means the variable is empty, `N/A` or still loading (`…`). A `0` counts as data.
- With several variables in one section, all of them need data. Use a section for each to hide them separately: `[[❤️ {{Heartbeat}}]][[ 🔋 {{TrackerBattery}}%]]`.
- A line that only had hidden sections is removed, so no gap is left.
- Sections can span lines but can't be nested. Brackets without a known variable inside stay as written.

## Heart rate

`{{Heartbeat}}` shows your live heart rate over Bluetooth LE, for example `❤️ {{Heartbeat}} bpm`. With an Apple Watch, use the HeartCast app:

1. Make sure Bluetooth is running on this computer. On Linux: `sudo systemctl enable --now bluetooth` (needs `bluez`).
2. Open HeartCast on the watch and the iPhone and start broadcasting. Keep it open on the iPhone.
3. Open **Heart rate** in the side panel. It connects by itself, and reconnects if the signal drops.

The app uses the standard Bluetooth Heart Rate service (`0x180D`), so chest straps and other broadcaster apps work too. It connects to the first sensor it finds. Without a reading for 30 seconds the variable shows `N/A`.

Building on Linux needs the D-Bus development files (`dbus` on Arch, `libdbus-1-dev` on Debian/Ubuntu).

## SlimeVR trackers

Start SlimeVR Server on this computer; the app finds it by itself. For example, `🔋 {{TrackerBattery}}% · {{TrackersActive}}/{{TrackersTotal}} trackers` shows `🔋 78% · 5/6 trackers`.

- An extension counts as its own tracker, as in SlimeVR, but shares its main tracker's battery in the average.
- A tracker that is asleep, switched off or out of range isn't active. It stays in the total until SlimeVR Server restarts. One that hasn't been switched on since the server started isn't in the total yet.
- SteamVR headsets, controllers and Vive trackers aren't counted.
- The variables show `N/A` while SlimeVR Server isn't running. `{{TrackerBattery}}` also does when no active tracker reports its charge.

## Local API

The app listens on `127.0.0.1:9123` for the browser extension. It only accepts requests from browser extensions or local tools, never from web pages.

| Request | Does |
|---|---|
| `POST /v1/spotify` (JSON) | Set the current song: `title`, `artists`, `album`, `duration_ms`, `position_ms`, `playing`, `url` |
| `DELETE /v1/spotify` | Clear the song |
| `GET /v1/spotify` | Current song, with the position moved forward to now |
| `GET /v1/status` | Health check |

A song the extension stops updating is dropped after 90 seconds. The side panel shows whether the extension is connected.

## Layout

| File | Purpose |
|---|---|
| `src/osc.rs` | OSC message encoder and UDP sender (no dependencies) |
| `src/model.rs` | Project, clips, settings, playback clock |
| `src/engine.rs` | Background OSC send loop |
| `src/template.rs` | `{{Variable}}` and `[[optional]]` rendering, chatbox limits |
| `src/api.rs` | Local HTTP API for the browser extension |
| `src/emoji.rs` | Emoji picker and insert-at-cursor helper |
| `src/heart.rs` | Bluetooth LE heart rate receiver |
| `src/slimevr.rs` | SlimeVR Server client for tracker count and battery |
| `src/weather.rs` | Open-Meteo weather fetcher and cache |
| `src/sysstats.rs` | Background CPU / RAM / GPU sampler |
| `src/timeline.rs` | Timeline widget |
| `src/app.rs` | Main window, clip editor, preview, autosave |
