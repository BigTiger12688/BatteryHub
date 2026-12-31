Unicode true
; Capture the initiating identity before UAC can switch accounts. The wizard
; still requests elevation, while /S inherits the caller's existing token.
RequestExecutionLevel user
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!define PUBLISHER "BigTiger"
!define DIFFERENT_USER 15
!define UNKNOWN_USER 16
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
!ifndef NUMVERSION
  !define NUMVERSION "${VERSION}.0"
!endif
VIProductVersion "${NUMVERSION}"
VIAddVersionKey "ProductName" "BatteryHub"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "BatteryHub"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "BatteryHub contributors, GPLv3+"
SetCompressor /SOLID lzma
SetCompressorDictSize 32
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
Var WizardOptions
Var ProtectedDir
Var LoginState
Var Migrate
Var Staged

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

; This code runs before reading installation state or extracting the UI.
; The SID argument can only veto an install, never select a profile or hive.
!macro profile_check prefix
Function ${prefix}ProfileError
  ; Direct "Run as different user" has no original caller to resume.
  IfSilent done
  System::Call 'kernel32::GetUserDefaultUILanguage() i .r0'
  IntOp $0 $0 & 0x3ff
  ${If} $0 == 4
    MessageBox MB_OK|MB_ICONSTOP "无法确认当前桌面的 Windows 账户。请返回自己的账户，直接双击安装或卸载程序，不要选择“以其他用户身份运行”。"
  ${Else}
    MessageBox MB_OK|MB_ICONSTOP "BatteryHub could not verify the desktop account. Sign in to your own Windows account and open the installer or uninstaller directly, without Run as different user."
  ${EndIf}
  done:
FunctionEnd

Function ${prefix}ReadUserSid
  ; $R0 is a query-only token handle. TOKEN_USER starts with a SID pointer.
  StrCpy $R1 ""
  System::Alloc 256
  Pop $R2
  StrCmp $R2 0 done
  System::Call 'advapi32::GetTokenInformation(p R0, i 1, p R2, i 256, *i .R3) i .R4'
  StrCmp $R4 0 free
  System::Call '*$R2(p .R3)'
  System::Call 'advapi32::ConvertSidToStringSidW(p R3, *p .R4) i .R5'
  StrCmp $R5 0 free
  System::Call '*$R4(&w${NSIS_MAX_STRLEN} .R1)'
  System::Call 'kernel32::LocalFree(p R4)'
  free:
    System::Free $R2
  done:
FunctionEnd

Function ${prefix}CheckProfile
  ; Windows 10+ pseudo-handle for the process token, no CloseHandle required.
  StrCpy $R0 -4
  Call ${prefix}ReadUserSid
  StrCmp $R1 "" unknown
  StrCpy $9 $R1
  ; Reject a credential switch before querying another user's shell. The
  ; latter may be inaccessible even with an elevated token.
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/BHOWNER=" $1
  IfErrors check_desktop
  StrCmp $1 $9 0 switched
  check_desktop:
  ; Reject direct Run As and updates initiated by a different account in
  ; this desktop session. Do not inspect an arbitrary explorer.exe or the
  ; console session: the installer may be running in a remote desktop.
  System::Call 'user32::GetShellWindow() p .R2'
  StrCmp $R2 0 no_shell
  System::Call 'user32::GetWindowThreadProcessId(p R2, *i .R3) i .R4'
  StrCmp $R4 0 unknown
  System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i R3) p .R4'
  StrCmp $R4 0 unknown
  System::Call 'advapi32::OpenProcessToken(p R4, i 8, *p .R0) i .R5'
  System::Call 'kernel32::CloseHandle(p R4)'
  StrCmp $R5 0 unknown
  Call ${prefix}ReadUserSid
  System::Call 'kernel32::CloseHandle(p R0)'
  StrCmp $R1 "" unknown
  StrCmp $R1 $9 ok
  !if "${prefix}" == ""
    Call ProfileError
  !endif
  switched:
  !if "${prefix}" == "un."
    Call un.ProfileError
  !endif
  SetErrorLevel ${DIFFERENT_USER}
  Quit
  no_shell:
    ; Non-interactive build agents have no desktop. Never install for a
    ; service account or infer an interactive account on its behalf.
    IfSilent 0 unknown
    StrCmp $9 "S-1-5-18" unknown
    StrCmp $9 "S-1-5-19" unknown
    StrCmp $9 "S-1-5-20" unknown
    ; If Explorer is restarting on an interactive desktop, fail closed.
    System::Call 'user32::GetProcessWindowStation() p .R2'
    System::Call '*(i 0,i 0,i 0) p .R3'
    StrCmp $R3 0 unknown
    System::Call 'user32::GetUserObjectInformationW(p R2, i 1, p R3, i 12, *i .R4) i .R5'
    System::Call '*$R3(i,i,i .R4)'
    System::Free $R3
    StrCmp $R5 0 unknown
    IntOp $R5 $R4 & 1
    StrCmp $R5 0 ok unknown
  unknown:
    Call ${prefix}ProfileError
    SetErrorLevel ${UNKNOWN_USER}
    Quit
  ok:
