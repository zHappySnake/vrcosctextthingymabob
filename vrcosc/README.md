# vrcosc: VRChat chatbox timeline

A small native app (Rust + egui) that drives the VRChat chatbox over OSC from a looping timeline.

## Run

```sh
cargo run --release
```

Turn on OSC in VRChat (Action Menu → Options → OSC → Enabled). The app sends to `127.0.0.1:9000` by default; you can change this under **Menu → Connection**.

## Using it

A short tour runs the first time you open the app. **Menu → Welcome tour** shows it again.

From top to bottom, the window shows:

- **The sky**, with the bubble as it is right now. It is lit while messages are going out and dark while they aren't.
- **The loop**, with every message as it reads right now. Its colour tells where its first live value comes from.
- **The text** of the message you picked.

Everything else is in a menu:

- **Menu**: add a message, undo and redo, loop length, *Send to VRChat* (turn it off to try a loop out without anyone seeing it), the OSC connection and [updates](#updates).
- **Insert**: every variable with its current value, emoji, and the setup for weather, heart rate and YTMDesktop.
- **Options**, or **right-click** a message: exact times, duplicate, delete, and hiding text that has no data.

Working with the loop:

- **Click** empty space to add a message. **Drag** it to move it, or drag its **edges** to resize it.
- There are two **layers**. The top one covers the bottom one, which is shaded where it's hidden. A message with nothing to say, for example because all its [optional text](#optional-text) is hidden, is drawn as an outline and covers nothing. Drag a message up or down to change its layer.
- Drag the **ruler** to scrub. Drag the **marker at the end** to change the loop length.
- **Ctrl+scroll** zooms, **scroll** pans while zoomed in, and **Show whole loop** in the menu zooms back out. Hold **Shift** while dragging to turn off 0.25 s snapping.

Writing a message:

- Type `{{` for a list of variables. Use the arrow keys and **Enter**, or click one. A misspelled variable is underlined.
- If it gets too long, the part VRChat would cut off is shown crossed out below it.
- VRChat's chatbox font doesn't have every emoji, so some may show as boxes in game.

| Key | Does |
|---|---|
| **Space** | Start or stop |
| **Home** | Back to the start |
| **Delete** | Delete the message |
| **Ctrl+D** | Duplicate it |
| **Ctrl+Z**, **Ctrl+Shift+Z** | Undo, redo |

Stopping, turning off *Send to VRChat*, or quitting clears the bubble in VRChat.

The project autosaves to `~/.config/vrcosc/project.json`.

## Updates

The app asks GitHub for the newest release when it starts and then once a day. If there is a newer version, an **Update** button appears below **Menu**. One click downloads it, puts it in place of the version you have, and restarts the app.

- The download is checked against the checksum GitHub lists for it. If anything fails, the version you have stays as it was.
- The app needs permission to replace its own file. If it's in a system folder, download the new version yourself.
- On macOS, the app has to be in Applications or another folder, not opened from the `.dmg`.
- The Chrome extension isn't updated with it. Get that from the [releases page](https://github.com/zHappySnake/vrcosctextthingymabob/releases).

**Menu → Updates** shows your version, checks right away, and turns the automatic check off.

## How sending works

- `/chatbox/input <text> True <notify>` goes out whenever the visible text changes. Messages are throttled to one every *Shortest gap* (default 1.5 s) because VRChat rate-limits the chatbox, so clips can't be shorter than 1.5 s.
- The current text is re-sent at the *Repeat every* interval (default 10 s) so the bubble doesn't fade.
- Text is cut to VRChat's limits of 144 characters and 9 lines, after variables are filled in.
- Sending runs on a background thread, so it keeps working while the window is minimized.

## Variables

Write `{{Name}}` in a clip. Stats are sampled once a second in the background.

| Variable | Example | Notes |
|---|---|---|
| `{{Time}}`, `{{Time12}}` | `14:05`, `2:05 PM` | Add a zone for another time zone: `{{Time\|Europe/Berlin}}` |
| `{{Date}}`, `{{Weekday}}` | `2026-11-29`, `Sunday` | Also accept `\|Zone` |
| `{{Weather}}`, `{{WeatherIcon}}`, `{{Condition}}` | `Overcast, 7°C`, `☁️`, `Overcast` | Set a location in the **Weather** tab of the Insert menu, or pick one per variable: `{{Temp\|Tokyo}}` |
| `{{Temp}}`, `{{FeelsLike}}`, `{{TempHigh}}`, `{{TempLow}}` | `7°C`, `4°C`, `7°C`, `1°C` | °C or °F, set in the Weather settings |
| `{{Humidity}}`, `{{Wind}}` | `86`, `6 km/h` | Humidity in % |
| `{{Sunrise}}`, `{{Sunset}}`, `{{WeatherPlace}}` | `07:57`, `15:54`, `Berlin, Germany` | Sun times are local to that place |
| `{{Heartbeat}}` | `72` | Heart rate in bpm. See [Heart rate](#heart-rate) |
| `{{TrackerBattery}}` | `78` | Average charge of your active SlimeVR trackers in %. See [SlimeVR trackers](#slimevr-trackers) |
| `{{TrackersActive}}`, `{{TrackersTotal}}` | `5`, `6` | SlimeVR trackers sending data, and all seen since the server started |
| `{{HMDBattery}}` | `64` | Charge of your VR headset in %. See [Headset battery](#headset-battery) |
| `{{Uptime}}` | `3h 12m` | Time since boot |
| `{{CPU}}`, `{{CPUTemp}}`, `{{CPUName}}` | `23`, `54`, `AMD Ryzen 5 5600X…` | Usage in %, temperature in °C |
| `{{RAMUsed}}`, `{{RAMFree}}`, `{{RAMTotal}}`, `{{RAMPercent}}` | `12.3`, `19.0`, `31.3`, `39` | GB, except `Percent` |
| `{{SwapUsed}}`, `{{SwapTotal}}`, `{{SwapPercent}}` | `0.5`, `8.0`, `6` | GB, except `Percent` |
| `{{GPU}}`, `{{GPUName}}` | `87`, `NVIDIA GeForce RTX 3060 Ti` | Usage in % |
| `{{CurrentSong}}` | `Rick Astley – Never Gonna Give You Up` | Needs the [Spotify extension](../spotify-extension/README.md) or [YTMDesktop](#ytmdesktop). Song variables are empty when nothing plays |
| `{{Song}}`, `{{Artist}}`, `{{Album}}` | | |
| `{{SongElapsed}}`, `{{SongLength}}`, `{{SongRemaining}}` | `1:23`, `3:45`, `2:22` | |
| `{{SongProgress}}`, `{{SongBar}}`, `{{SongStatus}}` | `37`, `━━━●──────`, `▶` | `{{SongBar\|20}}` for a longer bar (2 to 40) |
| `{{VRAMUsed}}`, `{{VRAMFree}}`, `{{VRAMTotal}}`, `{{VRAMPercent}}` | `5.1`, `2.9`, `8.0`, `64` | GB, except `Percent` |

Numbers have no units, to save chatbox characters. Write them yourself, for example `CPU {{CPU}}% · RAM {{RAMUsed}}/{{RAMTotal}} GB`.

- Time zones use IANA names such as `Europe/Berlin`, `America/New_York` or `UTC`. A misspelled zone stays as written so you can spot it.
- Weather comes from [Open-Meteo](https://open-meteo.com) (free, no key) and refreshes every 10 minutes. A location can be a city (`Berlin`), a city with a country or region to tell places apart (`Paris, US`, `Springfield, Illinois`), or coordinates (`52.52, 13.41`). Weather variables show `…` while loading and `N/A` if the place isn't found; the **Weather** tab of the Insert menu says why.
- With more than one GPU, the GPU stats use the one with the most VRAM. NVIDIA needs the proprietary driver (NVML); AMD works out of the box.
- A stat your system doesn't report, like a missing temperature sensor, shows `N/A`.

To add a variable, add a `VarInfo` entry with its source to `VARIABLES` in `src/template.rs` and a match arm in `lookup`, `song_var` or `live_stat`. An unknown variable is sent as written.

## Optional text

Put `[[` and `]]` around text to hide it while a variable inside has no data. `[[❤️ {{Heartbeat}} bpm]]` shows `❤️ 72 bpm`, or nothing at all without a heart rate. **Hide text if no data** under **Options** wraps the selected text.

- No data means the variable is empty, `N/A` or still loading (`…`). A `0` counts as data.
- With several variables in one section, all of them need data. Use a section for each to hide them separately: `[[❤️ {{Heartbeat}}]][[ 🔋 {{TrackerBattery}}%]]`.
- A line that only had hidden sections is removed, so no gap is left.
- Sections can span lines but can't be nested. Brackets without a known variable inside stay as written.

## Heart rate

`{{Heartbeat}}` shows your live heart rate over Bluetooth LE, for example `❤️ {{Heartbeat}} bpm`. With an Apple Watch, use the HeartCast app:

1. Make sure Bluetooth is running on this computer. On Linux: `sudo systemctl enable --now bluetooth` (needs `bluez`).
2. Open HeartCast on the watch and the iPhone and start broadcasting. Keep it open on the iPhone.
3. Open the **Heart rate** tab in the Insert menu. It connects by itself, and reconnects if the signal drops.

The app uses the standard Bluetooth Heart Rate service (`0x180D`), so chest straps and other broadcaster apps work too. It connects to the first sensor it finds. Without a reading for 30 seconds the variable shows `N/A`.

Building on Linux needs the D-Bus development files (`dbus` on Arch, `libdbus-1-dev` on Debian/Ubuntu).

## SlimeVR trackers

Start SlimeVR Server on this computer; the app finds it by itself. For example, `🔋 {{TrackerBattery}}% · {{TrackersActive}}/{{TrackersTotal}} trackers` shows `🔋 78% · 5/6 trackers`.

- An extension counts as its own tracker, as in SlimeVR, but shares its main tracker's battery in the average.
- A tracker that is asleep, switched off or out of range isn't active. It stays in the total until SlimeVR Server restarts. One that hasn't been switched on since the server started isn't in the total yet.
- SteamVR headsets, controllers and Vive trackers aren't counted.
- The variables show `N/A` while SlimeVR Server isn't running. `{{TrackerBattery}}` also does when no active tracker reports its charge.

## Headset battery

Start your VR runtime on this computer; the app finds it by itself. For example, `[[🥽 {{HMDBattery}}%]]` shows `🥽 64%`, or nothing outside VR.

- **SteamVR** works on Windows and on 64-bit Intel/AMD Linux. **WiVRn** and **Monado** work on Linux, if they are the active OpenXR runtime.
- The app never starts a runtime.
- The variable shows `N/A` while none is running, and for headsets that don't report a battery, such as wired ones.

## YTMDesktop

Song variables also work with [YTMDesktop](https://ytmdesktop.app), the YouTube Music desktop app:

1. In YTMDesktop's settings, under **Integrations**, turn on **Companion server** and **Enable companion authorization**.
2. In the **Music** tab of the Insert menu, click **Connect YTMDesktop**.
3. YTMDesktop asks whether to allow it. Check that both show the same code, and allow it within 30 seconds.

You only do this once; after that it connects by itself. The access token is stored in `~/.config/vrcosc/ytmdesktop-token`. **Disconnect YTMDesktop** deletes it; to revoke it as well, remove vrcosc from **Authorized companions** in YTMDesktop.

If Spotify and YTMDesktop both have a song, the one that is playing is shown, and Spotify if both are.

## Local API

The app listens on `127.0.0.1:9123` for the browser extension. It only accepts requests from browser extensions or local tools, never from web pages.

| Request | Does |
|---|---|
| `POST /v1/spotify` (JSON) | Set the current song: `title`, `artists`, `album`, `duration_ms`, `position_ms`, `playing`, `url` |
| `DELETE /v1/spotify` | Clear the song |
| `GET /v1/spotify` | Current song, with the position moved forward to now |
| `GET /v1/status` | Health check |

A song the extension stops updating is dropped after 90 seconds. The **Music** tab of the Insert menu shows the current song.

## Layout

| File | Purpose |
|---|---|
| `src/osc.rs` | OSC message encoder and UDP sender (no dependencies) |
| `src/model.rs` | Project, clips, settings, playback clock |
| `src/engine.rs` | Background OSC send loop |
| `src/template.rs` | `{{Variable}}` and `[[optional]]` rendering, chatbox limits |
| `src/api.rs` | Local HTTP API for the browser extension |
| `src/emoji.rs` | Emoji grid and insert-at-cursor helpers |
| `src/heart.rs` | Bluetooth LE heart rate receiver |
| `src/slimevr.rs` | SlimeVR Server client for tracker count and battery |
| `src/headset.rs` | Headset battery from SteamVR, WiVRn or Monado |
| `src/ytmdesktop.rs` | YTMDesktop companion server client |
| `src/music.rs` | Picks the current song from Spotify and YTMDesktop |
| `src/update.rs` | Checks GitHub for a newer version |
| `src/install.rs` | Downloads a release and replaces the app with it |
| `src/weather.rs` | Open-Meteo weather fetcher and cache |
| `src/sysstats.rs` | Background CPU / RAM / GPU sampler |
| `src/timeline.rs` | Timeline widget |
| `src/stage.rs` | Live bubble, Start and connection settings |
| `src/editor.rs` | Message text, its options, highlighting and suggestions |
| `src/palette.rs` | Insert menu: variables, emoji and source setup |
| `src/tour.rs` | Welcome tour |
| `src/theme.rs` | Colours, fonts and widget style |
| `src/app.rs` | Main window layout, shortcuts, undo, autosave |
| `fonts/` | Noto Sans, cut down to Latin, Greek and Cyrillic (SIL Open Font License) |
