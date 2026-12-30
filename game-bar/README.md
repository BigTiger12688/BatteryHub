# BatteryHub for Xbox Game Bar

## 独占全屏游戏与赛前定位

**BatteryHub Game Bar Widget 支持在独占全屏游戏中显示电量和低电指示条。** 安装版、便携版和商店版都能用。保持主程序运行即可，无需另装一份 BatteryHub。

1. 进入「游戏模式」，按引导补齐缺少的 Xbox Game Bar 或 BatteryHub Game Bar Widget。
2. 启用所需功能，将「浮窗显示方式」或「指示条显示方式」选为 Xbox Game Bar。两项可以单独设置，不会自动切换。
3. 赛前按 Win + G，分别拖动并固定 BatteryHub（电量）和 BatteryHub Strip（低电指示条）。开启「启用单击浏览」可让点击穿透所有固定的小组件。收起游戏栏后试显指示条。
4. 只想在电量低时看到提示？关闭浮窗，保留指示条并选择触发设备。游戏模式生效期间，符合条件的低电仍会触发指示条。

[从微软商店获取小组件](https://apps.microsoft.com/detail/9PH2K2WKGSBD?hl=zh-CN)。位置由游戏栏管理。若游戏或系统不允许游戏栏叠加，可改用无边框全屏或副屏。

## Exclusive fullscreen games and pre-game setup

**BatteryHub Game Bar Widget supports live readings and low-battery warnings in exclusive fullscreen games.** Keep BatteryHub running. The installer, portable and Store editions all work with the same widget.

1. In **Game mode**, follow the guide to install any missing components. You need Xbox Game Bar and BatteryHub Game Bar Widget, but only one copy of BatteryHub.
2. Enable the overlay, the strip or both. Select **Xbox Game Bar** separately for each output. It stays selected until you change it.
3. Before playing, press Win + G. Move and pin **BatteryHub** for readings and **BatteryHub Strip** for warnings. Enable click-through on the toolbar to pass clicks through all pinned widgets. Dismiss Game Bar and test the strip.
4. For warnings alone, turn off the battery overlay, leave the strip on and choose which devices can trigger it. The strip works independently while Game mode is active.

[Get the widget from Microsoft Store](https://apps.microsoft.com/detail/9PH2K2WKGSBD). Game Bar controls placement. If the game or Windows blocks Game Bar overlays, try borderless mode or a second display.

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
