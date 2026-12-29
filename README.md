# Luna Land

Luna Land is a native Dynamic Island for Windows 10 and Windows 11, written in pure Rust and Win32. It runs without Electron, WebView2, or .NET, keeping idle memory usage under 5 MB RAM and 0% idle CPU.

Download the Windows installer on the official website at [lunare.web.id/luna-land](https://lunare.web.id/luna-land).

| Idle clock pill | Synced lyrics pill | Multi-language CJK lyrics |
| :---: | :---: | :---: |
| ![Idle Pill](docs/01-idle-pill.png) | ![Media Lyrics Pill](docs/02-media-pill.png) | ![Mandarin Lyrics Pill](docs/02g-mandarin-pill.png) |

| Expanded music panel | Native desktop settings |
| :---: | :---: |
| ![Expanded Music](docs/03-expanded-music.png) | ![Desktop App](docs/07-native-app-overview.png) |

## Download

The easiest way to install Luna Land is to grab the Windows x64 installer (around 1.28 MB) from [https://lunare.web.id/luna-land](https://lunare.web.id/luna-land). You can also browse past builds in [GitHub Releases](https://github.com/fibzzyy/luna-land/releases).

### Install via PowerShell

If you want to skip browser download warnings, open Windows PowerShell and run:

```powershell
irm https://lunare.web.id/install.ps1 | iex
```

You can inspect the full script in [install.ps1](install.ps1). It downloads the latest Windows x64 build straight from GitHub Releases, installs it into `%LOCALAPPDATA%\Programs\Luna Land` without admin rights, creates Start Menu and Desktop shortcuts, and launches Luna Land automatically.

### Windows SmartScreen note

Because this is a free open-source build without a paid EV code-signing certificate, Windows SmartScreen may pop up the first time you run the installer. Click More info and then Run anyway, use the PowerShell command above, or build the executable yourself from the source code in this repository.

## Why I built this

Most Dynamic Island apps on Windows wrap Electron, WebView2, or WPF and sit around 60 to 300 MB of RAM just to draw a small floating bar. Luna Land draws directly to a Win32 layered DIB surface with `tiny-skia` and subsetted `Inter` and `Geist` fonts, releases expanded surfaces whenever the pill collapses, and stays quiet in the background.

| Implementation | Idle Private RAM | Idle Working Set | Installer Size | Processes |
| --- | ---: | ---: | ---: | ---: |
| Luna Land v0.4.1 (Rust + Win32) | < 5.0 MB | ~1.1 MB | ~1.40 MB | 1 |
| Typical WPF or WinUI 3 islands | 45 to 110 MB | 60 to 140 MB | 15 to 80 MB | 1 to 2 |
| Typical Electron or WebView2 islands | 150 to 320 MB | 180 to 350 MB | 80 to 160 MB | 4 to 7 |

## What it does

### Fluid island, smart idle clock, and fullscreen awareness

The pill animates on a DWM VSync loop and automatically hides when you play a fullscreen game or watch fullscreen video (while Pomodoro focus timers keep running in the background). Double-clicking the pill switches it into a slim ultra-mini lip at the top edge so browser tabs stay easy to click. The idle clock supports an optional compact date display and ignores stale or abandoned browser `.crdownload`/`.part` files.

### Live synced lyrics and real-time translation

Media controls hook straight into Windows SMTC events (Spotify, YouTube in Chrome or Edge, Apple Music, and local players) with an anti-timewarp playhead clock that stays locked across track changes, pauses, and seeks. Synced lyrics are matched by title, artist, album, and track duration via LRCLIB with automatic NetEase Cloud Music fallback, multi-version switching (`1/N`), persistent per-song timing offsets, optional real-time translation (`ID`/`EN`) with local disk caching, and native Windows GDI font fallback for Mandarin, Japanese, Korean, Thai, Arabic, and Cyrillic text.

### Notifications tab and in-app update reminders

The built-in Notifications tab (bell icon with a blue unread dot) keeps recent phone transfers, incoming notes, AI agent alerts, and release update reminders in one scrollable feed inside the island. When a new GitHub Release ships, Luna Land alerts you across the island banner (with changelog preview and 24-hour snooze), Notifications tab, tray menu, and Desktop App.

### Offline phone transfer

You can send files up to 4 GB and two-way text notes between your Windows laptop and iPhone or Android over local Wi-Fi or the built-in Direct Offline Wi-Fi hotspot without internet access. Scanning the QR code once saves the session on your phone, and you can add the phone page directly to your Home Screen as a standalone app.

### Local Voice Type (offline speech-to-text)

Press `Alt+Shift+Space` anywhere in Windows to dictate naturally into any app (WhatsApp, Chrome, Notion, Word, VS Code, or Discord). Powered by an on-demand out-of-process `whisper.cpp` local model (supports Indonesian, English, and 99 languages with zero cloud upload), keeping Luna Land's idle memory under 5 MB RAM.

### Audio output switcher, privacy dots, and multi-monitor

Switch between Speakers, Bluetooth TWS/Headsets, and Monitor HDMI audio in 1 click inside the island, with automatic iPhone-style device connect popups (including Bluetooth battery level when reported by Windows). Active microphone and camera indicators glow gently like macOS, and Display Monitor settings let you pin the island to Primary, Monitor 1..N, or Follow Cursor.

### System HUD and quick tools

Volume, brightness, charger status, and active browser downloads show inside the island instead of the stock Windows overlay. Expanding the controls tab gives you live CPU and RAM gauges, a quick ping test, mic mute, and power shortcuts.

### AI agent bridge

Luna Land ships with a built-in MCP server (`--mcp`) and simple CLI commands so agents like Antigravity, Claude Code, or Cursor can drop finished builds straight into your Phone Transfer shelf or display live progress inside the island.

## Documentation

Read the guides in the `docs` folder to get the most out of Luna Land.

| Guide | Topic |
| --- | --- |
| [Getting Started](docs/getting-started.md) | Installing, SmartScreen, gestures, Pill vs Flush Notch, and 1-click updates |
| [Offline Phone Transfer](docs/phone-transfer.md) | Local Wi-Fi transfer, Direct Offline mode, firewall setup, and iPhone/Android Home Screen install |
| [AI Agent Integration](docs/ai-agent.md) | Setting up `--mcp` with Antigravity, Claude Code, or Cursor, plus CLI examples |
| [Building from Source](docs/building.md) | Compiling with Rust 2024, running tests, and packaging the NSIS installer |

## Quick build from source

Install Rust and the Visual Studio C++ Build Tools on Windows x64, then run:

```powershell
cargo build --release
Copy-Item .\target\release\luna-land.exe ".\target\release\Luna Land.exe" -Force
cargo test --release -- --skip live_
python .\tests\smoke_test.py
```

## License and support

Luna Land is open-source under the [MIT License](LICENSE). Download the latest release at [lunare.web.id/luna-land](https://lunare.web.id/luna-land). If it helps your daily setup, you can also support development on [Sociabuzz](https://sociabuzz.com/aezrayt/tribe).
