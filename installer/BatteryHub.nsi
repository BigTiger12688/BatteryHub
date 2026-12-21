Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\BatteryHubRust"
Name "BatteryHub (Rust)"
OutFile "..\dist\${BUNDLE}-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\BatteryHub-Rust"
InstallDirRegKey HKCU "${ARP}" "InstallLocation"
!ifndef NUMVERSION
    !define NUMVERSION "${VERSION}.0"
!endif
VIProductVersion "${NUMVERSION}"
VIAddVersionKey "ProductName" "BatteryHub"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "BatteryHub Windows Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "BatteryHub contributors, GPLv3+"
SetCompressor /SOLID lzma
!define MUI_ABORTWARNING
!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\BatteryHub.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

!macro close_monitor
    FindWindow $0 "BatteryHub.Rust.Monitor"
    ${If} $0 != 0
        SendMessage $0 32771 0 0 /TIMEOUT=4000
        Sleep 500
    ${EndIf}
!macroend

Section "BatteryHub"
    ${IfNot} ${RunningX64}
        Abort "64-bit Windows required."
    ${EndIf}
    IfFileExists "$INSTDIR\BatteryHub.exe" 0 allow
    IfFileExists "$INSTDIR\Uninstall-BatteryHub-Rust.exe" allow 0
    Abort "Please choose an empty folder to avoid overwriting another program."
    allow:
    !insertmacro close_monitor
    SetOutPath "$INSTDIR"
    File "..\dist\${BUNDLE}\BatteryHub.exe"
    File "..\LICENSE"
    File "..\README.md"
    File "..\third_party\usbpcap\USBPcap-source.zip"
    File "..\third_party\usbpcap\USBPcap-NOTICE.txt"
    WriteUninstaller "$INSTDIR\Uninstall-BatteryHub-Rust.exe"
    CreateShortcut "$SMPROGRAMS\BatteryHub (Rust).lnk" "$INSTDIR\BatteryHub.exe"
    WriteRegStr HKCU "${ARP}" "DisplayName" "BatteryHub (Rust)"
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\BatteryHub.exe"
    WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall-BatteryHub-Rust.exe"'
    WriteRegDWORD HKCU "${ARP}" "NoModify" 1
    WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    !insertmacro close_monitor
    Delete "$SMPROGRAMS\BatteryHub (Rust).lnk"
    DeleteRegKey HKCU "${ARP}"
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "BatteryHubRust"
    ${If} $0 == '"$INSTDIR\BatteryHub.exe" --tray'
        DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "BatteryHubRust"
    ${EndIf}
    Delete "$INSTDIR\BatteryHub.exe"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\README.md"
    Delete "$INSTDIR\USBPcap-source.zip"
    Delete "$INSTDIR\USBPcap-NOTICE.txt"
    Delete "$INSTDIR\Uninstall-BatteryHub-Rust.exe"
    RMDir "$INSTDIR"
SectionEnd
