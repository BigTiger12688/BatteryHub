# My AI client

<p align="center"><a href="ai.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/ai.html">🌐 Online docs</a></p>

**Start in Custom devices and manage the result in Device library.** Wake one receiver and let the client inspect available reports before deciding whether to capture vendor traffic. If only one earbud or transmitter is available, leave other parts unverified. Compare disconnect, recovery and charging states before finishing.

![Choose a receiver for auto-detection](screenshots-en/custom-devices.png)

> [!TIP]
> Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

Select the receiver, choose **Auto-detect → Copy prompt** and give the prompt to a client that can run commands on this PC. Keep BatteryHub running.

Check USBPcap under **My AI client**. Copying the prompt leaves capture idle. The client chooses when to start and stop, read reports, analyze traffic, build a profile and replay it. No manual capture is needed. For an independent check, open the vendor battery page or change one charging state.

Open **Reports and traffic** to view recent data. The client can switch vendor reports on this device without a separate permissions dialog.

Use device notes for model, firmware or sanitized protocol details. Copying the prompt saves notes to the local task. Keep private information and credentials out.

> Give the task code only to a trusted client. It can access full vendor reports, traces and notes for this device and may forward them to its model provider. There is no task timer or call quota. Pause, disconnect AI, end the task or exit to invalidate the code. Data already sent cannot be recalled.

The client can test queries corroborated by current USB traffic. Even repeated commands can change settings. Verify their purpose and check fresh readings and charging states for each part before enabling monitoring.

### How to collect readings for comparison

The client checks its permissions and existing traces before starting USBPcap as needed. Keep the receiver connected. Complete any sign-in or device connection prompt in the vendor utility.

If asked for a control, change just one condition, such as plugging in a charger. Let the client capture again and compare. Check the original units, including bars or status labels, without converting them.

If there is no usable trace, the client should distinguish no matching traffic, one-way traffic and unpaired requests. Check whether the vendor utility is reading through this receiver. A single value cannot identify a battery field.

### When the vendor has no public protocol

Use USBPcap to observe vendor requests and replies. Once authorized, the client can review traces and continue listening with `usbCapture`.

Check USBPcap under **Custom devices** or **My AI client**. If missing, choose **Install USBPcap** and follow the installer. A restart may be needed.

USBPcap may see other traffic on the same receiver and cannot identify the sending program. BatteryHub filters events in memory, discards unrelated data and writes no traffic logs.

1. BatteryHub requests administrator rights at launch. If USBPcap access fails, exit BatteryHub from the tray, reopen it and accept the Windows prompt.
2. The client checks its permissions and existing traces before starting USBPcap as needed. Keep the receiver connected. Complete any sign-in or device connection prompt in the vendor utility.
3. If asked for a control, change just one condition, such as plugging in a charger. Let the client capture again and compare. Check the original units, including bars or status labels, without converting them.

