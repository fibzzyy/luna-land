# Getting Started

This guide walks through installing Luna Land, everyday controls, and keeping it up to date on Windows 10 and Windows 11.

## Installing Luna Land

### Option 1: Install via PowerShell (recommended for skipping browser warnings)

Open Windows PowerShell and run:

```powershell
irm https://lunare.web.id/install.ps1 | iex
```

The script fetches the latest release directly from `fibzzyy/luna-land` on GitHub, places the binary in `%LOCALAPPDATA%\Programs\Luna Land` without requiring administrator rights, adds Start Menu and Desktop shortcuts, turns on background startup, and launches the app. You can review the exact code in [install.ps1](../install.ps1) before running it.

### Option 2: Download the Windows installer

Download the latest Windows x64 installer from [https://lunare.web.id/luna-land](https://lunare.web.id/luna-land). You can also download the portable single executable from [GitHub Releases](https://github.com/fibzzyy/luna-land/releases) if you prefer not to run an installer.

1. Run `Luna-Land-0.5.0-x64-Setup.exe`.
2. If Windows SmartScreen appears because the binary is unsigned, click **More info** and choose **Run anyway**.
3. Finish the setup wizard. Luna Land installs to `%LOCALAPPDATA%\Programs\Luna Land` without requiring administrator rights and enables background startup with Windows by default (you can turn this off anytime inside Settings).

## Basic controls

Hover over the black pill at the top center of your screen to expand it. Move the pointer away to collapse it back to the idle clock pill.

| Action | Result |
| --- | --- |
| Hover over pill | Expands the active panel |
| Double-click pill | Toggles ultra-mini mode at the top bezel so browser tabs stay reachable |
| Right-click pill or tray icon | Opens quick menu (Desktop App, Pill or Flush Notch, Fullscreen hide, Language, Check Update) |
| Drag files onto pill | Drops files straight into the Phone Transfer shelf |
| Press `Alt + Shift + A` | Opens the built-in BYOK AI Chatbot anywhere in Windows |
| Press `Alt + Shift + Space` | Starts Local Voice Type offline speech-to-text dictation |
| Press `Esc` | Collapses the expanded panel |
| Press `Ctrl + Tab` | Switches between island tabs |

## Pill vs Flush Notch

Open the native desktop settings window from the system tray or the top-right app button inside the island. Choose **Dynamic Pill** for a floating capsule with a small gap below the top edge, or **Flush Notch** if you prefer it anchored flush against the top bezel like a MacBook notch.

## Live lyrics timing

When music is playing in Spotify, YouTube, Apple Music, or any Windows SMTC player, Luna Land fetches synced lyrics automatically (with NetEase YRC word-by-word karaoke timing when available, plus LRCLIB fallback). Click or drag the progress bar to seek anywhere in the track, switch between `Karaoke` and `Baris` mode in Settings, or tap `-` / `+` beside the lyrics icon to nudge timing by 0.2 seconds.

## Updating in one click

Open **Updates** in the desktop app or the **Settings** tab inside the island and click **Check Update**. Luna Land queries the official `fibzzyy/luna-land` repository over Windows WinHTTP, verifies the GitHub download host, swaps the executable cleanly, and relaunches itself.
