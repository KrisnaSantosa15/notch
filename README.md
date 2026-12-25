<p align="center">
  <img src="assets/notch-banner.jpg" alt="Notch Banner" width="100%" />
</p>

<h1 align="center">Notch</h1>

<p align="center">
  <a href="https://github.com/KrisnaSantosa15/notch/releases/latest"><img src="https://img.shields.io/github/v/release/KrisnaSantosa15/notch?style=flat-square&color=3B82F6" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-0078D6?style=flat-square" alt="Platform" />
  <img src="https://img.shields.io/badge/License-AGPL%20v3-green?style=flat-square" alt="License: AGPL v3" />
  <a href="https://github.com/microsoft/winget-pkgs/tree/master/manifests/k/KrisnaSantosa15/notch"><img src="https://img.shields.io/badge/WinGet-KrisnaSantosa15.notch-0078D6?style=flat-square" alt="WinGet Package" /></a>
</p>

<p align="center">
  <b>MacBook-like Dynamic Island & Notch for Windows 10/11.</b><br>
  Built with native Win32 and tiny-skia in Rust. Zero web engine, ~1.4 MB binary, ~40 MB RAM, and 0% CPU idle.
</p>

---

## Demo

<p align="center">
  <a href="https://youtu.be/evf-Ct_pw5A" target="_blank">
    <img src="assets/notch-demo.webp" alt="Notch morphing through Music, Lyrics, Focus, Shelf and Tasks" width="100%" />
  </a>
  <br>
  <sub>Click to watch the full 22-second launch film on YouTube (1080p, with sound).</sub>
</p>

| Music with Lyrics | Settings |
| :---: | :---: |
| ![Music with Lyrics](promo/images/music-with-lyrics.png) | ![Settings](promo/images/settings.png) |

## Features

- **Dynamic Island (Closed Notch)**:
  - **Ambient Media**: Live music visualizer, album art, and synchronized scrolling lyrics.
  - **Focus Timer**: Pomodoro countdown ring with glowing bottom-rim progress.
  - **Meeting Countdown**: Announces the next meeting from your calendar and joins Meet, Zoom, Teams and others with one click.
  - **Live Activities**: Any script can show its progress in the notch ([how](#live-activities-for-scripts)).
  - **Downloads**: A finished download appears in the notch, ready to open, drag out or keep on the Shelf.
  - **Satellite Bubble**: Detached island bubble when timer and music run concurrently.
  - **Quick HUD**: Instant volume, Caps Lock, battery status, and hardware privacy dots (camera/mic).
  - **Ambient Underglow**: Soft diffused aurora glow matching album art colors during playback.

- **Interactive Modules (Open Notch)**:
  - **Music**: Track info, playback controls, seekbar, and synchronized line-tap lyrics ([LRCLIB](https://lrclib.net)).
  - **Focus**: Pomodoro countdown (15/25/45/60 min) with live finish estimation and accent color matching.
  - **Shelf**: Staging ground for dragging files onto the notch and retrieving them later.
  - **Tasks**: Quick to-do list with natural time parsing (`Stand-up 09:30`, `Stand-up every weekday 09:30`), snooze and overdue alerts.
  - **Settings**: In-app controls for theme accents, tab visibility, system behaviors, and reset to defaults.

- **Engineering**:
  - **Spring Physics**: Critically damped physics without rubbery overshoot.
  - **Specular Rim Highlight**: Optical glass reflection tracking cursor position.
  - **Tactile Audio**: In-memory synthesized sound effects (pop, tick, chime, drop) without external files.
  - **Fullscreen Suppression**: Automatically hides during gaming, fullscreen video, and presentations.

---

## Controls and Shortcuts

| Action | Result |
| :--- | :--- |
| **Hover or Click Notch** | Opens / expands notch |
| **Win + Alt + N** | Toggle open / close globally |
| **Scroll Wheel over Notch** | Adjust system volume (with haptic ticks & header capsule) |
| **Shift + Scroll Wheel** | Seek media forward / backward (+/- 5s) |
| **Drag Files onto Notch** | Expands Shelf to stage files |
| **Right-Click / Tray Icon** | Context menu (Toggle, Autostart, About, Quit) |

---

## Installation

### Via WinGet (Recommended)
```powershell
winget install KrisnaSantosa15.notch
```

### Prebuilt Binary
Download `notch-windows-x86_64.zip` from the [Latest Release](https://github.com/KrisnaSantosa15/notch/releases/latest), extract, and run `notch.exe`.

### Build from Source
```powershell
git clone https://github.com/KrisnaSantosa15/notch.git
cd notch
cargo run --release
```

---

## Configuration

Configure Notch directly from the built-in **Settings** tab. 

For advanced customization, Notch reads `%APPDATA%\Notch\config.toml` (dimensions, auto-close delay, and behavior toggles).

### Connect your calendar

Copy the private iCal link of your calendar, then open **Settings → More** and click **Calendar**. In Google Calendar the link is under *Settings → your calendar → Integrate calendar → Secret address in iCal format*. Treat it like a password: anyone who has it can read your calendar.

---

## Live Activities for Scripts

While Notch is running, any script or program can show what it is doing:

```powershell
notch live "Build" 40     # title and percent; leave the percent out for a spinner
notch done "Build"        # or: notch fail "Build"
```

If `notch` is not on your `PATH`, use the full path to `notch.exe`. This PowerShell function wraps any command:

```powershell
function live {
    $command, $rest = $args
    notch live "$args"
    & $command @rest
    if ($LASTEXITCODE) { notch fail "$args" } else { notch done "$args" }
}

live cargo build --release
```

Nothing listens on the network, and a message can only change what the notch shows.

---

## Testing

```powershell
cargo test                 # unit tests
cargo test -- --ignored    # includes live LRCLIB network test
```

---

## Privacy

No account, analytics or telemetry. Notch only goes online to fetch synced lyrics (while lyrics are on), to read a calendar you connect, and to check GitHub for updates once at startup. See [PRIVACY.md](PRIVACY.md).

## License

Licensed under the [GNU Affero General Public License v3.0](LICENSE) (AGPLv3) &copy; 2026 Krisna Santosa.

<p align="center">
  <img src="assets/notch-logo.jpg" width="80" alt="Notch Logo" style="border-radius: 18px;" /><br>
  Built with precision by <b>Krisna Santosa</b>
</p>
