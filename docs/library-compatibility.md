# 设备库独立更新与回归检查

设备库使用自己的版本号。一个型号或硬件修订版保留一份独立 JSON，发布时合并成一次下载，验签后拆回独立文件。新增型号优先复用已有的输入输出、条件查询、响应解析、蓝牙和校准能力。新系统接口或新的底层操作仍需要在主程序实现。

## 新增和更新

1. 在设备库用可视化编辑器导出，或在 `device-library/rules/` 添加完整的源规则。精确指定设备、接口和报告，检查同编号下的其他型号。个人编辑保存在本机，不会改写官方文件。分享前请清除设备序列号等个人信息。
2. 在 `device-library/metadata.json` 增加库版本号，填写更新日期和中英文说明。获取上一份已发布的原始 `library.json`。以下示例使用 V10 作为基准。
3. 运行以下检查。生成器只改有变化的规则及其关联成员。请核对差异和实际收发报文。

```powershell
gh release download device-library-v10 --pattern library.json --dir target/baseline
node scripts/library-revisions.mjs --write target/baseline/library.json
node scripts/library-revisions.mjs --check target/baseline/library.json
node --test scripts/library-revisions.test.mjs
cargo run --locked --example library_gate -- device-library --strict
```

4. 通过原有设备库准备及签名工作流发布。工作流重新核对 GitHub 已发布资产的摘要，并对最近两个正式版的引擎进行只读检查。尚未实现能力协商的客户端留在原更新通道。只支持旧通道的程序需先升级一次才能使用新机制。软件和设备库使用不同的发布操作。

## 规则修订

- `compat.revision` 记录单条规则修订号。缺省为 1。`requires` 记录所需能力与最低能力版本。生成器推导常用字段，新增操作需要同步登记能力。显式声明更高的版本会保留。
- `aliases` 只负责检索。V10 旧品牌表在准备下一代时自动迁入对应规则。品牌名不能作为硬件识别依据。
- `group` 用于需要同时更新的规则。接收器与有线配对规则自动关联。共用解码方式的不同设备可以独立更新。
- `previous` 由生成器维护，禁止嵌套或更换标识。单条规则保留按能力区分的历史版本，成组规则最多保留最近八代。需要阻止退回有问题的配置时使用 `noFallback`。它禁止在不兼容时启用旧方案。
- 程序先检查官方包版本、签名、长度、摘要和条数，随后选择能执行的修订版。缺少能力时可保留兼容修订版或随程序提供的版本，没有可用版本就暂缓该规则。设备库会列出原因。全局身份冲突、非法文件、破坏安全约束及个人规则冲突仍可使整次更新取消。此时继续使用之前的库。
- 本地保留原始签名内容。使用新引擎重新加载时会重新选择。单条规则的比较与恢复在编辑器预览，确认后作为本机覆盖保存，不降低官方库版本。相互依赖的配置不可单独回退。

## 本地 AI 与检查工具

MCP 工具 `deviceLibrary` 使用 `task=local:system`，也可运行以下命令。

```powershell
BatteryHub.exe assist deviceLibrary local:system --json
'{"rule":"1038:230A"}' | BatteryHub.exe assist deviceLibrary local:system --stdin --json
```

给定规则编号时可附带 `file` 对象预览编辑，或用 `previous=true` 读取可恢复的上一版。不会启动抓包、发送查询或自动启用配置。兼容性检查只证明引擎可以处理规则，设备实际返回的电量和状态需要报文回放或实机核对。
