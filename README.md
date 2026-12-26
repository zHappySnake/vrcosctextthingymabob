# vrcosc

Tools for driving the VRChat chatbox over OSC.

> **Disclaimer:** The code in this repository was mostly written by AI, but has been verified by a human.

| Project | What it is |
|---|---|
| [`vrcosc/`](vrcosc/README.md) | Desktop app (Rust + egui): a looping timeline of chatbox messages with `{{Variables}}` for time, system stats, heart rate, SlimeVR trackers, headset battery and the current song (Spotify or YTMDesktop) |
| [`spotify-extension/`](spotify-extension/README.md) | Chrome extension that sends what's playing in the Spotify Web Player to the app |

```
Spotify Web Player ──(content script)──► extension service worker
        ──HTTP POST 127.0.0.1:9123──► vrcosc app ──OSC──► VRChat
```

The app is the server because a browser extension can't open a listening port.

## Download

Get the latest version from the [releases page](https://github.com/zHappySnake/vrcosctextthingymabob/releases).

| System | File |
|---|---|
| Windows | `windows-x86_64` for most PCs, `windows-x86` for 32-bit, `windows-arm64` for ARM |
| Linux | `linux-x86_64` or `linux-arm64`. Needs glibc 2.35 or newer and `libdbus` |
| macOS 11 or newer | `macos-universal.dmg`, for Intel and Apple Silicon |
| Chrome | `vrcosc-spotify-extension`. Unzip it, then follow [its README](spotify-extension/README.md) |

To install:

- **Windows**: unzip and run `install.exe`. It adds vrcosc to the Start menu. Uninstall it like any other app, in Windows' settings.
- **Linux**: extract and run `./install.sh`. It adds vrcosc to your app menu and `~/.local/bin`. `./uninstall.sh` removes it.
- **macOS**: open the `.dmg` and drag VRCOSC onto Applications. To uninstall, move it to the Trash.

Windows and Linux don't ask for administrator rights, and uninstalling keeps your messages and settings. On both you can also run `vrcosc` from the unpacked folder without installing it.

After that, the app [updates itself](vrcosc/README.md#updates) when you click **Update**.

The apps aren't signed with a paid certificate, so Windows SmartScreen and macOS Gatekeeper warn on first start. On macOS, allow it under **System Settings → Privacy & Security**.

## Build

```sh
cargo run --release   # from the repo root (Cargo workspace)
```

The extension needs no build step; see its README.

## Test

```sh
cargo test
node --test spotify-extension/tests/*.test.js
```

GitHub Actions runs both on every push.

## Release

1. Set the same version in `vrcosc/Cargo.toml` and `spotify-extension/manifest.json`, run `cargo check` to update `Cargo.lock`, and commit.
2. Tag it and push the tag: `git tag v0.1.0 && git push origin v0.1.0`

GitHub Actions then tests and builds every platform and publishes the release. To try the builds without publishing, run the **Release** workflow by hand.
