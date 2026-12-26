# winget

Lets people install Deskbud with `winget install Deskbud` (or `winget install nijil71.Deskbud`) and get
updates with `winget upgrade`. The manifests here track the latest GitHub release (`nijil71/Deskbud`).
They are for the package's first submission to
[microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs); after that, the `winget` job in
`.github/workflows/release.yml` opens the update pull request for each new release when the
`WINGET_TOKEN` secret is set. Until that first submission is accepted, `winget install` will not
find Deskbud yet — use the GitHub installer or Scoop instead.

## First submission (once)

1. Make the manifest point at the latest published release. Copy the newest folder here, rename it to
   the new version, and update `PackageVersion`, `ReleaseDate`, `InstallerUrl`, `InstallerSha256`
   (from the release's `SHA256SUMS.txt`, **not** a local build) and `ReleaseNotesUrl`.
2. Check it: `winget validate --manifest packaging/winget/nijil71.Deskbud/<version>`
3. Submit it with Microsoft's tool, which forks winget-pkgs and opens the pull request for you:
   ```
   winget install Microsoft.WingetCreate
   wingetcreate submit --token <github token> packaging/winget/nijil71.Deskbud/<version>
   ```
   The token needs the `public_repo` scope. Microsoft's bots test the installer; a person reviews
   it, usually within a few days.

## Automatic updates (after the first version is accepted)

1. Fork [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) to the same GitHub account.
2. Create a classic token with the `public_repo` scope and add it to this repository as the
   Actions secret `WINGET_TOKEN` (Settings → Secrets and variables → Actions).

From then on, pushing a `v*.*.*` tag publishes the GitHub release and then opens the winget update.
Without the secret, the job just prints a note and skips.

## Notes

- The installer is the NSIS `*_x64-setup.exe` (per-user, no admin rights, silent with `/S`).
- winget installs the GitHub-built installer, so it carries the same "not code-signed yet" caveat as
  a manual download.
