# App and device library updates

<p align="center"><a href="update.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/update.html">🌐 Online docs</a></p>

**Two versions appear here.** The app runs the protocol engine and interface. The library supplies matching and reading rules. Different app releases may receive different compatible libraries. Update the app first, then check the library under Settings → Updates. Leave the rules directory in place.

![Separate software and library checks](screenshots-en/updates.png)

BatteryHub updates the app and its [device library](../device-library/rules/) separately. The bundled library works offline. Verified library updates take effect without reinstalling the app. App installation still requires your confirmation.

Open **Device library** in the sidebar to search by name, `VID:PID` or protocol. The rule count includes hardware matches, shared receivers and system interfaces. A single model can use several rules. Library updates can revise existing report templates and battery parameters. New communication methods still require app support. Local edits leave the signed file intact.

| Setting | What happens when enabled |
| --- | --- |
| App updates → Check periodically | Check for app updates while BatteryHub is running and notify you when a new version is available. |
| Download installers automatically | BatteryHub downloads installers in advance only after verifying the signature. You still decide when to launch the installer. |
| All public releases | Checks every public release channel. Some releases may be unstable. Switching back to Stable never downgrades the app. |
| Device library updates → Check periodically | Check the library version and rule count independently at the same interval. |
| Download and enable automatically | When an automatic check finds a new library, BatteryHub downloads, verifies and enables it. You can update manually when this setting is off. |

BatteryHub checks both the app and the device library once at every launch. Reopening the window from the tray does not repeat the check. The two periodic switches control subsequent checks and share an interval of 1 to 168 hours, with a default of 24 hours. Launch checks, manual checks and download preferences remain in effect when periodic checks are off.

BatteryHub requests static indexes from Cloudflare R2 (`update.tiger007.com`) and GitHub in parallel over HTTPS. It picks the newest verified version received within the response window. Either source can work alone. Conflicting valid entries for the same version stop the update. Requests omit device lists, battery history, serial numbers and GitHub credentials.

Each bundled rule lives in `device-library/rules/` beside the executable. Look up a device by hardware ID, for example `3434-D030.json`. Import a single file in Device Library. To change a query, report or battery component, choose **Edit → Advanced**, test the reading and then enable the personal rule. Modifying installed files directly breaks the integrity check. Extract the entire folder when using the portable version.

Library updates use one authenticated download. Personal rules are stored separately and survive updates. Complex handshakes and system interfaces still depend on the application.

## App updates

The app index lives at `/software/current.json` and on the GitHub `update-feed` branch at `software/latest.json`. Stable is the default. All public releases also accepts newer versions from other public channels. BatteryHub checks signatures, file names and [version ordering](../src/update.rs). It falls back to the GitHub Releases API if neither static index is usable. Drafts are excluded.

