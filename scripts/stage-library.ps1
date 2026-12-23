param([Parameter(Mandatory)][string]$Bundle, [string]$NSIS)
$ErrorActionPreference='Stop'
$Bundle = (Resolve-Path -LiteralPath $Bundle).Path
$source = Join-Path $PSScriptRoot '../device-library'
$target = Join-Path $Bundle 'device-library'
$check = [Collections.Generic.List[string]]::new()
$remove = [Collections.Generic.List[string]]::new()
$expected = [Collections.Generic.HashSet[string]]::new()
foreach ($sub in @('', 'rules')) {
    $directory = Join-Path $target $sub
    if (Test-Path -LiteralPath $directory) {
        if ((Get-Item -LiteralPath $directory -Force).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) { throw 'Unexpected junction in bundle' }
    } else { [void][IO.Directory]::CreateDirectory($directory) }
    $files = if ($sub) { Get-ChildItem -LiteralPath (Join-Path $source $sub) -Filter '*.json' -File } else { Get-Item -LiteralPath (Join-Path $source 'metadata.json') }
    foreach ($file in $files) {
        if ($file.Name -cnotmatch '^[A-Za-z0-9._-]+\.json$') {throw "Unexpected filename $file"}
        $name = if ($sub) { "device-library\$sub\$($file.Name)" } else { "device-library\$($file.Name)" }
        $path = Join-Path $Bundle $name
        if ((Test-Path -LiteralPath $path) -and (Get-Item -LiteralPath $path -Force).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {throw 'Unexpected link in bundle'}
        Copy-Item -LiteralPath $file.FullName -Destination $path -Force
        [void]$expected.Add([IO.Path]::GetFullPath($path))
        $check.Add('  !insertmacro check_payload "'+$name+'"')
        $remove.Add('  Delete "$'+'{base}\'+$name+'"')
    }
}
foreach ($item in Get-ChildItem -LiteralPath $target -File -Recurse -Force) {
    if (!$expected.Contains($item.FullName)) {throw "Stale bundle file $item. Use a fresh build directory."}
}
if ($NSIS) {
    @('!macro check_library') + $check.ToArray() + @('!macroend','!macro remove_library_files base') + $remove.ToArray() + @('!macroend') |
        Set-Content -LiteralPath $NSIS -Encoding utf8
}
