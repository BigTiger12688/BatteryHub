# BatteryHub 设备库 v9 接入与验证

本页记录 2026 年 12 月 26 日开发分支的结果。对照范围固定到 [WDBM c46ba83](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/c46ba83205b33097d26b7e22fb43f7fad679c5ec)。原始证据、逐提交记录和版本差异见 [v8 基线](README.md)。协议来源及贡献者见 [NOTICE](../../../NOTICE.md)。

## 从编号查到实际配置

[逐项绑定表](coverage-v9.csv)列出每个编号的规则路径、读取方式、证据来源及验证状态。接收器、线缆和复用编号会影响计数，同一型号可以占多个编号。本表按唯一 VID:PID 计数。

`coverage.py` 会离线核对[设备申请原表](device-requests.md)中 457 个编号的分组和行号，再检查全部 487 个编号的规则绑定。原表摘自 [WDBM README 第 312–369 行](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/README.md#L312-L369)，保留了原文对实测范围的说明。

| 范围 | 编号数 | v8 已有精确绑定 | v9 新增精确绑定 |
| --- | ---: | ---: | ---: |
| 两批申请 | 456 | 21 | 435 |
| 表内单独追加 | 1 | 0 | 1 |
| 驱动中另有记录 | 30 | 1 | 29 |
| 总计 | 487 | 22 | 465 |

- 484 个编号使用独立产品规则。另 3 个编号 `3206:0861`、`3206:0871`、`3206:0881` 通过 [atk-serial.json](../../../device-library/rules/atk-serial.json) 绑定 Windows 串口，需要匹配的 COM 端口。可在设备库中按编号或型号查找。
- 486 个编号有电量读取路径，是否能读到取决于设备固件、报告布局和连接状态。`1B1C:3A42` 是 SCUF 未配对接收器，只标识未配对状态，不主动查询或生成电量。
- 设备库由 1,569 条增至 2,033 条。新增 462 个 USB 产品文件，另加 JBL Charge 6 和 GameSir G8+ 两条蓝牙规则。三个串口编号复用已有文件。
- 设备申请表的机主反馈仅表示上游的证据。本次用 Windows 即插即用清单只读核对了当前连接的 USB 编号，未发现这 487 个编号中的设备。没有开展逐台真机试读或长期监测，表中保留独立的 BatteryHub 验证列。

## 行为变化

- 接收器按接口、长度、产品名及协议特征分流。保留 `363C:ED00` 的旧版 AJ200 和 `3770:0300` 的 Hitscan，增加 NearLink 与 8K 布局。区分 EVision 键盘、鼠标和 IQUNIX 的命令及回显。ATK / VXE 区分线缆和无线读数。对启用初次重试策略的接收器，连续无响应后延长查询间隔。
- 补齐 M3 Pro Max 的 8E 响应、G3 Mouse 的精确名称、Rapoo 7 / 13 字节报告、Keychron M6 槽位、G98 V3 2025 和 VGN Dragonfly 3 SE 的 AA 30 帧。保留原有布局、校验和与错误帧拒绝条件。
- 修正 Nari 充电和满电、V9 PRO 放电、HECATE 重新连接后的瞬时满电及仅报告充电的情形。G435 与 Graphite 2 Pro 共用编号时区分接口。SCUF 查询结束释放会话。
- 修正 Apple 蓝牙输入设备电量缩放和伪满电、Nothing / CMF 单体电量、Sony WH-1000XM6 等路径。JBL 和 GameSir 的广播匹配存在歧义时跳过。PlayStation 蓝牙完整报告切换默认关闭，开启后仅在兼容手柄发出精简报告时尝试，重连可恢复。
- 区分当前读数、上次有效值、未知和断开。设备未响应时不推断为已休眠。监控快照和命令行 JSON 提供 `readingState`、`readingReason`、`lastReadingAt` 和 `readingAgeSeconds`，缺少时间依据时返回空值。避免不同类型设备共用充电状态，真实的仅充电事件可重新启用下一次低电提醒。
- 自动更新提醒按软件通道和设备库版本分别去重。手动检查保留结果。全屏电量显示已统一到「设置 → 游戏模式」中的游戏电量浮窗。

## 规则数量与兼容性

取消构建、目录装配、规则校验、签名更新、更新索引和发布准备中的固定条数限制。清单仍记录真实条数并与正文比对，保留签名、摘要、版本、文件名及结构检查。整个规范化设备库最多 8 MiB，读取单个拆分文件最多 128 KiB。签名清单自身的 2 KiB 字节预算与规则条数无关。

本分支增加了原生协议处理及配置字段。测试时应将同一构建的 Windows 程序与整个 `device-library` 目录放在一起。正式发布前需确认旧客户端的兼容策略，避免向旧版程序单独投放依赖新代码的 v9。此次未签名发布或变更线上更新源。

## 本地验收

在 Windows x64 上从仓库根目录执行。开发依赖安装参见[开发说明](../../development.md)。历史基线脚本 `verify.py` 适用于审计提交 `7013ea8`，下列命令适用于本次接入。

```powershell
python docs/audits/wdbm-20261226/coverage.py
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --no-fail-fast
cargo test --locked --example device_trial
cargo run --locked --example device_trial -- validate-library
node --test scripts/*.test.mjs
npm --prefix frontend run build
npm --prefix frontend test
cargo build --release --locked
```

- 逐项核对 487 个绑定并校验 2,033 条配置。覆盖错误接口、回显、短包、校验失败、断开、重连和缓存等场景。Rust 默认测试 945 项通过，42 项按测试标记跳过，不重复统计两个子进程。设备试读工具另有 4 项测试通过。Node 测试 63 项通过。
- 使用测试密钥签名的 2,097 条规则通过验证、拆分落盘和重新加载，清单计数被改动后会被拒绝。更新索引测试和 PowerShell 准备脚本另用 4,096 条模拟数据验证条数。真实 v9 的传输正文为 2,766,565 字节。
- 前端构建和两套 Playwright 测试通过，通信界面覆盖 26 种语言及明暗主题。Windows Release 便携包解压后核对了规则数量、`--demo --json` 的四条演示结果，并从原生设置窗口触发预览，确认显示示例 15% 后自动关闭。未实测独占全屏游戏。

后续真机验证应在同一设备上比对厂商工具与 BatteryHub 的至少两个电量区间，分别覆盖无线、插线充电、拔线、休眠和重连。共用编号还需核对另一型号和不匹配接口不会收到查询。记录固件、描述符、样本时间与连接方式，单次试读与持续监测分开记录。
