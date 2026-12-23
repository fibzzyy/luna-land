$ErrorActionPreference = 'Stop'

$Repo = 'fibzzyy/luna-land'
$InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\Luna Land'
$ExePath = Join-Path $InstallDir 'Luna Land.exe'

Write-Host ''
Write-Host 'Luna Land Installer' -ForegroundColor White
Write-Host 'Checking latest release from GitHub...' -ForegroundColor DarkGray

$release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{
    'User-Agent' = 'Luna-Land-Installer'
    'Accept'     = 'application/vnd.github+json'
}

$asset = $release.assets | Where-Object { $_.name -match '^Luna-Land-x64\.exe$' } | Select-Object -First 1
if (-not $asset) {
    $asset = $release.assets | Where-Object { $_.name -match '\.exe$' -and $_.name -notmatch 'Setup' } | Select-Object -First 1
}
if (-not $asset) {
    throw "No portable Windows executable found in release $($release.tag_name)."
}

Write-Host "Downloading $($asset.name) ($($release.tag_name))..." -ForegroundColor Cyan

Stop-Process -Name 'Luna Land' -Force -ErrorAction SilentlyContinue
Stop-Process -Name 'Lunare Dynamic Island' -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 350

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$TmpPath = "$ExePath.download"
Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $TmpPath -UseBasicParsing
Move-Item -Path $TmpPath -Destination $ExePath -Force

$Wsh = New-Object -ComObject WScript.Shell
foreach ($LnkPath in @(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Luna Land.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Luna Land.lnk')
)) {
    $sc = $Wsh.CreateShortcut($LnkPath)
    $sc.TargetPath = $ExePath
    $sc.WorkingDirectory = $InstallDir
    $sc.IconLocation = "$ExePath,0"
    $sc.Save()
}

Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'LunaLand' -Value "`"$ExePath`" --background"

Write-Host "Installed Luna Land $($release.tag_name) to $InstallDir" -ForegroundColor Green
Write-Host 'Launching Luna Land...' -ForegroundColor DarkGray
Start-Process -FilePath $ExePath
