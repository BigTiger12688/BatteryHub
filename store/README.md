# Microsoft Store

The Store product is [BatteryHub for Windows](https://apps.microsoft.com/detail/9NZNK4HHV1Z3). The package identity is permanent even when the public name changes.

On Windows x64 with the Windows SDK, Rust stable, Node 22 and PowerShell 7, run `./scripts/store-package.ps1`. The unsigned MSIX in `dist/store` is for Partner Center. Microsoft signs the published package. The app runs as the interactive user, uses a Windows startup task and leaves software updates to the Store. This build omits the bundled USB capture installer. Regular EXE and portable builds are unchanged.

The build derives all resource languages from the UI translation table, compares them with the installer and checks the unpacked manifest. Store listing translations are separate. The MSIX uses the same major, minor and patch numbers as the stable GitHub release, with revision 0 reserved for Microsoft. The first release is 1.0.0.0. Never reuse a submitted package version for different content.

## Publishing

1. Complete the first publication in Partner Center. Wait for the listing to be published.
2. Associate a dedicated Microsoft Entra app with the Partner Center account. Limit access to this product. Set `STORE_TENANT_ID`, `STORE_CLIENT_ID` and `STORE_CLIENT_SECRET` in the main-only GitHub environment `microsoft-store`. Rotate the secret before expiration.
3. Run **Microsoft Store MSIX** on main with **submit** off to test the build. For a manual update, enable **submit**. After a successful stable release sync, the workflow builds the release commit automatically. Only the separate submission job receives credentials. It reads the submission script from main and treats the MSIX as data.
4. The submission script clones the current listing via Microsoft's API, replaces the single x64 package and requests certification. It skips published versions and refuses to overwrite pending work. If submission fails after draft creation, inspect the draft in Partner Center before retrying. Check certification results in Partner Center.

Run `./scripts/test-store-submit.ps1 -Package <path-to-msix>` to test the submission logic offline. It never contacts Microsoft.
