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
    StrCpy $2 50
    wait_for_monitor:
      Sleep 100
      FindWindow $0 "BatteryHub.Rust.Monitor"
      IntOp $2 $2 - 1
      StrCmp $0 0 closed
      IntCmp $2 0 closed closed wait_for_monitor
    closed:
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

; Only our own files can conflict. Other applications may use sibling
; subfolders inside BatteryHub. Never follow a link at a destination file.
!macro check_payload name
  StrCpy $0 "$INSTDIR\${name}"
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1 ?e'
  Pop $2
  ${If} $1 == -1
    ${If} $2 != 2
    ${AndIf} $2 != 3
      Goto conflict
    ${EndIf}
  ${Else}
    IntOp $1 $1 & 0x410
    ${If} $1 != 0
    ${OrIf} $3 != 1
      Goto conflict
    ${EndIf}
  ${EndIf}
!macroend

Section "BatteryHub"
  ; Perform the same preflight for silent and interactive installs, before
  ; closing the monitor or changing any files, shortcuts or registry values.
  StrCpy $0 $INSTDIR
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1 ?e'
  Pop $2
  ${If} $1 == -1
    StrCmp $2 2 allow
    StrCmp $2 3 allow conflict
  ${EndIf}
  IntOp $1 $1 & 0x410
  IntCmp $1 0x10 +1 conflict conflict
  StrCpy $3 0
  ${If} ${FileExists} "$INSTDIR\Uninstall-BatteryHub.exe"
  ${OrIf} ${FileExists} "$INSTDIR\Uninstall-BatteryHub-Rust.exe"
  ${OrIf} $OldPath == $INSTDIR
    StrCpy $3 1
  ${EndIf}
  !insertmacro check_payload "BatteryHub.exe"
  !insertmacro check_payload "LICENSE"
  !insertmacro check_payload "README.md"
  !insertmacro check_payload "USBPcap-source.zip"
  !insertmacro check_payload "USBPcap-NOTICE.txt"
  !insertmacro check_payload "Uninstall-BatteryHub.exe"
  Goto allow
  conflict:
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

; Only the registered interactive uninstaller can request this operation.
; Never recursively remove the data directory or follow a junction.
Function un.delete_user_data
  ReadRegStr $1 HKCU "${ARP}" "InstallLocation"
  StrCmp $1 "$INSTDIR" 0 failed
  !insertmacro close_monitor
  StrCmp $0 0 +2
  Goto failed
  StrCpy $R0 "$LOCALAPPDATA\BatteryHub-Rust"
  StrCpy $0 $R0
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1 ?e'
  Pop $2
  ${If} $1 == -1
    StrCmp $2 2 done
    StrCmp $2 3 done
    Goto failed
  ${EndIf}
  IntOp $2 $1 & 0x410
  IntCmp $2 0x10 +1 failed failed
  ClearErrors
  Delete "$R0\ai.json"
  Delete "$R0\settings.json"
  Delete "$R0\history.json"
  Delete "$R0\known.json"
  Delete "$R0\status.json"
  Delete "$R0\profiles.json"
  Delete "$R0\official-disabled.json"
  Delete "$R0\pending-device.json"
  Delete "$R0\hid-families.tsv"
  Delete "$R0\g435-estimate.json"
  Delete "$R0\checks.json"
  Delete "$R0\checks.tmp"
  Delete "$R0\trace.log"
  Delete "$R0\ai-????????????????.tmp"
  Delete "$R0\settings.*.tmp"
  Delete "$R0\history.*.tmp"
  Delete "$R0\known.*.tmp"
  Delete "$R0\status.*.tmp"
  Delete "$R0\pending-*.tmp"
  Delete "$R0\profiles.json.*.tmp"
  Delete "$R0\official-disabled.json.*.tmp"
  IfErrors failed
  ; Retain exported files, custom translations and shared runtime caches.
  RMDir "$R0"
  done:
    ClearErrors
    Return
  failed:
    SetErrors
FunctionEnd

Function un.onInit
  IfSilent uninstall
  SetSilent silent
  InitPluginsDir
  CopyFiles /SILENT "$INSTDIR\BatteryHub.exe" "$PLUGINSDIR\BatteryHub.exe"
  StrCpy $3 ""
  prompt:
    ClearErrors
    ExecWait '"$PLUGINSDIR\BatteryHub.exe" --remove-ui "$INSTDIR" $3' $0
    IfErrors cancel
    StrCmp $0 42 uninstall
    StrCmp $0 43 0 cancel
    StrCpy $0 0
    Call un.delete_user_data
    IfErrors retry uninstall
  retry:
    StrCpy $3 "retry"
    Goto prompt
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
