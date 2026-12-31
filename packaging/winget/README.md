# winget

Lets people install Deskbud with `winget install Deskbud` (or `winget install nijil71.Deskbud`) and get
updates with `winget upgrade`. The package was accepted in
[microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) in December 2026. Every new release
needs a pull request there: the `winget` job in `.github/workflows/release.yml` opens it when the
`WINGET_TOKEN` secret is set; without the secret, submit it by hand. A new version can be installed
once Microsoft has merged its pull request.

## Submitting a version by hand

1. Copy the newest folder here, rename it to the new version, and update `PackageVersion`,
   `ReleaseDate`, `InstallerUrl`, `InstallerSha256` (from the release's `SHA256SUMS.txt`, **not** a
   local build) and `ReleaseNotesUrl`.
2. Check it: `winget validate --manifest packaging/winget/nijil71.Deskbud/<version>`
3. Submit it with Microsoft's tool, which opens the pull request for you:
   ```
   winget install Microsoft.WingetCreate
   wingetcreate submit packaging/winget/nijil71.Deskbud/<version>
   ```
   It asks you to sign in to GitHub. Microsoft's bots test the installer before it is merged.

## Automatic updates

1. Fork [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) to the same GitHub account.
2. Create a classic token with the `public_repo` scope and add it to this repository as the
   Actions secret `WINGET_TOKEN` (Settings → Secrets and variables → Actions).

From then on, pushing a `v*.*.*` tag publishes the GitHub release and then opens the winget update.
Without the secret, the job just prints a note and skips.

## Notes

- The installer is the NSIS `*_x64-setup.exe` (per-user, no admin rights, silent with `/S`).
- winget installs the GitHub-built installer, so it carries the same "not code-signed yet" caveat as
  a manual download.
