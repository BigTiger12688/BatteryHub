# Microsoft Store

The Store product is [BatteryHub for Windows](https://apps.microsoft.com/detail/9NZNK4HHV1Z3). The package identity is permanent even when the public name changes.

On Windows x64 with the Windows SDK, Rust stable, Node 22 and PowerShell 7, run `./scripts/store-package.ps1`. The unsigned MSIX in `dist/store` is for Partner Center. Microsoft signs the published package. The app runs as the interactive user, uses a Windows startup task and leaves software updates to the Store. This build omits the bundled USB capture installer. Regular EXE and portable builds are unchanged.

The build derives all resource languages from the UI translation table, compares them with the installer and checks the unpacked manifest. Store listing translations are separate. The MSIX uses the same major, minor and patch numbers as the stable GitHub release, with revision 0 reserved for Microsoft. The first release is 1.0.0.0. Never reuse a submitted package version for different content.

## Publishing

1. Complete the first publication in Partner Center. Wait for the listing to be published.
2. Associate a dedicated Microsoft Entra app with Partner Center. The [Store submission API](https://learn.microsoft.com/en-us/windows/uwp/monetize/create-and-manage-submissions-using-windows-store-services) calls for the account-wide Manager role. Protect the main branch and restrict the `microsoft-store` environment to main. Store only `STORE_TENANT_ID` and `STORE_CLIENT_ID` as environment secrets. Configure OIDC as described below.
3. Run **Microsoft Store MSIX** on main with **check_only** enabled to verify authentication and read the product without creating a submission. For a build only, leave both inputs off. For a manual update, enable **submit** alone. After a successful stable release sync, the workflow builds the release commit automatically. Only the access check and submission jobs have OIDC permission. The submission job reads the script from main and treats the MSIX as data.
4. The submission script clones the current listing via Microsoft's API, replaces the single x64 package and requests certification. It skips published versions and refuses to overwrite pending work. If submission fails after draft creation, inspect the draft in Partner Center before retrying. Check certification results in Partner Center.

Run `./scripts/test-store-submit.ps1 -Package <path-to-msix>` to test the submission logic offline. It never contacts Microsoft.

## GitHub Actions OIDC

In the Entra app registration, open **Certificates & secrets → Federated credentials** and add an exact match with the following values.

| Field | Value |
| --- | --- |
| Issuer | `https://token.actions.githubusercontent.com` |
| Audience | `api://AzureADTokenExchange` |
| Subject | The repository's OIDC subject prefix followed by `:environment:microsoft-store` |

Use `gh api repos/BigTiger12688/BatteryHub/actions/oidc/customization/sub` to check the prefix. This repository uses [immutable subject claims](https://docs.github.com/en/actions/reference/security/oidc#immutable-subject-claims), which include numeric owner and repository IDs. Keep the exact spelling and case. Review workflows allowed to use the environment, since they can act with the publisher's permissions if granted `id-token: write`.

Each run exchanges its short-lived GitHub assertion for a Store access token. No client secret is required. If the check fails, verify the environment's branch policy, the federated subject, and the Partner Center role before retrying.
