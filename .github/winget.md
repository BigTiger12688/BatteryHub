# WinGet release automation

[Run history](https://github.com/BigTiger12688/BatteryHub/actions/workflows/winget.yml) · [Initial review](https://github.com/microsoft/winget-pkgs/pull/513410) · [Package history](https://github.com/microsoft/winget-pkgs/tree/master/manifests/b/BigTiger/BatteryHub)

The workflow checks the signed stable software feed after update sync succeeds and every six hours. Until the initial review merges, automatic runs wait. If the initial review closes without merging, investigate the failure and update the gate before resuming. The first eligible run catches up to the latest stable release.

Each update inherits the most recent accepted manifests from Microsoft. The workflow checks the signed checksum against the GitHub x64 installer digest, preserves the installer switches and both locales, runs `winget validate` on Windows, and rechecks the plan before opening a pull request. Microsoft reviews and publishes the package separately.

## Operation

- Run `node --test scripts/winget.test.mjs scripts/update-index.test.mjs` for offline checks.
- Use **Run workflow** on **main** with **dry_run** checked for read-only validation. Before acceptance this uses the pinned initial submission as a template. An up-to-date catalog or existing PR ends the run early.
- Keep the fork's default branch free of local commits. Each update adds only the new version directory on a dedicated branch. A retry can reuse a matching branch after an interruption. A changed branch requires inspection.
- A previously submitted branch, including a closed PR, blocks automatic resubmission of that version. Review the existing PR for requested changes. If Microsoft changes the manifest layout, review the generator and its tests.
- Store `WINGET_TOKEN` only in the **winget** environment restricted to **main**. It authenticates the owner of the WinGet fork with the classic `public_repo` scope. Replace the environment secret if the token is revoked or becomes inactive. Keep this credential out of builds, pull request jobs and release artifacts.
