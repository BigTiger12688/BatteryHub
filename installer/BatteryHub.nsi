Unicode true
RequestExecutionLevel user
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\BatteryHub"
!define OLD "Software\Microsoft\Windows\CurrentVersion\Uninstall\BatteryHubRust"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
Name "BatteryHub"
Caption "BatteryHub"
UninstallCaption "BatteryHub"
Icon "..\icons\icon.ico"
UninstallIcon "..\icons\icon.ico"
OutFile "..\dist\${BUNDLE}-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\BatteryHub"
InstallDirRegKey HKCU "${ARP}" "InstallLocation"
!ifndef NUMVERSION
  !define NUMVERSION "${VERSION}.0"
!endif
VIProductVersion "${NUMVERSION}"
VIAddVersionKey "ProductName" "BatteryHub"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "BatteryHub"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "BatteryHub contributors, GPLv3+"
SetCompressor /SOLID lzma
SetOverwrite on
AutoCloseWindow true
ShowInstDetails nevershow
ShowUninstDetails nevershow
Page instfiles
UninstPage instfiles
Var DesktopLink
Var MenuLink
Var Startup
Var OldPath
Var Existing
Var RunName
Var RunValue

!macro close_monitor
  FindWindow $0 "BatteryHub.Rust.Monitor"
  ${If} $0 != 0
    SendMessage $0 32771 0 0 /TIMEOUT=4000
    Sleep 500
  ${EndIf}
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    SetErrorLevel 11
    Quit
  ${EndIf}
  StrCpy $Existing 0
  StrCpy $MenuLink 1
  StrCpy $DesktopLink 0
  StrCpy $Startup 0
  ReadRegStr $OldPath HKCU "${ARP}" "InstallLocation"
  ${If} $OldPath == ""
    ReadRegStr $OldPath HKCU "${OLD}" "InstallLocation"
    ${If} $OldPath != ""
    ${AndIf} $OldPath != "$LOCALAPPDATA\Programs\BatteryHub-Rust"
    ${AndIf} $INSTDIR == "$LOCALAPPDATA\Programs\BatteryHub"
      StrCpy $INSTDIR $OldPath
    ${EndIf}
  ${EndIf}
  ${If} $OldPath != ""
  ${AndIf} ${FileExists} "$OldPath\BatteryHub.exe"
    StrCpy $Existing 1
    StrCpy $MenuLink 0
    IfFileExists "$SMPROGRAMS\BatteryHub.lnk" 0 +2
      StrCpy $MenuLink 1
    IfFileExists "$SMPROGRAMS\BatteryHub (Rust).lnk" 0 +2
      StrCpy $MenuLink 1
    IfFileExists "$DESKTOP\BatteryHub.lnk" 0 +2
      StrCpy $DesktopLink 1
  ${EndIf}
  StrCpy $RunName "BatteryHub"
  ReadRegStr $RunValue HKCU "${RUN}" "$RunName"
  ${If} $RunValue == ""
    ReadRegStr $0 HKCU "${RUN}" "BatteryHubRust"
    ${If} $0 != ""
      StrCpy $RunValue $0
      StrCpy $RunName "BatteryHubRust"
    ${EndIf}
  ${EndIf}
  ${If} $RunValue == '"$OldPath\BatteryHub.exe" --tray'
  ${OrIf} $RunValue == '"$INSTDIR\BatteryHub.exe" --tray'
    StrCpy $Startup 1
  ${ElseIf} $RunValue != ""
    StrCpy $Startup 2
  ${EndIf}
  IfSilent worker
  SetSilent silent
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "..\dist\${BUNDLE}\BatteryHub.exe"
  ClearErrors
  ExecWait '"$PLUGINSDIR\BatteryHub.exe" --setup-ui "$EXEPATH" "$INSTDIR" "$DesktopLink$MenuLink$Startup$Existing"' $0
  IfErrors failed
  SetErrorLevel $0
  Quit
  failed:
    SetErrorLevel 12
    Quit
  worker:
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/BH=" $1
    IfErrors defaults
    StrCpy $DesktopLink $1 1 0
    StrCpy $MenuLink $1 1 1
    ${If} $Startup != 2
      StrCpy $Startup $1 1 2
    ${EndIf}
  defaults:
FunctionEnd

