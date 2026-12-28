# Independently versioned, unsigned Partner Center input. No desktop payload.
[CmdletBinding()]
param([string]$Tag)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repo=Split-Path $PSScriptRoot
$root=New-Item -ItemType Directory -Path (Join-Path $repo ('target/msix/'+[guid]::NewGuid().ToString('N')))
$vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
$msbuild = & $vswhere -version '[17.0,18.0)' -latest -products '*' -requires Microsoft.Component.MSBuild -find 'MSBuild\Current\Bin\MSBuild.exe' | Select-Object -First 1
if (!$msbuild) { throw 'Install Visual Studio with the UWP C# and .NET Native tools.' }
$work = New-Item -ItemType Directory -Path (Join-Path $root.FullName 'widget')
$source = Join-Path (Split-Path $PSScriptRoot) 'game-bar'
foreach ($file in 'Assets','App.xaml','App.xaml.cs','BatteryView.cs','BatteryHubWidget.csproj','Package.appxmanifest','BatteryHubWidget.v2') {
    Copy-Item -LiteralPath (Join-Path $source $file) -Destination $work.FullName -Recurse
}
$inputPath = Join-Path $work.FullName 'Package.appxmanifest'
[xml]$widget = Get-Content $inputPath -Raw -Encoding utf8
$version=$widget.Package.Identity.Version
if ($version -cnotmatch '^[1-9]\d*\.\d+\.\d+\.0$' -or ($Tag -and $Tag -cne ('Widget-V'+([version]$version).ToString(3)))) { throw 'Widget tag mismatch' }
$widget.Package.Identity.Name='BigTiger.BatteryHubGameBarWidget'
$widget.Package.Identity.Publisher='CN=58B631CD-0857-48C6-8421-18B89975C5C3'
$widget.Package.Properties.DisplayName='BatteryHub Game Bar Widget'
$widget.Package.Applications.Application.VisualElements.DisplayName='BatteryHub Game Bar Widget'
# The desktop client supplies translated pixels. Declare all supported locales.
$resources=$widget.Package.Resources
$resources.RemoveAll()
$languages=@('en-US','zh-CN')+@(((Get-Content "$repo/src/lang/labels.tsv" -First 1 -Encoding utf8) -split "`t") | Select-Object -Skip 1 | ForEach-Object {($_ -split '=',2)[0]})
# Windows registration rejects neutral uz even though MakeAppx accepts it.
$languages = @($languages -replace '^uz$', 'uz-Latn-UZ')
if (@($languages | Sort-Object -Unique).Count -ne 26) {throw 'Unexpected locale set'}
foreach ($language in $languages) {
    $entry=$widget.CreateElement('Resource',$resources.NamespaceURI)
    $entry.SetAttribute('Language',$language)
    [void]$resources.AppendChild($entry)
}
$widget.Save($inputPath)
& $msbuild (Join-Path $work.FullName 'BatteryHubWidget.csproj') /restore /t:Build /p:Configuration=Release /p:Platform=x64 /p:UapAppxPackageBuildMode=CI /p:AppxBundle=Never /m:2 /nologo /v:minimal
if ($LASTEXITCODE) { throw 'Game Bar widget build failed' }
# Store must compile the managed UWP package. Never substitute the native sideload MSIX.
$packages = @(Get-ChildItem (Join-Path $work.FullName 'AppPackages') -File -Filter 'BatteryHubWidget_*_x64.msixupload')
if ($packages.Count -ne 1) { throw 'Expected one managed widget Store upload' }
$output=New-Item -ItemType Directory -Force -Path "$repo/dist/widget"
$upload=Join-Path $output.FullName "BatteryHubWidget-$version-x64.msixupload"
Copy-Item -LiteralPath $packages[0].FullName -Destination $upload -Force
Get-FileHash $upload
if ($env:GITHUB_OUTPUT) { "package=$upload" | Add-Content -LiteralPath $env:GITHUB_OUTPUT }
