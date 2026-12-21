Ready-to-run builds of NeatCraft. No need to compile anything.

## Downloads

| Platform | File |
| --- | --- |
| **macOS** (Apple silicon, macOS 12+) | `NeatCraft-…-macOS-arm64.dmg` (or the `.pkg` installer) |
| **Windows** (64-bit) | `NeatCraft-…-Windows-x64-Setup.exe` (or the portable `.zip`) |
| **Linux** (x86_64) | `neatcraft_…_amd64.deb` for Debian/Ubuntu, or the portable `.tar.gz` |

`SHA256SUMS.txt` lists checksums so you can verify each download.

## First launch

- **macOS:** the app isn't notarized by Apple yet, so macOS may say it can't be opened. Right-click NeatCraft in Applications and choose **Open**, then **Open** again. If that doesn't work, go to System Settings → Privacy & Security and click **Open Anyway**.
- **Windows:** SmartScreen may warn about an unrecognized app. Click **More info**, then **Run anyway**.
- **Linux:** install the `.deb` with `sudo apt install ./neatcraft_*_amd64.deb`, or unpack the `.tar.gz` and run `./install.sh`.

Intel Macs aren't covered by these builds yet. You can build from source with `bash packaging/macos/build-macos.sh`.
