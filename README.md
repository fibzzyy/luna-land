# Luna Land

Luna Land is a native Dynamic Island for Windows 10 and Windows 11, written in pure Rust and Win32. It runs without Electron, WebView2, or .NET, keeping idle memory usage under 5 MB RAM and 0% idle CPU.

Download the Windows installer on the official website at [lunare.web.id/luna-land](https://lunare.web.id/luna-land).

| Adaptive Ambient pill | Synced karaoke lyrics | Multi-language CJK lyrics |
| :---: | :---: | :---: |
| ![Ambient Pill](docs/22-theme-ambient-pill.png) | ![Media Lyrics Pill](docs/02-media-pill.png) | ![Mandarin Lyrics Pill](docs/02g-mandarin-pill.png) |

| Music scrubber + word-by-word karaoke | Built-in BYOK AI Chatbot (`Alt+Shift+A`) |
| :---: | :---: |
| ![Expanded Music](docs/25-music-scrubber-ambient-crimson.png) | ![AI Chatbot](docs/28-ai-chatbot-multiturn.png) |

| Offline file convert & compress | Adaptive Ambient glass theme |
| :---: | :---: |
| ![File Convert](docs/29-controls-file-convert.png) | ![Ambient Theme](docs/19-theme-ambient-emerald.png) |

## Download

The easiest way to install Luna Land is to grab the Windows x64 installer (around 1.45 MB) from [https://lunare.web.id/luna-land](https://lunare.web.id/luna-land). You can also browse past builds in [GitHub Releases](https://github.com/fibzzyy/luna-land/releases).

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
| Luna Land v0.5.1 (Rust + Win32) | < 5.0 MB | ~1.1 MB | ~1.45 MB | 1 |
| Typical WPF or WinUI 3 islands | 45 to 110 MB | 60 to 140 MB | 15 to 80 MB | 1 to 2 |
| Typical Electron or WebView2 islands | 150 to 320 MB | 180 to 350 MB | 80 to 160 MB | 4 to 7 |

## What it does

### Fluid island, 4 signature themes, and smart idle clock

The pill animates on a DWM VSync loop with 4 atmospheric zero-overhead themes (`Obsidian`, album-aura `Ambient`, deep `Midnight`, and soft `Aurora`; 0 KB extra RAM, 0% idle CPU, 144 Hz smooth). It automatically hides when you play a fullscreen game or watch fullscreen video (while Pomodoro focus timers keep running in the background). Double-clicking the pill switches it into a slim ultra-mini lip at the top edge so browser tabs stay easy to click. The idle clock can be toggled on or off (or combined with live CPU & RAM metrics), supports an optional compact date display, and ignores stale or abandoned browser `.crdownload`/`.part` files.

### Built-in BYOK AI Chatbot (`Alt+Shift+A`)

Press `Alt+Shift+A` anywhere in Windows (even in fullscreen) to open a native multi-turn AI chat right inside the island. Bring your own API key for **Gemini** (defaulting to ultra-fast `gemini-3.1-flash-lite-preview`), **Groq**, **OpenAI**, or **OpenRouter** over native WinHTTP with zero extra crates. Includes 10-turn conversation memory, 1-click clipboard actions (`Summarize`, `Translate`, `Explain`), masked key storage, and sanitized config export.

### Offline File Convert & Compress

Inside `Controls -> File`, convert and compress files 100% offline with crisp vector file-type icons: **Compress JPG** (45% / 70% / 88% quality), **To PNG**, **To WebP**, **Images to PDF** (multi-select), **PDF to JPG**, **Merge PDF**, **PDF to Word** (Word 2016+ Reflow or on-demand isolated `pdf2docx` child process), and **Doc/PPT to PDF**. Idle RAM stays under 5 MB because heavy conversion only runs on demand.

### Word-by-word karaoke lyrics, interactive scrubber, and smooth track transitions

Media controls hook straight into Windows SMTC events (Spotify, YouTube in Chrome or Edge, Apple Music, and local players) with an anti-timewarp playhead clock and a clickable/draggable **interactive music scrubber** with live time preview. Synced lyrics prioritize **NetEase YRC millisecond word-by-word karaoke timestamps** alongside LRCLIB consensus matching, multi-version switching (`1/N`), persistent per-song timing offsets, a `Baris | Karaoke` style toggle, optional real-time translation (`ID`/`EN`), smooth cover & color crossfades on track switch, and native Windows GDI font fallback for Mandarin, Japanese, Korean, Thai, Arabic, and Cyrillic text.

### PC app notifications and in-app update reminders

Luna Land mirrors incoming Windows toast notifications (Discord, WhatsApp, Telegram, browsers, and desktop apps) straight into the Dynamic Island and the built-in Notifications tab (bell icon with a blue unread dot) alongside phone transfers, incoming notes, AI agent alerts, and release update reminders. When a new GitHub Release ships, Luna Land alerts you across the island banner (with changelog preview and 24-hour snooze), Notifications tab, tray menu, and Desktop App.

### Offline phone transfer

You can send files up to 4 GB and two-way text notes between your Windows laptop and iPhone or Android over local Wi-Fi or the built-in Direct Offline Wi-Fi hotspot without internet access. Scanning the QR code once saves the session on your phone, and you can add the phone page directly to your Home Screen as a standalone app.

### Local Voice Type (offline speech-to-text)

Press `Alt+Shift+Space` anywhere in Windows to dictate naturally into any app (WhatsApp, Chrome, Notion, Word, VS Code, or Discord). Powered by an on-demand out-of-process `whisper.cpp` local model (supports Indonesian, English, and 99 languages with zero cloud upload), keeping Luna Land's idle memory under 5 MB RAM.

### Audio output switcher, privacy dots, and multi-monitor

Switch between Speakers, Bluetooth TWS/Headsets, and Monitor HDMI audio in 1 click inside the island, with automatic iPhone-style device connect popups (including Bluetooth battery level when reported by Windows). Active microphone and camera indicators glow gently like macOS, and Display Monitor settings let you pin the island to Primary, Monitor 1..N, or Follow Cursor.

### System HUD and quick tools

Volume, brightness, charger status, and active browser downloads show inside the island instead of the stock Windows overlay. Expanding the controls tab gives you live CPU and RAM gauges, a quick ping test, mic mute, power shortcuts, and 1-click access to Task Manager, Control Panel, and Windows App Search.

### AI agent bridge (MCP v2, 11 tools)

Luna Land ships with a built-in MCP server (`--mcp`) and CLI shortcuts so agents like Antigravity, Claude Code, or Cursor can drop finished builds (`lunare_drop_file`), read incoming phone transfers & notes (`lunare_list_transfer`), push notes (`lunare_send_note`), show live task progress (`lunare_set_activity` / `lunare_clear_activity`), trigger notifications (`lunare_notify`), control Pomodoro timers (`lunare_timer`), control media/volume/mic mute (`lunare_media`), manage todos (`lunare_todo`), switch themes (`lunare_theme`), and read live app status (`lunare_get_status`).

### Platform scope

Luna Land is **Windows-first** (Windows 10 and 11 x64). An experimental **Linux** build (MPRIS / Wayland / X11) is planned on the `v0.6.0` roadmap. On **macOS**, native alternatives like Boring Notch and Alcove already integrate directly with the hardware notch.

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
