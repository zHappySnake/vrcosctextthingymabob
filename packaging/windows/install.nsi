; Windows installer (NSIS). Installs for the current user, so neither it nor the app's own updates
; need administrator rights.
;   makensis -DVERSION=1.2.3 -DPROGRAM=/path/to/vrcosc.exe -DOUTPUT=/path/to/install.exe install.nsi

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\vrcosc"

Name "vrcosc"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\vrcosc"
; Install over an earlier installation.
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "vrcosc"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "vrcosc installer"
VIAddVersionKey "LegalCopyright" ""

!define MUI_FINISHPAGE_RUN "$INSTDIR\vrcosc.exe"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Add a desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION AddDesktopShortcut

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
    SetOutPath "$INSTDIR"
    ; A running program can't be overwritten, but it can be renamed. The app deletes the .old file
    ; when it starts, as after its own updates.
    Delete "$INSTDIR\vrcosc.exe.old"
    Rename "$INSTDIR\vrcosc.exe" "$INSTDIR\vrcosc.exe.old"
    File "/oname=vrcosc.exe" "${PROGRAM}"
    Delete "$INSTDIR\vrcosc.exe.old"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\vrcosc.lnk" "$INSTDIR\vrcosc.exe"

    ; No DisplayVersion: it would be wrong after the app updates itself.
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "vrcosc"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\vrcosc.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/zHappySnake/vrcosctextthingymabob"
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Function AddDesktopShortcut
    CreateShortcut "$DESKTOP\vrcosc.lnk" "$INSTDIR\vrcosc.exe"
FunctionEnd

; Messages and settings in %APPDATA%\vrcosc stay.
Section "Uninstall"
    retry:
    ClearErrors
    Delete "$INSTDIR\vrcosc.exe"
    IfErrors 0 deleted
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Can't delete vrcosc. Close it and try again." /SD IDCANCEL IDRETRY retry
        SetErrorLevel 1
        Quit
    deleted:
    Delete "$INSTDIR\vrcosc.exe.old"
    Delete "$INSTDIR\vrcosc.exe.new"
    Delete "$INSTDIR\uninstall.exe"
    ; Only if it's empty, as people can pick any folder.
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\vrcosc.lnk"
    Delete "$DESKTOP\vrcosc.lnk"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
