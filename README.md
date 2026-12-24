# vrcosc

Tools for driving the VRChat chatbox over OSC.

> **Disclaimer:** The code in this repository was mostly written by AI, but has been verified by a human.

| Project | What it is |
|---|---|
| [`vrcosc/`](vrcosc/README.md) | Desktop app (Rust + egui): a looping timeline of chatbox messages with `{{Variables}}` for time, system stats, heart rate and the current song |
| [`spotify-extension/`](spotify-extension/README.md) | Chrome extension that sends what's playing in the Spotify Web Player to the app |

```
Spotify Web Player ──(content script)──► extension service worker
        ──HTTP POST 127.0.0.1:9123──► vrcosc app ──OSC──► VRChat
```

The app is the server because a browser extension can't open a listening port.

## Build

```sh
cargo run --release   # from the repo root (Cargo workspace)
```

The extension needs no build step; see its README.
