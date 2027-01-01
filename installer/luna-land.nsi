Unicode true
!include "MUI2.nsh"

Name "Luna Land"
OutFile "..\target\release\Luna-Land-0.5.1-x64-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Luna Land"
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "..\src\assets\luna-land.ico"
!define MUI_UNICON "..\src\assets\luna-land.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Luna Land.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Luna Land"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Indonesian"

Section "Install"
  ; Ask running Luna Land to exit cleanly first (cleans tray icon & Wi-Fi Direct AP)
  FindWindow $0 "LunareDynamicIslandClass" "Luna Land · Island"
  IntCmp $0 0 +2
    SendMessage $0 0x0010 0 0 /TIMEOUT=800
  FindWindow $0 "LunareNativeDesktopAppClass" ""
  IntCmp $0 0 +2
    SendMessage $0 0x0010 0 0 /TIMEOUT=500
  Sleep 250

  nsExec::ExecToStack 'taskkill /F /IM "Luna Land.exe"'
  Pop $0
  Pop $1
  nsExec::ExecToStack 'taskkill /F /IM "Lunare Dynamic Island.exe"'
  Pop $0
  Pop $1
  Sleep 350

  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "LunareDynamicIsland"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "ReyLand"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "LunaLand"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "ReyLand"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunareDynamicIsland"
  Delete "$SMPROGRAMS\Lunare Dynamic Island.lnk"
  Delete "$DESKTOP\Lunare Dynamic Island.lnk"
  RMDir /r "$LOCALAPPDATA\Programs\Lunare Dynamic Island"

  SetOutPath "$INSTDIR"
  File "..\target\release\Luna Land.exe"
  File "..\src\assets\luna-land.ico"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateShortCut "$SMPROGRAMS\Luna Land.lnk" "$INSTDIR\Luna Land.exe" "" "$INSTDIR\luna-land.ico" 0
  CreateShortCut "$DESKTOP\Luna Land.lnk" "$INSTDIR\Luna Land.exe" "" "$INSTDIR\luna-land.ico" 0

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "LunaLand" '"$INSTDIR\Luna Land.exe" --background'

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "DisplayName" "Luna Land"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "DisplayVersion" "0.5.1"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "Publisher" "Lunare"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "DisplayIcon" "$INSTDIR\luna-land.ico"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "URLInfoAbout" "https://lunare.web.id/luna-land"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "HelpLink" "https://github.com/fibzzyy/luna-land/issues"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "EstimatedSize" 4320
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand" "NoRepair" 1

  ; Relaunch cleanly when installed/updated silently via /S
  IfSilent 0 +2
    Exec '"$INSTDIR\Luna Land.exe" --background --relaunch'
SectionEnd

Section "Uninstall"
  FindWindow $0 "LunareDynamicIslandClass" "Luna Land · Island"
  IntCmp $0 0 +2
    SendMessage $0 0x0010 0 0 /TIMEOUT=800
  Sleep 250
  nsExec::ExecToStack 'taskkill /F /IM "Luna Land.exe"'
  Pop $0
  Pop $1
  Sleep 350

  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "LunaLand"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "LunaLand"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LunaLand"
  Delete "$SMPROGRAMS\Luna Land.lnk"
  Delete "$DESKTOP\Luna Land.lnk"
  Delete "$INSTDIR\Luna Land.exe"
  Delete "$INSTDIR\Luna Land.exe.old"
  Delete "$INSTDIR\Luna Land.old.exe"
  Delete "$INSTDIR\luna-land.ico"
  Delete "$INSTDIR\lunare.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
