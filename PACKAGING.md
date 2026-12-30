# Building NeatCraft Installers (macOS, Windows & Linux)

## macOS (Built & Ready Now)
Already built on this Mac inside `dist/macos/`:
- `NeatCraft.app` — standalone macOS application bundle (with the NeatCraft octopus icon)
- `NeatCraft-0.2.0-macOS-arm64.dmg` — drag-to-Applications disk image
- `NeatCraft-0.2.0-macOS-arm64.pkg` — double-click macOS installer

To rebuild anytime on macOS:
```bash
bash packaging/macos/build-macos.sh
```

## Windows (`.exe` Setup Installer & Portable `.zip`)
Run on a Windows PC (with Rust and optional NSIS installed via `winget install NSIS.NSIS`):
```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\build-windows.ps1
```
Produces:
- `dist/windows/NeatCraft-0.2.0-Windows-x64-Setup.exe` (full wizard installer + Start Menu & Desktop shortcuts + Uninstaller)
- `dist/windows/NeatCraft-0.2.0-Windows-x64-Portable.zip`

## Linux (`.deb`, `.AppImage`, & `.tar.gz`)
Run on a Linux machine (Ubuntu/Debian/Fedora). The result starts only on systems at least as new as that one:
```bash
bash packaging/linux/build-linux.sh
```
Produces:
- `dist/linux/neatcraft_0.2.0_amd64.deb` (Debian/Ubuntu installer)
- `dist/linux/NeatCraft-0.2.0-Linux-x86_64.AppImage` (if `appimagetool` is installed)
- `dist/linux/NeatCraft-0.2.0-Linux-x86_64.tar.gz` (portable archive with desktop entry & icon)

## Automated All-3-Platforms Cloud Build
`.github/workflows/release.yml` builds the macOS, Windows, and Linux installers on native runners. Start it from the repo's **Actions** tab (Build NeatCraft Installers > Run workflow), or push a version tag such as `v0.2.0`. When all three builds succeed, it publishes them as a GitHub Release (tagged with the version in `Cargo.toml`, such as `v0.2.0`), with SHA256 checksums. Running it again for the same version replaces the files. Bump `version` in `Cargo.toml` before releasing a new version.

## In-app updates
The scripts read the version from `Cargo.toml`, so that is the only place to change it. Installed copies look at the latest GitHub Release, compare its tag with their own version, and download the file whose name matches their platform. Keep the file names above unchanged, or change `asset_name` in `src/updater.rs` with them: a copy that can't find its file sends the user to the download page instead. Drafts and pre-releases are not offered.
