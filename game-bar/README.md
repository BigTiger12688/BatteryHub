# BatteryHub for Xbox Game Bar

可选的 Windows x64 本机测试组件。安装后在 BatteryHub 开启游戏模式和游戏电量浮窗，进入游戏后按 **Win + G**，在小组件菜单里打开 **BatteryHub**，拖到目标屏幕后点击图钉，再按 **Win + G** 收起游戏栏。用游戏浮窗原有快捷键切换显隐。取消固定或关闭小组件即可停止使用。

更新后若固定的窗口没有恢复，可按 **Win + R** 运行 `ms-gamebar://launch/activate/BigTiger.BatteryHub.GameBar_n8aefmf1hrkhg_Widget_Batteries`。回到开启游戏模式的游戏中确认读数。

- 由 Game Bar 控制固定位置、窗口大小和附加透明度。电量、图标、配色、可见设备及按键查看模式由主程序决定。未开启游戏模式、没有实时读数或快捷键隐藏时，固定区域会留空。
- 主程序只向本次登录会话中该应用容器创建的共享内存发送电量浮窗像素。小组件不查询设备、不读取配置文件、不联网。停止接收后约 4.5 秒清空。低电指示条仍使用桌面窗口。桌面浮窗保持独立，在无边框模式中两者可能同时可见，只需保留一个时请取消固定小组件。
- 这是独立开发包。普通安装包没有附带它。开发机需要已启用开发人员模式、Xbox Game Bar、Visual Studio 2022 UWP 和 .NET Native 工具、Windows SDK 10.0.26100 及相应的 x64 运行库。构建和注册步骤见下文。请先卸载测试小组件再清理其注册目录。

## Local testing

Build BatteryHub as usual. This separate x64 UWP companion requires Xbox Game Bar, Windows developer mode, Visual Studio 2022 with UWP and .NET Native tools, Windows SDK 10.0.26100 and the corresponding x64 framework packages. In a Developer PowerShell with MSBuild and the x64 MakeAppx tool on PATH, run the following from this directory.

~~~powershell
msbuild .\BatteryHubWidget.csproj /restore /t:Build /p:Configuration=Release /p:Platform=x64
if ($LASTEXITCODE) { throw 'Build failed' }
$pkg = Get-Item '.\AppPackages\BatteryHubWidget_1.0.2.0_x64_Test\BatteryHubWidget_1.0.2.0_x64.msix'
$layout = Join-Path $env:LOCALAPPDATA 'BatteryHubGameBarTest'
if (Test-Path -LiteralPath $layout) { throw 'Choose an unused layout directory' }
MakeAppx.exe unpack /p $pkg.FullName /d $layout
if ($LASTEXITCODE) { throw 'Unpack failed' }
Add-AppxPackage -Register "$layout\AppxManifest.xml"
~~~

Enable game mode and the game overlay in BatteryHub. In a game, press **Win + G**, open **BatteryHub** from the widget menu, move it to the desired display, pin it and dismiss the bar. The existing HUD shortcut and device selection apply. Game Bar manages placement, size and extra opacity. The widget stays blank when pinned without live HUD content. If the widget does not return after an update, use **Win + R** and run `ms-gamebar://launch/activate/BigTiger.BatteryHub.GameBar_n8aefmf1hrkhg_Widget_Batteries` to restore it. It discards stale pixels after 4.5 seconds. The low battery edge strip remains a desktop feature. The regular desktop HUD stays independent, so both can appear in borderless mode. Unpin the widget to keep only the desktop HUD.

Only the current HUD image and sizing, opacity and freshness metadata cross the local shared memory channel. The widget never polls devices or accesses game processes. No network, account or certificate installation is required at runtime. The main application runs without the companion. To remove the test component, close the widget, uninstall **BatteryHub Game Bar** in Windows Settings and only then clean the registered layout. A Store build needs its own registered identity and the corresponding package family name in the desktop publisher.
