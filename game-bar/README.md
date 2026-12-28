# BatteryHub for Xbox Game Bar

## 赛前定位

安装版、便携版和商店版均可在「游戏模式」单独安装、更新或卸载 BatteryHub Game Bar Widget。启用游戏电量浮窗，选择「Xbox Game Bar」，点击「打开并定位」。按 Win + G，拖到目标屏幕并固定。选择「常驻」后，收起游戏栏仍会在桌面和游戏中显示所选设备的实时电量。没有有效读数时不显示电量。要让点击落到下方游戏，请在游戏栏顶部工具栏选择「启用单击浏览」，这会影响所有固定的小组件。桌面浮窗的位置单独保存。

电量和低电指示条可独立选择输出方式。按 Win + G，分别固定 BatteryHub 和 BatteryHub Strip，把后者拖到屏幕边缘。具体边界由游戏栏决定。收起游戏栏后可以试显指示条。游戏期间隐藏电量不会关闭独立的低电提醒。桌面浮窗的多屏设置单独保留。需要普通桌面浮窗时，请手动切换显示方式。独占全屏可能遮挡桌面浮窗，具体兼容性取决于游戏、系统和游戏栏设置。

## Before playing

Installer, portable and Store users can install, update or remove BatteryHub Game Bar Widget separately in Game mode. Enable the battery overlay, select Xbox Game Bar, then open the widget. Press Win + G, drag the widget to your screen and pin it. In Always mode the pinned widget keeps showing available live readings on the desktop and in games after you dismiss Game Bar. Enable click-through on the Game Bar toolbar to pass clicks to the game. This affects all pinned widgets. The desktop overlay keeps its own position.

Xbox Game Bar follows the pin. Desktop mode uses only the standard window. Switch to Desktop manually to use the ordinary window instead. Some exclusive games can hide ordinary desktop windows. The package registers two independent widgets. Move and pin BatteryHub Strip separately near the edge allowed by Game Bar. Each widget has its own frame buffer, heartbeat and acknowledgement. Dismiss Game Bar to test it. During gameplay the strip can appear without the battery readings. Desktop monitor preferences are saved separately. Game Bar controls placement and extra opacity.

## Distribution

The widget has its own Microsoft Store identity and version. Removing it leaves BatteryHub, device profiles and history intact. See [Store automation](../store/README.md#xbox-game-bar). The desktop installer and the portable ZIP do not install it silently.

The widget accepts premultiplied BGRA pixels and display metadata over shared memory in the current login session. It never queries hardware or reads game processes. The reader clears stale frames after three seconds. Closing Game Bar hides positioning frames even if the desktop process stops.

## Local development

Use Windows developer mode, Xbox Game Bar, Visual Studio 2022 with UWP and .NET Native tools, Windows SDK 10.0.26100 and the corresponding x64 framework packages. In Developer PowerShell with MSBuild and the x64 MakeAppx tool on PATH, run from this directory.

~~~powershell
msbuild .\BatteryHubWidget.csproj /restore /t:Build /p:Configuration=Release /p:Platform=x64
if ($LASTEXITCODE) { throw 'Build failed' }
$pkg = Get-Item '.\AppPackages\BatteryHubWidget_1.2.0.0_x64_Test\BatteryHubWidget_1.2.0.0_x64.msix'
$layout = Join-Path $env:LOCALAPPDATA 'BatteryHubGameBarTest'
if (Test-Path -LiteralPath $layout) { throw 'Choose an unused layout directory' }
MakeAppx.exe unpack /p $pkg.FullName /d $layout
if ($LASTEXITCODE) { throw 'Unpack failed' }
Add-AppxPackage -Register "$layout\AppxManifest.xml"
~~~

The developer package uses a separate identity. Close and uninstall **BatteryHub Game Bar** before removing its registered folder. For Store packaging, use [the Store build script](../scripts/store-widget.ps1) so the native widget and its resource index are built for the Store identity.
