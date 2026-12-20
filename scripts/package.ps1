# Run with PowerShell 7 from a clean checkout on Windows.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo fmt --all --check
    if ($LASTEXITCODE) { throw "Formatting failed" }
    cargo clippy --locked --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw "Clippy failed" }
    cargo test --locked
    if ($LASTEXITCODE) { throw "Tests failed" }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw "Build failed" }

    $version = (Get-Content -Raw Cargo.toml | Select-String -Pattern '(?m)^version = "([^"]+)"').Matches[0].Groups[1].Value
    $name = "BatteryHub-$version-windows-$([System.Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant())"
    $bundle = Join-Path 'dist' $name
    New-Item -Path $bundle -ItemType Directory -Force | Out-Null
    Copy-Item -LiteralPath 'target/release/BatteryHub.exe','LICENSE','README.md' -Destination $bundle -Force
    $exe = Join-Path $bundle 'BatteryHub.exe'
    $result = & $exe --demo --json | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $result.Count -ne 4 -or $result[0].percent -ne 86) {
        throw "Packaged executable failed the JSON smoke test"
    }
    $zip = Join-Path 'dist' "$name.zip"
    Compress-Archive -LiteralPath $exe,"$bundle/LICENSE","$bundle/README.md" -DestinationPath $zip -Force
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
    "$hash  $name.zip" | Set-Content -Encoding ascii -LiteralPath "$zip.sha256"
    Get-Item -LiteralPath $exe,$zip,"$zip.sha256" | Select-Object FullName,Length
}
finally {
    Pop-Location
}
