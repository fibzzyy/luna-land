# Building from Source

Luna Land compiles with standard Rust on Windows x64. No Node.js, Electron, WebView2 SDK, or .NET runtime is required.

If you just want to use the app without compiling, download the prebuilt Windows installer from [https://lunare.web.id/luna-land](https://lunare.web.id/luna-land).

## Requirements

1. Windows 10 or Windows 11 (x64)
2. Rust toolchain (2024 edition, stable)
3. Visual Studio Build Tools with the C++ desktop workload (for MSVC linker and `rc.exe`)
4. Optional: Python 3 for running the end-to-end transfer smoke test
5. Optional: NSIS 3 (`makensis.exe`) for building the Windows installer

## Compile and test

```powershell
cargo build --release
Copy-Item .\target\release\luna-land.exe ".\target\release\Luna Land.exe" -Force

# Run unit tests
cargo test --release -- --skip live_

# Run end-to-end transfer, QR, Range, SHA-256, and session test
python .\tests\smoke_test.py
```

## Render UI previews

You can generate crisp 2x PNG previews of every Dynamic Island state and desktop settings screen without opening any windows:

```powershell
& ".\target\release\Luna Land.exe" --render-preview .\target\preview
```

## Build the Windows installer

After compiling the release binary and copying it to `target\release\Luna Land.exe`, compile the NSIS script:

```powershell
makensis .\installer\luna-land.nsi
```

This creates `target\release\Luna-Land-0.2.3-x64-Setup.exe` (around 1.30 MB compressed with solid LZMA).
