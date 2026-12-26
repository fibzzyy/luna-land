$ErrorActionPreference = 'Stop'

$Repo = 'fibzzyy/luna-land'
$InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\Luna Land'
$ExePath = Join-Path $InstallDir 'Luna Land.exe'
$DirectUrl = "https://github.com/$Repo/releases/latest/download/Luna-Land-x64.exe"
$VersionLabel = 'latest'

Write-Host ''
Write-Host 'Luna Land Installer' -ForegroundColor White
Write-Host 'Checking latest release from GitHub...' -ForegroundColor DarkGray

$DownloadUrl = $DirectUrl
$AssetName = 'Luna-Land-x64.exe'

try {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{
        'User-Agent' = 'Luna-Land-Installer'
        'Accept'     = 'application/vnd.github+json'
    } -TimeoutSec 8
    if ($release.tag_name) {
        $VersionLabel = $release.tag_name
    }
    $asset = $release.assets | Where-Object { $_.name -match '^Luna-Land-x64\.exe$' } | Select-Object -First 1
    if (-not $asset) {
        $asset = $release.assets | Where-Object { $_.name -match '\.exe$' -and $_.name -notmatch 'Setup' } | Select-Object -First 1
    }
    if ($asset -and $asset.browser_download_url) {
        $DownloadUrl = $asset.browser_download_url
        $AssetName = $asset.name
    }
} catch {
    Write-Host 'GitHub API unavailable, using direct release download...' -ForegroundColor DarkGray
}

Write-Host "Downloading $AssetName ($VersionLabel)..." -ForegroundColor Cyan

Stop-Process -Name 'Luna Land' -Force -ErrorAction SilentlyContinue
Stop-Process -Name 'Lunare Dynamic Island' -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 350

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$TmpPath = "$ExePath.download"
Invoke-WebRequest -Uri $DownloadUrl -OutFile $TmpPath -UseBasicParsing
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
$ApprovedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
if (Test-Path $ApprovedKey) {
    Remove-ItemProperty -Path $ApprovedKey -Name 'LunaLand' -ErrorAction SilentlyContinue
}

Write-Host "Installed Luna Land ($VersionLabel) to $InstallDir" -ForegroundColor Green
Write-Host 'Launching Luna Land...' -ForegroundColor DarkGray
Start-Process -FilePath $ExePath
