; Up to version 0.2 the app was called DM220. Windows would keep that as a second app next to this
; one, and both would want the same hotkeys. So the installer removes it and takes over
; "Start with Windows". Profiles and settings are copied by the app itself (src/config.rs).

!ifndef OLD_NAME
  !define OLD_NAME "DM220"
!endif
!define OLD_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLD_NAME}"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

!macro NSIS_HOOK_PREINSTALL
  Push $0
  Push $1
  ReadRegStr $0 HKCU "${OLD_UNINSTALL_KEY}" "InstallLocation"
  ; The path is stored in quotes.
  StrCpy $1 $0 1
  ${If} $1 == '"'
    StrCpy $0 $0 -1 1
  ${EndIf}
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\uninstall.exe"
    ReadRegStr $1 HKCU "${RUN_KEY}" "${OLD_NAME}"
    DetailPrint "Removing the old ${OLD_NAME} app"
    ; /S also closes the running app. _?= makes it run in place, so ExecWait really waits, but then
    ; it cannot delete itself.
    ExecWait '"$0\uninstall.exe" /S _?=$0'
    Delete "$0\uninstall.exe"
    RMDir "$0"
    ReadRegStr $0 HKCU "${OLD_UNINSTALL_KEY}" "InstallLocation"
    ${If} $0 == ""
    ${AndIf} $1 != ""
      WriteRegStr HKCU "${RUN_KEY}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
!macroend
