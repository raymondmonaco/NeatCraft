**Using 0.1.0?** It can't update itself, so download this version once by hand. From 0.2.0 on, NeatCraft tells you about new versions and offers to install them.

**Used the password vault in 0.1.0?** Change any password you sent as a share link, and replace any passphrase its generator made. Both were easier to guess than they should have been.

## What's new

- **Live Flights**, in Weather: a live map of aircraft with search, filters, routes and flight details.
- **Intel**: a world map with 18 live layers, from earthquakes, storms and fires to ships, satellites and road cameras. Replay the last 24 hours, read a briefing and watch places you choose.
- **Updates**: NeatCraft asks before it downloads and installs a new version, on macOS, Windows and Linux.
- **Made for your system**: macOS, Windows and Linux each get their own wording, shortcuts and folders.
- **Easier to read and use**: clearer text, keyboard control on every page, names for screen readers, a text size setting and Reduce Motion.
- **Security and safety fixes** in the vault, sync, scripts, updates and cleanup. Cleanup no longer preselects files that belong to installed apps, and removing one scheduled task no longer clears the rest.

![Live Flights](https://raw.githubusercontent.com/raymondmonaco/neatcraft/v0.2.0/.github/readme/flights-dark.webp)

![Intel](https://raw.githubusercontent.com/raymondmonaco/neatcraft/v0.2.0/.github/readme/intel-dark.webp)

![Intel weather layers](https://raw.githubusercontent.com/raymondmonaco/neatcraft/v0.2.0/.github/readme/intel-weather.webp)

![Intel road cameras](https://raw.githubusercontent.com/raymondmonaco/neatcraft/v0.2.0/.github/readme/intel-cameras.webp)

![Update notice](https://raw.githubusercontent.com/raymondmonaco/neatcraft/v0.2.0/.github/readme/update-dark.webp)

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
- **Linux:** install the `.deb` with `sudo apt install ./neatcraft_*_amd64.deb`, or unpack the `.tar.gz` and run `./neatcraft`.

**Known limits:** ships in Intel cover only the waters around Finland. Items deleted on one device can come back from another when both sync.

Intel Macs aren't covered by these builds yet. You can build from source with `bash packaging/macos/build-macos.sh`.
