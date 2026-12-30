# 软件与设备库更新

<p align="center"><strong>简体中文</strong> · <a href="update.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/update.html">🌐 在线文档</a></p>

**更新页有两个版本号。** 软件负责执行协议和显示界面，设备库负责匹配和读取规则。不同客户端可能收到不同的兼容设备库。软件版本较旧时，先更新应用，再回到「设置 → 更新」检查设备库。无需手动覆盖规则目录。

![软件与设备库分别检查](updates.png)

BatteryHub 分别更新软件和[设备库](../device-library/rules/)。设备库随应用提供，离线也能读取设备。新版设备库通过签名校验后立即生效，无需重装。安装软件更新仍需确认。

在左侧「设备库」按名称、`VID:PID` 或协议搜索规则。规则数包括硬件匹配、共享接收器和系统接口，不等于独立型号数。库更新可修改已有协议的报告模板和电量参数。全新的通信方式仍需软件提供支持。本机编辑不会改写签名文件。

| 设置 | 开启后的行为 |
| --- | --- |
| 软件更新 → 定时检查 | 运行期间按间隔检查软件，有新版本时提醒。 |
| 自动预下载 | 仅预下载通过签名验证的安装包。不会自动启动安装向导。 |
| 所有公开版本 | 检查 GitHub 上所有发布通道。部分版本可能不稳定，切回正式版不会降级。 |
| 设备库更新 → 定时检查 | 按相同间隔独立检查设备库的版本和规则数。 |
| 自动下载设备库 | 自动检查发现新版后下载、校验并启用。关闭时可手动更新。 |

每次启动 BatteryHub 时，软件和设备库各检查一次。从托盘重新打开窗口不会重复检查。两个「定时检查」开关只控制启动之后的检查，共用间隔默认为 24 小时，可设置为 1 至 168 小时。关闭定时检查后，启动检查、手动检查和下载偏好仍然有效。

程序通过 HTTPS 并行读取 Cloudflare R2（`update.tiger007.com`）和 GitHub 上的静态清单。优先采用及时返回且通过验证的较新版本，同一版本的有效清单相互冲突时停止更新。一方不可用时可使用另一方。更新请求不包含设备列表、电量历史、序列号或 GitHub 凭据。

每条随软件安装的规则都在程序旁的 `device-library/rules/` 目录中。按硬件 ID 查找，例如 `3434-D030.json`。打开「设备库」可导入单个文件；需要更改查询、报告或电池部件时，请选择「编辑 → 高级设置」，先试读再启用。直接改动安装文件会导致完整性校验失败。便携版请解压整个目录。

更新时会把规则打包为一个签名校验的下载文件。个人规则保存在用户目录，更新不会覆盖它们。复杂设备的握手和系统接口仍需由应用提供。

## 软件更新

软件清单位于 `/software/current.json`，GitHub 副本位于 `update-feed` 分支的 `software/latest.json`。默认只接收正式版。选择「所有公开版本」也可接收其他公开通道的较新版本。程序校验签名、文件名和[版本顺序](../src/update.rs)。两份静态清单均不可用时才回退到 GitHub Releases API。草稿不会触发更新。

