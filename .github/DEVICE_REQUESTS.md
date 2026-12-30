# 设备支持申请 · Device support requests

[提交申请 / Request support](https://github.com/BigTiger12688/BatteryHub/issues/new?template=device-request.yml) · [查找同款 / Existing requests](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) · [English](#english)

## 先查已有申请

[按型号或硬件编号查找](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request)。同型号、同连接方式、同硬件版本可以在原帖补充。更正设备信息请编辑原帖正文。其他型号共用同一编号时，请单独提交并注明区别。

## 首次申请

1. 只接入需要测试的接收器，唤醒设备。右键托盘图标 → **申请设备支持**，选择设备。把「Wireless Receiver」一类的通用名称改成产品上的完整型号。写清接收器版本、硬件批次和固件版本（如果知道）。
2. 核对设备类型和连接方式。检测到的接口类型可能与实际设备不同。保留 HID release 行，便于区分同一编号的硬件版本。2.4 GHz 接收器、蓝牙直连和数据线连接可能用三个不同的协议。检查要提交的内容后，打开 GitHub 草稿。保留设备信息栏里的 VID:PID 和 HID 行。如果缺少这些字段，说明设备类型、接入方式和软件能否识别。找不到设备也能申请。
3. 说明 Windows 或哪款厂商软件能显示电量、实际读数、BatteryHub 显示什么、能否协助试读。没有对照就写明尝试过的方法。**首次申请不要求安装抓包驱动。** 不要公开姓名、账号、蓝牙地址、设备序列号、密钥、任务码、完整日志或原始抓包。

## 自动试读

选「可以试用配置并对照读数」，并选择同一连接方式下的独立读数来源。符合条件的申请会在机器人的同一条回复中得到 JSON 下载链接、可复制的配置和完整指纹。请核对发帖账号、型号、HID release 和配置指纹，尤其要区分有线与接收器模式。离线模拟通过不能证明实机兼容。没有收到配置时，请按初审提示补充信息。

机器人只读取公开文本。导入、发送厂商查询和提交测试结果都由你在本机确认。反馈使用客户端生成的单个 JSON 代码块。若误填了参考值，请更正原反馈。请保留真实的失败记录供维护者复核。配置变更后要用新指纹重新测试。

## 需要补测时

机器人只根据申请内容核对设备库。它会检查接口用途、报告长度和规则要求的配套接口，也会核对已提供的接收器产品名。多个型号可能共用同一个 VID:PID，接口吻合后仍需实测。请在原帖补充情况，修改申请正文会重新分类。

| 初审结果 | 下一步 |
| --- | --- |
| `needs-info` | 选择设备，点「复制信息」，更新原申请或用发帖账号回复完整接口表。 |
| `info-received` | 已收到回复中的接口表，等待维护者核对。要重新自动匹配，请将信息补进原申请。 |
| `standard` | 优先核对系统读数。存在电源接口也可能无法读取电量。 |
| `bluetooth` | 提供 Windows 蓝牙设置与厂商软件的读数，说明是 BLE 还是经典蓝牙（如知道）。无需 USB 抓包。 |
| `shared-id` | 同一接收器可能搭配不同设备。按回复补齐缺项即可。维护者会分别核对查询前的接口和产品名条件、回包中的配对型号及电量格式。 |
| `id-only` | 仅编号吻合，缺少可自动核对的接口规则。请说明设备是否出现、哪些部件或读数异常。 |
| `model-review` | 型号或设备类型有出入。请核对实际型号，接收器名称可另写在 `HID product: …` 一行。 |
| `layout-mismatch` | 编号相同，但接口或硬件版本不符。请确认选对接收器，并保留该连接方式下的完整接口表。 |
| `layout-match` | 接口符合已知规则，仍需实测。请在同一连接方式下对照电量和充电状态。 |
| `vendor` | 同厂商的规则与接口相符。请提供接收器产品名，以及 Windows 或厂商软件能否显示电量。 |
| `auto-detect` | 接口符合实验性探测条件。如愿意试用，请在「设置 → 设备识别」开启探测，遇到异常立即关闭，并在原帖反馈。 |
| `pid-add` | 可能可以复用已有键盘规则。请核实接收器版本和无线模式，等维护者提供候选配置后再试读。 |
| `needs-review` | 多种协议可能共用接口，或存在特殊限制。请提供产品与软件的公开链接。 |
| `needs-capture` | 尚无匹配规则。按下方方法补充对照信息。 |
| `needs-reference` | 缺少独立读数。可补充产品资料或指示灯含义，暂时不用抓包。 |
| `awaiting-tester` | 暂无可试读的同款设备，等待其他持有人自愿协助。 |
| `duplicate-review` | 找到同一账号的相同申请。请到较早的申请补充，或编辑本帖注明区别。由维护者核对后处理。 |
| `awaiting-hardware-test` | 按本帖说明核对试用配置。 |
| `needs-more-tests` | 还需另一档电量或指定的充电、离线等状态。在原帖追加同一版本、同一配置的测试报告。 |
| `trial-failed` | 本次读取失败或对照不符。停止使用有问题的配置，按提示核对。 |
| `awaiting-merge` | 修复或候选规则正在等待审核合并。 |
| `awaiting-release` | 候选规则已合并，尚待发布。实际可用版本请看发布说明。 |

### 如何提供可验证的证据

接收器编号和接口相同，只能说明设备可能使用同一种通信方式。若同系列的电量格式已经核实，未收录的型号可能先显示通用名称。遇到不同协议、校验失败或未连接的回包，BatteryHub 不会据此猜测电量。提供过型号和接口表后，无需重复提交。

先确认厂商软件能在**同一种连接方式**下读取电量。在「自定义设备」里按[教程](../docs/custom-devices.md)进行本机对比。厂商软件自动轮询时，打开电量页等待更新即可。每轮只改变一项，记录同一时刻的真实读数。下表仅为示例。

| 轮次 | 参考读数 | 充电 | 观察结果 |
| --- | --- | --- | --- |
| A | 72% | 否 | 一个候选字段为 72 |
| B | 72% | 是 | 电量字段未变，另一个状态位变化 |
| C | 76% | 是 | 候选字段变为 76 |
| D | 76% | 否 | 状态位恢复，候选字段仍为 76 |

设备只有格数时记录 `2/4`，只有低电与正常时记录原文。多部件请逐个改变状态。用新读数做独立验证，不能把同一组样本既用于推断又当作验证。

如果已完成本机分析，可补充这些**已核实、已脱敏**的内容。不会分析时只需说明能否试测。

- 公开协议或开源驱动链接，或在本机验证过的自定义配置。先检查名称和查询数据中是否有私密字段。
- 接口号、Usage Page、Usage、报告类型、报告 ID、长度、偏移是否包含报告 ID。哪份报告提供哪个部件的数据？
- 已确认的电量字段偏移、掩码、单位、范围、充电和离线状态。只分享必要的字段对照，不上传总线记录。
- 需要主动查询时，请说明经确认的只读查询依据、响应特征、序号与校验规则。无法排除配对、固件和设置写入时停止，不要重放未知指令。

收到候选配置后，先在本机试读，和参考读数比对后再启用。请在原申请回复型号、连接模式、读数、充电变化和断开再连接的结果。没有可读数据的设备可能只能标记为待研究。

**收到候选配置后怎么试？**

选择 JSON 后看按钮名称。如果显示「打开配置」，这是完整的设备库规则。核对读取步骤后点「添加到设备库」或确认替换，再到「设备总览」对照实机。填入原申请号可打开反馈入口，留空也能添加。成功导入只说明文件已保存，请在原申请说明实际电量和充电状态是否一致，或遇到了什么问题。

如果显示「验证并导入」，按下面的步骤试读个人规则。

1. 打开「申请设备支持 → 试用候选配置」，只使用维护者或本仓库 `github-actions[bot]` 在原申请里提供的 JSON。选择文件可从标准文件名填入申请编号。粘贴配置时填写申请编号或完整链接，再点「验证并导入」。没有此入口时可通过「自定义设备 → 导入配置」手动试读并回帖。
2. 核对型号、VID:PID 和配置指纹。只连接一台目标设备。点「读取一次」，厂商查询需另行核对并确认。导入本身不会发命令。
3. 在「参考电量」填写同一时刻的厂商读数，如 `72%`、`3/4` 或「电量低」。单独核对充电等状态，再选择「一致」或「不一致」。改变电量或充电状态后再测，最多记录 32 轮。按部件分别填写参考值，格数、文字、休眠或离线状态按原样记录。没有对照时不要选「一致」。读不到也可以反馈。
4. **试完请回到原申请留言，成功和失败都很有用。** 展开「测试反馈」检查记录，点「复制并打开申请」，在原帖粘贴并核对后提交。无法生成报告时，写下卡在哪一步即可。试用已内置规则的版本时，请告诉我们软件版本、电量和充电状态是否与同一时刻的对照一致。不要发序列号、完整抓包或日志。
5. 关闭窗口前先复制试测报告。只协助试读无需保存。若选「仅保存」，可在「设备库 → 个人规则」找到配置，点「编辑 → 高级设置」，试读正确后再启用监测。官方收录相同接收器和硬件版本后，先暂停这条个人规则的监测，确认对应的设备库规则已启用，再核对读数。个人配置可以保留作备份。

## English

[Search by model or VID:PID](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request) before filing. Add to an existing request when the model, connection and hardware revision match. Edit the original description to correct it. A matching ID alone does not establish a duplicate. If testing is unavailable, another owner may volunteer.

Right-click the tray icon, select **Request device support** and choose the device. Check the device type even if Windows reports a keyboard interface. Keep the HID release line to identify possible hardware variants. Check the exact model, receiver revision, firmware if known, and connection mode. Keep the VID:PID and HID lines. If these are missing, give the device type and describe detection. Include a reference reading, its source, the BatteryHub result and whether you can help test. No capture driver is needed to file a request.

The bot checks the details in your issue against the device library. It checks the interface usage, report lengths, any required companion interface and the receiver product name when supplied. Different models can share a VID:PID. Even a matching layout needs hardware verification. Edit the original issue to rerun the check.

| Review label | What to check |
| --- | --- |
| `needs-info` | Choose the device, select **Copy info** and update the issue or reply with the full interface table from the same account. |
| `info-received` | A maintainer will review the table in your reply. Update the original issue to run automatic matching again. |
| `standard` | Check whether Windows shows a battery level for the device. |
| `bluetooth` | Compare Windows and vendor readings. Include the Bluetooth mode if known. You can skip USB capture. |
| `shared-id` | One receiver can pair with different devices. Add only missing details. Maintainers check the interface and name before a query, then the paired model and battery format in the reply. |
| `id-only` | The ID matches but no automatic layout check is available. Describe missing devices, components or incorrect readings. |
| `model-review` | Check the exact model and device type. You can add the Windows receiver name on a separate `HID product: …` line. |
| `layout-mismatch` | Interfaces or hardware revision differ. Check the selected receiver and include all interfaces in this connection mode. |
| `layout-match` | The interface matches a known rule. Compare battery levels and charging states on real hardware using the same connection mode. |
| `vendor` | A rule for this vendor matches the interface. Include the receiver name and whether Windows or the vendor app shows a battery level. |
| `auto-detect` | The interface meets the criteria for experimental detection. If you try it, turn it off at the first sign of trouble and reply in the issue. |
| `pid-add` | An existing keyboard rule may fit. Confirm the receiver revision and wireless mode, then wait for a candidate profile. |
| `needs-review` | The interface is ambiguous or subject to additional checks. Link the product page or vendor software. |
| `needs-capture` | No matching rule yet. Check the reference readings described below first. |
| `needs-reference` | Explain the battery indicator or link its manual. You can skip capture for now. |
| `awaiting-tester` | Another owner with suitable hardware can help test. |
| `duplicate-review` | Update your earlier request or explain how the two devices differ. |
| `awaiting-hardware-test` | Follow the instructions for the candidate profile in your issue. |
| `needs-more-tests` | Add the missing readings or states in the same issue using the same version and profile. |
| `trial-failed` | Stop using this profile and check the reported mismatch. |
| `awaiting-merge` | A change is waiting for review or merge. |
| `awaiting-release` | The change has merged. Check the release notes for availability. |

The same receiver and interface can serve more than one model. When a reply matches a verified battery format, an unlisted model may appear under a generic name. Incompatible formats, failed checksums and offline reports do not establish a battery reading. You only need to provide the model and interface table once.

If more evidence is needed, compare the same connection mode in the vendor utility and [Custom devices](../docs/custom-devices.en.md). Change one thing per sample. For example, record 72% unplugged, 72% charging, 76% charging and 76% unplugged. Keep bars and text states in their original units. Change one component at a time and reserve a new reading for independent verification.

If available, share a public protocol reference, a reviewed profile or sanitized field observations. Include interface, usage, report type and ID, offset convention, units, masks and charging or offline flags. Active polling also needs evidence of a read-only query and matching replies. Never replay unknown commands. Keep full traces, logs, addresses, serial numbers, credentials and task codes private. For Bluetooth, start with Windows and vendor readings instead of a USB trace.

Compare any proposed fix against real readings, charging changes and reconnects before enabling monitoring. Reply in the original issue with the result.

If you opt in and can compare an independent reading, eligible requests get a pinned download and a copyable JSON block in the bot’s original reply. Verify its author, hardware revision, mode and fingerprint. Post one unmodified report block per reply. A new profile needs fresh evidence. `needs-more-tests` indicates missing levels or states. Stop using a failed profile. A draft or merged rule is not a published update.

**How do I test a proposed profile?**

1. Choose **Request device support → Try a proposed profile**. Use JSON from a maintainer or this repository’s `github-actions[bot]` on the original issue. A standard filename fills in the issue number. If pasting JSON, enter the issue number or URL and select **Validate and import**. If this entry is missing, use **Custom devices → Import profile** and report your findings manually.
2. Connect only the target device. Check the model, VID:PID and profile fingerprint. Choose **Read once**. Vendor queries need separate review and approval. Importing alone sends no commands.
3. Enter the simultaneous reference reading, such as `72%`, `3/4` or `Low`. Check charging and other flags separately. Select **Matches** or **Does not match**. Change one level or charging state and test again, up to 32 rounds. Enter a reference for each part. Preserve bars, labels, sleep and offline states. Choose Matches only after checking each part. Failed reads can also be reported.
4. **After testing, please return to the original issue, whether it worked or not.** Review **Test report**, select **Copy and open issue**, then paste and submit the report. If you couldn't generate one, tell us where you got stuck. For a build with a bundled rule, share the version and whether the battery level and charging state matched a simultaneous reference. Keep serial numbers, logs and captures private.
5. Copy your report before closing the window. You can skip saving if you only want to help test. If you choose **Save only**, open **Device library → My rules → Edit → Advanced**. Test the reading before enabling monitoring. Once the official library covers the same receiver and hardware revision, pause monitoring for that personal rule. Check that the matching library rule is enabled and compare its readings. You can keep the personal rule as a backup.

## 维护者 · Maintainers

### 自动化范围与交接

- [模板](../scripts/device-templates.mjs)只允许仓库内审核过的查询。首批精确匹配 Lenovo Legion M220（USB、17EF:627F、0110）和 VK M5 Super（2.4 GHz、374A:A337、0800），同时核对型号、鼠标类型及完整接口表。二者是候选，尚未确认实机兼容。M220 保留鼠标查询，VK 只读鼠标电量和在线状态，不能区分所有槽位或推断充电。两者都不能凭零值收录。
- 新 PID 的 SONiX 键盘还需人工核对相同厂商、无线模式、型号和只读命令。确认后加 `approve-trial`，仅对当前申请正文生效，修改后须重新核对。BY 多步查询仍走下方补丁流程。未知协议、共用编号或多个候选均不猜测命令。后续研究接口 `researchInput` 只返回结构化硬件字段，当前不调用外部服务。
- 校验调用 `device_trial bot`，用客户端导入、导出并回放正常和无效的模拟帧。试用文件存入独立的 `device-trials` 分支（首份配置时自动创建），公开回复固定到具体提交。已有文件不覆盖。自动试读使用 `trial:managed`。要人工接手先加 `trial:hold` 暂停处理，恢复时移除并手动重新运行。VK 首次仅报告超时时可换一次 1000 ms 配置，保持命令不变。其他异常需复核。
- 反馈只处理试用回复之后、完整指纹匹配的客户端报告。多份报告要求同一账号和软件版本，合计最多 32 轮。错误、矛盾、混合来源和未确认读数均不触发草稿。原有 #7、#10 的维护者配置继续接受自愿测试者的匹配反馈。普通手工发出的其他配置仍走下方人工审核。
- 通过 Rust 收录校验后，机器人从 main 新建 `device-review/issue-N` 和草稿 PR，仅修改设备库元数据及一条规则。原始报告、用户输入及日志不会写进设备库。相同证据重跑复用原草稿，冲突时保留维护者修改。用户修改或撤回证据后重新检查 Issue 状态，失效草稿标为 `status:needs-review`，合并前务必回看原帖。草稿需人工审阅、转为可审核并检查 CI。关闭未合并的草稿返回复核，合并进入等待发布。不会自动关闭申请、批准 PR、合并、签名或发布。
- The bot replays allowlisted templates and offers a pinned profile to consenting testers with a reference source. Review a new SONiX keyboard PID before applying `approve-trial`. Use `trial:hold` to pause processing. Check the latest evidence on the issue before marking any draft ready. Review the full library diff and CI yourself. Releasing the library remains a separate manual operation.

### 设备工具缓存和草稿检查

- Windows 工具和配套设备库使用相同的源码指纹。改动前端、桌面窗口、托盘或普通文档可复用缓存。Rust 库、依赖、内嵌配置或设备规则改变时重新构建。主分支先运行设备测试并保存工具，再打包应用。
- 申请和评论仅读取缓存。缺失时先等主分支构建，必要时自动触发一次不带申请编号的主分支离线测试。缓存不可用或等待超时会在当前任务中编译。手动运行时留空也能预热，不发帖。
- 新草稿仅改动 `device-library/metadata.json` 和 `device-library/rules/issue-*.json`。机器人在创建前将离线回放、反馈校验、设备库校验以及实际提交与预期文件完全一致的结果写到该提交的 `BatteryHub / device evidence` 状态。证据失效时重新标记。请核实实机结果后再点击 **Ready for review**，等待完整 Windows CI 通过再合并。
- 新建的纯候选数据 PR 不启动常规的首次代码构建。人工直接提交的非草稿纯数据 PR 由只读任务使用目标分支的校验器检查 JSON。代码改动仍走常规流程。后续推送、重开和转为正式审核均按普通非草稿 PR 检查。其他由机器人触发的工作流仍可能需要 GitHub 授权。
- Drafts receive a commit-specific evidence check before creation. Verify physical results and mark the draft ready to run full CI. The data-only validator uses trusted base code and reads only JSON blobs. Running Device support requests without an issue number warms the main cache without posting.

### 人工处理

- 邀请实测时给出适用版本、测试步骤和回到原申请的链接。请对方无论成功或失败都在原帖留言，能读到时对照电量和充电状态，读不到时说明停在哪一步。仅有接口匹配或离线回放时保留待验证状态。对已说明无法试读的申请人无需催测。
- When asking for a test, specify the compatible build, the steps and a link back to the original issue. Invite replies there for successes and failures. Ask for simultaneous readings and charging state or the step that failed. Keep the issue open after an offline check alone. Respect anyone who declined testing.

- 初审只更新机器人原有的一条评论。相同账号、标题、正文和明确硬件信息完全一致的较早开放申请会触发 `status:duplicate-review`。核对后使用 GitHub 的重复关闭功能指向原帖。单凭硬件编号不会关闭申请。
- 发试用配置时在仓库所有者的回复里保留标准文件名 `BatteryHub-申请编号-16位指纹.json`，再加 `status:awaiting-hardware-test`。待合并时移除该标签并加 `status:awaiting-merge`。这两个阶段优先于自动分类。改回初审前先移除人工进度标签。
- [待复核的试读反馈](https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aopen%20label%3Afeedback-received) 包括失败、不一致和待确认结果。机器人只核对回复格式、申请编号、设备编号、配置指纹前缀和可用的硬件版本。该标签只用于提醒。核对完整指纹和原始参考读数后，再按下方流程审核。未带报告的文字回复仍需人工查看。
- 在 Actions → Device support requests 手动运行时，留空只执行离线测试。填入申请编号将重新读取当前正文、标签和反馈，更新开放申请。不会自动合并、关闭或发布。
- Keep the standard trial filename in the repository owner's reply. Apply `status:awaiting-hardware-test` for a trial or `status:awaiting-merge` for pending code. Review `feedback-received` manually, including failures and mismatches. A report is only a lead. A manual run with an issue number refreshes one open request. Leave it blank for offline tests.

- 本地初审 / Offline review (Windows, repository root)

```powershell
cargo build --locked --example device_request --example device_trial
node --test scripts/device-request.test.mjs scripts/device-trials.test.mjs
node scripts/device-request.mjs path/to/issue-body.md
```

- 初审调用项目的 Rust 驱动 ID 和协议匹配逻辑。按 `device:vid-pid` 关联历史申请。只更新机器人的一条评论，保留手动标签。
- 仅维护者在核对后添加 `prepare-patch` 标签，可为明确的 SONiX 或 BY 键盘候选生成 `candidate.patch`。在该次 Actions 运行的 Artifacts 下载。仅生成并检查差异文件，不提交代码，不合并。多解、信息不全或无适配表的情况需要人工分析。
- For a single eligible SONiX or BY keyboard candidate, a maintainer may apply the `prepare-patch` label. Download the diff from Actions. Inspect it in a separate branch, run tests, then arrange a real-device trial. No source is changed automatically.

### 从申请到收录 · From trial to review

对能用普通 USB HID 配置表达的设备，先用 Windows 上的工具验证配置并生成文件。将示例中的 123 换成实际申请编号。生成的文件位于 `target/device-trials/`。在原申请提供单份文件和指纹前 16 位，并把同一份文件上传到[配置分享中心](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell)。标题标注 `[待实测]`，说明适用的软件版本、接收器版本、试读步骤和原申请链接。请试用者无论成功或失败都回原帖反馈。发布前检查个人信息。配置指纹只用来识别文件。

For compatible USB HID devices, replace 123 with the actual issue number. Prepare the standard JSON on Windows. Check the file for private information. Share the file from `target/device-trials/` and the first 16 fingerprint characters on the original issue. Attach the same file in [Community profiles](https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell) with `[Unverified]` in the title, the app version, receiver revision, steps and a link back to the issue. Ask testers to report both success and failure there. A fingerprint identifies the rule and does not authenticate its author.

原仓库的自动试读流程完成离线校验后，会在分享中心提供指向同一提交的 JSON 下载。每份申请复用一个机器人帖子。试读失败时撤下下载入口，收到足够反馈后标为待审核。人工上传的附件由维护者管理。若讨论区暂时不可用，原申请和试读文件仍保留，可在主分支按申请编号重新运行。分享不会将配置自动收录到设备库。

After offline checks, the original repository’s trial workflow posts a download pinned to the same commit. It reuses one bot discussion per request, pauses downloads on failed trials and marks sufficiently documented results for review. Maintainers manage manual attachments. If Discussions is unavailable, rerun the review on main with the issue number. The issue and file remain available. Sharing does not enroll a rule in the library.

```powershell
cargo run --locked --example device_trial -- prepare 123 profile.json
cargo run --locked --example device_trial -- stage 123 profile.json feedback.md
```

把用户回帖中的单个 JSON 代码块保存为 `feedback.md`，用原配置运行第二条命令。每个部件至少需要两个不同电量，配置了在线、充电、充满或静音标志的部件还要分别验证对应标志的两种状态。有状态码时，逐项验证配置中的在线、充电、充满、离线和休眠状态。离线和休眠样本只用于验证状态。编号、指纹、硬件版本、对照不符或存在失败记录时请先跟进。设备无法提供两种读数时，保留人工审核。蓝牙和超出配置能力的协议仍需单独审查驱动。

第二条命令只生成本地候选库和审核摘要。核对每条厂商命令的只读依据、分支、会话重连、各部件的电量及状态变化。对照回复是申请人的实测陈述，摘要只校验文件一致性。确认无误后，将输出中的完整 `Review SHA256` 替换下方占位值。

```powershell
cargo run --locked --example device_trial -- include 123 profile.json feedback.md REVIEW_SHA256
git status --short -- device-library/
git diff -- device-library/
```

`include` 重新验证申请、配置、反馈和当前库，再与暂存文件逐字节核对。校验通过才替换本地[设备库源码](../device-library/)。文件变更或日期改变后请重新暂存并审核。公开库只保存规则、申请编号、样本数及配置指纹。不要提交原始反馈或抓包。提交审核后的差异，再按[设备库更新流程](../docs/update.md)验证、离线签名和发布。SONiX 的候选补丁只添加匹配项，实测后还需更新版本、日期和中英文说明。

Save the JSON block from the reply as `feedback.md`. Stage the original profile with the matching issue number. Each component needs two distinct levels and both states of each configured online, charging, full or mute flag. Check every mapped status. Offline and sleeping samples verify state only. Resolve any mismatches before continuing.

Review the read-only purpose of every vendor command, all branches, reconnects and the owner's observations. The digest checks file consistency and cannot independently verify physical results. Replace `REVIEW_SHA256` with the full review digest printed by `stage`. The `include` command rebuilds the candidate, compares it with the staged file and updates only the local [library source](../device-library/). Restage and review when the files or date change. Keep raw feedback and captures private. For a SONiX patch, update the version, date and bilingual notes after hardware testing. Inspect the diff, commit it and follow the [signed update procedure](../docs/update.en.md).