FunctionEnd
!macroend
!insertmacro profile_check ""
!insertmacro profile_check "un."

Function StartWizard
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/BHOWNER=" $1
  IfErrors initial
  UserInfo::GetAccountType
  Pop $0
  StrCmp $0 "Admin" ready failed
  initial:
    UserInfo::GetAccountType
    Pop $0
    StrCmp $0 "Admin" ready
    ; ShellExecuteEx lets us distinguish a different consenting account from
    ; cancellation or installation failure. Forward only the initiator's SID.
    StrCpy $1 "/BHOWNER=$9"
    StrCpy $2 "$EXEPATH"
    ; NSIS uses the 32-bit SHELLEXECUTEINFOW layout. Keep the three UTF-16
    ; buffers alive until ShellExecuteEx has consumed them.
    System::Call '*(&w6 "runas") p .R0'
    System::Call '*(&w${NSIS_MAX_STRLEN} r2) p .R1'
    System::Call '*(&w${NSIS_MAX_STRLEN} r1) p .R2'
    System::Call '*(i 60, i 0x140, p 0, p R0, p R1, p R2, p 0, i 1, p 0, p 0, p 0, p 0, i 0, p 0, p 0) p .r3'
    StrCmp $3 0 failed
    System::Call 'shell32::ShellExecuteExW(p r3) i .r4 ?e'
    Pop $5
    System::Call '*$3(i,i,p,p,p,p,p,i,p,p,p,p,i,p,p .r6)'
    System::Free $R0
    System::Free $R1
    System::Free $R2
    System::Free $3
    StrCmp $4 0 denied
    StrCmp $6 0 failed
    System::Call 'kernel32::WaitForSingleObject(p r6, i -1) i .r4'
    System::Call 'kernel32::GetExitCodeProcess(p r6, *i .r5) i .r7'
    System::Call 'kernel32::CloseHandle(p r6)'
    StrCmp $4 0 0 failed
    StrCmp $7 0 failed
    ; The elevated process did no work if credentials changed. Resume in
    ; this original, unelevated process using only its own user-writable paths.
    StrCmp $5 ${DIFFERENT_USER} ready
    SetErrorLevel $5
    Quit
  denied:
    StrCmp $5 1223 0 failed
    SetErrorLevel 2
    Quit
  failed:
    SetErrorLevel 12
    Quit
  ready:
FunctionEnd

