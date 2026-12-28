# BatteryHub for Xbox Game Bar

## 赛前定位

1. 启动 BatteryHub，在「游戏模式」中选择「自动切换」或「Xbox Game Bar」。点击「打开并定位」。若显示安装入口，请先安装 Xbox Game Bar 以及含小组件的 BatteryHub 商店版。
2. 在桌面按 **Win + G**，打开 BatteryHub 小组件，拖到游戏所在的屏幕，调整大小并点图钉。预览使用已有读数。没有读数时显示 BatteryHub 占位标记。
3. 收起游戏栏即可结束预览。游戏中由主程序控制显示时机、设备、样式、主题、低电指示与快捷键。Windows 保存小组件的位置和额外透明度。「试显 8 秒」和「拖动定位」只调整普通桌面浮窗。
4. 自动模式优先遵守目标屏幕。选择 Xbox Game Bar 时以固定位置为准。小组件未固定或停止响应时恢复桌面浮窗。独占全屏可能遮挡桌面浮窗，具体兼容性取决于游戏、系统和游戏栏设置。

## Before playing

In Game mode, choose automatic switching or Xbox Game Bar and open the widget. On the desktop press **Win + G**, select BatteryHub, resize and move it to the target monitor, then pin it. Existing readings are used for placement. A dash appears if none are available. Dismiss Game Bar to end the preview. The desktop display test and drag controls keep their own position.

Auto respects the selected monitor. Xbox Game Bar follows the pin. Desktop mode uses only the standard window. If the widget is unavailable, unpinned or stops acknowledging frames, the desktop overlay resumes. Some exclusive games can hide ordinary desktop windows. The widget mirrors the game HUD and can show a low battery strip inside its bounds. Game Bar controls placement and extra opacity.

## Distribution

The Store build combines the desktop app and the hidden widget in one x64 MSIX. Store updates and removal cover both. The installer and portable app can use the widget from that Store package. The installation link opens the **full BatteryHub Store app**. Only one desktop client needs to run. Removing the standalone client leaves the separately installed Store package intact. No automatic sideloading or changes to Game Bar settings are required.

The widget accepts premultiplied BGRA pixels and display metadata over shared memory in the current login session. It never queries hardware or reads game processes. The reader clears stale frames after three seconds. Closing Game Bar hides positioning frames even if the desktop process stops.

## Local development

Use Windows developer mode, Xbox Game Bar, Visual Studio 2022 with UWP and .NET Native tools, Windows SDK 10.0.26100 and the corresponding x64 framework packages. In Developer PowerShell with MSBuild and the x64 MakeAppx tool on PATH, run from this directory.

~~~powershell
msbuild .\BatteryHubWidget.csproj /restore /t:Build /p:Configuration=Release /p:Platform=x64
if ($LASTEXITCODE) { throw 'Build failed' }
$pkg = Get-Item '.\AppPackages\BatteryHubWidget_1.1.0.0_x64_Test\BatteryHubWidget_1.1.0.0_x64.msix'
$layout = Join-Path $env:LOCALAPPDATA 'BatteryHubGameBarTest'
if (Test-Path -LiteralPath $layout) { throw 'Choose an unused layout directory' }
MakeAppx.exe unpack /p $pkg.FullName /d $layout
if ($LASTEXITCODE) { throw 'Unpack failed' }
Add-AppxPackage -Register "$layout\AppxManifest.xml"
~~~

The developer package uses a separate identity. Close and uninstall **BatteryHub Game Bar** before removing its registered folder. For Store packaging, use [the Store build script](../scripts/store-package.ps1) so the native widget and its resource index are built for the Store identity.
