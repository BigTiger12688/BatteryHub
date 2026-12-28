# Compile a native UWP widget under the Store identity. Its PRI embeds App.xbf
# and must be indexed for the final package, not the standalone developer PFN.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Stage,[Parameter(Mandatory)][string]$MakeAppx)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$manifestPath = Join-Path $Stage 'AppxManifest.xml'
[xml]$hostManifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding utf8
$identity = $hostManifest.Package.Identity
$vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
$msbuild = & $vswhere -version '[17.0,18.0)' -latest -products '*' -requires Microsoft.Component.MSBuild -find 'MSBuild\Current\Bin\MSBuild.exe' | Select-Object -First 1
if (!$msbuild) { throw 'Install Visual Studio with the UWP C# and .NET Native tools.' }
$work = New-Item -ItemType Directory -Path (Join-Path (Split-Path $Stage) 'widget')
$source = Join-Path (Split-Path $PSScriptRoot) 'game-bar'
foreach ($file in 'Assets','App.xaml','App.xaml.cs','BatteryView.cs','BatteryHubWidget.csproj','Package.appxmanifest','BatteryHubWidget.v2') {
    Copy-Item -LiteralPath (Join-Path $source $file) -Destination $work.FullName -Recurse
}
$inputPath = Join-Path $work.FullName 'Package.appxmanifest'
[xml]$widget = Get-Content $inputPath -Raw -Encoding utf8
$widget.Package.Identity.SetAttribute('Name', $identity.Name)
$widget.Package.Identity.SetAttribute('Publisher', $identity.Publisher)
$widget.Package.Identity.SetAttribute('Version', $identity.Version)
$widget.Save($inputPath)
& $msbuild (Join-Path $work.FullName 'BatteryHubWidget.csproj') /restore /t:Build /p:Configuration=Release /p:Platform=x64 /m:2 /nologo /v:minimal
if ($LASTEXITCODE) { throw 'Game Bar widget build failed' }
$package = @(Get-ChildItem (Join-Path $work.FullName 'AppPackages') -File -Recurse -Filter 'BatteryHubWidget_*_x64.msix')
if ($package.Count -ne 1) { throw 'Expected one native widget package' }
$layout = Join-Path $work.FullName 'layout'
& $MakeAppx unpack /p $package[0].FullName /d $layout | Out-Null
if ($LASTEXITCODE) { throw 'Widget extraction failed' }
[xml]$compiled = Get-Content (Join-Path $layout 'AppxManifest.xml') -Raw -Encoding utf8
$root = $hostManifest.Package
$part = $compiled.Package
if ($part.Identity.Name -cne $identity.Name -or $part.Identity.Publisher -cne $identity.Publisher -or
    $part.Identity.Version -cne $identity.Version -or $part.Applications.Application.Id -cne 'Widget') { throw 'Wrong UWP identity' }
foreach ($file in 'BatteryHubWidget.exe','BatteryHubWidget.dll','BatteryHubWidget.v2','clrcompression.dll','resources.pri',
    'Microsoft.Gaming.XboxGameBar.dll','Microsoft.Gaming.XboxGameBar.winmd','Microsoft.Gaming.XboxGameBar.Private.winmd') {
    if (Test-Path (Join-Path $Stage $file)) { throw "Store file collision: $file" }
    Copy-Item -LiteralPath (Join-Path $layout $file) -Destination $Stage
}
foreach ($dep in $part.Dependencies.PackageDependency) {
    [void]$root.Dependencies.AppendChild($hostManifest.ImportNode($dep,$true))
}
$root.SetAttribute('xmlns:uap3','http://schemas.microsoft.com/appx/manifest/uap/windows10/3')
$root.SetAttribute('IgnorableNamespaces',($root.IgnorableNamespaces + ' uap3'))
[void]$root.Applications.AppendChild($hostManifest.ImportNode($part.Applications.Application,$true))
[void]$root.InsertBefore($hostManifest.ImportNode($part.Extensions,$true),$root.Capabilities)
$hostManifest.Save($manifestPath)
