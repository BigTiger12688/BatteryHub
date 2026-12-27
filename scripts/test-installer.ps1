#Requires -Version 7.0
# From PowerShell: ./scripts/test-installer.ps1 -Bundle BatteryHub-0.6.5-windows-x64
# Default mode compiles the same NSIS source with private profile/registry paths.
# Only a disposable hosted runner may install the unmodified distribution.
param([Parameter(Mandatory)][string]$Bundle, [switch]$HostedRunner, [switch]$TestLogin)
if ($TestLogin -and ($HostedRunner -or !([Security.Principal.WindowsPrincipal]::new(
    [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)))) {
    throw 'Use an elevated interactive account with an isolated test installer for -TestLogin'
}
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Use x64 PowerShell on Windows' }
if ($Bundle -notmatch '^BatteryHub-[a-zA-Z0-9.-]+$') { throw 'Invalid bundle name' }
$version = (Get-Content -Raw "$root/tauri.conf.json" | ConvertFrom-Json).version
$source = "$root/dist/$Bundle/BatteryHub.exe"
$setup = "$root/dist/$Bundle-Setup.exe"
$arp = 'Software\Microsoft\Windows\CurrentVersion\Uninstall'
$run = 'Software\Microsoft\Windows\CurrentVersion\Run'
$menu = [Environment]::GetFolderPath('Programs')
$desktop = [Environment]::GetFolderPath('DesktopDirectory')
$profileDir = $env:LOCALAPPDATA
$registryRoots = @("HKCU:\$arp", "HKLM:\$arp", 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')
if ($HostedRunner) {
    if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'The real installer test requires a GitHub-hosted runner'
    }
} else {
    $id = [guid]::NewGuid().ToString('N')
    $profileDir = "$root\target\Store QA $id"
    $menu = "$profileDir\Menu"
    $desktop = "$profileDir\Desktop"
    $setup = "$profileDir\BatteryHub-QA.exe"
    $scope = "Software\BatteryHubInstallerTest-$id"
    $script = Get-Content -LiteralPath "$root/installer/BatteryHub.nsi" -Raw
    $script = $script.Replace($arp, "$scope\Uninstall").Replace($run, "$scope\Run").
        Replace('$LOCALAPPDATA', $profileDir).Replace('$SMPROGRAMS', $menu).Replace('$DESKTOP', $desktop).
        Replace('BatteryHub.Rust.Monitor', "BatteryHub.Test.$id").Replace('..\', "$root\")
    $script = $script -replace '(?m)^OutFile .*$', ('OutFile "' + $setup + '"')
    if ($script -match 'Software\\Microsoft|\$LOCALAPPDATA|\$SMPROGRAMS|\$DESKTOP\b|BatteryHub\.Rust\.Monitor' -or
        !$script.Contains("InstallDir `"$profileDir\Programs\BatteryHub`"")) { throw 'Failed to isolate installer' }
    # Simulate the user's explicit data-deletion choice in this private
    # uninstaller only. Never run the uninstall UI or touch real app data.
    if (!$TestLogin) {
        $remove = @($script -split '\r?\n' | Where-Object { $_ -match 'ExecWait .*--remove-ui' })
        if ($remove.Count -ne 1) { throw 'Unexpected removal dialog' }
        $script = $script.Replace($remove[0], '    StrCpy $0 43')
    }
    $arp = "$scope\Uninstall"
    $run = "$scope\Run"
    $registryRoots += "HKCU:\$arp"
    # Only in this isolated build, exercise the interactive parent/child
    # handoff without a credential prompt. Substitute a different SID in
    # the child and a headless stand-in for the wizard's Install button.
    $wizard = @'
  System::Call 'kernel32::GetCurrentProcessId() i .r4'
  FileOpen $6 "$EXEDIR\wizard.pid" w
  FileWrite $6 "$4"
  FileClose $6
  ExecWait '"$EXEPATH" /S /BH=111 /D=$INSTDIR' $0
'@
    $child = @'
  IfSilent +5
  System::Call 'kernel32::GetCurrentProcessId() i .r4'
  FileOpen $6 "$EXEDIR\child.pid" w
  FileWrite $6 "$4"
  FileClose $6
  StrCmp $1 $9 0 switched
'@
    $uiLine = @($script -split '\r?\n' | Where-Object { $_ -match 'ExecWait .*--setup-ui' })
    if ($uiLine.Count -ne 1) { throw 'Unexpected wizard entry point' }
    $script = $script -replace '(?m)^    StrCmp \$0 "Admin" ready\r?$', '    StrCpy $$0 "User"'
    $script = $script.Replace('w6 "runas"', 'w6 "open"').
        Replace('StrCpy $1 "/BHOWNER=$9"', 'StrCpy $1 "/BHOWNER=S-1-0-0"').
        Replace('StrCmp $1 $9 0 switched', $child).
        Replace($uiLine[0], $wizard)
    if ($script.Contains('w6 "runas"') -or !$script.Contains('w6 "open"') -or
        !$script.Contains('"/BHOWNER=S-1-0-0"') -or !$script.Contains('child.pid')) {
        throw 'Cannot simulate cross-account setup safely'
    }
    New-Item -ItemType Directory -Path $profileDir | Out-Null
    Set-Content -LiteralPath "$profileDir/test.nsi" -Value $script -Encoding utf8BOM
    $builder = @((Get-Command makensis.exe -ErrorAction Ignore).Source,
        "${env:ProgramFiles(x86)}\NSIS\makensis.exe", "$env:LOCALAPPDATA\tauri\NSIS-3.13\makensis.exe") |
        Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
    if (!$builder) { throw 'NSIS 3 is required' }
    & $builder /V2 "/DVERSION=$version" "/DBUNDLE=$Bundle" "$profileDir/test.nsi"
    if ($LASTEXITCODE) { throw 'Test package build failed' }
}

function Get-ProgramEntries {
    foreach ($path in $registryRoots) {
        if (Test-Path -LiteralPath $path) {
            foreach ($key in (Get-Item -LiteralPath $path).GetSubKeyNames()) { "$path\$key" }
        }
    }
}
function Invoke-SilentPackage([string]$File, [string]$Options = '/S', [int]$ExpectedCode = 0) {
    $process = Start-Process -FilePath $File -ArgumentList $Options -WindowStyle Hidden -PassThru
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (!$process.WaitForExit(50)) {
        $process.Refresh()
        if ($process.MainWindowHandle -ne 0) { throw "Unexpected setup window: $File" }
        if ($timer.Elapsed.TotalSeconds -gt 90) { throw "Timeout: $File" }
    }
    if ($process.ExitCode -ne $ExpectedCode) { throw "$File returned $($process.ExitCode), expected $ExpectedCode" }
}
function Get-LoginCommand {
    # Disabling startup leaves an existing Run key without our value.
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($run)
    if ($null -ne $key) {
        try { return $key.GetValue('BatteryHub') }
        finally { $key.Dispose() }
    }
}
function Test-ProductInfo([string]$File) {
    $info = (Get-Item -LiteralPath $File).VersionInfo
    if ($info.CompanyName -cne 'BigTiger' -or $info.ProductName -cne 'BatteryHub' -or
        $info.ProductVersion -ne $version) { throw "Incorrect PE product information: $File" }
}

$entry = "HKCU:\$arp\BatteryHub"
$folder = "$profileDir\Programs\BatteryHub"
$uninstall = "$folder\Uninstall-BatteryHub.exe"
$link = "$menu\BatteryHub.lnk"
foreach ($path in @($entry, "${entry}Rust", $folder, $link, "$desktop\BatteryHub.lnk", "$menu\BatteryHub (Rust).lnk")) {
    if (Test-Path -LiteralPath $path) { throw "Not a clean test profile: $path" }
}
Test-ProductInfo $setup
Test-ProductInfo $source
if (Get-LoginCommand) { throw 'Existing BatteryHub startup command in test profile' }
$before = @(Get-ProgramEntries)
$hash = (Get-FileHash -LiteralPath $source).Hash
$owner = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($TestLogin) {
    # Keep the production desktop, uninstall registry and monitor isolated. The
    # protected folder and Scheduler identity must be real and initially unused.
    $folder = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) "BigTiger\$owner\BatteryHub"
    $taskName = "BatteryHub Login $owner"
    $scheduler = New-Object -ComObject Schedule.Service
    $scheduler.Connect()
    $tasks = $scheduler.GetFolder('\')
    if ((Test-Path -LiteralPath $folder) -or ($tasks.GetTasks(1) | Where-Object Name -eq $taskName)) {
        throw 'Refusing to touch an existing installation or login task'
    }
    $exe = "$folder\BatteryHub.exe"
    $uninstall = "$folder\Uninstall-BatteryHub.exe"
    Invoke-SilentPackage $source '--login-enable' 10
    Invoke-SilentPackage $setup "/S /BH=111 /D=$folder"
    if ((Get-FileHash -LiteralPath $exe).Hash -ne $hash) { throw 'Wrong protected executable' }
    Invoke-SilentPackage $exe '--login-status' 1
    $task = $tasks.GetTask($taskName)
    $definition = $task.Definition
    if ($definition.Actions.Count -ne 1 -or $definition.Actions.Item(1).Path -ne $exe -or
        $definition.Actions.Item(1).Arguments -ne '--tray' -or $definition.Principal.RunLevel -ne 1 -or
        $definition.Principal.LogonType -ne 3 -or $definition.Triggers.Item(1).Type -ne 9 -or
        $definition.Settings.DisallowStartIfOnBatteries -or $definition.Settings.StopIfGoingOnBatteries -or
        $definition.Settings.ExecutionTimeLimit -ne 'PT0S' -or (Get-LoginCommand)) { throw 'Unexpected task definition' }
    Write-Output 'Protected installation and scoped interactive task verified'
    $task.Enabled = $false
    Invoke-SilentPackage $setup
    Invoke-SilentPackage $exe '--login-status' 2
    $tasks.GetTask($taskName).Enabled = $true
    Invoke-SilentPackage $setup
    Invoke-SilentPackage $exe '--login-status' 1
    Invoke-SilentPackage $setup '/S /BH=110'
    Invoke-SilentPackage $exe '--login-status' 0
    Invoke-SilentPackage $setup '/S /BH=111'
    Invoke-SilentPackage $exe '--login-status' 1
    Write-Output 'Upgrade, disabled state and toggling verified'
    $lock = [IO.File]::OpenRead($exe)
    try {
        Invoke-SilentPackage $uninstall "/S _?=$folder" 5
        Invoke-SilentPackage $source '--login-status' 1
        if (!(Test-Path -LiteralPath $entry)) { throw 'Locked install lost registration' }
    } finally { $lock.Dispose() }
    Write-Output 'Locked protected file retained task and registration'
    # Let NSIS relocate itself. _?= would lock the very file it must delete.
    Invoke-SilentPackage $uninstall
    $limit = [datetime]::UtcNow.AddSeconds(45)
    while ((Test-Path -LiteralPath $folder) -or (Test-Path -LiteralPath $entry)) {
        if ([datetime]::UtcNow -gt $limit) { throw 'Protected uninstall incomplete' }
        Start-Sleep -Milliseconds 200
    }
    Invoke-SilentPackage $source '--login-status' 0
    if ((Test-Path -LiteralPath $exe) -or (Test-Path -LiteralPath $entry) -or (Get-LoginCommand) -or
        (Test-Path -LiteralPath $link) -or (Test-Path -LiteralPath "$desktop\BatteryHub.lnk")) {
        throw 'Login uninstall left active registration or links'
    }
    foreach ($key in @("$scope\Uninstall", "$scope\Run", $scope)) {
        [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($key, $false)
    }
    Remove-Item -LiteralPath $setup, "$profileDir/test.nsi"
    foreach ($dir in @($menu, $desktop, $profileDir)) {
        if (Test-Path -LiteralPath $dir) { [IO.Directory]::Delete($dir) }
    }
    Write-Output 'Protected uninstall verified'
    return
}
$other = 'S-1-0-0'
Invoke-SilentPackage $setup "/S /BHOWNER=$other /BH=111" 15
if ((Test-Path -LiteralPath $entry) -or (Test-Path -LiteralPath $folder) -or
    (Test-Path -LiteralPath $link) -or (Get-LoginCommand)) { throw 'Cross-account setup modified the target profile' }
Write-Output 'Mismatched owner refused before installation'
$data = "$profileDir\BatteryHub-Rust"
if (Test-Path -LiteralPath $data) { throw 'User data already exists' }
New-Item -ItemType Directory -Path $data | Out-Null
New-Item -ItemType Directory -Path "$data/local-rules" | Out-Null
$fixtures = @{
    'local-rules.lock' = 'QA'
    'local-rules/FA01-0020.json' = '{"id":"FA01:0020"}'
    'local-rules/FA01-0021.inactive' = '{"id":"FA01:0021"}'
    'local-rules/FA01-0022.0123456789abcdef.bad' = 'bad'
    'local-rules/FA01-0022.json.0123456789abcdef.tmp' = 'tmp'
    'communication.json' = '{}'
    'runtime-learning.json' = '{"series":{}}'
    'history.json' = '[{"percent":61}]'
    'settings.json' = '{"language":"zh-CN"}'
    'profiles.json' = '[{"name":"QA"}]'
}
foreach ($file in $fixtures.Keys) {
    Set-Content -LiteralPath "$data/$file" -Value $fixtures[$file] -NoNewline
}
function Assert-ProfilePreserved {
    foreach ($file in $fixtures.Keys) {
        if ((Get-Content -LiteralPath "$data/$file" -Raw) -cne $fixtures[$file]) {
            throw "Modified user file: $file"
        }
    }
}
$ordinaryFolder = $folder
$protectedFolder = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) "BigTiger\$owner\BatteryHub"
$protectedLogin = $false
function Confirm-LoginState([int]$Wanted) {
    if ($protectedLogin) {
        if (Get-LoginCommand) { throw 'Duplicate Run entry in protected installation' }
        Invoke-SilentPackage $source '--login-status' $Wanted
    }
}
foreach ($stage in @('Clean install', 'Upgrade', 'In-place reinstall')) {
    if ($HostedRunner -and $stage -eq 'Upgrade') {
        # Hosted Windows runs the actual package with an interactive admin
        # token. Local tests redirect the registration and must stay isolated.
        Invoke-SilentPackage $source '--login-plan'
        $folder = $protectedFolder
        $uninstall = "$folder\Uninstall-BatteryHub.exe"
        $protectedLogin = $true
    }
    $options = if ($stage -eq 'Clean install') { '/S' } else { "/S /BHOWNER=$owner" }
    Invoke-SilentPackage $setup $options
    $added = @(Get-ProgramEntries | Where-Object { $_ -notin $before })
    if ($added.Count -ne 1 -or $added[0] -ne $entry) { throw "Unexpected program entries: $added" }
    $app = Get-ItemProperty -LiteralPath $entry
    if ($app.DisplayName -cne 'BatteryHub' -or $app.Publisher -cne 'BigTiger' -or
        $app.DisplayVersion -ne $version -or $app.InstallLocation -ne $folder -or $app.EstimatedSize -le 0 -or
        $app.UninstallString -ne ('"' + $uninstall + '"') -or
        $app.QuietUninstallString -ne ('"' + $uninstall + '" /S')) { throw "Invalid uninstall entry at $stage. Expected $folder, got $($app.InstallLocation)" }
    Confirm-LoginState 0
    if ($protectedLogin -and (Test-Path -LiteralPath "$ordinaryFolder\BatteryHub.exe")) {
        throw 'Old executable left installed after migration'
    }
    Test-ProductInfo $uninstall
    if ((Get-FileHash -LiteralPath "$folder\BatteryHub.exe").Hash -ne $hash) { throw 'Payload mismatch' }
    if (!(Test-Path -LiteralPath $link) -or (Test-Path -LiteralPath "$desktop\BatteryHub.lnk") -or
        (Get-LoginCommand)) {
        throw 'Unexpected shortcuts or autostart'
    }
    $exes = @(Get-ChildItem -LiteralPath $folder -Filter '*.exe' -Recurse)
    if ($exes.Count -ne 2) { throw 'Extra executable installed' }
    Assert-ProfilePreserved
    Write-Output "$stage passed: /S, one entry, $($app.DisplayName) $version by $($app.Publisher)"
}
# The wizard passes desktop, menu and login as three flags to the same worker.
# A plain /S upgrade must preserve both enabled and disabled choices.
foreach ($login in @(1, 0, 1)) {
    $expected = if ($login -and !$protectedLogin) { '"' + $folder + '\BatteryHub.exe" --tray' } else { $null }
    foreach ($options in @("/S /BH=01$login", '/S')) {
        Invoke-SilentPackage $setup $options
        Confirm-LoginState $login
        if ((Get-LoginCommand) -cne $expected) { throw "Incorrect login setting after $options ($login)" }
    }
}
Write-Output 'Autostart passed: enabled, disabled, retained on silent upgrade'
Invoke-SilentPackage $setup "/S /BHOWNER=$other /BH=000" 15
if ((Get-LoginCommand) -cne $expected -or !(Test-Path -LiteralPath $link)) { throw 'Cross-account update changed login or shortcuts' }
Confirm-LoginState 1
# _?= keeps NSIS in the calling process so we observe the actual exit code.
Invoke-SilentPackage $uninstall "/S /BHOWNER=$other _?=$folder" 15
if (!(Test-Path -LiteralPath $entry) -or !(Test-Path -LiteralPath $uninstall) -or
    (Get-LoginCommand) -cne $expected) { throw 'Cross-account uninstall changed the original profile' }
Write-Output 'Mismatched owner refused on upgrade and uninstall'
if (!$HostedRunner) {
    # A real second process must reject the SID, and the original process
    # must resume the wizard.
    if (Test-Path -LiteralPath "$profileDir/child.pid") { throw 'Unexpected handoff during silent setup' }
    $parent = Start-Process -FilePath $setup -WindowStyle Hidden -PassThru
    if (!$parent.WaitForExit(90000) -or $parent.ExitCode -ne 0) { throw 'Wizard handoff failed' }
    $childId = [int](Get-Content -LiteralPath "$profileDir/child.pid" -Raw)
    $wizardId = [int](Get-Content -LiteralPath "$profileDir/wizard.pid" -Raw)
    if (!$childId -or $childId -eq $parent.Id -or $wizardId -ne $parent.Id) {
        throw 'Wizard was not resumed by the initiating process'
    }
    Invoke-SilentPackage $setup
    Assert-ProfilePreserved
    $shell = New-Object -ComObject WScript.Shell
    foreach ($path in @($link, "$desktop\BatteryHub.lnk")) {
        if (!(Test-Path -LiteralPath $path) -or $shell.CreateShortcut($path).TargetPath -ne "$folder\BatteryHub.exe") {
            throw "Wrong shortcut target after handoff: $path"
        }
    }
    if ((Get-ItemProperty -LiteralPath $entry).InstallLocation -ne $folder -or (Get-LoginCommand) -cne $expected) {
        throw 'Wrong install folder or startup entry after handoff'
    }
    Write-Output 'Simulated credential switch passed: original wizard PID, folder, both shortcut targets and login'
    $locked = [IO.File]::OpenRead("$folder\BatteryHub.exe")
    try {
        Invoke-SilentPackage $uninstall "/S _?=$folder" 5
        if (!(Test-Path -LiteralPath $entry) -or !(Test-Path -LiteralPath $uninstall) -or
            (Get-LoginCommand) -cne $expected) { throw 'Failed uninstall lost registration' }
        Write-Output 'Locked file: uninstall registration and login retained'
    } finally {
        $locked.Dispose()
    }
}
Invoke-SilentPackage $uninstall
# NSIS may finish cleanup in a temporary child process.
$limit = [datetime]::UtcNow.AddSeconds(45)
while ((Test-Path -LiteralPath $folder) -or (Test-Path -LiteralPath $entry)) {
    if ([datetime]::UtcNow -gt $limit) { throw 'Silent uninstall incomplete' }
    Start-Sleep -Milliseconds 150
}
if ((Test-Path -LiteralPath $link) -or (Test-Path -LiteralPath "$desktop\BatteryHub.lnk") -or (Get-LoginCommand)) {
    throw 'Shortcut or startup command left behind'
}
Assert-ProfilePreserved
Confirm-LoginState 0
Write-Output 'Silent uninstall passed, settings, profiles and history preserved'

# Exercise the original release installers (pinned by GitHub asset
# digests) on disposable Windows only. Keep release builds independent of
# the availability of historical downloads.
if ($HostedRunner -and $env:GITHUB_REPOSITORY -eq 'BigTiger12688/BatteryHub' -and
    $env:GITHUB_WORKFLOW -eq 'Windows build and test') {
    $packages = [ordered]@{
        '0.6.7' = '41b678999797a8646177e7c923d9d14c997068d5bf8d67798ce68db7b90d4d55'
        '1.0.0' = '37481e2f131127f346a0f977891a5ebf3046ecb033ead3bc07a9d8cb95b3c5f4'
    }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($prior in $packages.Keys) {
        $asset = "BatteryHub-$prior-windows-x64-Setup.exe"
        $path = Join-Path $env:RUNNER_TEMP $asset
        $url = "https://github.com/BigTiger12688/BatteryHub/releases/download/v$prior/$asset"
        Invoke-WebRequest -Uri $url -OutFile $path -MaximumRetryCount 2 -RetryIntervalSec 5
        if ((Get-FileHash -LiteralPath $path).Hash -ne $packages[$prior]) { throw "Invalid $asset" }
        Invoke-SilentPackage $path '/S /BH=111'
        if ((Get-ItemProperty $entry).DisplayVersion -ne $prior -or
            (Get-LoginCommand) -cne ('"' + $ordinaryFolder + '\BatteryHub.exe" --tray')) {
            throw "Unexpected baseline for $asset"
        }
        Invoke-SilentPackage $source '--login-plan'
        $saved = (Get-FileHash -LiteralPath "$desktop\BatteryHub.lnk").Hash
        $handle = [IO.File]::OpenRead($link)
        try { Invoke-SilentPackage $setup '/S' 14 } finally { $handle.Dispose() }
        if ((Get-ItemProperty $entry).InstallLocation -ne $ordinaryFolder -or
            (Get-LoginCommand) -cne ('"' + $ordinaryFolder + '\BatteryHub.exe" --tray') -or
            (Get-FileHash -LiteralPath "$desktop\BatteryHub.lnk").Hash -ne $saved -or
            (Test-Path -LiteralPath $protectedFolder)) { throw "Failed rollback from $prior" }
        Invoke-SilentPackage $source '--login-status' 0
        Assert-ProfilePreserved
        Invoke-SilentPackage $setup
        Confirm-LoginState 1
        foreach ($shortcut in @($link, "$desktop\BatteryHub.lnk")) {
            if ($shell.CreateShortcut($shortcut).TargetPath -ne "$protectedFolder\BatteryHub.exe") {
                throw "Incorrect migrated shortcut for $prior"
            }
        }
        if ((Get-ItemProperty $entry).InstallLocation -ne $protectedFolder -or
            (Get-FileHash -LiteralPath "$protectedFolder\BatteryHub.exe").Hash -ne $hash -or
            (Test-Path -LiteralPath "$ordinaryFolder\BatteryHub.exe")) { throw "Failed migration from $prior" }
        Assert-ProfilePreserved
        Invoke-SilentPackage $uninstall
        $deadline = [datetime]::UtcNow.AddSeconds(45)
        while ((Test-Path -LiteralPath $protectedFolder) -or (Test-Path -LiteralPath $entry)) {
            if ([datetime]::UtcNow -gt $deadline) { throw "Failed uninstall after $prior" }
            Start-Sleep -Milliseconds 200
        }
        Confirm-LoginState 0
        Assert-ProfilePreserved
        Write-Output "Published $prior installer passed rollback, migration, task, links, user data and uninstall"
    }
}
if (!$HostedRunner) {
    Invoke-SilentPackage $setup
    Assert-ProfilePreserved
    $unrelated = Join-Path $data 'exported.json'
    $userNote = Join-Path $data 'local-rules/user-note.json'
    Set-Content -LiteralPath $userNote -Value 'note' -NoNewline
    Set-Content -LiteralPath $unrelated -Value 'export' -NoNewline
    $removal = Start-Process -FilePath $uninstall -WindowStyle Hidden -PassThru
    if (!$removal.WaitForExit(90000) -or $removal.ExitCode) { throw 'Explicit data deletion failed' }
    $deadline = [datetime]::UtcNow.AddSeconds(45)
    while ((Test-Path -LiteralPath $folder) -or (Test-Path -LiteralPath $entry)) {
        if ([datetime]::UtcNow -gt $deadline) { throw 'Explicit uninstall incomplete' }
        Start-Sleep -Milliseconds 150
    }
    foreach ($file in $fixtures.Keys) {
        if (Test-Path -LiteralPath "$data/$file") { throw "Left behind $file after confirmed data deletion" }
    }
    if ((Get-Content -LiteralPath $unrelated -Raw) -cne 'export') { throw 'Unrelated data lost' }
    if ((Get-Content -LiteralPath $userNote -Raw) -cne 'note') { throw 'Unexpected local-rules cleanup' }
    Remove-Item -LiteralPath $unrelated, $userNote
    [IO.Directory]::Delete("$data/local-rules")
    Write-Output 'Explicit deletion passed, unrelated export preserved'
    foreach ($key in @("$scope\Uninstall", "$scope\Run", $scope)) {
        [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($key, $false)
    }
    Remove-Item -LiteralPath $setup, "$profileDir/test.nsi"
    Remove-Item -LiteralPath "$profileDir/child.pid", "$profileDir/wizard.pid"
    foreach ($dir in @($menu, $desktop, "$profileDir\Programs", $data, $profileDir)) { [IO.Directory]::Delete($dir) }
}
