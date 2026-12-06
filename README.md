# Pomo

A Pomodoro timer that lives in the macOS menu bar, built on gpui-kit.

## Install

Download the latest `.dmg` from [Releases](../../releases/latest), open it, and drag **Pomo** into Applications. Pomo has no Dock icon — look for the Pomo mark in the menu bar.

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
- **Right-click** for Start/Pause, Skip, the long-focus option and Quit (there's no Dock icon, so Quit lives here).
- While a session runs or is paused, the time left shows next to the icon: `24m`, `Break 4m`, `Ready`, or nothing at the start of a cycle.

## Building the app

```
cargo install cargo-bundle
cargo bundle --release
```

The app lands in `target/release/bundle/osx/Pomo.app`. Its metadata comes from `[package.metadata.bundle]` in `Cargo.toml`; `packaging/Info.plist.ext` adds `LSUIElement`, so it runs from the menu bar with no Dock icon.

## Behaviour

- Two rhythms: **Standard** (25 min focus, 5 min break, 15 min long break) and **Long focus** (50 / 10 / 20). A long break follows every fourth focus session; the dots track sessions in the current cycle. The choice is remembered in `~/Library/Application Support/Pomo/rhythm`.
- Changing rhythm takes effect immediately if the current phase hasn't started, otherwise from the next phase, so a running session is never cut short or stretched.
- When focus ends the break starts by itself. When a break ends the next focus waits, paused, until you press play.
- **Reset** restarts the current phase; pressing it again on an untouched phase clears the cycle. **Skip** moves on without counting the current phase, and skipping into a break starts it.
- Focus pauses while the Mac sleeps or the screen locks, and stays paused until you resume it. Breaks keep counting in wall-clock time, so being away is resting.
- When a phase ends, Pomo posts a notification ("Focus done. Break started." / "Break over. Ready to focus."). It asks for notification permission the first time you press play; without a bundle (running `cargo run`) or without permission it plays the system chime instead. It never opens the popup by itself.
- Keys in the popup: `space` play/pause, `esc` hide.

## Layout

| File | |
|---|---|
| `src/main.rs` | App setup, the `Controller` that owns the timer, tray, popup and alerting |
| `src/timer.rs` | Timer state, rhythms, deadlines and the saved rhythm |
| `src/popup.rs` | The popup UI: progress ring, controls, cycle dots, light/dark palettes |
| `src/tray.rs` | Menu bar item via the `tray-icon` crate, and the embedded logo |
| `src/alerts.rs` | Phase-end notifications, falling back to the system chime |
| `src/system.rs` | Sleep and screen-lock notifications |

## Notes

- GPUI has no status-item API, so the menu bar item comes from `tray-icon`, which hooks into the NSApplication GPUI already runs. Its events are forwarded into GPUI over a channel.
- The popup is positioned from the status item's reported frame relative to the primary display. On a multi-monitor setup with mixed scale factors it may land slightly off on the secondary display.
- Focus deadlines use `std::time::Instant`, which on macOS is `CLOCK_UPTIME_RAW` and does not advance while the machine is asleep; breaks use wall-clock time.
- Notifications need a bundle identifier, so test them from `Pomo.app`, not `cargo run`.
