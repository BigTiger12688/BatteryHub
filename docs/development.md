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

### 每台设备如何学习

[同一个模块](../src/battery.rs)处理所有来源，接收器、蓝牙设备和自定义规则都按设备键和部件名称分别统计。曲线只负责把毫伏换算成候选值。没有匹配的校准数据就沿用驱动读数。算法不会按充电时间生成百分比，也不会根据上涨猜测充电状态。

| 观察项目 | 对显示的影响 |
| --- | --- |
| 有效采样间隔 | 用最近最多 17 个间隔的中位数调整确认时间。至少需要 5 个间隔。轮询型设备测得的是客户端采样节奏 |
| 非充电时常见下降幅度 | 至少观察 4 次后估计步长。刚回弹又落回原位的变化不计作正常下降 |
| 回弹、唤醒、接电、拔线 | 分开统计。频繁的小幅回弹需要更长时间确认，拔线后立即更新充电标志 |
| 同一电量下的电压波动 | 用于识别插线时的电压突升。出现较大突升时先显示充电状态，等待后续读数确认涨幅 |
| 多部件 | 分别确认后再汇总。低电部件下线时，剩余部件可立即成为主读数 |

同一秒重复采样、缓存回放、休眠和无效读数不增加学习样本。明确的低电上报直接采用。只有换算结果下降而原始读数未变时，可等待下一份报告验证电压下陷。暂时升高通常需要至少 3 个不同秒的读数。明显上升的确认窗口为 10 到 30 秒，微小变化通常为 2 到 10 分钟，已有明确充电周期或正常状态时可达 20 分钟。确认后采用这段时间内实际观察到的最低候选。时间只用于等待，低频设备要等到下一份有效读数。确认断开或连续 30 分钟没有读数后重新取基准。

### 在本机核对

开启历史记录后，桌面客户端将学习统计和最近最多 32 个变化事件保存在本机的 `battery-study.json`。常规写入间隔约两分钟，正常退出时也会保存。关闭历史记录会清除这个文件，当前运行期间仍能在内存里学习。清除历史时会清除相应设备的学习记录。报告可能含本机设备标识，分享前请检查。

```powershell
$study = .\BatteryHub.exe --battery-study | ConvertFrom-Json
$study.batteries | Select-Object device,part,samples,medianSampleSec,medianDrop,nonCharging
$study.batteries[0].recent | Format-Table time,raw,mv,charging,candidate,display,reason
```

`raw` 是驱动解码的值。仅上报电压的设备可能已在驱动中换算，档位和状态使用排序值，需结合 `scale` 查看。`candidate` 是本轮候选，`display` 是最终读数。`nonCharging` 对比未观察到充电标志时三者各自的上涨次数。空的中位数表示观察不足。用 `cargo test --locked --lib battery::` 复核回放与长序列测试。验证绝对容量仍需独立电量计和完整充放电数据。

设备库维护者可参考[电量参数说明](../device-library/POWER.md)。内置校准表来自已有驱动及其参考实现，具体硬件需要单独实测。

## 编辑与验证设备库规则

打开 **设备库 → 编辑**，展开「电量报告」。修改前先导出原配置，记录设备在正常使用、充电和断开时的读数。改动只作用于选中的规则，可以恢复默认值。导入外部配置时，请核对硬件标识、接口和发送内容。相同的 VID/PID 可能对应不同固件。

| 要核对的内容 | 在配置中查看 |
| --- | --- |
| 接口与应答格式 | 对照用法页、用法、接口号、报告长度和报告 ID。简单请求和应答布局保存在同一文件的 `templates` 中。 |
| 握手与动态请求 | 展开 `config.flows`。步骤从 0 开始编号，条件可以引用先前的回复。`copy` 按顺序指定来源步骤、回复偏移、写入偏移和字节数。跳过的步骤保留空位。[多步 HID 示例](../device-library/rules/2DC8-6012.json) |
| 协商与回退 | [音频示例](../device-library/rules/sony.json)用首个匹配的回复长度选择分支。优先使用设备返回的能力列表，缺少能力列表时按配置的顺序尝试。界面中的 `XX` 是运行时填入的参数。 |
| 多部件读数 | `fields` 定义取值、掩码、换算和充电条件。音频解码器把左耳、右耳、充电盒依次转换为三对电量与充电标志，缺失值用 255 表示。这里的偏移指解码后的报告，不能直接套用到 USB 原始数据上。 |

每个[设备文件](../device-library/rules/)独立随程序分发。Windows 直接提供电量时无需构造查询包。Rust 负责访问设备、收发、拆帧、校验和执行规则。全新的传输或帧编码仍需增加对应的底层能力。

运行 `cargo test --locked --lib individual_files_import_without_a_protocol_directory` 检查每份文件能否导出并重新导入。随后在真实设备上核对查询是否生效、插拔充电线后状态是否变化、断开时是否保留上次读数。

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
| `runtime-learning.json` | 每块电池的长期耗电摘要、充电习惯及预测回测统计 |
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
