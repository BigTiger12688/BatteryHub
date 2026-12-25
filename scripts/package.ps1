# Run with PowerShell 7 from a clean checkout on Windows.
param([switch]$ZstdZip, [switch]$CheckOnly, [switch]$DeviceToolsChecked)
$ErrorActionPreference = 'Stop'

function Get-InstallerNumericVersion([string]$Version) {
    # NSIS stores each component of VS_FIXEDFILEINFO as an unsigned WORD.
    # Keep the full channel suffix in display strings and artifact names.
    $digits = '(?:0|[1-9][0-9]{0,8})'
    if ($Version -cnotmatch "\A$digits\.$digits\.$digits(?:-(?:beta|rc)\.$digits)?\z") {
        throw "Unsupported BatteryHub version: $Version"
    }
    $base = $Version.Split('-')[0]
    foreach ($part in $base.Split('.')) {
        if ([int]$part -gt 65535) { throw "NSIS version components cannot exceed 65535: $Version" }
    }
    return "$base.0"
}

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $version = (Get-Content -Raw Cargo.toml | Select-String -Pattern '(?m)^version = "([^"]+)"').Matches[0].Groups[1].Value
    $numericVersion = Get-InstallerNumericVersion $version
    npm --prefix frontend ci --no-audit --no-fund
    if ($LASTEXITCODE) { throw "Frontend dependency installation failed" }
    npm --prefix frontend run build
    if ($LASTEXITCODE) { throw "Frontend build failed" }
    cargo fmt --all --check
    if ($LASTEXITCODE) { throw "Formatting failed" }
    cargo clippy --locked --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw "Clippy failed" }
    cargo test --locked
    if ($LASTEXITCODE) { throw "Tests failed" }
    cargo test --locked --example device_trial
    if ($LASTEXITCODE) { throw "Device trial review tests failed" }
    if (!$DeviceToolsChecked) {
        cargo build --locked --example device_request --example device_trial
        if ($LASTEXITCODE) { throw "Device request classifier build failed" }
        node --test scripts/device-request.test.mjs scripts/device-trials.test.mjs
        if ($LASTEXITCODE) { throw "Device request tests failed" }
    }
    if ($CheckOnly) { return }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw "Build failed" }

    $name = "BatteryHub-$version-windows-$([System.Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant())"
    $bundle = Join-Path 'dist' $name
    New-Item -Path $bundle -ItemType Directory -Force | Out-Null
    Copy-Item -LiteralPath 'target/release/BatteryHub.exe','LICENSE','README.md' -Destination $bundle -Force
    New-Item -Path "$bundle/icons" -ItemType Directory -Force | Out-Null
    Copy-Item -LiteralPath 'third_party/usbpcap/USBPcap-source.zip','third_party/usbpcap/USBPcap-NOTICE.txt' -Destination $bundle -Force
    Copy-Item -LiteralPath 'icons/128x128.png' -Destination "$bundle/icons" -Force
    & "$PSScriptRoot/stage-library.ps1" -Bundle $bundle -NSIS "dist/$name-library.nsh"
    $exe = Join-Path $bundle 'BatteryHub.exe'
    $result = & $exe --demo --json | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $result.Count -ne 4 -or $result[0].percent -ne 86) {
        throw "Packaged executable failed the JSON smoke test"
    }
    $zip = Join-Path 'dist' "$name.zip"
    & "$PSScriptRoot/portable.ps1" -Bundle $bundle -Zip $zip -ZstdZip:$ZstdZip
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
    "$hash  $name.zip" | Set-Content -Encoding ascii -LiteralPath "$zip.sha256"
    $nsis = @(Get-Command makensis.exe -ErrorAction Ignore | Select-Object -ExpandProperty Source)
    $nsis += "${env:ProgramFiles(x86)}\NSIS\makensis.exe", "$env:LOCALAPPDATA\tauri\NSIS-3.13\makensis.exe"
    $builder = $nsis | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (!$builder) { throw "Install NSIS 3 to build the Windows installer" }
    & $builder /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DNUMVERSION=$numericVersion" "/DBUNDLE=$name" installer/BatteryHub.nsi
    if ($LASTEXITCODE) { throw "NSIS failed" }
    $setup = Join-Path 'dist' "$name-Setup.exe"
    # Run the actual distribution on disposable hosted Windows VMs only.
    if ($env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted') {
        & "$PSScriptRoot/test-installer.ps1" -Bundle $name -HostedRunner
    }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $setup).Hash.ToLowerInvariant()
    "$hash  $name-Setup.exe" | Set-Content -Encoding ascii -LiteralPath "$setup.sha256"
    Get-Item -LiteralPath $exe,$zip,$setup,"$zip.sha256","$setup.sha256" | Select-Object FullName,Length
}
finally {
    Pop-Location
}
