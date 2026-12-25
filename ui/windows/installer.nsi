; The Windows installer, made by scripts/release:
;   makensis -DVERSION=0.1.0 -DFROM=<folder of programs> -DICON=<icon.ico> -DOUT=<setup.exe> installer.nsi
; It installs for the person running it, so it asks for no administrator. /S installs silently.
; What the app keeps (settings, chats, the research browser) is elsewhere and stays on removal.
Unicode true
SetCompressor /SOLID lzma
!include MUI2.nsh
!include x64.nsh

!define APP "Ploceus"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ploceus"

Name "${APP}"
OutFile "${OUT}"
; Always this folder, so that removing can take the app's own folders whole.
InstallDir "$LOCALAPPDATA\Programs\Ploceus"
RequestExecutionLevel user
ManifestDPIAware true
BrandingText " "
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${APP}"
VIAddVersionKey FileDescription "${APP} installer"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "MIT license"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\ploceus-build.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${APP}"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!ifdef SIGN
  !uninstfinalize '"${SIGN}" "%1"' = 0
!endif

; Windows does not replace a program that is running: ask, before anything is changed.
!macro CLOSED un
Function ${un}Closed
  again:
    IfFileExists "$INSTDIR\ploceus-build.exe" 0 done
    ClearErrors
    FileOpen $0 "$INSTDIR\ploceus-build.exe" a
    IfErrors 0 closed
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Close ${APP}, then try again." /SD IDCANCEL IDRETRY again
    SetErrorLevel 1
    Quit
  closed:
    FileClose $0
  done:
FunctionEnd
!macroend
!insertmacro CLOSED ""
!insertmacro CLOSED "un."

; The app's own files, and nothing else that may be in the folder.
!macro CLEAR
  RMDir /r "$INSTDIR\agent"
  RMDir /r "$INSTDIR\kit"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\ploceus.exe"
  Delete "$INSTDIR\ploceus-build.exe"
  Delete "$INSTDIR\ploceus-browser.exe"
  Delete "$INSTDIR\ploceus_browser.dll"
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "${APP} needs 64-bit Windows." /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}
  Call Closed
FunctionEnd

Function un.onInit
  Call un.Closed
FunctionEnd

Section
  !insertmacro CLEAR
  SetOutPath "$INSTDIR"
  ClearErrors
  File /r "${FROM}/*"
  File "/oname=ploceus.ico" "${ICON}"
  IfErrors 0 +3
    SetErrorLevel 1
    Abort "Could not write to $INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\ploceus-build.exe" "" "$INSTDIR\ploceus.ico"
  WriteRegStr HKCU "${KEY}" DisplayName "${APP}"
  WriteRegStr HKCU "${KEY}" DisplayVersion "${VERSION}"
  WriteRegStr HKCU "${KEY}" DisplayIcon "$INSTDIR\ploceus.ico"
  WriteRegStr HKCU "${KEY}" InstallLocation "$INSTDIR"
  WriteRegStr HKCU "${KEY}" UninstallString '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" QuietUninstallString '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" NoModify 1
  WriteRegDWORD HKCU "${KEY}" NoRepair 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${KEY}" EstimatedSize $0
SectionEnd

Section Uninstall
  !insertmacro CLEAR
  Delete "$INSTDIR\ploceus.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