Function .onInit
  SetShellVarContext current
  ${IfNot} ${RunningX64}
    SetErrorLevel 11
    Quit
  ${EndIf}
  Call CheckProfile
  IfSilent +2
  Call StartWizard
  ; The same account must own the desktop, the task and the installation.
  StrCpy $ProtectedDir "$PROGRAMFILES64\BigTiger\$9\BatteryHub"
  StrCpy $LoginState 0
  StrCpy $Migrate 0
  StrCpy $Staged 0
  StrCpy $Existing 0
  StrCpy $WizardOptions 0
  StrCpy $MenuLink 1
  StrCpy $DesktopLink 0
  StrCpy $Startup 0
  ReadRegStr $OldPath HKCU "${ARP}" "InstallLocation"
  ${If} $OldPath != ""
  ${AndIf} $INSTDIR == "$LOCALAPPDATA\Programs\BatteryHub"
    StrCpy $INSTDIR $OldPath
  ${EndIf}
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
  ${If} $Existing == 0
  ${AndIf} $INSTDIR == "$LOCALAPPDATA\Programs\BatteryHub"
  ${AndIfNot} ${Silent}
    UserInfo::GetAccountType
    Pop $0
    ${If} $0 == "Admin"
      StrCpy $INSTDIR $ProtectedDir
    ${EndIf}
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
  ; Only migrate a registered default installation in the initiating
  ; administrator's interactive session. Silent /D overrides stay explicit.
  ${If} $Existing == 1
  ${AndIf} $Startup != 2
    ${If} $OldPath == "$LOCALAPPDATA\Programs\BatteryHub"
    ${OrIf} $OldPath == "$LOCALAPPDATA\Programs\BatteryHub-Rust"
      ${If} $INSTDIR == "$LOCALAPPDATA\Programs\BatteryHub"
      ${OrIf} $INSTDIR == $ProtectedDir
        UserInfo::GetAccountType
        Pop $0
        StrCmp $0 "Admin" 0 migration_checked
        System::Call 'user32::GetShellWindow() p .r0'
        StrCmp $0 0 migration_checked
        ${If} $INSTDIR != $ProtectedDir
          ${GetParameters} $0
          ClearErrors
          ${GetOptions} $0 "/D=" $1
          IfErrors +2
          Goto migration_checked
        ${EndIf}
        InitPluginsDir
        SetOutPath "$PLUGINSDIR"
        File "..\dist\${BUNDLE}\BatteryHub.exe"
        ClearErrors
        ExecWait '"$PLUGINSDIR\BatteryHub.exe" --login-plan' $0
        IfErrors failed
        ${If} $0 == 0
          StrCpy $Migrate 1
          StrCpy $INSTDIR $ProtectedDir
        ${ElseIf} $INSTDIR == $ProtectedDir
          ; The wizard chose this directory but the plan changed meanwhile.
          Goto failed
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  migration_checked:
  ; If an update wizard offered migration, a changed Run value or an
  ; account switch must not turn its worker into an unguarded new install.
  ${If} $Existing == 1
  ${AndIf} $INSTDIR == $ProtectedDir
  ${AndIf} $Migrate == 0
    ${If} $OldPath == "$LOCALAPPDATA\Programs\BatteryHub"
    ${OrIf} $OldPath == "$LOCALAPPDATA\Programs\BatteryHub-Rust"
      Goto failed
    ${EndIf}
  ${EndIf}
  ; Probe with this package's helper, never a path read from HKCU.
  ${If} $Migrate == 1
    ; --login-plan already checked that no task exists.
  ${ElseIf} $OldPath == $ProtectedDir
  ${OrIf} $INSTDIR == $ProtectedDir
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File "..\dist\${BUNDLE}\BatteryHub.exe"
    ClearErrors
    ExecWait '"$PLUGINSDIR\BatteryHub.exe" --login-status' $LoginState
    IfErrors failed
    ${If} $LoginState == 1
      StrCpy $Startup 1
    ${ElseIf} $LoginState == 2
      StrCpy $Startup 2
    ${ElseIf} $LoginState != 0
      Goto failed
    ${EndIf}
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
    StrCpy $WizardOptions 1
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

