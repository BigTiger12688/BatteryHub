# Windows 更新检查

BatteryHub 仅在用户发起检查时访问 [BigTiger12688/BatteryHub 的最新正式版](https://github.com/BigTiger12688/BatteryHub/releases/latest)。请求不携带设备清单、序列号、历史电量或账户凭据。GitHub 可能限制匿名请求次数，遇到限流请稍后重试。

普通开发版没有内置发布公钥。检测到新版本后可打开官方发布页，自行选择安装包或便携压缩包。未验证的发布资源无法通过程序内安装入口启动。

## 程序内更新

发布者需要在**当前安装的版本**编译时设置 `BATTERYHUB_UPDATE_PUBLIC_KEY`，内容为 32 字节 Ed25519 公钥的 64 位十六进制字符串。仅在新版本中加入公钥无法让旧版本自动信任新版本。运行时环境变量无法替换内置公钥。

程序按 `主版本.次版本.修订号` 逐项进行数值比较，也接受前置的 `v`。相同版本、降级版本、预发布、草稿和无法完整解析的标签不会触发安装。更新检查只获取发布信息、小型校验文件和签名。

只有用户确认安装后，程序才会下载安装包。下载链接由项目地址、版本标签与固定命名规则构造，不执行发布说明中的链接。HTTPS 下载只允许一次跳转到 GitHub 发布资源主机。安装包最大 128 MiB，必须与发布信息中的长度和已签名摘要完全一致。写入当前用户的更新目录后，程序会重新打开文件并在禁止其他写入和删除期间复核，再启动常规安装向导。没有静默安装参数。

如果程序在向导完成前退出，暂存文件可能保留在 `%LOCALAPPDATA%\BatteryHub-Rust\updates`。安装完毕后可删除其中对应的旧安装包。

## 发布端签名

使用仓库的 [打包脚本](../scripts/package.ps1) 构建。示例版本 `0.2.0` 在 x64 平台需要以下三个**同名配套文件**。

| 文件 | 内容 |
| --- | --- |
| `BatteryHub-0.2.0-windows-x64-Setup.exe` | Windows 安装程序 |
| `BatteryHub-0.2.0-windows-x64-Setup.exe.sha256` | SHA-256 的十六进制摘要、两个空格和安装程序完整文件名，单行 ASCII |
| `BatteryHub-0.2.0-windows-x64-Setup.exe.sha256.sig` | 对上一行所指校验文件的全部原始字节生成的 64 字节 Ed25519 二进制签名 |

下列 PowerShell 示例使用已安全保管的 Ed25519 PEM 私钥和 OpenSSL 3。请在可信的发布环境设置 `BATTERYHUB_SIGNING_KEY_FILE` 指向私钥文件。不要将私钥、密钥环境文件或测试密钥发布到仓库。示例中的文件名须按实际版本和架构调整。

```powershell
$checksum = 'dist/BatteryHub-0.2.0-windows-x64-Setup.exe.sha256'
openssl pkeyutl -sign -rawin -inkey "$env:BATTERYHUB_SIGNING_KEY_FILE" -in "$checksum" -out "$checksum.sig"
if ($LASTEXITCODE) { throw 'Ed25519 signing failed' }
```

签名后不要修改文件名、换行、编码或摘要。将三个文件一起附加到同一正式版本中。此签名供 BatteryHub 验证更新，Windows Authenticode 代码签名另行处理。

## 本地验证

`cargo test --lib update::` 使用固定测试数据验证版本比较、重定向限制、改名和篡改拒绝，以及无签名时禁用安装。测试全程离线，不会运行任何安装包。
