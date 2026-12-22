# BatteryHub 开发与诊断参考

<p align="center"><strong>简体中文</strong> · <a href="development.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/development.html">🌐 在线文档</a></p>

[项目首页](../README.zh-CN.md) · [使用帮助](help.md) · [常见问题](faq.md) · [自定义设备](custom-devices.md) · [更新与签名](update.md)

## 命令行

在 `BatteryHub.exe` 所在目录打开 PowerShell。以下示例用模拟数据检查输出格式，去掉 `--demo` 即可扫描真实设备。

```powershell
.\BatteryHub.exe --demo --json | ConvertFrom-Json |
    Where-Object { $_.connected -and -not $_.asleep -and $null -eq $_.cachedAt -and $_.percent -in 0..100 } |
    Select-Object name, via, percent, charging
```

`percent` 的有效范围为 0–100，`-1` 表示没有可靠的百分比。若有 `cachedAt`，其值为上次读数的 Unix 时间戳（秒）。耳机、无线麦克风等设备可在 `batteries` 中提供分项读数，先检查各项的 `online`。详见 [JSON 字段定义](../src/lib.rs)。

| 参数 | 用途 |
| --- | --- |
| `--list`、`--text`、`--json` | 分别输出一次设备列表、单行状态或 JSON 数组。每次选一种格式。 |
| `--watch 60` | 每轮输出一行 JSON 数组，再等待 60 秒。间隔可设 5–3600 秒，默认 60 秒。 |
| `--tray`、`--history`、`--quit` | 分别在托盘启动、打开电量历史或退出监控。用 `--demo --quit` 退出演示实例。 |
| `--help`、`--version` | 查看[命令行参数](../src/main.rs)或当前版本。 |

## 设备没有读数时

1. 唤醒设备，检查连接模式，暂时退出可能独占接收器的厂商软件，运行 `.\BatteryHub.exe --list`。如已设置忽略规则，检查设备的 VID 和 PID。
2. 运行 `.\BatteryHub.exe --trace --list`，在数据目录的 `trace.log` 中查看扫描耗时和设备数量。运行 `.\BatteryHub.exe --dump` 将诊断信息输出到终端并写入 `%TEMP%\BatteryHub-Rust-dump.txt`。这两项排查需要真实设备数据。
3. 对照 [HID 兼容性说明](../src/hid/README.md) 检查 VID:PID、用法页、用法和报告长度。若仍需反馈，运行 `.\BatteryHub.exe --report`，选择只查看本地报告或同时打开 GitHub 反馈草稿。程序不会自动提交，请先检查设备名称和标识。

`--experimental` 可为本次运行开启受限 HID 探测，默认关闭。探测可能唤醒外设或短暂影响音频。

## 电量是怎么得出的

先分清三个值。**原始读数**来自设备报告，可能是百分比、电压或档位。**估算值**来自针对特定硬件验证过的换算曲线。**显示值**经过连续读数确认，供监测界面、托盘、提醒和历史采样使用。抓包和自定义规则试读保留原始证据。

例如，同一只无线鼠标在静置前后分别上报 3,990 mV 和 3,995 mV，原始电量都是 65%，充电标志都为关。按这款硬件的曲线单独换算，结果是 73% 和 74%。连续监测时保持 73%。这说明软件能抑制这次回跳，无法由此证明电芯实际剩余容量恰好为 73%。

### 为什么没有一条通用电压公式