软件发布标题和 Git 标签统一使用大写 `V`。R2 保留小写目录和 `/software/latest.json` 供旧客户端使用，两份索引指向相同的安装包。旧客户端如果只能访问 GitHub，请先从[发布页](https://github.com/BigTiger12688/BatteryHub/releases/latest)手动升级一次。

如果 GitHub 的正式版查询返回 404，界面提示暂未发现发布版本。未配置有效公钥、签名无效、资产缺失或架构不匹配时，程序不会启动或预下载对应安装包。可以在 [GitHub 发布页](https://github.com/BigTiger12688/BatteryHub/releases) 手动核实。

每次软件更新需要同一标签下的三个文件。下表以 x64 为例，`{version}` 代表构建时读取的版本号。

| 文件 | 用途 |
| --- | --- |
| `BatteryHub-{version}-windows-x64-Setup.exe` | Windows 安装包，最多 128 MiB |
| `BatteryHub-{version}-windows-x64-Setup.exe.sha256` | 一行十六进制 SHA-256、两个空格和完整文件名 |
| `BatteryHub-{version}-windows-x64-Setup.exe.sha256.sig` | 对校验文件原始字节生成的 64 字节 Ed25519 签名 |

便携版另附 ZIP 文件和对应的 SHA-256 校验文件。发布流程会检查压缩包的文件名和摘要，软件自动更新只使用带签名摘要的安装包。

安装包优先从更新域名获取，失败时切换到 GitHub Releases。传输中断后可在本次下载内跨站续传，服务器不支持续传时从头下载。安装包必须同时满足文件名、文件长度、文件头和签名摘要校验。预下载缓存位于 `%LOCALAPPDATA%\BatteryHub-Rust\updates\setup.cache`。安装时再次校验，并在启动安装向导前锁定和复核暂存文件。缓存损坏时重新获取安装包。若安装期间程序被关闭，暂存目录可能保留至用户清理。此处的签名用于 BatteryHub 更新验证，不能代替 Windows Authenticode 代码签名。

## 设备库更新

BatteryHub 验证签名清单，优先从 R2 下载设备库，失败时通过 GitHub 下载。两个站点按读取引擎的兼容范围分别维护索引。

| 索引目录 | 对应版本 |
| --- | --- |
| `standalone/` | 旧版客户端使用设备库 V8 |
| `standalone-v2/` | 共用此入口的客户端保留独立设备库 V9 |
| `standalone-v3/` | 支持扩展规则的新版客户端使用 V10 起的设备库 |

**为什么仍显示设备库 V9？** 部分应用随附的 V9 已包含独立 [V10](https://github.com/BigTiger12688/BatteryHub/releases/tag/device-library-v10) 的全部 2,962 条规则。由于独立 V9 与随附 V9 的内容不同，检查更新时可能提示“设备库与同版本内置内容不一致”。请保留随附规则，无需手动导入。若只有 2,033 条规则，请先[更新应用](https://github.com/BigTiger12688/BatteryHub/releases/latest)，旧的读取引擎无法加载完整的 V10。

### 开发者下载设备库

[GitHub Packages](https://github.com/BigTiger12688/BatteryHub/pkgs/container/batteryhub-device-library) 提供同一组已签名文件。可在空文件夹里用 [ORAS](https://oras.land/) 下载指定版本。

```sh
oras pull ghcr.io/bigtiger12688/batteryhub-device-library:v10
```

用 `v9` 获取历史版本，用 `latest` 跟随最新独立发布。普通用户无需安装 ORAS，客户端不会向 GHCR 发请求。请勿将整库文件当作单条个人规则导入。

[发布工作流](../.github/workflows/library-package.yml) 在正式公开设备库 Release 后运行，也可在 main 上输入已发布标签重跑。工作流验证原签名，逐个回读比对三份文件。发布新规则前先递增 `device-library/metadata.json` 的版本号，更新日期和中英文变更说明，并用接收端的 `library_compat` 检查解析能力。

| 文件 | 内容 |
| --- | --- |
| `manifest.json` | UTF-8 清单，最多 2 KiB，含 `schema`、`version`、`length`、`count`、`sha256` |
| `manifest.json.sig` | 对清单原始字节生成的 64 字节 Ed25519 签名 |
| `library.json` | 设备库不设固定规则条数上限。文件最多 8 MiB，版本号和实际规则数量必须与清单相同 |

尚未公开清单时，检查会提示暂无发布，随应用提供的设备库继续工作。软件与设备库分别使用独立公钥。

| 规则 | 读取方式 |
| --- | --- |
| 硬件匹配 | 每份规则独立保存匹配条件、报告模板和查询参数。大写十六进制标识 `1234:ABCD` 对应 `rules/1234-ABCD.json`。 |
| 协议适配器 | `adapter` 将硬件标识或 Windows 系统接口关联至应用提供的通信实现。一个共享接收器可按通道区分配对设备。 |
| 规则参数 | `config.reports` 指定报告模板。每个数据帧可定义电量字节、掩码和状态判断。其他规则可配置原始值量程、事务编号或电量学习参数。 |
| 经实测的配置 | 使用[自定义设备](custom-devices.md)的读取引擎，按设备 ID、硬件版本、接口和报告匹配。已启用的个人规则优先。暂停个人规则后，匹配且已启用的官方规则可恢复读取。若要同时停用两者，在设备库里也停用对应的官方规则。 |

支持只读厂商查询、多报告、握手、分段回复、动态参数和跨轮会话。每条查询配置需要唯一的 `id`、明确的 USB `release`、申请编号、实测样本数及配置指纹。维护者按[申请和收录流程](../.github/DEVICE_REQUESTS.md)核对查询和实测数据。个人导入的文件不会因此自动获准发送命令。

每次发布递增 `version`，更新 `updated` 和 `changes.zh`、`changes.en`。发布完整快照，保留应用自带的硬件匹配和协议。独立更新可增加使用现有 HID 读取流程的新厂商和新编号、扩展兼容型号，或添加、修订和撤回配置规则。新增底层通信能力、改变应用自带的硬件映射或引入新格式时，先发布支持它们的客户端。

单独分享的设备配置可在「设备库 → 导入配置」离线打开。完整配置可以直接添加新的 VID:PID，无需签名或预先收录。本机添加的配置独立保存，官方更新遇到同一编号时仍沿用本机选择。要切回官方配置，在对应条目选择「使用官方规则」。

更新源用一份 `library.json` 传输全部规则。客户端先校验签名、长度、摘要、规则结构和版本，再将规则逐个写入临时目录。回读校验通过后才切换版本。更新中断或校验失败时，已经加载的配置继续工作。相同版本号不能替换为其他内容。

安装目录下的 `device-library/` 和本地更新目录 `%LOCALAPPDATA%\BatteryHub-Rust\updates\device-library\v<版本>-<摘要>` 都使用 `metadata.json` 存放版本和变更说明，`rules/` 下每个 JSON 文件保存一条配置。两个小型签名记录用于离线核验版本。损坏的配置可通过重新下载同版或更新版本修复。个人规则单独保存。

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
3. 再次手动选择相同产品，填入原运行编号和签名。选择 `verify` 只校验原工件并生成已验证工件。只有显式选择 `draft` 才会在验证通过后新建未发布的发布草稿。草稿无法被程序检测到，设备库草稿也不会更新独立分支。

离线单元测试可用 `cargo test --locked --lib update::`。测试使用固定测试身份和临时目录，覆盖版本排序、签名与摘要、缓存损坏和版本回退，不启动安装包。

## 维护者配置自动同步

1. 在管理 `tiger007.com` 的 Cloudflare 账户创建标准 R2 桶 `batteryhub`。在桶的「设置 → 自定义域」中[绑定域名](https://developers.cloudflare.com/r2/buckets/public-buckets/) `update.tiger007.com`。保持文件可公开读取，不启用浏览器验证。若有全站缓存规则，请对所有 `latest.json` 和 `current.json` 路径绕过缓存。
2. 在 R2 概览中[创建 API 令牌](https://developers.cloudflare.com/r2/api/tokens/)，权限为「对象读和写」，仅授权该桶。将 S3 的 Access Key ID 和 Secret Access Key 分别保存到 GitHub 仓库的 Actions Secrets `R2_ACCESS_KEY_ID` 和 `R2_SECRET_ACCESS_KEY`。将 Cloudflare 账户 ID 保存到 Actions 变量 `R2_ACCOUNT_ID`。如另取桶名，增加变量 `R2_BUCKET_NAME`。签名私钥始终保留在本地。
3. 在主仓库发布已经签名的 GitHub Release 时，[同步工作流](../.github/workflows/sync-updates.yml)会验证附件、更新 GitHub 静态清单，再上传到 R2。各文件从自定义域名回读并通过校验后，才替换对应的 R2 清单。设备库使用 `device-library-v{序号}` 标签，发布时标记为非正式版本，避免占用软件的最新发布入口。
4. 首次配置或重试时，在 Actions 中选择同步工作流，点击 Run workflow，分支选 `main`。标签留空同步最新正式软件，设备库需填已发布的完整标签。若其他工作流用 `GITHUB_TOKEN` 发布，请从主分支工作流显式调用本工作流，传入 `tag` 及对应 Secrets。

在 Windows 上运行 `cargo test --locked --lib update::tests::live_signed_download -- --ignored --nocapture` 可实测 GitHub 清单、签名、安装包下载及中断恢复。R2 配好后，在同一个 PowerShell 窗口先执行 `$env:BATTERYHUB_TEST_R2 = '1'` 即可同时核对两个渠道。测试仅在内存中校验文件。
