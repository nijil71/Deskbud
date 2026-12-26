# Scoop

Install Deskbud with Scoop from this repository (no bucket submission required):

```powershell
scoop install https://raw.githubusercontent.com/nijil71/Deskbud/main/packaging/scoop/deskbud.json
```

The manifest points at the GitHub Release NSIS installer and checks the hash against that release's `SHA256SUMS.txt`. `checkver` follows GitHub Releases, so `scoop update deskbud` picks up a new version once this file is bumped (or once a bucket that vendors it updates).

The installer is per-user, silent with `/S`, and needs no admin rights.
