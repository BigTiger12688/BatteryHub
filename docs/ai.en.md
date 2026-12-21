# Find a new device’s battery reading with built-in AI

<p align="center"><a href="ai.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/ai.html">🌐 Online docs</a></p>

> [!TIP]
> Setting up a custom device can be complex and requires capturing data exchanged with the device. We recommend starting with AI assistance.

Select an unrecognized receiver in **Custom devices → Choose device**, then choose **Auto-detect → Built-in AI**. If you have a local client with tool access, choose **My AI client** instead. When BatteryHub already shows the correct readings, verify them and enable monitoring.

**Sampling returns filtered candidate fields by default.** If several numbers look like battery levels or state flags arrive separately, you can [allow AI to read selected full reports](custom-devices.en.md#let-ai-capture-device-reports). AI can request multiple Input or Feature snapshots, compare changes, draft a profile, replay the data and test a reading.

> **Check costs and privacy first.** Built-in AI uses the model provider you choose. Testing the connection sends one short request. An analysis may send several requests. Your provider may charge for these requests. Saving settings does not contact the provider. During analysis, the service receives a description of the selected device, possible battery readings, your notes and relevant tool results. Allowing full reports for Built-in AI may also send vendor data containing device identifiers. Choose a provider you trust and leave personal information, keys and verification codes out of your notes.

## First-time setup

Open **Settings → AI service**. You can also select **Built-in AI** after the first detection attempt and configure it on the same page. Use information from the same provider for all four fields.

| Field | What to enter |
| --- | --- |
| API format | Choose the interface your provider offers. For a compatible service, check the request path in its documentation. |
| API base URL | Enter the API base URL from your provider’s documentation, often called `base_url`. Check both the domain and path. Avoid chat pages, links containing keys and developer console URLs. |
| Model name | Copy the model ID exactly as your provider lists it, including capitalization. Choose a model that supports the selected API and **tool calling** (also called function calling). |
| API key | Create a dedicated key in your provider’s developer console. Paste the key alone, omitting the `Bearer ` prefix. Consider setting a separate spending limit with your provider. |

### Choosing the API format

| API format | Suggested base URL | Path BatteryHub appends | Authentication |
| --- | --- | --- | --- |
| [OpenAI Chat Completions](https://platform.openai.com/docs/api-reference/chat/create) | `https://api.openai.com/v1` or a compatible provider’s base URL | `/chat/completions` | Bearer |
| [OpenAI Responses](https://platform.openai.com/docs/api-reference/responses/create) | `https://api.openai.com/v1` | `/responses` | Bearer |
| [Anthropic Messages](https://platform.claude.com/docs/en/api/messages/create) | `https://api.anthropic.com/v1` | `/messages` | `x-api-key` |
| [Gemini generateContent](https://ai.google.dev/api/generate-content) | Use the default URL shown in Settings | `/models/{model ID}:generateContent` | `x-goog-api-key` |

For example, if the documentation specifies `POST /v1/messages`, choose Anthropic Messages and enter a base URL ending in `/v1`. For Gemini, enter either `models/name` or just the model name. If you use an API gateway, keep any path prefix the provider specifies. Changing formats updates the default URL and clears the key you were typing. Double-check the URL before continuing.

### Chat Completions URL and model examples

| Service | API base URL | Example model name | Details |
| --- | --- | --- | --- |
| DeepSeek | `https://api.deepseek.com` | `deepseek-flash` | [API reference](https://api-docs.deepseek.com/api/create-chat-completion/) and [tool calling](https://api-docs.deepseek.com/guides/tool_calls/) |
| OpenAI | `https://api.openai.com/v1` | `gpt-5.4-mini` | [API reference](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create) and [model details](https://developers.openai.com/api/docs/models/gpt-5.4-mini) |
| Compatible local server | `http://127.0.0.1:1234/v1` | Copy the ID of the model loaded on your server. | Replace the example port 1234 with your server’s port. Check that the server is running and supports tool calling. |

Choose a model ID currently available to your account. You can also paste the full request URL if it matches the selected format and model. Chat website links and browser sign-in credentials cannot be used with these APIs.

1. Select **Test connection**. This asks for a short text reply without sending device information or calling tools. Success means the URL, key and model worked for a single exchange. An actual analysis is needed to verify tool calling.
2. Select **Save**. Testing does not save the settings. BatteryHub hides the key once saved. If you change only the model and keep the same format and URL, leave the key field blank to reuse the saved key.
3. If you change the API format, provider, port or path, enter the key for the new endpoint. To switch to a local service that needs no key, select **Clear settings** first, then enter the local URL and model.

## Walk through an example

Suppose BatteryHub does not recognize your wireless mouse. The numbers below illustrate how to gather evidence. **Always use your device’s actual readings.**

1. Plug in the receiver and wake the mouse. If several receivers of the same model are connected, temporarily unplug all except the one you want to test. Open **Custom devices → Choose device → Auto-detect**.
2. Review the results. If a field looks like a battery level but you are unsure, check the current percentage in the manufacturer’s app or on the device display. Suppose it shows 73%. Record that reference reading in BatteryHub. Wait for the actual level to change, for example to 69%, then record a second reference reading for the same device. If the first sample already gave you a reliable rule, go straight to a test reading.
3. Add redacted protocol details and sample replies you have permission to share in the device notes, up to 12,000 characters. Include the firmware version and the known level and charging state for each frame. **Numbers in notes cannot replace independent references.** Include the relevant text because the built-in tools cannot follow a link.
4. Select **Built-in AI → Start analysis**. BatteryHub first saves the notes to the local task, then includes them in the request to your provider. The model can compare local samples, check a rule’s format, propose one rule and request one direct read. If a query is required, the model waits for your approval in the desktop app. Local tools record the progress. The model may simply suggest a next step, such as taking another reference reading at a different battery level.
5. Review any previous test results before deciding whether to change the rule. If the rule has yet to be tested, select **Test again**. Compare the result with the manufacturer’s app or the device display. Ideally, wait for another change in battery level and check that the reading follows it. If the rule includes charging status, check what happens when you plug in and unplug the charging cable.
6. Select **Confirm and monitor** only after verifying the result. If the reading is wrong, never changes or comes from a different device, stop and run detection again. A model’s conclusion, a valid rule format or a numeric response alone cannot prove that the value represents battery level.

Without a reference level or a reliable protocol, the model should identify the missing evidence. A profile can include a fixed vendor battery request. Authentication challenges, settings changes and firmware operations are outside this workflow. See [Fixed queries and multiple reports](custom-devices.en.md#fixed-queries-and-multiple-reports).

### How to collect readings for comparison

1. Under your chosen assistant, open **Full reports → Select reports**. Pick the necessary vendor reports on one interface, check the recipient and choose **Allow for this task**. Ordinary keyboard and pointer input and mixed input reports are excluded.
2. Leave the device unchanged and collect two sets to identify noise. Then change one condition yourself, such as plugging in just the mouse. Fill in **State label (optional)** and select **Capture reports**. Open **View captures** and check that the receiver stayed the same.
3. Ask AI to compare the reports and explain its evidence. A charging bit may change immediately, while the percentage can take time. If unsure, wait for a real change in battery level and check again. AI can read only the state the device reports at that moment.

### When the vendor has no public protocol

If direct reads fail but the vendor app shows a level, both Built-in AI and My AI client can observe vendor traffic using `usbCapture`. This feature requires USBPcap. Ordinary reads and report snapshots need no extra driver.

Before starting a task, select **USBPcap** at the top of **Custom devices** to check driver status. During a task, open **Full reports → Select reports** under the chosen assistant. If the driver is missing, select **Install USBPcap** below the report list and confirm again to start the bundled original installer. Installation requires administrator privileges and may require a restart. AI cannot install the driver for you.

USBPcap may see other traffic on the same receiver and cannot identify the sending program. BatteryHub filters events in memory, discards unrelated data and writes no traffic logs.

1. BatteryHub requests administrator rights at launch. If USBPcap access fails, exit BatteryHub from the tray, reopen it and accept the Windows prompt.
2. Once the driver is available, choose the replies and check **Include vendor traffic**, which is off by default. Verify the recipient, then select **Allow for this task**. Only the selected assistant receives filtered vendor requests and the replies you selected. They may include identifiers.
3. Open **Traffic analysis** and select **Start listening**. Keep the receiver connected and open the device page in the vendor app. Capture stops after repeated traffic or 60 seconds. Run it in the background or select **Stop and analyze** to keep the data so far.
4. Use **State label** for independent readings such as A=72% B=35% charging=1. Capture another level and vary one condition at a time. Use 0 and 1 for off and on. At least two distinct readings are required to find offsets. Verify with a third.

See [Observe a vendor battery query](custom-devices.en.md#observe-a-vendor-battery-query).

**Compare multiple readings**

Use label on capture or usbCapture (sync or action=start) only with independent observations. Example `L=76% R=3/5 charge=1 level=low mode=status:charging V=3810mV`. Limit 75 characters. Keep names and units consistent, once per name. An AI label proves nothing by itself. Inspect again. Compare `live.analysis` by global report index and source, or `live.usb.analysis.groups`. occurrence is zero-based order only. fields.matches counts alternatives even if positions is shortened. Verify encoding, mask, polarity, range and codes with another observation. Vary one condition to resolve ties. Voltage needs calibration before estimation.

Use disjoint reply prefixes for streamed Inputs or multiple Input replies to the same fixed request sharing an ID. For `A1 ?? 02` use `prefix=[161,0,2]` and `prefixMask=[255,0,255]`. Allowed masks are 0, 15, 240 and 255. Zero ignored bits and keep at least one full byte. Never mask outgoing commands.

**Counter queries** work only for read-only polling with a +1 byte counter wrapping from 255 to 0 and echoed by the device. Check live.usb.analysis.sequences. An AI proposal requires three consecutive matching exchanges in one trace. Independently confirm the command purpose even if the pattern matches. Never probe or approve a request. Stop on ambiguous protocols or authentication challenges.

Use the first complete request for query.bytes. Set query.sequence.offset to the request counter offset (at least 2) and echo to the reply offset marked ?? in the prefix. ID is at 0. Optional query.sequence.checksum has type (sum8, negSum8 or xor8), start and offset. Cover the bytes from start up to but excluding checksum offset, including the counter. Keep the low byte. The template must pass this check. A restart resets the sequence to the template.

For a verified read-only handshake set query.initialize=true on the first fixed command only. By default wait for an ACK every poll. Inspect analysis.dependencies. sourceRequest, request, copies[].sources[].reply and replyHeaders are [trace,event] hints. Verify all changing bytes and alternative checksumCandidates, never guess. Copy at most eight bytes using query.parameters=[{"report":0,"from":3,"offset":2,"echo":2}]. Source report and from are physical slot and byte (ID=0, from>=1). Destination offset>=2. Optional echo must be wildcarded in every reply prefix. Optional query.checksum uses the counter checksum format and covers all parameters. Do not combine with passive reports. AI submission needs USB observation, three distinct values per copied byte across complete polls and one exact template cycle. Check parameterMismatch in replay.

suggestedSource=observeVendor recommends observing the vendor app when available. It neither grants access nor proves a command is required. If canSample=false, skip percentage matching. Ask for vendor traffic access. Check analysis.latest.status after each capture. For empty, connect in the vendor app while listening. requestsOnly means check the selected reports. inputOnly may indicate unsolicited updates. For unpaired check timing. Never treat old pairs as fresh evidence.

**Multi-poll sessions.** Use analysis.flows as leads only. Capture startup and consecutive polls on each connection. Set query.sessionPolls (2–1024, including startup) only on initialize. The handle and ACK persist in memory, never battery readings. Reconnect, failure or expiry resets the session and counter seed. For two-poll sessions confirm two separate pairs. Combine sequence and parameters at distinct offsets with distinct echoes. Use only sequence.checksum after both substitutions.

**Conditional requests.** With query.branch={"report":1,"offset":4,"mask":8,"equals":8,"otherwise":[…]}, use bytes when (earlier reply byte & mask) matches the equals field. Otherwise use the full alternate template. Keep the same ID, length and counter seed and change at least one fixed command byte. Verify each path twice in complete polls and check replay for resumed sessions and branches.

**Variable Input replies.** Set query.stream instead of join. For a single variable-length packet specify only length, payload and minLength. For fragments, index, length and count are offsets of the fragment number, valid payload size and total count. Alternatively replace count with last and lastMask for a final bit. Set base to 0 or 1, payload to the data start and minLength to the shortest complete size. Retain the first header and append valid payloads in index order. Map fields after the header within minLength. Limit 32 fragments and 256 bytes total. Use observed USB replay for raw transfers, one assembled frame per stream for manual replay. Never fill gaps or splice sessions.

For fragmented Input replies use identical query objects with join=true and disjoint prefixes. Order fragments in the profile, regardless of arrival order. Read fields from the first slot, retaining its full packet then appending each subsequent fragment without ID or prefix. Replay physical packets in profile order. Test multi-byte fields across boundaries in both byte orders against independent controls.

## How does the AI connect several queries?

Some receivers report one battery as a percentage, another in bars and both charging flags in a third reply. BatteryHub looks for repeated command sequences using the transport and all command bytes, even when IDs match. With USB observation active, a proposed series needs at least two complete cycles. Each must fit one recording and 1,400 ms. A conflicting reply, a missing step or an intervening command invalidates that run. Check actual readings against the vendor display before approving any query.

**Try it with synthetic data.** In Custom devices, select a device and enter only `/cycleLab` in Device notes. Start the built-in AI or copy the prompt for your AI client. The task exposes only the simulation and instructions. No USB observation is needed. The AI gets random examples and submits a profile for four hidden checks. The result measures decoding of that simulation only. Clear the note before starting a real device task.

**Dynamic simulation.** Enter only `/dynamicLab` instead to test initialization, changing parameters, fragmented data and stale replies. Enter `/sessionLab` or call `cycleLab` with `{"mode":"session"}` to test session reuse, counter wrap, conditional requests and variable fragments.

## Check just the parts you use

In **Custom devices → Auto-detect → Compare readings**, choose the device type. Mice, keyboards, headsets, gamepads, microphones, speakers, phones and other devices can all use a single level or 1–8 individually named parts. The type sets the device category in the app. Reading the battery still requires an accessible report containing the level.

| Device | Setup | What to verify |
| --- | --- | --- |
| Wireless keyboard | Select **Keyboard**. A single battery needs no part name. | Wait until the level changes, then compare the second reading with the keyboard display or manufacturer's app. |
| Shared keyboard and mouse receiver | If one interface provides both levels, choose **Other** and add **Keyboard** and **Mouse**. | Record the two levels separately. Use just the mouse for a while and check that its reading changes under the right name. |
| Gamepad with several batteries | Choose **Gamepad** and add only the batteries that report individual levels. | If the device reports only a combined level, keep a single reading. |
| Wireless headset or microphone | Add either earbud and the case independently. Add as many microphones as needed and use names such as Host or Guest. | Disconnect one part at a time and check the remaining levels and offline status. |

Combine up to eight reports on one HID interface. Configure different receivers or interfaces separately.

Select one part, enter its actual percentage and compare. Repeat when the level changes. **Each part needs at least two different valid percentages.** Two readings of 80% count as one level. A mouse and keyboard need at least four readings in total. BatteryHub keeps the last four distinct levels per part. You can pause the task and reconnect the same receiver later. Manual comparisons run locally and do not use model requests. The automatic window reader accepts only one clearly labelled percentage.

Reordering keeps the readings for parts with unchanged names. A renamed part, or one that you remove and later add back, needs fresh readings. The next successful comparison saves your selection. Each part needs one unambiguous match across directly readable reports on the same interface. If two parts show the same level, try using one by itself and compare again once their levels differ. Names and display order cannot tell you the byte positions.

AI can show which part still needs another reading. If you have a public protocol description, include the report ID, offset and bit definitions in your notes. The model can check an example offline before requesting a test read. Confirm the identities of the individual parts, their connection states and the lowest online level. Look at another part even if the displayed minimum has stayed the same. For report ordering and replay, see [Full report capture](../skills/batteryhub/SKILL.en.md#full-report-capture).

### How to work with a receiver that needs a query

1. If you have a protocol, verify the firmware, request type and bytes, reply type and ID, length, prefix, timeout and fields for each part. Otherwise use the controlled captures above. While traffic access is active, each query AI proposes needs at least two identical requests, each followed by a matching reply. Timing alone cannot identify the purpose. Keep keys and private captures out of the notes.
2. AI can put fixed requests in `query` and additional replies in `source.reports`. For example, use `charge.report` 1 when the main report holds the level and the next one indicates charging. For offline replay, use only `IN` replies from the same round. Skip `OUT` commands. You can also use public or synthetic samples. Check one part offline, an online 0% reading and charging.
3. **AI cannot send a query on your behalf.** Verify that the request only reads battery or device status. Check the receiver, bytes and interval before choosing **Review and test**. Sharing the raw reply from that test also requires permission for the matching report. Ask AI to review the result. Approve periodic monitoring separately once verified. Never try a command of uncertain purpose.

In groups, request and reply are [trace sequence, zero-based event index]. constantStart is only an observed common start. Do not copy it as a prefix. Use next to open the page, check reports, repeat sampling, change one condition or verify independently.

## What the model can do

| Tool | Permitted action |
| --- | --- |
| `inspect` | Review the model, parts, report descriptors, notes, candidate and existing readings. When authorized, `live` shows the permitted scope and captures. |
| `sample` | Return filtered candidate fields only. AI cannot provide its own reference level. |
| `capture` | Request 1–3 sets of snapshots from the vendor reports you authorized for this recipient. This tool never sends vendor queries. |
| `usbCapture` | Only use usbCapture with live.usb. Check analysis first. {} listens adaptively for up to 60 seconds. durationMs fixes a 2000–60000 ms window. Set action to start for background listening, status for progress, stop to finish and keep data, or analyze for cross-trace analysis. Read results once running is false. |
| `compare` | Compare samples against the user’s independent readings. If multiple fields still match at different battery levels, the tool cannot identify a unique rule. |
| `schema` | Check the profile format, 8-bit and 16-bit levels, masks and optional per-part states. |
| `candidates` | Identify which parts still need evidence, have multiple matching fields or were only partially sampled. |
| `diff` | Match candidate positions in the last two filtered observations and show which percentages changed. |
| `template` | Build a draft for 1–8 independently named parts in the chosen order, each with a documented byte position. For multiple reports, supply one `reportIndices` entry per offset. Optional per-part `fields` specify units, masks, status codes and flags such as charging. |
| `compose` | Pair names with independently identified candidate positions across reports on the same interface and combine them into one profile. |
| `replay` | Check session records with `observed=capture` or `observed=usb`. Review `incompleteReasons` and discrepancies. Alternatively pass up to eight examples in `frames`. |
| `cycleLab` | Get synthetic samples with `{}`, then grade with `{profile}`. No device I/O or saved profile. |
| `audit` | Compare the proposed fields against independent percentage references and identify missing evidence. This cannot verify command semantics or other units. |
| `validate` | Check that a complete rule or candidate index meets the format requirements and applies to the selected device. Candidate numbering starts at 0. |
| `propose` | Submit one proposed rule with supporting evidence. It still needs local verification. |
| `test` | Try one direct read. With `query`, this returns a pending confirmation (`requiresConfirmation`) or a prior result (`cached`), both with `hardwareRead: false`. |
| `status` | Review progress, test results and authorized captures. |

Only the desktop user can approve a query and enable monitoring. These tools cannot run arbitrary scripts, read or write files, update firmware, independently send commands to devices or enable rules automatically. AI can miscalculate, misunderstand a device description or invent evidence. Rely on the actual results displayed locally and your independent readings.

The copied prompt follows the current display language. Simplified and Traditional Chinese each have their own prompts. All other languages use English. Copy the prompt again after changing languages. This does not change when the current task expires.

If you already use an MCP-compatible client, select **My AI client** and use **Copy prompt** and **Copy MCP config**. Both assistants share the same device notes. Copying the prompt saves them to the local task. Your client can retrieve `notes` through `inspect`. Only the authorized recipient gets full reports. Granting or revoking access changes the task code, so copy a fresh prompt. Clients may forward reports to their providers. Check the client’s data handling before sharing. Your external client handles model selection, requests and billing. Share the current task configuration only with a trusted client and keep it private. The network and usage limits below apply to **Built-in AI**.

## Data, costs and cancellation

- **What gets sent.** Analysis includes the device name, vendor and product IDs, report descriptors, candidate fields, rules, notes, comparisons and test results. With your permission, Built-in AI can also send selected full reports and labels to the configured provider. With separate traffic permission, this also includes eligible Output or Set Feature commands and selected Input or Get Feature replies. Vendor data may include device identifiers. Keep serial numbers, secrets and full reports out of shared notes.
- **How long access lasts.** A task lasts at most 30 minutes from creation. Up to 24 sets of report snapshots are available. You and AI also share six traffic captures. BatteryHub keeps both kinds of capture in task memory. Fixed query bytes are saved with the profile. Check them before sharing. Choose **Revoke access** to stop further sharing. Revocation cannot recall data a provider or external client already received.
- **API key.** BatteryHub sends the key only to the configured endpoint in the authentication header for the selected format. Remote endpoints require HTTPS. HTTP is allowed only on the local loopback interface. The client does not follow redirects, retry automatically or use the system proxy. Never give a provider’s key to a gateway or local program you do not trust.
- **Local storage.** BatteryHub saves settings in `%LOCALAPPDATA%\BatteryHub-Rust\ai.json`. The URL and model name are readable. [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) protects the key for the current Windows user. BatteryHub also binds the key to the API format and full service URL. You may need to enter it again after changing Windows accounts or computers. Keep your Windows account secure. **Clear settings** removes local AI settings. It leaves the provider’s key and request history intact and keeps devices you have added.
- **Usage limits.** Each analysis allows up to six model requests and ten local tool calls, including at most one ordinary `sample`, one successful proposal and one test reading. A grant permits multiple `capture` calls. Request bodies are limited to 128 KiB. The output limit is 32 tokens for a connection test and 1,200 per ordinary analysis request. Before the model submits a profile, the limit rises to 4,096 tokens if you grant built-in AI access to full reports, notes exceed 2,000 characters or there is clear evidence of a vendor query or multiple reports. BatteryHub stops making requests once the provider reports 32,000 tokens in total. Providers may charge for input. The last request can exceed the threshold, and some providers omit usage data. Check the provider’s bill even if the counter shows zero.
- **Cancellation.** Stopping an analysis ends the wait and prevents further calls. Requests that have already reached the provider may still incur charges. A local read in progress may take a moment to finish. The connection timeout is 8 seconds, each request can take up to 45 seconds and the entire analysis lasts up to about 3 minutes. Starting again creates a new task.

## Troubleshooting

| Problem | What to try |
| --- | --- |
| The server requests a redirect. | Find the final API URL in the provider’s official documentation. BatteryHub blocks redirects and never forwards the key to the redirect target. |
| Access denied, quota exceeded or rate limited. | Check your model permissions, which provider issued the key, your quota and billing. Avoid repeatedly starting new requests. |
| The connection test succeeds but analysis fails. | Check that the model supports tool calling for the selected API, non-streaming responses and JSON function arguments. A text-only chat model may pass the connection test. |
| The model reaches its output limit. | Shorten your notes or choose a non-reasoning model that supports tool calling and can answer briefly. |
| A test reading never returns a result. | Wake the device, check the connection type and make sure no other app has exclusive access to the interface. If the device reports only when its state changes, wait for a change and try again. |
| The saved key stops working after moving to a new computer. | Clear the local AI settings, then re-enter and save the key under your current Windows account. |
