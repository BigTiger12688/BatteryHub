param([Parameter(Mandatory)][string]$Bundle, [Parameter(Mandatory)][string]$Zip, [switch]$ZstdZip)
$ErrorActionPreference = 'Stop'
$items = @('BatteryHub.exe','LICENSE','README.md','icons/128x128.png','USBPcap-source.zip','USBPcap-NOTICE.txt')
$items += 'device-library'
$zipPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Zip)
$stage = "$zipPath.$([guid]::NewGuid()).zip"
try {
    # The updater and Windows shell need an ordinary method-8 archive.
    if (Get-Command 7z.exe -ErrorAction Ignore) {
        Push-Location -LiteralPath $Bundle
        try {
            & 7z.exe a -tzip -mm=Deflate -mx=9 -mfb=258 -mpass=15 $stage @items
            if ($LASTEXITCODE) { throw 'Failed to compress portable files' }
        } finally { Pop-Location }
    } else {
        $paths = $items | ForEach-Object { Join-Path $Bundle $_ }
        $paths[3] = Join-Path $Bundle 'icons'
        Compress-Archive -LiteralPath $paths -DestinationPath $stage -CompressionLevel Optimal
    }
    $items = @($items | Where-Object { $_ -ne 'device-library' })
    $base = (Resolve-Path -LiteralPath $Bundle).Path
    $items += @(Get-ChildItem -LiteralPath "$base/device-library" -File -Recurse | ForEach-Object {
        [IO.Path]::GetRelativePath($base,$_.FullName).Replace('\','/')
    })
    $reader = [IO.Compression.ZipFile]::OpenRead($stage)
    try {
        if (@($reader.Entries | Where-Object { $_.Name }).Count -ne $items.Count) { throw 'Unexpected ZIP entries' }
        foreach ($item in $items) {
            $entry = $reader.GetEntry($item)
            if (!$entry) { throw "Missing file $item" }
            $stream = $entry.Open()
            try { $digest = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
            finally { $stream.Dispose() }
            if ($digest -ne (Get-FileHash -LiteralPath (Join-Path $Bundle $item)).Hash) { throw "Invalid ZIP entry $item" }
        }
    } finally { $reader.Dispose() }
    Move-Item -LiteralPath $stage -Destination $zipPath -Force
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage }
}
if ($ZstdZip) {
    $small = [IO.Path]::ChangeExtension($zipPath, 'zstd.zip')
    & python "$PSScriptRoot/portable.py" $Bundle $small
    if ($LASTEXITCODE) { throw 'Zstandard ZIP requires Python 3.14+' }
    if ((Get-Item -LiteralPath $small).Length -ge (Get-Item -LiteralPath $zipPath).Length) {
        Remove-Item -LiteralPath $small
        if (Test-Path -LiteralPath "$small.sha256") { Remove-Item -LiteralPath "$small.sha256" }
        Write-Host 'Skipping Zstandard ZIP because it would not reduce the download size.'
        return
    }
    $digest = (Get-FileHash -LiteralPath $small).Hash.ToLowerInvariant()
    "$digest  $([IO.Path]::GetFileName($small))" | Set-Content -Encoding ascii -LiteralPath "$small.sha256"
}
