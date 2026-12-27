Unicode true
RequestExecutionLevel user
Name "Vstack"
OutFile "Vstack-${VERSION}-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Vstack"
!define APP "$INSTDIR\app\Vstack.exe"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Vstack"

!include "MUI2.nsh"
!define MUI_FINISHPAGE_RUN "${APP}"
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Open Vstack at login"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION StartAtLogin
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function StartAtLogin
    WriteRegStr HKCU "${RUN}" "Vstack" '"${APP}"'
FunctionEnd

Section
    IfFileExists "${APP}" 0 ready
    ClearErrors
    FileOpen $0 "${APP}" a
    IfErrors 0 +3
    MessageBox MB_OK "Quit Vstack from the tray and try again." /SD IDOK
    Abort
    FileClose $0
ready:
    SetOutPath "$INSTDIR\app"
    SetOverwrite on
    File /r "Vstack\*"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortCut "$SMPROGRAMS\Vstack.lnk" "${APP}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Vstack"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "${APP}"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetOutPath "$TEMP"
    ClearErrors
    Delete "${APP}"
    IfErrors 0 +3
    MessageBox MB_OK "Quit Vstack from the tray and try again." /SD IDOK
    Abort
    RMDir /r "$INSTDIR\app"
    ReadRegStr $0 HKCU "${RUN}" "Vstack"
    StrCmp $0 '"${APP}"' 0 +2
    DeleteRegValue HKCU "${RUN}" "Vstack"
    DeleteRegKey HKCU "${UNINSTALL}"
    Delete "$SMPROGRAMS\Vstack.lnk"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd
