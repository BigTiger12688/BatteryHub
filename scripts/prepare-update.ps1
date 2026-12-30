#requires -Version 7.2
# Never creates a tag, uploads an asset, or contacts GitHub. Sign is local.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('software','library')][string]$Product,
    [Parameter(Mandatory)][ValidateSet('prepare','sign','verify')][string]$Action,
    [string]$Directory,
    [string]$SignatureHex,
    [switch]$ZstdZip
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$Product = $Product.ToLowerInvariant()
if (!$Directory) { $Directory = Join-Path $root "dist/update-$Product" }
$Directory = [IO.Path]::GetFullPath($Directory, $PWD.Path)
if ($Action -eq 'prepare') {
    [void][IO.Directory]::CreateDirectory($Directory)
    if (Get-ChildItem -Force -LiteralPath $Directory) { throw 'Choose an empty output directory.' }
}
if ($SignatureHex -and ($Action -ne 'verify' -or $SignatureHex -cnotmatch '\A[0-9a-fA-F]{128}\z')) {
    throw 'Only the verify operation accepts a 64-byte hex signature.'
}
$utf8 = [Text.UTF8Encoding]::new($false, $true)

if ($Product -eq 'library') {
    $fileName = 'library.json'
    $file = Join-Path $Directory $fileName
    $metadata = Join-Path $Directory 'manifest.json'
    $assembler = Join-Path $root 'scripts/library.mjs'
    if ($Action -eq 'prepare') {
        & node $assembler $file
        if ($LASTEXITCODE) { throw 'Library assembly failed' }
    }
    $size = (Get-Item -LiteralPath $file).Length
    if ($size -lt 1 -or $size -gt 8MB) { throw 'Invalid library size.' }
    $document = [IO.File]::ReadAllText($file, $utf8)
    & node $assembler --check $file
    if ($LASTEXITCODE) {
        throw 'Library does not match the checked-out version. Verify the source revision.'
    }
    $catalog = ConvertFrom-Json -AsHashtable -InputObject $document
    if ($catalog.schema -ne 1 -or $catalog.version -isnot [long] -or
        $catalog.version -lt 1 -or $catalog.version -gt [uint32]::MaxValue -or
        $catalog.rules -isnot [array]) {
        throw 'Invalid library header. Run the Rust library tests before signing.'
    }
    $tag = "device-library-v$($catalog.version)"
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
    $expected = [ordered]@{
        schema = 1; version = $catalog.version; length = $size
        count = $catalog.rules.Count; sha256 = $hash
    } | ConvertTo-Json -Compress
} else {
    $toml = [IO.File]::ReadAllText((Join-Path $root 'Cargo.toml'))
    $version = [regex]::Match($toml, '(?m)^version = "([^"]+)"').Groups[1].Value
    $digits = '(?:0|[1-9][0-9]{0,8})'
    if ($version -cnotmatch "\A$digits\.$digits\.$digits(?:-(?:beta|rc)\.$digits)?\z") {
        throw 'Invalid software version.'
    }
    $tag = "V$version"
    $arch = [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant()
    if ($arch -notin 'x64','arm64') { throw 'Unsupported architecture.' }
    $fileName = "BatteryHub-$version-windows-$arch-Setup.exe"
    $file = Join-Path $Directory $fileName
    $metadata = "$file.sha256"
    if ($Action -eq 'prepare') {
        Copy-Item -LiteralPath (Join-Path $root "dist/$fileName") -Destination $file
    }
    $size = (Get-Item -LiteralPath $file).Length
    if ($size -lt 2 -or $size -gt 128MB) { throw 'Invalid setup size.' }
    $stream = [IO.File]::OpenRead($file)
    try {
        if ($stream.ReadByte() -ne 77 -or $stream.ReadByte() -ne 90) { throw 'Expected a Windows installer.' }
    } finally { $stream.Dispose() }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
    $expected = "$hash  $fileName`n"
}

if ($Action -eq 'prepare') {
    [IO.File]::WriteAllText($metadata, $expected, $utf8)
} elseif (![Linq.Enumerable]::SequenceEqual([IO.File]::ReadAllBytes($metadata), $utf8.GetBytes($expected))) {
    throw 'Metadata does not match the original payload.'
}

$assets = @($file, $metadata)
# Portable downloads are separate from the signed installer used by the updater.
if ($Product -eq 'software') {
    $base = "BatteryHub-$version-windows-$arch"
    $source = if ($Action -eq 'prepare') { Join-Path $root 'dist' } else { $Directory }
    foreach ($suffix in '.zip', '.zstd.zip') {
        $zipName = "$base$suffix"
        $inputZip = Join-Path $source $zipName
        $zipFile = Join-Path $Directory $zipName
        if ($suffix -eq '.zstd.zip') {
            # Do not pick up a previous local build when preparing only a standard ZIP.
            if ($Action -eq 'prepare' -and !$ZstdZip) { continue }
            if (!(Test-Path -LiteralPath $inputZip) -and !(Test-Path -LiteralPath "$inputZip.sha256")) { continue }
            if ((Get-Item -LiteralPath $inputZip).Length -ge $standardSize) { throw 'Zstandard ZIP must be smaller.' }
        } else {
            $standardSize = (Get-Item -LiteralPath $inputZip).Length
        }
        if ($Action -eq 'prepare') {
            Copy-Item -LiteralPath $inputZip,"$inputZip.sha256" -Destination $Directory
        }
        $zipHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipFile).Hash.ToLowerInvariant()
        if ([IO.File]::ReadAllText("$zipFile.sha256", $utf8).TrimEnd() -cne "$zipHash  $zipName") {
            throw 'Portable archive checksum or filename mismatch.'
        }
        $assets += @($zipFile, "$zipFile.sha256")
    }
}
if ($Action -ne 'prepare') {
    if ($Action -eq 'sign') {
        . (Join-Path $PSScriptRoot 'update-keys.ps1')
        Write-UpdateSignature -Purpose $Product -File $metadata
    } elseif ($SignatureHex) {
        [IO.File]::WriteAllBytes("$metadata.sig", [Convert]::FromHexString($SignatureHex))
    }
    $publicKey = Join-Path $root "keys/$Product.pub"
    node (Join-Path $PSScriptRoot 'update-key-tool.cjs') verify $metadata $publicKey
    if ($LASTEXITCODE -ne 0) { throw 'Ed25519 verification failed.' }
    $SignatureHex = [Convert]::ToHexString([IO.File]::ReadAllBytes("$metadata.sig"))
    $assets += "$metadata.sig"
}
[PSCustomObject]@{ Tag = $tag; Assets = $assets; SignatureHex = $SignatureHex }
