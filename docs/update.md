# 软件与设备库更新

<p align="center"><strong>简体中文</strong> · <a href="update.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/update.html">🌐 在线文档</a></p>

BatteryHub 有两条独立的更新通道。软件安装需要用户确认。设备库只包含声明式 HID 读取规则，验证通过后可立即生效，无须重装软件或重启。内置的 [设备库](../device-library/library.json) 可以为空，驱动和个人自定义设备仍然工作。

| 设置 | 开启后的行为 |
| --- | --- |
| 自动检查软件更新 | 按设置的周期查询 GitHub。有新版本时提示用户。 |
| 自动预下载 | 仅预下载通过签名验证的安装包。不会自动启动安装向导。 |
| 接收预发布版 | 同时检查正式版、Beta 和 RC。关闭后只检查正式版，不会降级。 |
| 自动检查设备库 | 仅检查签名清单即可获知新版号和规则数。 |
| 自动下载设备库 | 自动检查发现新版后下载、校验并启用。关闭时可手动更新。 |

联网检查仅向固定 GitHub 地址发送 HTTPS 请求，不携带设备清单、电量记录、序列号或用户的 GitHub 凭据。网络错误和请求限流不会被当作“已是最新”。开发阶段可能尚无公开版本，未发布的草稿不会出现在更新列表。

## 软件更新