!include "..\dist\${BUNDLE}-library.nsh"
!macro verify_dir base rel fail
  StrCpy $0 "${base}\${rel}"
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1 ?e'
  Pop $2
  ${If} $1 == -1
    ${If} $2 != 2
    ${AndIf} $2 != 3
      Goto ${fail}
    ${EndIf}
  ${Else}
    IntOp $1 $1 & 0x410
    ; Compare the numeric attribute mask (16), not its textual spelling.
    IntCmp $1 0x10 +1 ${fail} ${fail}
  ${EndIf}
!macroend
!macro verify_library base fail
  !insertmacro verify_dir "${base}" "device-library" ${fail}
  !insertmacro verify_dir "${base}" "device-library\rules" ${fail}
!macroend
!macro cleanup_library base
  !insertmacro verify_library "${base}" keep_library
  !insertmacro remove_library_files "${base}"
  RMDir "${base}\device-library\rules"
  RMDir "${base}\device-library"
  keep_library:
  ClearErrors
!macroend

Function CloseDesktop
  !insertmacro close_monitor
FunctionEnd

Function DiscardStaged
  ${If} $Staged == 1
    SetOutPath "$PLUGINSDIR"
    !insertmacro cleanup_library "$INSTDIR"
    Delete "$INSTDIR\BatteryHub.exe"
    Delete "$INSTDIR\Uninstall-BatteryHub.exe"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\README.md"
    Delete "$INSTDIR\USBPcap-source.zip"
    Delete "$INSTDIR\USBPcap-NOTICE.txt"
    RMDir "$INSTDIR"
    StrCpy $Staged 0
  ${EndIf}
FunctionEnd

Function .onInstFailed
  Call DiscardStaged
FunctionEnd

