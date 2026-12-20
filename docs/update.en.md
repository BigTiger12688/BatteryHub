# App and device library updates

<p align="center"><a href="update.md">简体中文</a> · <strong>English</strong>　|　<a href="https://bigtiger12688.github.io/BatteryHub/update.html">🌐 Online docs</a></p>

BatteryHub updates the app and the device library independently. Installing an app update requires your confirmation. The device library contains only declarative rules for reading HID reports. Verified rules take effect immediately without reinstalling or restarting BatteryHub. The bundled [device library](../device-library/library.json) can be empty. Built-in drivers and your own custom devices will still work.

| Setting | What happens when enabled |
| --- | --- |
| Check for app updates automatically | BatteryHub checks GitHub at the interval you set and alerts you when a new version is available. |
| Download installers automatically | BatteryHub downloads installers in advance only after verifying the signature. You still decide when to launch the installer. |
| Stable and preview | BatteryHub checks stable releases, betas and release candidates (RCs). Switching back to Stable checks only stable releases and never downgrades the app. |
| Check the library automatically | BatteryHub needs only the signed manifest to check the latest version number and rule count. |
| Download and enable automatically | When an automatic check finds a new library, BatteryHub downloads, verifies and enables it. You can update manually when this setting is off. |

Update checks send HTTPS requests only to fixed GitHub addresses. They omit your device list, battery history, serial numbers and GitHub credentials. BatteryHub reports network errors and rate limits separately from “Up to date.” There may be no public releases during development. Unpublished drafts never appear in the update list.

## App updates

The stable channel uses the GitHub API to check the [latest stable release](https://github.com/BigTiger12688/BatteryHub/releases/latest). With previews enabled, BatteryHub chooses the highest eligible version among the 30 most recent public releases. Stable tags may use `vX.Y.Z` or `X.Y.Z`. Preview tags must use `vX.Y.Z-beta.N` or `vX.Y.Z-rc.N`. The release’s prerelease flag on GitHub must agree with the tag. Each number is either `0` or a positive decimal integer of up to 9 digits with no leading zeros. For the same base version, a beta precedes an RC, which precedes the stable release. BatteryHub will only install a newer version.

If GitHub returns 404 for the stable release query, BatteryHub reports that no release was found. It will neither launch nor automatically download an installer if the public key is missing or invalid, the signature is invalid, a required asset is missing or the architecture does not match. You can check the [GitHub releases page](https://github.com/BigTiger12688/BatteryHub/releases) manually.

Each app update requires three files under the same tag. This example uses version `1.2.3` for x64.

| File | Purpose |
| --- | --- |
| `BatteryHub-1.2.3-windows-x64-Setup.exe` | Windows installer, up to 128 MiB |
| `BatteryHub-1.2.3-windows-x64-Setup.exe.sha256` | One line containing the hexadecimal SHA-256 digest, two spaces and the complete filename |
| `BatteryHub-1.2.3-windows-x64-Setup.exe.sha256.sig` | A 64-byte Ed25519 signature over the original bytes of the checksum file |

BatteryHub builds the download URL from the fixed repository name, version and architecture. It allows one redirect to a GitHub release asset host. The installer must pass checks for the filename, file length, file header and signed digest. BatteryHub caches the downloaded installer at `%LOCALAPPDATA%\BatteryHub-Rust\updates\setup.cache`. At installation time, it verifies the installer again, then locks and rechecks the staged file before launching Windows Setup. If the cache is damaged, BatteryHub downloads the installer again. If the app closes during installation, the staging directory may remain until you remove it. The update signature is specific to BatteryHub. Windows Authenticode code signing is a separate process.

## Device library updates

BatteryHub reads the following files from the root of the dedicated `device-library` branch in `BigTiger12688/BatteryHub` via `raw.githubusercontent.com`. The app and the library have separate version numbers. A new installation loads the bundled library first, then checks for verified updates stored locally.

| File | Contents |
| --- | --- |
| `manifest.json` | UTF-8 manifest of up to 2 KiB containing `schema`, `version`, `length`, `count` and `sha256` |
| `manifest.json.sig` | A 64-byte Ed25519 signature over the original bytes of the manifest |
| `library.json` | Up to 2 MiB and 2,048 device rules. The version and rule count must match the manifest. |

If the manifest has yet to be published, BatteryHub reports that no device library is available. Rules use the restricted read format described in [Custom devices](custom-devices.en.md). Each rule also needs a unique `id` and an exact USB `release` version. Increment `version` for every change. The allowed range is 1 to 4,294,967,295. To withdraw a faulty rule, publish a corrected library with a higher version. An empty rule list is valid. The app and device library use separate public keys.

BatteryHub checks the signature, length, digest, rule structure and version order. If any check fails, it never uses the downloaded content to read devices. A different signed library cannot replace an existing one with the same version number.

The cache at `%LOCALAPPDATA%\BatteryHub-Rust\updates\device-library` contains two signed copies and a separate version record. BatteryHub writes each file to a temporary file in the same directory before replacing it. It loads only a copy of the highest valid signed version. If one copy is damaged, it can use the other. If both copies are damaged but the version record is intact, BatteryHub can download that version or a newer one again. If all signed records are damaged, it stops using the cache and keeps the rules currently available. Rollback protection depends on the local records and the bundled version. Someone with local write access could delete or restore all records together.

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
3. Trigger the workflow again for the same product and supply the original run ID and signature. Select `verify` to check the original artifact and produce a verified artifact. Only an explicit `draft` action creates an unpublished prerelease draft after verification succeeds. BatteryHub cannot detect drafts. A library draft also leaves the separate library branch unchanged.

Run the offline unit tests with `cargo test --locked --lib update::`. They use fixed test identities and temporary directories to check version ordering, signatures and digests, cache corruption and version rollback. They never launch an installer.