Software release titles and Git tags use uppercase `V`. R2 retains lowercase directories and `/software/latest.json` for older clients. Both indexes point to the same installer. Older clients with access to GitHub alone need a one-time manual upgrade from [Releases](https://github.com/BigTiger12688/BatteryHub/releases/latest).

If GitHub returns 404 for the stable release query, BatteryHub reports that no release was found. It will neither launch nor automatically download an installer if the public key is missing or invalid, the signature is invalid, a required asset is missing or the architecture does not match. You can check the [GitHub releases page](https://github.com/BigTiger12688/BatteryHub/releases) manually.

Each app update requires three files under the same tag. For x64, replace `{version}` with the version from the build.

| File | Purpose |
| --- | --- |
| `BatteryHub-{version}-windows-x64-Setup.exe` | Windows installer, up to 128 MiB |
| `BatteryHub-{version}-windows-x64-Setup.exe.sha256` | One line containing the hexadecimal SHA-256 digest, two spaces and the complete filename |
| `BatteryHub-{version}-windows-x64-Setup.exe.sha256.sig` | A 64-byte Ed25519 signature over the original bytes of the checksum file |

Each release also includes a portable ZIP and its SHA-256 checksum. Release preparation verifies the archive name and checksum. Automatic updates use the installer with its signed checksum.

Installer downloads start on R2 and fall back to GitHub Releases. Within a download attempt, interrupted transfers can resume on the other host or restart if that host does not support ranges. The installer must pass checks for the filename, file length, file header and signed digest. BatteryHub caches the downloaded installer at `%LOCALAPPDATA%\BatteryHub-Rust\updates\setup.cache`. At installation time, it verifies the installer again, then locks and rechecks the staged file before launching Windows Setup. If the cache is damaged, BatteryHub downloads the installer again. If the app closes during installation, the staging directory may remain until you remove it. The update signature is specific to BatteryHub. Windows Authenticode code signing is a separate process.

## Device library updates

BatteryHub verifies the signed manifest and downloads rules from R2 with GitHub as fallback. Both hosts maintain separate indexes for compatible reader generations.

| Feed directory | Compatible releases |
| --- | --- |
| `standalone/` | Legacy clients stay on V8 |
| `standalone-v2/` | Clients sharing this feed stay on standalone V9 |
| `standalone-v3/` | New clients with extended rule support use V10 and later |

**Why does the app still show library V9?** Some builds bundle all 2,962 rules from [standalone V10](https://github.com/BigTiger12688/BatteryHub/releases/tag/device-library-v10) under the V9 label. Checking for updates may report a mismatch because standalone V9 and bundled V9 differ. Keep the bundled rules. No manual import is needed. If your copy has only 2,033 rules, [update the app](https://github.com/BigTiger12688/BatteryHub/releases/latest) first. Older readers cannot load the complete V10 library.

### Download the library for development

[GitHub Packages](https://github.com/BigTiger12688/BatteryHub/pkgs/container/batteryhub-device-library) carries the same signed files. Use [ORAS](https://oras.land/) in an empty directory to fetch a specific version.

```sh
oras pull ghcr.io/bigtiger12688/batteryhub-device-library:v10
```

Use `v9` for the previous version or `latest` to follow new standalone releases. BatteryHub requires no ORAS installation and makes no requests to GHCR. Do not import the full catalog as an individual profile.

The [publishing workflow](../.github/workflows/library-package.yml) runs when a library release is published. To replay it on main, pass an existing release tag. It verifies the original signature and reads back all three files. Before releasing changed rules, increment the version in `device-library/metadata.json`, update its date and bilingual notes, and run `library_compat` from the receiving client to check the new format.

| File | Contents |
| --- | --- |
| `manifest.json` | UTF-8 manifest of up to 2 KiB containing `schema`, `version`, `length`, `count` and `sha256` |
| `manifest.json.sig` | A 64-byte Ed25519 signature over the original bytes of the manifest |
| `library.json` | Up to 8 MiB with no fixed rule count limit. The version and rule count must match the manifest. |

If no manifest is available, BatteryHub continues using the bundled library. The app and library have separate public keys.

| Rule | How it works |
| --- | --- |
| Hardware binding | Each rule contains its matching criteria, report templates and query parameters. An uppercase hexadecimal ID such as `1234:ABCD` corresponds to `rules/1234-ABCD.json`. |
| Protocol adapter | An `adapter` entry connects a hardware ID or Windows provider to the installed transport code. A shared receiver can use different channels for its paired devices. |
| Per-rule settings | `config.reports` selects report templates. A frame defines the battery byte, bit mask and state tests. Other rules can define raw scales, transaction IDs or battery learning parameters. |
| Tested profile | Uses the [custom device engine](custom-devices.en.md) to match hardware IDs, revisions, interfaces and reports. Enabled personal rules take priority. When you pause a personal rule, a matching enabled library rule can resume reading. To pause both, disable the corresponding official rule in the library too. |

Reviewed profiles can use read-only vendor queries, multiple reports, handshakes, fragmented replies, dynamic parameters and persistent sessions. Each query profile needs a unique `id`, an exact USB `release`, issue number, sample count and profile fingerprint. Follow the [device request and review process](../.github/DEVICE_REQUESTS.md) to inspect the commands and hardware observations. Importing a personal profile still requires local approval before sending commands.

Increment `version` and update `updated`, `changes.zh` and `changes.en` for each publication. Ship complete snapshots that preserve the bundled hardware bindings and protocols. Independent updates can add new vendors and IDs that use supported HID reading methods, extend compatible models, and add, revise or withdraw profiles. Release a compatible client first when introducing a new transport or file format or changing a bundled hardware mapping.

Use **Device library → Import profile** to open an individual shared file offline. A complete rule can add a new VID:PID without a signature or a prior listing. Locally added rules are stored separately. If an official update adds the same ID, your local choice stays active. Select **Use official rule** on that entry to switch back.

BatteryHub checks the signature, length, digest, rule structure and version order. If any check fails, it never uses the downloaded content to read devices. A different signed library cannot replace an existing one with the same version number.

The update service sends one `library.json` payload. BatteryHub writes each rule to a staging directory, reads the files back and verifies the signed digest before switching versions. An interrupted transfer leaves the loaded rules in use.

Both the installed `device-library/` and the local update folder `%LOCALAPPDATA%\BatteryHub-Rust\updates\device-library\v<version>-<digest>` store version information and release notes in `metadata.json` and one configuration per JSON file under `rules/`. Two small signed records protect the offline version check. Download the same or a newer version to repair damaged rules. Personal rules are stored separately.

## Local preparation for maintainers

You need Windows, PowerShell 7.2 or later, Node.js 22 and the project’s Rust build environment. Use the same trusted commit throughout.

1. At build time, BatteryHub reads the [app public key](../keys/software.pub) and [device library public key](../keys/library.pub). Each 32-byte Ed25519 public key is encoded as 64 hexadecimal characters. You can also supply the respective keys at build time through `BATTERYHUB_UPDATE_PUBLIC_KEY` and `BATTERYHUB_LIBRARY_PUBLIC_KEY`. The trusted keys cannot be replaced at runtime.
2. Use the [key initialization script](../scripts/init-update-keys.ps1) only when setting up the original signing machine. Windows DPAPI encrypts the private keys for the current user (`CurrentUser`). The script stores them outside the repository in `%LOCALAPPDATA%\BatteryHub-Signing`. It refuses to overwrite an existing signing identity and stops if public keys exist but the local keys are missing. Never upload private keys, encrypted key files or your entire user directory. Signing requires the original Windows user account and matching key. Regular users and CI do not need to run this script.
3. For an app update, build with the [packaging script](../scripts/package.ps1) and run the software commands below. You can prepare the device library separately. Start each preparation in an empty output directory. Verify that the artifacts came from a trusted build before signing. Keep filenames and encodings unchanged after signing.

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

By default, the [preparation script](../scripts/prepare-update.ps1) writes app artifacts to `dist/update-software` and library artifacts to `dist/update-library`. Signing takes place entirely on the local machine. The script does not create tags, upload files or publish releases.

## Optional manual workflow

The [Prepare signed update](../.github/workflows/prepare-update.yml) workflow runs only when manually triggered on `main`. The default `build` action produces artifacts ready for signing. The workflow has no step that publishes a release, pushes a branch or automatically makes an update channel public.

1. Choose `software` or `library`, run `build` and record the run ID. Check the commit and artifacts, then extract the downloaded unsigned artifact into an empty directory.
2. On the signing machine, check out the same commit and run `$result = ./scripts/prepare-update.ps1 -Product library -Action sign -Directory ./pending`. For an app update, replace `library` with `software`. Read `$result.SignatureHex` to get the signature as 128 hexadecimal characters.
3. Trigger the workflow again for the same product and supply the original run ID and signature. Select `verify` to check the original artifact and produce a verified artifact. Only an explicit `draft` action creates an unpublished release draft after verification succeeds. BatteryHub cannot detect drafts. A library draft also leaves the separate library branch unchanged.

Run the offline unit tests with `cargo test --locked --lib update::`. They use fixed test identities and temporary directories to check version ordering, signatures and digests, cache corruption and version rollback. They never launch an installer.

## Automatic synchronization for maintainers

1. Create a Standard R2 bucket named `batteryhub` in the Cloudflare account managing `tiger007.com`. Under Settings → Custom Domains, [connect](https://developers.cloudflare.com/r2/buckets/public-buckets/) `update.tiger007.com`. Allow public reads without browser challenges. If you cache everything, bypass all `latest.json` and `current.json` paths.
2. In R2 Overview, [create a token](https://developers.cloudflare.com/r2/api/tokens/) with Object Read & Write scoped to this bucket. Store the S3 access key ID and secret access key in GitHub Actions secrets `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY`. Set repository variable `R2_ACCOUNT_ID` to the Cloudflare account ID. Set `R2_BUCKET_NAME` only for a different bucket name. Keep signing keys offline.
3. Publishing a signed GitHub release in the upstream repository runs the [sync workflow](../.github/workflows/sync-updates.yml). It validates the assets, updates the static GitHub index, uploads files to R2 and verifies public downloads before replacing the R2 index. Publish libraries as prereleases tagged `device-library-v{number}` to keep the latest stable release link pointing to the app.
4. To initialize or retry, select Run workflow on `main`. Leave the tag empty for the latest stable app or enter a published library tag. When publishing through another workflow using `GITHUB_TOKEN`, call the sync workflow explicitly from the main branch with the tag and required secrets.

On Windows, run `cargo test --locked --lib update::tests::live_signed_download -- --ignored --nocapture` to check the live GitHub index, signature, download and interrupted transfer recovery. After configuring R2, set `$env:BATTERYHUB_TEST_R2 = '1'` in the same PowerShell session first to compare both channels. Verification happens in memory without launching the installer.