Section "BatteryHub" SecApp
  ; Perform the same preflight for silent and interactive installs, before
  ; closing the monitor or changing any files, shortcuts or registry values.
  StrCpy $0 $INSTDIR
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1 ?e'
  Pop $2
  ${If} $1 == -1
    StrCmp $2 2 allow
    StrCmp $2 3 allow conflict
  ${EndIf}
  ; A migration may never overwrite a pre-existing destination.
  StrCmp $Migrate 1 conflict
  IntOp $1 $1 & 0x410
  IntCmp $1 0x10 +1 conflict conflict
  StrCpy $3 0
  ${If} ${FileExists} "$INSTDIR\Uninstall-BatteryHub.exe"
  ${OrIf} ${FileExists} "$INSTDIR\Uninstall-BatteryHub-Rust.exe"
  ${OrIf} $OldPath == $INSTDIR
    StrCpy $3 1
  ${EndIf}
  !insertmacro check_payload "BatteryHub.exe"
  !insertmacro verify_library "$INSTDIR" conflict
  !insertmacro check_library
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
  ${If} $INSTDIR == $ProtectedDir
  ${OrIf} $OldPath == $ProtectedDir
    UserInfo::GetAccountType
    Pop $0
    ${If} $0 != "Admin"
      SetErrorLevel 5
      Quit
    ${EndIf}
  ${EndIf}
  ${If} $Migrate == 1
    CreateDirectory "$PROGRAMFILES64\BigTiger\$9"
    StrCpy $0 "$INSTDIR"
    System::Call 'kernel32::CreateDirectoryW(w r0, p 0) i .r1'
    StrCmp $1 0 conflict
    StrCpy $Staged 1
  ${Else}
    Call CloseDesktop
  ${EndIf}
  ClearErrors
  SetOutPath "$INSTDIR"
  File "..\dist\${BUNDLE}\BatteryHub.exe"
  SetOutPath "$INSTDIR\device-library"
  File /r "..\dist\${BUNDLE}\device-library\*.*"
  SetOutPath "$INSTDIR"
  File "..\LICENSE"
  File "..\README.md"
  File "..\third_party\usbpcap\USBPcap-source.zip"
  File "..\third_party\usbpcap\USBPcap-NOTICE.txt"
  WriteUninstaller "$INSTDIR\Uninstall-BatteryHub.exe"
  IfErrors fail
  ${If} $Migrate == 1
    ; The helper verifies the payload and owns rollback of task, links and
    ; registry. It never opens settings, profiles, history or the monitor.
    SectionGetSize ${SecApp} $1
    ExecWait '"$INSTDIR\BatteryHub.exe" --login-migrate=$DesktopLink$MenuLink$Startup,$1' $0
    IfErrors fail
    StrCmp $0 0 0 fail
    StrCpy $Staged 0
    Goto retire
  ${EndIf}
  ; Register before removing an old Run entry. Never recreate a task on a
  ; plain upgrade, or re-enable a task disabled in Task Scheduler.
  ${If} $INSTDIR == $ProtectedDir
  ${AndIf} $Startup == 1
  ${AndIf} $LoginState == 0
    ExecWait '"$INSTDIR\BatteryHub.exe" --login-enable' $0
    IfErrors fail
    StrCmp $0 0 0 fail
  ${EndIf}
  ${If} $OldPath == $ProtectedDir
  ${AndIf} $LoginState != 0
    ${If} $INSTDIR != $ProtectedDir
    ${OrIf} $Startup == 0
      ExecWait '"$PLUGINSDIR\BatteryHub.exe" --login-remove' $0
      IfErrors fail
      StrCmp $0 0 0 fail
    ${EndIf}
  ${EndIf}
  ; Register the installed payload before touching optional shell folders.
  ; Use one per-user entry for both interactive setup and Store /S.
  WriteRegStr HKCU "${ARP}" "DisplayName" "BatteryHub"
  WriteRegStr HKCU "${ARP}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" '"$INSTDIR\BatteryHub.exe",0'
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall-BatteryHub.exe"'
  WriteRegStr HKCU "${ARP}" "QuietUninstallString" '"$INSTDIR\Uninstall-BatteryHub.exe" /S'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
  WriteRegStr HKCU "${ARP}" "URLInfoAbout" "https://github.com/BigTiger12688/BatteryHub"
  WriteRegStr HKCU "${ARP}" "HelpLink" "https://github.com/BigTiger12688/BatteryHub/issues"
  SectionGetSize ${SecApp} $0
  WriteRegDWORD HKCU "${ARP}" "EstimatedSize" $0
  IfErrors fail
  ; Some fresh Windows profiles have no Programs folder yet. A redirected,
  ; unavailable shell folder must not invalidate an unattended install.
  !macro apply_link folder flag
    ClearErrors
    ${If} "${folder}" != ""
      ${If} ${flag} == 1
        CreateDirectory "${folder}"
        CreateShortcut "${folder}\BatteryHub.lnk" "$INSTDIR\BatteryHub.exe"
      ${ElseIf} $Existing == 1
        Delete "${folder}\BatteryHub.lnk"
      ${EndIf}
    ${ElseIf} ${flag} == 1
      SetErrors
    ${EndIf}
    ${If} ${Errors}
    ${AndIf} $WizardOptions == 1
      Goto fail
    ${EndIf}
    ClearErrors
  !macroend
  !insertmacro apply_link "$SMPROGRAMS" $MenuLink
  !insertmacro apply_link "$DESKTOP" $DesktopLink
  ClearErrors
  ReadRegStr $0 HKCU "${RUN}" "$RunName"
  ${If} $0 == $RunValue
    ClearErrors
    ${If} $Startup == 1
    ${AndIf} $INSTDIR != $ProtectedDir
      ${If} $RunValue == ""
      ${OrIf} $RunValue == '"$OldPath\BatteryHub.exe" --tray'
      ${OrIf} $RunValue == '"$INSTDIR\BatteryHub.exe" --tray'
        WriteRegStr HKCU "${RUN}" "$RunName" '"$INSTDIR\BatteryHub.exe" --tray'
      ${EndIf}
    ${ElseIf} $Startup != 2
      ${If} $RunValue == '"$OldPath\BatteryHub.exe" --tray'
      ${OrIf} $RunValue == '"$INSTDIR\BatteryHub.exe" --tray'
        DeleteRegValue HKCU "${RUN}" "$RunName"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  IfErrors fail
  retire:
  ${If} $Migrate == 1
    ; Defer shutdown until the transaction has succeeded. A locked old
    ; payload can safely be left behind. Never delete the profile directory.
    Call CloseDesktop
    Delete "$OldPath\BatteryHub.exe"
    ${If} $OldPath == "$LOCALAPPDATA\Programs\BatteryHub-Rust"
      Delete "$OldPath\Uninstall-BatteryHub-Rust.exe"
    ${Else}
      Delete "$OldPath\Uninstall-BatteryHub.exe"
    ${EndIf}
    RMDir "$OldPath"
    SetErrorLevel 0
    Goto done
  ${EndIf}
  ; Only retire the old default program files after a successful replacement.
  ; Settings, history and any unknown user files remain untouched.
  ${If} $OldPath == "$LOCALAPPDATA\Programs\BatteryHub-Rust"
  ${AndIf} $OldPath != $INSTDIR
  ${AndIf} ${FileExists} "$OldPath\Uninstall-BatteryHub-Rust.exe"
    !insertmacro cleanup_library "$OldPath"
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
  ${If} "$SMPROGRAMS" != ""
    Delete "$SMPROGRAMS\BatteryHub (Rust).lnk"
  ${EndIf}
  DeleteRegKey HKCU "${OLD}"
  SetErrorLevel 0
  Goto done
  fail:
    Call DiscardStaged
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
  Delete "$R0\new-year-2027.json"
  Delete "$R0\history.json"
  Delete "$R0\communication.json"
  Delete "$R0\runtime-learning.json"
  Delete "$R0\battery-study.json"
  Delete "$R0\known.json"
  Delete "$R0\status.json"
  Delete "$R0\profiles.json"
  Delete "$R0\device-library.bin"
  Delete "$R0\library-overrides.json"
  Delete "$R0\local-rules.lock"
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
  Delete "$R0\communication.*.tmp"
  Delete "$R0\runtime-learning.*.tmp"
  Delete "$R0\battery-study.*.tmp"
  Delete "$R0\library-overrides.json.*.tmp"
  Delete "$R0\known.*.tmp"
  Delete "$R0\status.*.tmp"
  Delete "$R0\pending-*.tmp"
  Delete "$R0\profiles.json.*.tmp"
  Delete "$R0\official-disabled.json.*.tmp"
  IfErrors failed
  ; Only the explicit Delete data option reaches this section. Never walk
  ; a junction and never delete other files in the user's profile directory.
  StrCpy $0 "$R0\local-rules"
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1 ?e'
  Pop $2
  StrCmp $1 -1 0 check_rules
  StrCmp $2 2 rules_done
  StrCmp $2 3 rules_done failed
  check_rules:
    IntOp $2 $1 & 0x410
    IntCmp $2 0x10 +1 failed failed
    ClearErrors
    FindFirst $1 $2 "$0\????-????.*"
    IfErrors rules_close
  rules_loop:
    StrCpy $3 $2 1 4
    StrCmp $3 "-" 0 rules_next
    StrCpy $3 $2 4
    StrCpy $4 $2 4 5
    StrCpy $3 "$3$4"
    System::Call 'shlwapi::StrSpnW(w r3, w "0123456789ABCDEF") i .r4'
    StrCmp $4 8 0 rules_next
    StrCpy $3 $2 "" 9
    StrCmp $3 ".json" rules_delete
    StrCmp $3 ".inactive" rules_delete
    ; Backup after bad JSON or an interrupted atomic write.
    StrCpy $4 $3 6
    StrCmp $4 ".json." 0 rules_backup
    StrCpy $4 $3 "" 22
    StrCmp $4 ".tmp" 0 rules_next
    StrCpy $3 $3 16 6
    Goto rules_nonce
  rules_backup:
    StrCpy $4 $3 1
    StrCmp $4 "." 0 rules_next
    StrCpy $4 $3 "" 17
    StrCmp $4 ".bad" 0 rules_next
    StrCpy $3 $3 16 1
  rules_nonce:
    System::Call 'shlwapi::StrSpnW(w r3, w "0123456789abcdef") i .r4'
    StrCmp $4 16 0 rules_next
  rules_delete:
    ClearErrors
    Delete "$0\$2"
    IfErrors 0 rules_next
    FindClose $1
    Goto failed
  rules_next:
    FindNext $1 $2
    IfErrors rules_close
    Goto rules_loop
  rules_close:
    FindClose $1
    RMDir "$0"
  rules_done:
  ; Retain exported files, custom translations and shared runtime caches.
  RMDir "$R0"
  done:
    ClearErrors
    Return
  failed:
    SetErrors
