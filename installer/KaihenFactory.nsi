; KaihenFactory Per-User Windows Installer (NSIS 3.x)
; Non-destructive contract:
; - Installs only under %LOCALAPPDATA%\Programs\KaihenFactory (no UAC / admin required)
; - Preserves existing user config.json, logs, KaihenFactoryData, BOOTH assets, Unity projects, and Vault data
; - Uninstall removes only application binaries, notices, shortcuts, and installer HKCU registry entries

Unicode True
RequestExecutionLevel user

!ifndef APP_VERSION
  !define APP_VERSION "0.1.0"
!endif
!ifndef APP_VI_VERSION
  !define APP_VI_VERSION "${APP_VERSION}.0"
!endif
!ifndef STAGE_DIR
  !error "STAGE_DIR must be defined when invoking makensis"
!endif
!ifndef OUT_EXE
  !define OUT_EXE "KaihenFactory-Setup.exe"
!endif

!define APP_NAME "KaihenFactory"
!define APP_PUBLISHER "KaihenFactory"
!define APP_EXE "kaihenfactory.exe"
!define APP_REG_KEY "Software\KaihenFactory"
!define UNINSTALL_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KaihenFactory"

!include "MUI2.nsh"
!include "FileFunc.nsh"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUT_EXE}"
InstallDir "$LOCALAPPDATA\Programs\KaihenFactory"
InstallDirRegKey HKCU "${APP_REG_KEY}" "InstallDir"
ShowInstDetails show
ShowUninstDetails show
SetCompressor /SOLID lzma

VIProductVersion "${APP_VI_VERSION}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "FileDescription" "${APP_NAME} Installer"
VIAddVersionKey "FileVersion" "${APP_VI_VERSION}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "OriginalFilename" "KaihenFactory-Setup.exe"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${APP_REG_KEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"

!insertmacro MUI_PAGE_WELCOME
!ifdef HAVE_LICENSE
  !insertmacro MUI_PAGE_LICENSE "${STAGE_DIR}\LICENSE"
!else
  !ifdef HAVE_EULA
    !insertmacro MUI_PAGE_LICENSE "${STAGE_DIR}\EULA-ja.txt"
  !endif
!endif
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "English"

LangString ERR_APP_RUNNING ${LANG_JAPANESE} "KaihenFactory が起動中です。アプリを終了してから再実行してください。"
LangString ERR_APP_RUNNING ${LANG_ENGLISH} "KaihenFactory is currently running. Please close it and try again."

Function .onInit
  IfSilent +2
    !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Function un.onInit
  IfSilent +2
    !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Section "KaihenFactory" SecMain
  SectionIn RO
  SetShellVarContext current
  SetOverwrite on
  SetOutPath "$INSTDIR"

  ClearErrors
  File "${STAGE_DIR}\${APP_EXE}"
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONSTOP "$(ERR_APP_RUNNING)" /SD IDOK
    Abort

  File "${STAGE_DIR}\THIRD_PARTY_LICENSES.txt"
  File "${STAGE_DIR}\sbom.spdx.json"
!ifdef HAVE_EULA
  File "${STAGE_DIR}\EULA-ja.txt"
!endif
!ifdef HAVE_README_JA
  File "${STAGE_DIR}\README-ja.txt"
!endif
!ifdef HAVE_LICENSE
  File "${STAGE_DIR}\LICENSE"
!endif

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Start Menu and Desktop shortcuts (per-user scope)
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\Uninstall.exe" 0
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0

  ; Per-user installation and Apps & Features metadata (HKCU only)
  WriteRegStr HKCU "${APP_REG_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${APP_REG_KEY}" "Version" "${APP_VERSION}"

  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_REG_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_REG_KEY}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_REG_KEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  SetShellVarContext current

  ClearErrors
  Delete "$INSTDIR\${APP_EXE}"
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONSTOP "$(ERR_APP_RUNNING)" /SD IDOK
    Abort

  Delete "$INSTDIR\THIRD_PARTY_LICENSES.txt"
  Delete "$INSTDIR\sbom.spdx.json"
  Delete "$INSTDIR\EULA-ja.txt"
  Delete "$INSTDIR\README-ja.txt"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\Uninstall.exe"

  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"

  DeleteRegKey HKCU "${UNINSTALL_REG_KEY}"
  DeleteRegKey HKCU "${APP_REG_KEY}"

  ; Non-destructive RMDir (never /r): preserves config.json, logs, KaihenFactoryData,
  ; BOOTH assets, Unity projects, and modification history if present.
  RMDir "$INSTDIR"
SectionEnd
