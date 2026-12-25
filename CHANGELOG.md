# Changelog

All notable changes to Notch are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.8.0] - 2026-12-25

### Added
- **Meeting countdown.** Connect a calendar with its private iCal link (Google, Outlook, iCloud and others): copy the link, then click Calendar in Settings → More. The notch announces a meeting ten minutes ahead, counts down the last two, and joins Google Meet, Zoom, Teams, Webex, Whereby or Jitsi with one click. The next meeting also sits on top of the Tasks tab.
- **Live activities for scripts.** `notch live "Build" 40`, `notch done "Build"` and `notch fail "Build"` show progress, success or failure in the closed notch, from any script or program.
- **Repeating reminders.** End a task with `every day 09:30`, `every weekday 09:30` or `every mon 9am`. Indonesian works too: `tiap hari jam 7.00`, `setiap hari kerja 16:00`.
- Reminders have buttons: mark as done, or ring again in 10 minutes.
- Settings has a second page with switches for the calendar, downloads, scripts and the equalizer.

### Changed
- Hovering a reminder keeps it on screen instead of opening the notch, so its buttons can be used. Click beside them to open it.
- "Reset" in Settings keeps the calendar link.

## [0.7.0] - 2026-12-25

### Added
- **Liquid motion.** The panel bows as it opens, the pill swells under the cursor, and a second activity pinches off into its own bubble like a drop.
- **A real equalizer.** The bars follow the sound your PC is playing instead of a fixed animation. Turn it off with `audio_reactive = false`.
- **Cover light.** The Music tab glows in the colors of the album cover and breathes with the bass. Covers turn over when the track changes.
- **Sung lyrics.** The current line fills with light as it is sung, in the pill and in the panel.
- **Download pill.** A finished download appears in the closed notch: open it, drag it out, or add it to the Shelf. Programs are shown in their folder, never run. Turn it off with `download_pill = false`.
- Sparks when a Focus session or a task is finished.
- Notch keeps its motion plain when "Animation effects" is off in Windows.

### Fixed
- The cover and equalizer no longer flash each time the lyric line changes.

## [0.6.1] - 2026-12-25

### Changed
- Animations follow the monitor's refresh rate instead of stopping at about 64 fps. On a 180 Hz display the panel now opens at about 177 fps.
- Release builds use `opt-level = 3`. Drawing the open panel takes about 5 ms instead of 30 ms, for a binary that is 0.3 MB larger.

## [0.6.0] - 2026-10-30

### Added
- Hover delay (`hover_delay_ms = 120` in `config.toml`) so sweeping past the notch toward browser tabs does not accidentally open it.
- Pressing `Esc` collapses the open notch from anywhere.
- Pin button in the header and `Win + Alt + P` shortcut to keep the notch open while working.
- Configurable global toggle shortcut (`toggle_hotkey = "Win+Alt+N"` in `config.toml`).
- Middle-click on the closed media notch to immediately play or pause without opening the panel.
- Expressive idle eyes that glance toward the cursor, smile (`^ ^`) when a task or Pomodoro finishes, and grow sleepy after 5 minutes of inactivity.
- Optional **Clips** tab (off by default in Settings) keeping your last 30 copied text items in memory only, with URL/code badges and click-to-copy.
- GitHub Actions CI workflow (`clippy` and tests on every push and PR) and tag-version verification on release.

### Fixed
- Tray icon is automatically restored when Windows Explorer restarts (`TaskbarCreated`).
- Typing or pasting emoji (UTF-16 surrogate pairs) into tasks now works.
- CJK lyrics and long unbroken strings now wrap by character when a single word exceeds the column width.
- Clipboard UTF-16 reads are bounded by `GlobalSize`, and update URLs are validated against the official repository prefix before opening.

## [0.5.1] - 2026-10-28

### Added
- Typing a task that ends with a time now shows a bell, tints the time in the accent color, and adds a return button you can click instead of pressing Enter.
- Times like `9pm`, `9:30am` and `12:30pm` are recognized as reminders.
- Characters missing from Segoe UI (Chinese, Japanese, Korean, Thai, symbols, emoji) now render through system fallback fonts instead of empty boxes.
- Launch film and an animated demo in the README.

