# BatteryHub continuous integration

Open **Actions → Windows build and test → Run workflow** to build a test
installer and portable ZIP for a selected revision. Download the
`BatteryHub-Windows-x64` artifact from that run. This does not create a tag,
a release or a Store submission. Use the separate, manually initiated signed
update process for distribution.

## What runs automatically

The **checks** job first compares the checkout with the start of the whole
push or the first parent of a PR merge. The workflow name stays the same
even when the Windows job is skipped. Look for **CI plan** in the run summary.

The planner uses Git's complete list of changed paths, including both sides
of renames. A large batch of screenshots cannot hide a source change later
in the list. If the base is missing, CI falls back to full checks on a PR
or packaging on a push.

| Mode | Typical change | Work |
| --- | --- | --- |
| content | READMEs, contributor credits, repository templates, site prose and screenshots | Only select the plan and write the summary. No app build, automation tests or Windows runner. |
| light | Automation scripts, download statistics, driver inventories | Parse PowerShell and run Node automation tests on Linux. |
| web | UI code and tests, embedded help, sponsor assets | Also build the production frontend, check TypeScript and run browser tests on Linux. |
| tools | Device request scripts | Test the Windows classifiers and trial handling. A matching tools cache avoids installing Rust. |
| library | Device rules and metadata | Validate the library with the runtime parser, run relevant Rust tests and check trial handling. |
| check | Rust, dependencies, mixed or unknown changes | Build the UI, check formatting and Clippy, run Rust and device tests on Windows. |
| package | Installer, migration, packaging inputs on main, or manual run | Full Windows checks, optimized binary, ZIP, installer and installation tests. |
| reuse | Previously verified merge | Link to a passing Windows PR run for the same tree. |

Pages publishes the site separately when its inputs change, including either
homepage README. Editing only `.all-contributorsrc` or `CONTRIBUTORS.md` does
not redeploy the site. If a regenerated README is committed too, Pages runs.

Some files under `docs/` are application or test inputs. Help, FAQ and their
bundled illustrations need the web checks. Custom device examples and the
audited device CSV need Rust checks. Changes to the four driver TSV files
run the standalone inventory test on Linux, including in mixed changes,
unless the full Rust suite already covers it. The shared tray and card JSON
files under `frontend/src/` are also compiled into Rust.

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