FunctionEnd

Function un.onInit
  SetShellVarContext current
  Call un.CheckProfile
  ; A different signed-in user may also have access to a shared drive.
  ; Require their own registration to point to this exact installation.
  ReadRegStr $1 HKCU "${ARP}" "InstallLocation"
  ${If} $1 != $INSTDIR
    Call un.ProfileError
    SetErrorLevel ${DIFFERENT_USER}
    Quit
  ${EndIf}
  ; A custom location (e.g. Program Files) may still need same-user UAC.
  ; Probe directory write access without creating a file. Silent callers must
  ; provide sufficient rights themselves. Never drop registration on denial.
  StrCpy $0 $INSTDIR
  System::Call 'kernel32::CreateFileW(w r0, i 2, i 7, p 0, i 3, i 0x02000000, p 0) p .r1'
  ${If} $1 == -1
    IfSilent denied
    UserInfo::GetAccountType
    Pop $0
    StrCmp $0 "Admin" denied
    ClearErrors
    ExecShell "runas" "$INSTDIR\Uninstall-BatteryHub.exe" "/BHOWNER=$9"
    IfErrors denied
    SetErrorLevel 0
    Quit
    denied:
      SetErrorLevel 5
      Quit
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r1)'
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
  ${If} $1 != $INSTDIR
    SetErrorLevel ${DIFFERENT_USER}
    Quit
  ${EndIf}
  !insertmacro close_monitor
  ClearErrors
  ${If} $INSTDIR == "$PROGRAMFILES64\BigTiger\$9\BatteryHub"
    ; An open handle without FILE_SHARE_DELETE would leave the user
    ; installed but with no logon task. Check before removing the task.
    StrCpy $0 "$INSTDIR\BatteryHub.exe"
    System::Call 'kernel32::CreateFileW(w r0, i 0x10000, i 7, p 0, i 3, i 0, p 0) p .r1'
    StrCmp $1 -1 remove_failed
    System::Call 'kernel32::CloseHandle(p r1)'
    ClearErrors
    ExecWait '"$INSTDIR\BatteryHub.exe" --login-remove' $0
    IfErrors remove_failed
    StrCmp $0 0 0 remove_failed
  ${EndIf}
  Delete "$INSTDIR\BatteryHub.exe"
  IfErrors remove_failed
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\USBPcap-source.zip"
  Delete "$INSTDIR\USBPcap-NOTICE.txt"
  IfErrors remove_failed
  !insertmacro cleanup_library "$INSTDIR"
  Delete "$INSTDIR\Uninstall-BatteryHub.exe"
  IfErrors remove_failed
  ReadRegStr $1 HKCU "${ARP}" "InstallLocation"
  ${If} $1 == $INSTDIR
    ${If} "$SMPROGRAMS" != ""
      Delete "$SMPROGRAMS\BatteryHub.lnk"
    ${EndIf}
    ${If} "$DESKTOP" != ""
      Delete "$DESKTOP\BatteryHub.lnk"
    ${EndIf}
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
  RMDir "$INSTDIR"
  SetErrorLevel 0
  Goto removed
  remove_failed:
    SetErrorLevel 5
    Quit
  removed:
SectionEnd