正式通道查询 [最新正式版](https://github.com/BigTiger12688/BatteryHub/releases/latest) 的 GitHub API。启用预发布后，在最近 30 个公开版本中按版本号选取最高的可用版本。正式标签可为 `vX.Y.Z` 或 `X.Y.Z`，预发布标签必须为 `vX.Y.Z-beta.N` 或 `vX.Y.Z-rc.N`，且 GitHub 上的预发布标记须一致。每段为至多 9 位的非负十进制整数，除 0 外不允许前导零。同一版本依次为 Beta、RC、正式版。相同或更旧的版本无法安装。

如果 GitHub 的正式版查询返回 404，界面提示暂未发现发布版本。未配置有效公钥、签名无效、资产缺失或架构不匹配时，程序不会启动或预下载对应安装包。可以在 [GitHub 发布页](https://github.com/BigTiger12688/BatteryHub/releases) 手动核实。

以 x64 的示例版本 `1.2.3` 为例，每次软件更新需要同一标签下的三个文件。

| 文件 | 用途 |
| --- | --- |
| `BatteryHub-1.2.3-windows-x64-Setup.exe` | Windows 安装包，最多 128 MiB |
| `BatteryHub-1.2.3-windows-x64-Setup.exe.sha256` | 一行十六进制 SHA-256、两个空格和完整文件名 |
| `BatteryHub-1.2.3-windows-x64-Setup.exe.sha256.sig` | 对校验文件原始字节生成的 64 字节 Ed25519 签名 |

下载地址由固定仓库名、版本和架构生成，只允许一次跳转到 GitHub 发布资源主机。安装包必须同时满足文件名、文件长度、文件头和签名摘要校验。预下载缓存位于 `%LOCALAPPDATA%\BatteryHub-Rust\updates\setup.cache`。安装时再次校验，并在启动安装向导前锁定和复核暂存文件。缓存损坏时重新获取安装包。若安装期间程序被关闭，暂存目录可能保留至用户清理。此处的签名用于 BatteryHub 更新验证，不能代替 Windows Authenticode 代码签名。

## 设备库更新

程序只读取仓库 `BigTiger12688/BatteryHub` 的独立 `device-library` 分支根目录，使用 `raw.githubusercontent.com` 访问以下文件。应用版本与设备库版本分别管理。新客户端先加载内置库，再检查本机已验证的更新。

| 文件 | 内容 |
| --- | --- |
| `manifest.json` | UTF-8 清单，最多 2 KiB，含 `schema`、`version`、`length`、`count`、`sha256` |
| `manifest.json.sig` | 对清单原始字节生成的 64 字节 Ed25519 签名 |
| `library.json` | 设备规则，最多 2 MiB、2048 条，版本号和规则数量必须与清单相同 |

尚未公开清单时，检查返回“暂无发布”。规则使用 [自定义设备](custom-devices.md) 的受限读取布局，每条规则还需独立的 `id` 与精确的 USB `release` 版本。每次修改都需递增 `version`，范围为 1 至 4294967295。撤销错误规则应提交更高版本的修正库，允许规则列表为空。不同通道使用不同公钥。

设备库按签名、长度、摘要、规则结构和版本顺序校验，任一步失败都不会将下载的内容用于读设备。相同版本号不能替换已有的签名内容。缓存位于 `%LOCALAPPDATA%\BatteryHub-Rust\updates\device-library`，包含两份已签名副本和独立版本记录。每份文件先写入同目录临时文件再替换。只有最高有效签名版本的副本可加载，损坏一份可以使用另一份。若两份内容均损坏但版本记录完整，可重新下载同版本或更高版本。全部签名记录损坏时停止采用该缓存，保留当前可用规则。防回退依据本机保留记录和程序内置版本，无法防止具有本地写权限的人同时删除或还原全部记录。

## 维护者本地准备

需要 Windows、PowerShell 7.2 以上、Node.js 22 及项目的 Rust 构建环境。请在可信的同一提交上操作。

1. 构建时从 [软件公钥](../keys/software.pub) 和 [设备库公钥](../keys/library.pub) 读取各 32 字节 Ed25519 公钥的 64 位十六进制文本。也可在构建时分别设置 `BATTERYHUB_UPDATE_PUBLIC_KEY` 和 `BATTERYHUB_LIBRARY_PUBLIC_KEY`。运行时无法替换信任的公钥。
2. [密钥初始化脚本](../scripts/init-update-keys.ps1) 仅适用于初始签名机。私钥由 Windows CurrentUser DPAPI 加密后保存在仓库外的 `%LOCALAPPDATA%\BatteryHub-Signing`。脚本拒绝覆盖现有身份。已有公钥但缺少本机密钥时会停止。不要上传私钥、加密文件或整个用户目录。签名需要原 Windows 用户和对应密钥。普通用户和 CI 无须运行初始化脚本。
3. 软件使用 [打包脚本](../scripts/package.ps1) 构建后执行以下命令。设备库可单独准备。每次准备使用空输出目录，签名前确认产物来自可信构建，签名后不要更名或重新编码。

```powershell
./scripts/package.ps1
./scripts/prepare-update.ps1 -Product software -Action prepare
./scripts/prepare-update.ps1 -Product software -Action sign
./scripts/prepare-update.ps1 -Product software -Action verify

cargo test --locked --lib -- hid::custom::catalog:: update::
./scripts/prepare-update.ps1 -Product library -Action prepare
./scripts/prepare-update.ps1 -Product library -Action sign
./scripts/prepare-update.ps1 -Product library -Action verify
```

[准备脚本](../scripts/prepare-update.ps1) 默认分别写入 `dist/update-software` 和 `dist/update-library`。签名只在本机执行，脚本不创建标签、不上传文件、不公开发布。

## 可选手动工作流

[Prepare signed update](../.github/workflows/prepare-update.yml) 仅接受手动触发，限 `main`。默认 `build` 生成待签名的构建产物。工作流没有正式发布、分支推送或自动公开渠道的步骤。

1. 选择 `software` 或 `library`，执行 `build` 并记录运行编号。核对提交和产物后，将下载的未签名工件解压到空目录。
2. 在对应提交的签名机上执行 `$result = ./scripts/prepare-update.ps1 -Product library -Action sign -Directory ./pending`。软件则改用 `software`。用 `$result.SignatureHex` 取得签名的 128 位十六进制文本。
3. 再次手动选择相同产品，填入原运行编号和签名。选择 `verify` 只校验原工件并生成已验证工件。只有显式选择 `draft` 才会在验证通过后新建未发布的预发布草稿。草稿无法被程序检测到，设备库草稿也不会更新独立分支。

离线单元测试可用 `cargo test --locked --lib update::`。测试使用固定测试身份和临时目录，覆盖版本排序、签名与摘要、缓存损坏和版本回退，不启动安装包。