### Changed
- Shelf drag-in ripples now radiate from the notch outline instead of from inside it.
- Reminders ring an accent-colored bell and show their time on the right.
- Dotted times (`15.30`) only count as reminders after `at`, `jam`, `pukul` or `@`, so text like "Version 2.10" stays plain.

### Fixed
- `state.txt` and `config.toml` are written atomically, so a crash or power loss can no longer truncate tasks, Shelf items or settings.
- An unreadable `config.toml` is kept as `config.toml.bad` instead of being overwritten by defaults on the next settings change.
- Out-of-range sizes in `config.toml` are clamped instead of breaking rendering.
- A non-ASCII accent color no longer crashes the app.
- The notch now auto-closes after being opened with `Win + Alt + N` or from the tray.
- Turning off sound effects also silences timer and reminder alerts.
- Lyrics from the previous track can no longer appear on the next one.
- Lyrics and update requests give up after 10 seconds instead of hanging.
- Pre-releases such as `0.6.0-rc1` are no longer offered as updates over `0.6.0`.
- A fullscreen app on another monitor no longer hides the notch.

### Performance
- Camera and microphone status is checked every 3 seconds instead of every second.
- CPU and RAM usage are only sampled while the notch is open.
- The drawing canvas is reused between frames instead of being reallocated.

## [0.5.0] - 2026-10-28

### Added
- First-run welcome: an animated pill with eyes and short guide tips.
- In-notch Settings tab for tabs, dimensions, accent color, sound, hover-to-open, fullscreen hiding and autostart, with a one-click reset to defaults.
- Hover micro-player with playback controls in the closed notch.
- Split "satellite" bubble when music and the Focus timer run at the same time.
- Scroll over the notch to change volume, and scrub media.
- Subtle sound effects for interactions.
- Glowing progress line along the bottom rim for the timer and media.
- Cursor-following highlight on the glass rim.
- Pulsing underglow while music plays.
- Shelf expands when you drag a file toward it, with pulsing ripples.

### Changed
- The accent color now applies to the Focus ring, countdown and alert.
- Snappier spring animations.
- Official Notch logo for the tray icon.

### Fixed
- The rectangular blur halo around the open notch's corners is gone.
- The add-task bar now sits clear of the bottom curve.
- Missing-glyph boxes in the welcome text.
- The volume HUD shows in the header when scrolling while the notch is open.

## [0.4.1] - 2026-10-28

### Changed
- The volume HUD now uses Core Audio notifications instead of a low-level keyboard hook.

## [0.4.0] - 2026-10-27

### Added
- Global shortcut `Win + Alt + N` to open and close the notch.
- System tray icon with a menu and click-to-toggle.
- Privacy indicator: a dot when the webcam or microphone is in use.
- CPU and RAM usage in the open notch header.
- Multi-monitor support.
- `config.toml` for notch dimensions, auto-close timing, enabled tabs and a custom accent color.
- Update checker that points to new GitHub releases.
- WinGet package: `winget install KrisnaSantosa15.notch`.
- AGPL-3.0 license.

### Fixed
- The notch was sometimes hidden when no fullscreen app was running.
- Privacy indicator state detection and dot visibility.

## [0.3.0] - 2026-10-27

First public release.

### Added
- Closed notch with live activities: blinking eyes when idle, artwork and equalizer while music plays, the current lyric line, the Focus countdown, task reminders, and short HUDs for volume, Caps Lock, charging and keyboard layout.
- Open notch with frosted glass and four tabs:
  - **Music:** artwork, controls, and a seekable progress bar.
  - **Focus:** Pomodoro timer with 5, 15, 25 and 45 minute presets.
  - **Shelf:** drag files in and out. Files are never copied.
  - **Tasks:** to-do list where a trailing time becomes a reminder.
- Synced lyrics from LRCLIB, fetched only when lyrics are turned on. Click a line to jump to it.
- Auto-hide during games, fullscreen video and presentations.
- Start with Windows.

[0.8.0]: https://github.com/KrisnaSantosa15/notch/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/KrisnaSantosa15/notch/compare/v0.6.1...v0.7.0
[0.6.1]: https://github.com/KrisnaSantosa15/notch/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/KrisnaSantosa15/notch/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/KrisnaSantosa15/notch/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/KrisnaSantosa15/notch/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/KrisnaSantosa15/notch/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/KrisnaSantosa15/notch/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/KrisnaSantosa15/notch/releases/tag/v0.3.0
