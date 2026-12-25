# BatteryHub continuous integration

Open **Actions → Windows build and test → Run workflow** to build a test
installer and portable ZIP for a selected revision. Download the
`BatteryHub-Windows-x64` artifact from that run. This does not create a tag,
a release or a Store submission. Use the separate, manually initiated signed
update process for distribution.

## What runs automatically

The Linux job tests automation, parses PowerShell scripts without executing
them, and compares the checked-out tree with the start of a push or the
first parent of a PR merge. The run summary shows the selected mode.

| Mode | Typical change | Work |
| --- | --- | --- |
| light | README, notices, site content | Linux automation checks. The site has its own deployment workflow. |
| web | UI code, embedded help, sponsor assets | Linux also runs the production frontend build and TypeScript checks. |
| tools | Device request scripts | Test the Windows classifiers and trial handling. A matching tools cache avoids installing Rust. |
| library | Device rules and metadata | Validate the library with the runtime parser, run relevant Rust tests and check trial handling. |
| check | Rust, dependencies, mixed or unknown changes | Build the UI, check formatting and Clippy, run Rust and device tests on Windows. |
| package | Installer, migration, packaging inputs on main, or manual run | Full Windows checks, optimized binary, ZIP, installer and installation tests. |
| reuse | Previously verified merge | Link to a passing Windows PR run for the same tree. |

An installer PR runs checks before merge. On main, automatic packaging waits
two minutes on Linux so a newer packaging change can supersede it. Manual
builds are independent. Changes to the installer language table retain
Windows coverage. The release path still builds its own software packages.

For Windows check reuse, the push must be a two-parent merge onto the
previous main with the same tree as its PR head. The matching PR run must
be from this repository, started by its owner within 24 hours, and have a
successful Windows job and application test step for that tree. Changes to
CI, scripts or toolchain inputs require fresh checks. Missing evidence or
API errors also run the checks. No PR binaries are promoted to main.

Device-data-only PRs opened for review are validated using base-branch code.
Bot drafts keep their existing prevalidation. Updated and ready PRs run the
normal planner. Publishing device tools to the shared cache remains limited
to main pushes and trusted, manually dispatched intake runs.

Run `node --test scripts/ci-plan.test.mjs scripts/device-cache.test.mjs`
after changing the planner. When updating Rust, change the explicit toolchain
in `build.yml` and run the Windows checks. Keep installer inputs and Rust
embedded files covered when adding new assets.
