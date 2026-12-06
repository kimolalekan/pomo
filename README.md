# Pomo

A Pomodoro timer that lives in the macOS menu bar, built on gpui-kit.

## Install

Download the latest `.dmg` from [Releases](../../releases/latest), open it, and drag **Pomo** into Applications. Pomo has no Dock icon — look for the tomato in the menu bar.

The DMG contains a universal (Apple silicon + Intel) build and is ad-hoc signed, so the first launch needs **right-click → Open** (or System Settings → Privacy & Security → *Open Anyway*).

## Build

```
cargo run --release
```

To produce `Pomo.app` and `dist/Pomo-<version>-macos-<arch>.dmg`:

```
scripts/package-macos.sh              # native architecture
scripts/package-macos.sh --universal  # arm64 + x86_64
```

Releases are cut by pushing a tag: `git tag v0.1.0 && git push origin v0.1.0`. [`macos-release.yml`](.github/workflows/macos-release.yml) then builds the universal app on a macOS runner and attaches the DMG to the GitHub release.

- **Left-click** the menu bar icon to open the timer; click anywhere else or press Esc to hide it.
- **Right-click** for Start/Pause, Reset, Skip and Quit (there's no Dock icon, so Quit lives here).
- While a session runs or is paused, the time left shows next to the icon.

## Behaviour

- Focus → short break (5 min) → focus … after 4 focus sessions, a long break (15 min), then the cycle restarts. The dots track sessions in the current cycle.
- When a phase ends, a system sound plays and the popup opens. The next phase waits for you to press play.
- **Reset** restarts the current session; pressing it again on an untouched session clears the cycle.
- **Skip** moves to the next phase without counting the current one.
- The focus length menu changes the focus duration; if you're mid-focus it restarts that session at the new length.
- Keys in the popup: `space` play/pause, `r` reset, `s` or `→` skip, `esc` hide.

## Layout

| File | |
|---|---|
| `src/main.rs` | App setup, the `Controller` that owns the timer, tray and popup window |
| `src/timer.rs` | Timer state and phase logic (deadline-based, keeps running with the popup closed) |
| `src/popup.rs` | The popup UI: progress ring, controls, focus-length picker, light/dark palettes |
| `src/tray.rs` | Menu bar item via the `tray-icon` crate, and the procedurally drawn icon |

## Notes

- GPUI has no status-item API, so the menu bar item comes from `tray-icon`, which hooks into the NSApplication GPUI already runs. Its events are forwarded into GPUI over a channel.
- The popup is positioned from the status item's reported frame relative to the primary display. On a multi-monitor setup with mixed scale factors it may land slightly off on the secondary display.
- To ship as a `.app`, set `LSUIElement = true` in `Info.plist` so it never flashes a Dock icon at launch; `scripts/package-macos.sh` does this when it assembles the bundle.