- 负载改变后的端电压会恢复。建立开路电压曲线需要控制静置、温度和充放电历史。[开路电压建模综述](https://www.mdpi.com/1996-1073/15/18/6803) 介绍了这些条件。
- 库仑计量需要初始电量、流过电池的电流、时间和可用容量。[库仑计量误差分析](https://www.mdpi.com/1996-1073/14/14/4074) 讨论了误差如何累积。[电池建模与估算综述](https://www.mdpi.com/1996-1073/16/19/6846) 介绍了卡尔曼滤波等模型方法。只收到一个百分比时，无法据此还原设备内部的电流和电芯参数。
- [TI 电量计技术手册](https://www.ti.com/lit/ug/sluua04d/sluua04d.pdf#page=87) 的 SMOOTH 和 RELAX_JUMP_OK 区分了内部估算与显示平滑。[蓝牙电池服务规范](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/BAS_v1.1/out/en/index-en.html) 允许充电状态未知。因此，缺少充电标志时还要考虑未上报的充电或换电池。

### 连续监测如何确认变化

有匹配曲线和有效电压的单电池沿用[专用估算逻辑](../src/hid/charge.rs)。其余读数进入[通用处理](../src/battery.rs)。以下时间和幅度是 BatteryHub 的工程取值，尚未用所有设备标定。

| 收到的信号 | 通用处理 |
| --- | --- |
| 首次读数、下降、明确充电或明确充满 | 立即采用。低电提醒无需等待确认 |
| 无充电信号，短暂升高 | 保留原值。回到原值或以下就取消候选 |
| 升高至少 5 个百分点、到达 100% 或升档 | 至少 3 个不同秒的有效读数，跨度至少 30 秒。采用这段时间内的最低候选值 |
| 充电状态不明，持续小幅升高 | 至少 3 个不同秒的读数，跨度至少 10 分钟。已观察到充电后转为未充电，或当前明确报告正常状态时，抑制这类小幅回升 |
| 左右耳、充电盒、多个发射器等 | 按设备和部件名称分别处理，再按原规则选取主读数。较低的部件退出后，主读数可以升高 |

重复使用的缓存不累计确认次数。确认断开、读数单位变化或距离上次有效读数已达 30 分钟时，重新建立基准。每次独立运行 `--json` 都会启动新进程，观察连续变化请用 `--watch` 或桌面客户端。通用处理优先保留低电提示，异常偏低的单次上报可能让显示暂时偏低。

### 如何复核

运行 `cargo test --locked --lib battery::tests` 回放短暂跳升、持续校正、档位和多电池变化。运行 `cargo test --locked --lib hid::charge::tests` 检查曲线和充放电切换。实测时同步记录时间、负载、原始电量、电压、充电标志和显示结果。验证剩余容量精度还需要独立计量装置和完整充放电数据，厂商页面仅适合做显示对照。

## 驱动索引

四份清单按[上游固定版本](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/src/drivers)的 **143 个驱动源文件**整理。每行列出上游文件名、从仓库根目录起算的 Rust 路径、移植状态与实现范围。兼容性还取决于产品批次、接口和固件。

| 对照表 | 源文件数 | 主要内容 |
| --- | ---: | --- |
| [输入设备](driver-input.tsv) | 71 | 鼠标、键盘、复合接收器、自动识别 |
| [音频与手柄](driver-audio.tsv) | 51 | 耳机、游戏手柄、厂商专用协议 |
| [蓝牙与系统接口](driver-bt.tsv) | 20 | 蓝牙、串口、系统电池、手机连接 |
| [外部辅助程序](driver-helper.tsv) | 1 | HeadsetControl 只读电量查询 |

AirPods 广播提供近似分档，AAP 模式需要兼容桥。使用可选的 HeadsetControl 时，将环境变量 `BATTERYHUB_HEADSETCONTROL` 设为可信的本机 `headsetcontrol.exe` 绝对路径并重启 BatteryHub。新增 USB HID 规则可参考 [Feature 示例](custom-device.example.json) 和 [Input 示例](custom-device.input.json)。内置协议示例见 [LARK A2 报告格式与测试](lark-a2.md)。

## 本地数据与隐私

安装版与便携版共用 `%LOCALAPPDATA%\BatteryHub-Rust\`，也可从「设置 → 关于」打开。卸载后保留个人配置与历史。

| 文件或目录 | 内容 |
| --- | --- |
| `settings.json`、`known.json`、`history.json` | 监控偏好、已知设备、电量历史 |
| `status.json` | 桌面监控提供给本地状态栏的快照，正常退出时移除 |
| `profiles.json`、`pending-device.json` | 自定义设备规则、可恢复的接入草稿 |
| `checks.json`、`updates\` | 更新检查记录、软件预下载和设备库缓存 |
| `lang\` | [本地翻译包](../src/lang/README.md) |

### 我的 AI 客户端

选中接收器，点「自动识别 → 复制提示词」，将提示词交给这台电脑上能运行命令的 AI 客户端。保持 BatteryHub 运行。

请只把任务码交给可信客户端。客户端可读取当前设备的完整厂商报告、通信记录和备注，也可能转发给模型服务商。任务不限时、不限累计调用次数。暂停、断开 AI、结束任务或退出程序会使任务码失效，已发送的数据无法收回。

## 从源码构建

目标平台为 **Windows x64**。后台与命令行使用 Rust，桌面端采用 Tauri 2、React 19、TypeScript、HeroUI v3 和 Tailwind CSS 4。按 [Tauri Windows 环境说明](https://v2.tauri.app/start/prerequisites/) 安装 Visual Studio C++ Build Tools、Windows SDK、WebView2 运行时和稳定版 Rust MSVC 工具链。建议使用与 CI 一致的 Node.js 22.x（至少 22.12）及 npm。

在仓库根目录运行以下命令。修改前端后，先重新生成 `frontend/dist`，再用 Cargo 构建嵌入前端资源的程序。

```powershell
rustup component add rustfmt clippy
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
.\target\release\BatteryHub.exe --demo --json | ConvertFrom-Json
```

需要安装包时，另装 PowerShell 7 和 NSIS 3，执行 `pwsh -File .\scripts\package.ps1`。[打包脚本](../scripts/package.ps1) 会完成构建、测试和演示 JSON 自检，在 `dist\` 生成便携 ZIP、安装程序和对应的 SHA-256 校验文件。默认不执行 Windows 代码签名。[GitHub Actions](../.github/workflows/build.yml) 使用同一脚本，产物名为 `BatteryHub-Windows-x64`。