Section "BatteryHub"
  IfFileExists "$INSTDIR\BatteryHub.exe" 0 allow
  IfFileExists "$INSTDIR\Uninstall-BatteryHub.exe" allow 0
  IfFileExists "$INSTDIR\Uninstall-BatteryHub-Rust.exe" allow 0
  SetErrorLevel 13
  Quit
  allow:
  !insertmacro close_monitor
  ClearErrors
  SetOutPath "$INSTDIR"
  File "..\dist\${BUNDLE}\BatteryHub.exe"
  File "..\LICENSE"
  File "..\README.md"
  File "..\third_party\usbpcap\USBPcap-source.zip"
  File "..\third_party\usbpcap\USBPcap-NOTICE.txt"
  WriteUninstaller "$INSTDIR\Uninstall-BatteryHub.exe"
  IfErrors fail
  ${If} $MenuLink == 1
    CreateShortcut "$SMPROGRAMS\BatteryHub.lnk" "$INSTDIR\BatteryHub.exe"
  ${ElseIf} $Existing == 1
    Delete "$SMPROGRAMS\BatteryHub.lnk"
  ${EndIf}
  ${If} $DesktopLink == 1
    CreateShortcut "$DESKTOP\BatteryHub.lnk" "$INSTDIR\BatteryHub.exe"
  ${ElseIf} $Existing == 1
    Delete "$DESKTOP\BatteryHub.lnk"
  ${EndIf}
  IfErrors fail
  ClearErrors
  ReadRegStr $0 HKCU "${RUN}" "$RunName"
  ${If} $0 == $RunValue
    ClearErrors
    ${If} $Startup == 1
      WriteRegStr HKCU "${RUN}" "$RunName" '"$INSTDIR\BatteryHub.exe" --tray'
    ${ElseIf} $Startup == 0
    ${AndIf} $RunValue != ""
      DeleteRegValue HKCU "${RUN}" "$RunName"
    ${EndIf}
  ${EndIf}
  IfErrors fail
  WriteRegStr HKCU "${ARP}" "DisplayName" "BatteryHub"
  WriteRegStr HKCU "${ARP}" "Publisher" "BigTiger"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\BatteryHub.exe"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall-BatteryHub.exe"'
  WriteRegStr HKCU "${ARP}" "QuietUninstallString" '"$INSTDIR\Uninstall-BatteryHub.exe" /S'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
  IfErrors fail
  ; Only retire the old default program files after a successful replacement.
  ; Settings, history and any unknown user files remain untouched.
  ${If} $OldPath == "$LOCALAPPDATA\Programs\BatteryHub-Rust"
  ${AndIf} $OldPath != $INSTDIR
  ${AndIf} ${FileExists} "$OldPath\Uninstall-BatteryHub-Rust.exe"
    Delete "$OldPath\BatteryHub.exe"
    Delete "$OldPath\Uninstall-BatteryHub-Rust.exe"
    Delete "$OldPath\LICENSE"
    Delete "$OldPath\README.md"
    Delete "$OldPath\USBPcap-source.zip"
    Delete "$OldPath\USBPcap-NOTICE.txt"
    RMDir "$OldPath"
  ${EndIf}
  ${If} $OldPath == $INSTDIR
    Delete "$INSTDIR\Uninstall-BatteryHub-Rust.exe"
  ${EndIf}
  Delete "$SMPROGRAMS\BatteryHub (Rust).lnk"
  DeleteRegKey HKCU "${OLD}"
  SetErrorLevel 0
  Goto done
  fail:
    SetErrorLevel 14
    Quit
  done:
SectionEnd

Function un.onInit
  IfSilent uninstall
  SetSilent silent
  InitPluginsDir
  CopyFiles /SILENT "$INSTDIR\BatteryHub.exe" "$PLUGINSDIR\BatteryHub.exe"
  ClearErrors
  ExecWait '"$PLUGINSDIR\BatteryHub.exe" --remove-ui "$INSTDIR"' $0
  IfErrors cancel
  StrCmp $0 42 uninstall
  cancel:
    SetErrorLevel 2
    Quit
  uninstall:
FunctionEnd

Section "Uninstall"
  ReadRegStr $1 HKCU "${ARP}" "InstallLocation"
  ${If} $1 == $INSTDIR
    !insertmacro close_monitor
    Delete "$SMPROGRAMS\BatteryHub.lnk"
    Delete "$DESKTOP\BatteryHub.lnk"
    DeleteRegKey HKCU "${ARP}"
    !macro remove_run value
      ReadRegStr $0 HKCU "${RUN}" "${value}"
      ${If} $0 == '"$INSTDIR\BatteryHub.exe" --tray'
        DeleteRegValue HKCU "${RUN}" "${value}"
      ${EndIf}
    !macroend
    !insertmacro remove_run BatteryHub
    !insertmacro remove_run BatteryHubRust
  ${EndIf}
  Delete "$INSTDIR\BatteryHub.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\USBPcap-source.zip"
  Delete "$INSTDIR\USBPcap-NOTICE.txt"
  Delete "$INSTDIR\Uninstall-BatteryHub.exe"
  RMDir "$INSTDIR"
SectionEnd