See [Observe a vendor battery query](custom-devices.en.md#observe-a-vendor-battery-query).

**Compare multiple readings**

Use label on capture or usbCapture (sync or action=start) only with independent observations. Example `L=76% R=3/5 charge=1 level=low mode=status:charging V=3810mV`. Limit 75 characters. Keep names and units consistent, once per name. An AI label proves nothing by itself. Inspect again. Compare `live.analysis` by global report index and source, or `live.usb.analysis.groups`. occurrence is zero-based order only. fields.matches counts alternatives even if positions is shortened. Verify encoding, mask, polarity, range and codes with another observation. Vary one condition to resolve ties. Voltage needs calibration before estimation.

Use disjoint reply prefixes for streamed Inputs or multiple Input replies to the same fixed request sharing an ID. For `A1 ?? 02` use `prefix=[161,0,2]` and `prefixMask=[255,0,255]`. Allowed masks are 0, 15, 240 and 255. Zero ignored bits and keep at least one full byte. Never mask outgoing commands.

**Counter queries** work only for read-only polling with a +1 byte counter wrapping from 255 to 0 and echoed by the device. Check live.usb.analysis.sequences. An AI proposal requires three consecutive matching exchanges in one trace. Independently confirm the command purpose even if the pattern matches. Never probe or approve a request. Stop on ambiguous protocols or authentication challenges.

Use the first complete request for query.bytes. Set query.sequence.offset to the request counter offset (at least 2) and echo to the reply offset marked ?? in the prefix. ID is at 0. Optional query.sequence.checksum has type (sum8, negSum8 or xor8), start and offset. Cover the bytes from start up to but excluding checksum offset, including the counter. Keep the low byte. The template must pass this check. A restart resets the sequence to the template.

For a verified read-only handshake set query.initialize=true on the first fixed command only. By default wait for an ACK every poll. Inspect analysis.dependencies. sourceRequest, request, copies[].sources[].reply and replyHeaders are [trace,event] hints. Verify all changing bytes and alternative checksumCandidates, never guess. Copy at most eight bytes using query.parameters=[{"report":0,"from":3,"offset":2,"echo":2}]. Source report and from are physical slot and byte (ID=0, from>=1). Destination offset>=2. Optional echo must be wildcarded in every reply prefix. Optional query.checksum uses the counter checksum format and covers all parameters. Do not combine with passive reports. AI submission needs USB observation, three distinct values per copied byte across complete polls and one exact template cycle. Check parameterMismatch in replay.

suggestedSource=observeVendor recommends observing the vendor app when available. It neither grants access nor proves a command is required. If canSample=false, skip percentage matching. Check usbPcapStatus and use usbCapture if available. Check analysis.latest.status after each capture. For empty, connect in the vendor app while listening. requestsOnly means check the selected reports. inputOnly may indicate unsolicited updates. For unpaired check timing. Never treat old pairs as fresh evidence.

**Multi-poll sessions.** Use analysis.flows as leads only. Capture startup and consecutive polls on each connection. Set query.sessionPolls (2–1024, including startup) only on initialize. The handle and ACK persist in memory, never battery readings. Reconnect, failure or expiry resets the session and counter seed. For two-poll sessions confirm two separate pairs. Combine sequence and parameters at distinct offsets with distinct echoes. Use only sequence.checksum after both substitutions.

**Conditional requests.** With query.branch={"report":1,"offset":4,"mask":8,"equals":8,"otherwise":[…]}, use bytes when (earlier reply byte & mask) matches the equals field. Otherwise use the full alternate template. Keep the same ID, length and counter seed and change at least one fixed command byte. Verify each path twice in complete polls and check replay for resumed sessions and branches.

**Variable Input replies.** Set query.stream instead of join. For a single variable-length packet specify only length, payload and minLength. For fragments, index, length and count are offsets of the fragment number, valid payload size and total count. Alternatively replace count with last and lastMask for a final bit. Set base to 0 or 1, payload to the data start and minLength to the shortest complete size. Retain the first header and append valid payloads in index order. Map fields after the header within minLength. Limit 32 fragments and 256 bytes total. Use observed USB replay for raw transfers, one assembled frame per stream for manual replay. Never fill gaps or splice sessions.

For fragmented Input replies use identical query objects with join=true and disjoint prefixes. Order fragments in the profile, regardless of arrival order. Read fields from the first slot, retaining its full packet then appending each subsequent fragment without ID or prefix. Replay physical packets in profile order. Test multi-byte fields across boundaries in both byte orders against independent controls.

## How does the AI connect several queries?

Some receivers report one battery as a percentage, another in bars and both charging flags in a third reply. BatteryHub looks for repeated command sequences using the transport and all command bytes, even when IDs match. With USB observation active, a proposed series needs at least two complete cycles. Each must fit one recording and 1,400 ms. A conflicting reply, a missing step or an intervening command invalidates that run. Check actual readings against the vendor display before approving any query.

**Try it with synthetic data.** In Custom devices, select a device and enter only `/cycleLab` in Device notes. Copy the prompt for your AI client. The task exposes only the simulation and instructions. No USB observation is needed. The AI gets random examples and submits a profile for four hidden checks. The result measures decoding of that simulation only. Clear the note before starting a real device task.

**Dynamic simulation.** Enter only `/dynamicLab` instead to test initialization, changing parameters, fragmented data and stale replies. Enter `/sessionLab` or call `cycleLab` with `{"mode":"session"}` to test session reuse, counter wrap, conditional requests and variable fragments.

## Check just the parts you use

Name each battery and label recordings with the actual readings. Change one condition at a time and verify against a fresh recording. Omit parts without independent evidence.

AI can show which part still needs another reading. If you have a public protocol description, include the report ID, offset and bit definitions in your notes. The model can check an example offline before requesting a test read. Confirm the identities of the individual parts, their connection states and the lowest online level. Look at another part even if the displayed minimum has stayed the same. For report ordering and replay, see [Full report capture](../skills/batteryhub/SKILL.en.md#full-report-capture).

### How to work with a receiver that needs a query

1. If you have a protocol, verify the firmware, request type and bytes, reply type and ID, length, prefix, timeout and fields for each part. Otherwise use the controlled captures above. While traffic access is active, each query AI proposes needs at least two identical requests, each followed by a matching reply. Timing alone cannot identify the purpose. Keep keys and private captures out of the notes.
2. AI can put fixed requests in `query` and additional replies in `source.reports`. For example, use `charge.report` 1 when the main report holds the level and the next one indicates charging. For offline replay, use only `IN` replies from the same round. Skip `OUT` commands. You can also use public or synthetic samples. Check one part offline, an online 0% reading and charging.
3. Use test repeatedly on a submitted profile. For a query with live.canTestQueries=true the client can test requests corroborated by current USB traces. Only hardwareRead=true means a new reading. requiresConfirmation indicates desktop review and cached marks a previous result. Check status and audit. The user confirms monitoring.

In groups, request and reply are [trace sequence, zero-based event index]. constantStart is only an observed common start. Do not copy it as a prefix. Use next to open the page, check reports, repeat sampling, change one condition or verify independently.

## What the model can do

| Tool | Permitted action |
| --- | --- |
| `inspect` | Review the model, parts, report descriptors, notes, candidate and existing readings. When authorized, `live` shows the permitted scope and captures. |
| `sample` | Return filtered candidate fields only. AI cannot provide its own reference level. |
| `capture` | Request 1–3 sets of snapshots from the vendor reports you authorized for this recipient. This tool never sends vendor queries. |
| `selectReports` | Call selectReports with a reports array of inspect.reports indices from one collection on this device. Stop capture and analyze the existing data first. Changing selection clears prior traces. Repeat the same selection to refresh USBPcap. |
| `exportProfile` | exportProfile returns filename and json for the current candidate. Save it as UTF-8. The file omits tokens, notes and traces. |
| `usbCapture` | Only use usbCapture with live.usb. Check analysis first. {} listens adaptively for up to 60 seconds. durationMs fixes a 2000–60000 ms window. Set action to start for background listening, status for progress, stop to finish and keep data, or analyze for cross-trace analysis. Read results once running is false. |
| `schema` | Check the profile format, 8-bit and 16-bit levels, masks and optional per-part states. |
| `diff` | Match candidate positions in the last two filtered observations and show which percentages changed. |
| `template` | Build a draft for 1–8 independently named parts in the chosen order, each with a documented byte position. For multiple reports, supply one `reportIndices` entry per offset. Optional per-part `fields` specify units, masks, status codes and flags such as charging. |
| `compose` | Pair names with independently identified candidate positions across reports on the same interface and combine them into one profile. |
| `monitorPolicy` | When the user requests diagnostics, use `{"task":"local:system","diagnostics":true}` to read saved statistics without querying hardware. Match `diagnostics.devices[].rule` to the installed rule. The `transport` counters cover that run only. Where available, compare active and idle first-attempt timeout rates by `transport.stages[]`. Explain the current plan and the limits of the evidence. Use `rule` and `patch.powerPolicy` to produce an importable copy preserving unspecified settings. See [background queries and diagnostics](development.en.md#power-management-and-local-ai-diagnostics). |
| `calibration` | Read calibration evidence for the task. Supply `profile` with ordered `frames` (seconds in `time`, entire reports in `hex`) to replay locally. Pass `library` to prepare an edited library file for review. For monitored devices use `BatteryHub assist calibration offline:VID:PID --json` or MCP with `task=offline:VID:PID`. Substitute four uppercase hex digits per ID. This reads local records without hardware access. Check groups individually when devices share IDs. |
| `adaptive` (result field) | Without full or low flags inspect adaptive.bands. Compare raw and curve dwell seconds per point and their later forecast errors. Band tests count later passes scored with the correction fixed in advance. rawMae, curveMae and adjustedMae use elapsed time as a proxy only. Never claim absolute accuracy or turn plateau or tail hints into full, low or lowAt. Check state and suggestedSettings. Set validationRuns to 3–12, maxCorrection to 0–3 pp (0 observes without local adjustment), and learnEndpoints to enable endpoint hints. Replace hex with event sleep or offline in a timestamped frame to simulate gaps. Compare identical frames, preserve existing options and keep personal study data out of shared files. |
| `replay` | Check session records with `observed=capture` or `observed=usb`. Review `incompleteReasons` and discrepancies. Alternatively pass up to eight examples in `frames`. |
| `cycleLab` | Get synthetic samples with `{}`, then grade with `{profile}`. No device I/O or saved profile. |
| `audit` | Review tested parts, units and connectivity. This does not establish field semantics. |
| `validate` | Check that a complete rule or candidate index meets the format requirements and applies to the selected device. Candidate numbering starts at 0. |
| `propose` | Submit one proposed rule with supporting evidence. It still needs local verification. |
| `test`  | Use test repeatedly on a submitted profile. For a query with live.canTestQueries=true the client can test requests corroborated by current USB traces. Only hardwareRead=true means a new reading. requiresConfirmation indicates desktop review and cached marks a previous result. Check status and audit. The user confirms monitoring. |
| `status` | Review progress, test results and authorized captures. |

USBPcap supplies vendor traffic on demand. Copying the prompt does not start capture. Choose usbCapture action=start for one window or action=watch to repeat windows. Use status for progress and stop to finish and keep the current window. Wait for running=false before testing. History rolls in memory. Track new data by seq. observations counts windows started. No task timer or cumulative quota applies. Retry empty results without renewing access.

The copied prompt follows the current display language. Simplified and Traditional Chinese each have their own prompts. All other languages use English. Copy the prompt again after changing languages.
