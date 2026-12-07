# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## What gets signed

The Windows release files `quiver.exe` and `QuiverSetup.exe`. They are built by GitHub Actions
([release.yml](.github/workflows/release.yml)) from the public source code in this repository.
Nothing else is signed with this certificate.

## Team roles

Quiver is a one-person project.

| Role | Who |
|---|---|
| Author (committer) | [Kevin Gandler](https://github.com/KevinGandler) |
| Reviewer | [Kevin Gandler](https://github.com/KevinGandler) – reviews every pull request from other contributors before merging |
| Approver | [Kevin Gandler](https://github.com/KevinGandler) – approves every signing request by hand |

Multi-factor authentication is enabled for GitHub and SignPath.

## Privacy

Quiver does not collect or send any personal data and has no telemetry.
The only network request it makes is the update check: it asks the public GitHub API
(`api.github.com`) for the latest release of this repository, and downloads the new version
from GitHub only when you click "Update". This can be turned off in the settings.

## Uninstall

The installer adds a normal entry to "Apps & Features". Uninstalling removes the program;
your settings in `%APPDATA%\Quiver` are kept unless you choose to delete them.
