# Microsoft Store

The Store product is [BatteryHub for Windows](https://apps.microsoft.com/detail/9NZNK4HHV1Z3). The package identity is permanent even when the public name changes.

On Windows x64 with the Windows SDK, Rust stable, Node 22 and PowerShell 7, run `./scripts/store-package.ps1`. The unsigned MSIX in `dist/store` is for Partner Center. Microsoft signs the published package. The app runs as the interactive user, uses a Windows startup task and leaves software updates to the Store. This build omits the bundled USB capture installer. Regular EXE and portable builds are unchanged.

The build derives all resource languages from the UI translation table, compares them with the installer and checks the unpacked manifest. Store listing translations are separate. The MSIX uses the same major, minor and patch numbers as the stable GitHub release, with revision 0 reserved for Microsoft. The first release is 1.0.0.0. Never reuse a submitted package version for different content.

## Publishing

1. Complete the first publication in Partner Center. Wait for the listing to be published.
2. Associate a dedicated Microsoft Entra app with Partner Center. The [Store submission API](https://learn.microsoft.com/en-us/windows/uwp/monetize/create-and-manage-submissions-using-windows-store-services) calls for the account-wide Manager role. Protect the main branch and restrict the `microsoft-store` environment to main. Store only `STORE_TENANT_ID` and `STORE_CLIENT_ID` as environment secrets. Configure OIDC as described below.
3. Run **Microsoft Store MSIX** on main with **check_only** enabled to read the product and back up its last published listing without changing Store data. Optional **preview_notes** checks the localized summary fallback against a public release in an isolated job. Leave the inputs off for a build only. For a manual update, enable **submit** alone. Automatic releases follow a successful stable release sync. The protected job reads the submission script from main and treats the MSIX as data.
4. The publisher refuses pending submissions and skips versions already published. It archives the previous listing before creating a new draft. Only the x64 package and localized release notes may change. The copied draft, outgoing data and Partner Center readback must agree, including listing order within image arrays, trailers, pricing and publication settings. If a check fails, inspect the reported fields in Partner Center. Automatic runs never delete or resume pending drafts.

### Resume after a verified upload

If the main app upload succeeded but the saved draft check stopped before commit, run **check_only** first. Confirm the pending ID, package pair, pricing and changed fields. For a matching `PendingCommit` draft, manually dispatch with **submit** enabled and **resume** set to `draftID/runID` using the original failed Store run on main. Leave **check_only** off. The job compares the existing uploaded MSIX with that run’s artifact by SHA-256 and checks the entire saved listing against the published version plus expected release notes. It cannot edit the draft or upload a replacement. A different, unreadable or expired upload blocks submission.

After saving a free listing, Partner Center may recompute the account capability `isAdvancedPricingModel`. Only a boolean flip on an unchanged Free tier is accepted at readback or publication. Prices, markets, media and all other properties remain protected.

## Localized release notes

For reviewed translations, commit a UTF-8 JSON object at `scripts/store-notes/V<major>.<minor>.<patch>.json` before publishing. Use the exact lower-case Store locale codes and one plain-text string for each live language. The original approved translations also define the minimum supported locale set. Additional live languages are included automatically.

Without a matching file the workflow retrieves the public, stable GitHub release for the exact MSIX version. The workflow matches topics in the English and Chinese notes and lists the matching feature names in each language using the local vocabulary in `scripts/store-notes/topics.tsv`. The summary omits details and unrecognized changes. Use a reviewed file for full release notes. A missing release, no recognized topics, or missing locale data stops publication before a draft is created.

## Backup and publication audit

Partner Center can leave localized titles unset when the package supplies the product name. The guard checks the product identity, package display names and language coverage. It accepts a null, absent or empty localized title only for a supported locale with the expected English product name. It never writes a fallback into the listing. Every explicit title and all media references must survive the draft and readback checks unchanged.

Only transient GET failures are retried (three attempts total). A widget still in preprocessing can be read again if its listing is incomplete. Creation, uploads, updates and commits are never retried automatically. Check the job summary for affected fields and inspect Partner Center before retrying. Read-only jobs use the protected environment without creating a deployment.

Keep the original PNGs, videos, subtitle files and self-contained Partner Center import folder in the private recovery repository. Archive new original files there when changing media by hand. The submission API returns references and does not expose every field from the Partner Center CSV. A snapshot cannot replace the original files.

The protected workflow uses the existing R2 settings from release sync. It encrypts listing snapshots with the public certificate in `scripts/store-recovery.pem`, then verifies each upload by downloading and hashing it. The matching private certificate is held in the maintainer's Windows user certificate store. Keep a password-protected PFX backup offline before replacing that account or computer. Keep older private certificates after rotation. To recover, download the relevant CMS object from R2 and run `Unprotect-CmsMessage -LiteralPath ./snapshot.cms | Set-Content -Encoding utf8 ./snapshot.json` on the recovery machine. Keep decrypted files out of Git.

Before committing, a separate audit ticket records the submission ID, version and expected metadata digest. Every six hours a read-only Store check follows just these tickets. Failed certification, a delay over seven days, or a mismatch fails the workflow. After publication it verifies the version and metadata, archives a fresh snapshot, and removes only the completed ticket. Review failed tickets before clearing them. The audit never attempts rollback or another submission.

Run `./scripts/test-store-submit.ps1` and `node --test scripts/store-notes.test.mjs` offline. Supply `-Package <path-to-msix>` to check a real package instead of the test fixture.

## GitHub Actions OIDC

In the Entra app registration, open **Certificates & secrets → Federated credentials** and add an exact match with the following values.

| Field | Value |
| --- | --- |
| Issuer | `https://token.actions.githubusercontent.com` |
| Audience | `api://AzureADTokenExchange` |
| Subject | The repository's OIDC subject prefix followed by `:environment:microsoft-store` |

Use `gh api repos/BigTiger12688/BatteryHub/actions/oidc/customization/sub` to check the prefix. This repository uses [immutable subject claims](https://docs.github.com/en/actions/reference/security/oidc#immutable-subject-claims), which include numeric owner and repository IDs. Keep the exact spelling and case. Review workflows allowed to use the environment, since they can act with the publisher's permissions if granted `id-token: write`.

Each run exchanges its short-lived GitHub assertion for a Store access token. No client secret is required. If the check fails, verify the environment's branch policy, the federated subject, and the Partner Center role before retrying.

## Xbox Game Bar

[BatteryHub Game Bar Widget](../game-bar/README.md) is a separate optional product (`9PH2K2WKGSBD`). The desktop MSIX contains only the client and its startup task. Build the widget independently with `./scripts/store-widget.ps1` using Visual Studio 2022 UWP C#, .NET Native and Windows SDK 10.0.26100. Its version comes from `game-bar/Package.appxmanifest`. Use the signed Store distribution for end users.

The [widget workflow](../.github/workflows/game-bar.yml) builds and tests a managed `.msixupload` for Store compilation on relevant main pushes. Use **build** to create an artifact. **Check** reads the publication mode and compares the submission details with the [submission status endpoint](https://learn.microsoft.com/windows/uwp/monetize/get-status-for-an-app-submission) without changing the submission. From preprocessing through the publication hold it also checks the listing languages, descriptions, features, keywords and two distinct screenshots per language. Open Partner Center to read private certification reports.

Complete the first publication in Partner Center before enabling automated updates. Use **submit** on main to request certification of a newer package, or opt in to automatic requests by setting `GAME_BAR_AUTO_SUBMIT=true` on the upstream repository. Certification uses the existing protected OIDC environment. It refuses pending drafts, checks for missing listings before creating a draft, compares listing metadata before and after upload and requires manual publication. No main app release, tag, listing or archive change is needed.
