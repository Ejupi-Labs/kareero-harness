# Hosted Windows ARM64 qualification

The manual operations are in [Hosted desktop verification](../../.github/workflows/hosted-desktop.yml). The regular pull-request jobs test the current source. The historical baseline job says nothing about the change under review, and runs only by hand and for a pull request which [changes the files it is made of](../../specs/run-checks-which-see-the-change/spec.md). Manual jobs require the official repository and a GitHub-hosted runner. Use reviewed public commits, synthetic inputs and unexpired artifacts.

## Package and archive replays

Choose `standard` with no revision for the two regular Windows jobs. To produce the standard ZIP, dispatch from `main` and supply `package_revision`. The chosen revision must be reachable from `package_branch`, which defaults to `main`. The job checks out that exact SHA, runs the normal integration checks and uploads one ZIP, its digest, the manifest and the package receipt. The final job summary gives the run and artifact IDs and both digests. Its Setup smoke uses a temporary installation root.

Archive operations require `package_revision`, `archive_run_id`, `archive_artifact_id`, `artifact_sha256` for the outer GitHub artifact and `archive_sha256` for the original ZIP. The job rechecks the successful package job, exact contents and both hashes before installing. The historical package carrier is accepted by its recorded SHA and ref. A new qualifying package is built by the official workflow on `main`.

| Operation | Evidence |
| --- | --- |
| `archive-installed-documents` | Default Setup, native Cancel, PDF and DOCX import, two normal closes and exact cold readback |
| `archive-installed-worker` | Document first run, then a single explicit worker Start after both desktop processes close |
| `archive-installed-worker-before-window` | Default Setup and a single explicit worker Start before the first desktop window |
| `archive-installed-worker-quiet-bootstrap` | Before-window Start, 30 seconds with no observer children from acknowledgment, at most three serial samples by 55 seconds |
| `archive-installed-worker-limited-readback` | Separate temporary task, same user/session and medium token required. Readback and cleanup, with no production Start |
| `archive-installed-worker-manual-console` | Exact installed CLI child, two running intervals and one interrupt, with no task registration |
| `archive-browser-pairing` | Load and identify the reviewed Companion and pair through the installed CLI |
| `archive-browser-host-channel` | Pairing and the supported pre-navigation host checks for the fixture's Companion |
| `archive-browser` | Full synthetic two-page reader vector, including ordinary TLS validation and bounded cleanup |

The browser operations use the reviewed `6add65d` and `dad07fe` product revisions and their matching fixture and Companion combinations. Every run checks out the source and extension by SHA and checks their trees. A new browser protocol combination requires its own reviewed fixture. The browser receipt keeps unobserved checkpoints separate from failures and complete checks. Details on runner trust and browser prerequisites are in the [fixture runbook](https://github.com/Ejupi-Labs/kareero-harness/blob/be7d77c8c6c2273e26f25d772381a92161f8acd4/tests/hosted-desktop/installed-chrome-reuse.md).

## Controlled GUI and MIME

Choose `gui-with-controlled-receiver` to build the reviewed test image and its companion stock package in an isolated checkout. The default `fixture_revision` and `fixture_tree` select the witnessed `0af4b80` fixture. Set `dom_controls=false` for the UI Automation driver. The controlled receiver evidence is separate from application installation, Windows sign-in, and use of a real provider account. [Fixture contract](../../specs/persistent-campaigns/contracts/windows-gui-mime-carrier.md)

The exact historical Harness fixture commits and reviewed superseded carrier revisions are preserved as ancestors. Preserve those commits with a normal merge when moving the consolidated branch to `main`. The runner selects the recorded SHAs after their old branch names are retired.
