# Windows x64. Only Partner Center signs the resulting package.
[CmdletBinding()]
param([string]$Tag, [switch]$SkipFrontend)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $sdk = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots').KitsRoot10
    $tools = Get-ChildItem -Path (Join-Path $sdk 'bin\10.*\x64\makeappx.exe') |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (!$tools) { throw 'Install the Windows SDK with MakeAppx.exe' }
    $version = (Get-Content -Raw tauri.conf.json | ConvertFrom-Json).version
    if ($version -cnotmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$' -or
        ($Tag -and $Tag -ne "V$version")) { throw "Expected a matching stable tag for $version" }
    $cargoVersion = [regex]::Match((Get-Content -Raw Cargo.toml),'(?m)^version = "([^"]+)"').Groups[1].Value
    if ($cargoVersion -ne $version -or (Get-Content -Raw frontend/package.json | ConvertFrom-Json).version -ne $version) {
        throw 'Version mismatch across Rust, Tauri and frontend'
    }
    # Store requires a positive major and reserves the fourth field.
    $v = [version]$version
    if ($v.Major -lt 1 -or $v.Major -gt 65535 -or $v.Minor -gt 65535 -or $v.Build -gt 65535) {
        throw 'MSIX version out of range'
    }
    $storeVersion = "$version.0"
    if (!$SkipFrontend) {
        npm --prefix frontend ci --no-audit --no-fund
        if ($LASTEXITCODE) { throw 'npm ci failed' }
        npm --prefix frontend run build
        if ($LASTEXITCODE) { throw 'Frontend failed' }
    }
    $target = 'x86_64-pc-windows-msvc'
    cargo build --target $target --release --locked --features ms-store --bin BatteryHub
    if ($LASTEXITCODE) { throw 'Store build failed' }
    $work = New-Item -ItemType Directory -Path ('target/msix/' + [guid]::NewGuid().ToString('N'))
    $stage = New-Item -ItemType Directory -Path (Join-Path $work.FullName 'stage')
    $assets = New-Item -ItemType Directory -Path (Join-Path $stage.FullName 'Assets')
    Copy-Item -LiteralPath "target/$target/release/BatteryHub.exe",'LICENSE' -Destination $stage.FullName
    & "$PSScriptRoot/stage-library.ps1" -Bundle $stage.FullName
    [xml]$manifest = Get-Content -Raw store/AppxManifest.xml
    $manifest.Package.Identity.Version = $storeVersion
    # Rust's translation table has English keys, a separate zh-CN source and locale=value columns.
    $header = (Get-Content -Encoding UTF8 -TotalCount 1 src/lang/labels.tsv) -split "`t"
    $languages = @('en-US','zh-CN') + @($header | Select-Object -Skip 1 | ForEach-Object {
        ($_ -split '=', 2)[0]
    })
    $installerLanguages = @(Get-Content -Encoding UTF8 frontend/src/setup-languages.tsv | ForEach-Object {
        (($_ -split "`t")[0] -replace '^en$', 'en-US')
    })
    if (($languages | Sort-Object -Unique).Count -ne $languages.Count -or
        (Compare-Object $languages $installerLanguages -CaseSensitive)) { throw 'Check the UI and installer locales' }
    $resources = $manifest.Package.Resources
    $resources.RemoveAll()
    foreach ($language in $languages) {
        $resource = $manifest.CreateElement('Resource', $resources.NamespaceURI)
        $resource.SetAttribute('Language', $language)
        [void]$resources.AppendChild($resource)
    }
    $manifest.Save((Join-Path $stage.FullName 'AppxManifest.xml'))
    Add-Type -AssemblyName System.Drawing
    foreach ($item in @{ StoreLogo=50; Square44x44Logo=44; Square150x150Logo=150 }.GetEnumerator()) {
        $size = $item.Value
        $icon = [Drawing.Icon]::new((Resolve-Path 'icons/icon.ico').Path,256,256)
        $image = $icon.ToBitmap()
        $bitmap = [Drawing.Bitmap]::new($size,$size)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $graphics.DrawImage($image,0,0,$size,$size)
            $bitmap.Save((Join-Path $assets.FullName ($item.Key + '.png')), [Drawing.Imaging.ImageFormat]::Png)
        } finally {
            $graphics.Dispose()
            $bitmap.Dispose()
            $image.Dispose()
            $icon.Dispose()
        }
    }
    & "$PSScriptRoot/store-widget.ps1" -Stage $stage.FullName -MakeAppx $tools.FullName
    $output = New-Item -ItemType Directory -Path 'dist/store' -Force
    $msix = Join-Path $output.FullName "BatteryHub-$storeVersion-x64.msix"
    & $tools.FullName pack /d $stage.FullName /p $msix /o /l
    if ($LASTEXITCODE) { throw 'MSIX packaging failed' }
    $verify = Join-Path $work.FullName 'unpacked'
    & $tools.FullName unpack /p $msix /d $verify /o
    if ($LASTEXITCODE) { throw 'Unpacking failed' }
    $exe = Join-Path $verify 'BatteryHub.exe'
    $readings = & $exe --demo --json | ConvertFrom-Json
    if ($LASTEXITCODE -or $readings.Count -ne 4 -or $readings[0].percent -ne 86) { throw 'MSIX smoke test failed' }
    [xml]$packed = Get-Content -Raw (Join-Path $verify 'AppxManifest.xml')
    if (Compare-Object $languages @($packed.Package.Resources.Resource.Language) -CaseSensitive) {
        throw 'Missing or incorrect MSIX language declarations'
    }
    Write-Host "Verified $($languages.Count) UI languages: $($languages -join ', ')"
    if ($packed.Package.Identity.Version -ne $storeVersion -or
        $packed.Package.Identity.Name -cne 'BigTiger.BatteryHubbyBigTiger' -or
        $packed.Package.Identity.Publisher -cne 'CN=58B631CD-0857-48C6-8421-18B89975C5C3' -or
        @(Get-ChildItem $verify -Recurse -Filter '*.exe').Count -ne 2 -or
        !(Test-Path (Join-Path $verify 'BatteryHubWidget.exe')) -or
        (Get-Content -LiteralPath (Join-Path $verify 'BatteryHubWidget.v2') -Raw).Trim() -cne 'BatteryHub.Hud.v2' -or
        @($packed.Package.Applications.Application).Count -ne 2 -or
        !$packed.SelectSingleNode("//*[local-name()='Application' and @Id='BatteryHub' and @Executable='BatteryHub.exe']//*[local-name()='StartupTask' and @TaskId='BatteryHubLogin' and @Enabled='false']") -or
        !$packed.SelectSingleNode("//*[local-name()='Application' and @Id='Widget' and @Executable='BatteryHubWidget.exe']/*[local-name()='VisualElements' and @AppListEntry='none']") -or
        !$packed.SelectSingleNode("//*[local-name()='Application' and @Id='Widget']//*[local-name()='AppExtension' and @Id='Batteries' and @Name='microsoft.gameBarUIExtension']")) { throw 'Unexpected Store identity or payload' }
    Get-FileHash -Algorithm SHA256 -LiteralPath $msix
    if ($env:GITHUB_OUTPUT) { "package=$msix" | Add-Content -LiteralPath $env:GITHUB_OUTPUT }
} finally {
    Pop-Location
}
