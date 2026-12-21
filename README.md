# NeatCraft

**Cross-platform system care, live telemetry, zero-knowledge password vault, power utilities, and official meteorological studio — built in native Rust (`eframe` / `egui`) for macOS, Windows, and Linux.**

![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue)
![Language](https://img.shields.io/badge/rust-2021%20edition-orange)
![Encryption](https://img.shields.io/badge/vault-AES--256--GCM%20%2B%20PBKDF2--600k-brightgreen)
![Weather](https://img.shields.io/badge/weather-NOAA%20%7C%20MET%20Norway%20%7C%20ECCC%20%7C%20NASA-teal)

---


## Download

Get the ready-to-run app for **macOS, Windows or Linux** from the [latest release](https://github.com/raymondmonaco/NeatCraft/releases/latest). No build tools needed. The release notes explain the one-time security prompt on first launch.

## Preview

| Smart Care Dashboard (ArtCraft Light) | Official Weather Studio (NOAA / NWS) |
| --- | --- |
| ![Smart Care Dashboard](shots/now.png) | ![Weather Studio Dashboard](shots/weather_home.png) |

| Interactive Radar & Multi-Layer Controls | Floating Map Type & Official Layers Drawer |
| --- | --- |
| ![Radar Controls](shots/weather_radar_gmaps.png) | ![Layers Drawer](shots/weather_layers_open.png) |

| Zero-Knowledge Password Vault | Cross-Device Sync & Settings |
| --- | --- |
| ![Password Vault](shots/vault.png) | ![Cross-Device Sync Settings](shots/settings.png) |

---

## What's Inside

### 1. System Care, Cleanup & Storage
- **Smart Care** — One-click automated routine combining system junk cleanup, threat scanning, performance tune-ups, app updates, and duplicate download detection.
- **My Activity & My Tools** — Storage savings tracker, time-saved telemetry, health insights, and a customizable pinned-utility hub.
- **Cleanup** — System Junk, Mail Attachments, Trash Bins (internal, external, and app-specific trash).
- **My Clutter** — Interactive **Space Lens** bubble map, **Duplicate Finder**, **Similar Images**, **Large & Old Files**, **Downloads** audit, and **AI Clutter** cleanup.
- **Screen Cleaning Mode** — Temporary 2-minute dark smudge-finder overlay that prevents accidental inputs while wiping down your display.

### 2. Performance, Protection & Applications
- **Performance** — Login Items, Background Items (LaunchAgents/Daemons & services), Maintenance Tasks (DNS flush, Spotlight reindex, Mail speedup, permissions), and local Time Machine Snapshots.
- **Protection & Privacy** — Malware scanner (Quick / Normal / Deep), Privacy traces cleanup, and sensitive hardware/data Application Permissions audit.
- **Applications** — Full Uninstaller, App Leftovers hunter, App Updater, App Reset, Installer Removal (`.dmg` / `.pkg`), and **Dev & Packages** manager (Homebrew / winget / dpkg / rpm / pacman).
- **Network Guard** — Live process-to-endpoint network connection monitor, allow/block rules with regex and expiry, code-signature/hash inspection, and silent/block-all modes.

### 3. Official Weather Studio
Powered directly by **official government and national meteorological agencies** (no commercial weather aggregators):
- **Primary Forecasts**: **NOAA / National Weather Service** (`api.weather.gov` — human-written briefings, hourly & 7-day forecasts, ASOS observations, and verbatim Area Forecast Discussions) for the US, and **MET Norway** (`api.met.no`) for official global coverage worldwide.
- **Interactive Radar & Satellite**:
  - Click-and-drag panning with grab cursors, scroll-wheel / pinch zooming anchored to your cursor, double-click zoom, arrow-key navigation, floating bottom-right Recenter & `+ / −` zoom stack, live scale bar (`km` / `mi`), and cursor coordinates.
  - Floating **Layers** drawer to switch basemaps (**Dark Radar**, **Default Light**, **Satellite**, **USGS Terrain**, **Storm Mode**) and **stack or remove** multiple official layers with an opacity slider:
    - **NOAA NEXRAD 50-Minute Animated Loop** (11-frame Level-III mosaic)
    - **NOAA NCEP openGeo Live Base Reflectivity & Storm Echo Tops** (`opengeo.ncep.noaa.gov`)
    - **NOAA GOES-East IR/Visible & GOES-West IR Satellite**
    - **NOAA MRMS 24-Hour Rainfall**
    - **Environment & Climate Change Canada 1km Radar** (`geo.weather.gc.ca`)
    - **NASA / NOAA Suomi NPP VIIRS True Color Satellite** (`gibs.earthdata.nasa.gov`)
  - Toggleable live **NOAA SPC Day 1 Convective Outlook polygons**, animated wind particles, custom dBZ highlighting, Single / Split / Quad Expert views, and **Draw-Your-Own Storm Track** with ETA calculation.
- **Severe Alerts, Aviation, Space Weather & Models**:
  - Live **NOAA/NWS Warnings**, **NOAA SPC Day 1 & Day 2 Outlooks**, **NOAA NHC Active Hurricanes**, and **NWS Area Forecast Discussions**.
  - **NOAA Aviation Weather Center** (`aviationweather.gov`) worldwide airport **METAR & TAF** with flight category badges (`VFR` / `MVFR` / `IFR` / `LIFR`).
  - **NOAA Space Weather Prediction Center** (`services.swpc.noaa.gov`) live `R` / `S` / `G` scales, 24-hour Planetary **Kp Index**, and aurora visibility indicator.
  - **5-Agency Forecast Models** (NOAA GFS, NOAA HRRR, ECMWF IFS, DWD ICON, ECCC GEM), 10-level vertical **Atmospheric Soundings** (CAPE, 0–6 km shear, lapse rate, LCL), EPA/CAMS Air Quality & Smoke, Winter Precip Type, Historical Archive, **Official Sources** live health tab, and up to **2,000 Saved Locations**.

### 4. Zero-Knowledge Password Vault
- **Cryptography**: Local AES-256-GCM authenticated encryption with 600,000-round PBKDF2-HMAC-SHA256 key derivation and an optional 128-bit **Secret Key**.
- **Platform Unlock**: macOS Keychain / Touch ID, Windows DPAPI, and Linux Secret Service (`secret-tool`), plus Passwordless Device-Key login.
- **Credentials & Developer Tools**: Multiple named vaults, **Travel Mode**, Logins with live RFC 6238 **TOTP 2FA**, Autofill, **Ed25519 Passkeys & SSH Keys**, Payment Cards, Identities, Encrypted Notes & File Attachments, and CLI secret retrieval (`--secret nc://Vault/Item/field`).
- **Security Intelligence**: Password health audit, HIBP k-anonymity breach checks, Dark Web email monitoring, Phishing URL Guard, expiring WebCrypto share links, CSV import/export, Emergency Kit, and Business Governance (policies, device health trust gate, audit log).

### 5. Desktop Power Tools & Live Telemetry
- **Menu Bar / System Tray Hub** — Live mini-graphs for CPU, Memory, Disk, Network, and Temperature with interactive floating dropdown popovers (including manual RAM freeing and Battery health).
- **Window Manager** — Drag/shortcut snapping (halves through ninths, center, maximize, cross-display move), auto-tiling, and window switcher across macOS, Windows, and Linux.
- **Capture Studio** — Area, window, full-screen, and delayed captures with annotations (arrows, text, shapes, spotlight, step badges), blur/pixelate redaction, OCR text recognition, color picker (WCAG/APCA contrast), backdrops, and floating pinned screenshots.
- **Quick Tasks** — Natural-language task entry, priorities, labels, recurring dates, projects, and list/board/calendar views.
- **Hardware & Battery Reports** — Battery cycle/capacity history, charge-threshold & low-battery alerts, SSD read/write totals, and printable HTML/Markdown reports.

### 6. Cross-Device Sync (macOS · Windows · Linux)
- Automatically detects shared cloud or LAN folders (**iCloud Drive**, **OneDrive**, **Dropbox**, **Google Drive**, **Nextcloud**, **Syncthing**, or any custom folder) under **Settings → Cross-Device Sync**.
- Two-way union-merges Saved Weather Locations, Tasks, Network Rules, Battery History, App Exceptions, Favorites, portable Theme/Preferences, and your AES-256-GCM encrypted Password Vault (`NeatCraft-Vault.ncvault`).

---

## Quick Start

### Prebuilt Installers
Ready-to-run builds are generated in `dist/` (and `neatcraft.dmg` at the project root):
- **macOS (Apple Silicon)**: `neatcraft.dmg`, `dist/macos/NeatCraft-0.1.0-macOS-arm64.dmg`, `dist/macos/NeatCraft-0.1.0-macOS-arm64.pkg`, `dist/macos/NeatCraft.app`
- **Windows (x64)**: `dist/windows/neatcraft.exe`, `dist/windows/NeatCraft-0.1.0-Windows-x64-Portable.zip`
- **Linux (x86_64)**: `dist/linux/neatcraft_0.1.0_amd64.deb`, `dist/linux/NeatCraft-0.1.0-Linux-x86_64.tar.gz`

### Build & Run From Source

**Prerequisites**: Rust stable toolchain (`rustup` / `cargo`).

```bash
# Run in debug mode
cargo run

# Build optimized release binary
cargo build --release

# Run the unit test suite
cargo test
```

### Build Cross-Platform Installers
See [PACKAGING.md](PACKAGING.md) for platform-specific signing and installer details, or run the unified packaging script:

```bash
bash packaging/build-all.sh
```

---

## CLI & Automation

NeatCraft supports command-line automation, URL scheme triggers, headless screenshots, and developer secret injection:

```bash
# Open a specific module or Weather Studio tab directly
neatcraft --page weather
neatcraft --page weather:radar
neatcraft --page weather:layers
neatcraft --page weather:sources
neatcraft --page vault
neatcraft --page settings

# Force ArtCraft Light or Dark theme
neatcraft --theme light
neatcraft --theme dark

# Run automation commands
neatcraft --cmd snap:left
neatcraft --cmd snap:max
neatcraft --cmd capture:area
neatcraft --cmd report

# Retrieve a developer secret from your local encrypted vault
neatcraft --secret nc://Development/API-Key/password

# Capture a headless screenshot and exit (useful for CI/UI checks)
neatcraft --page weather:radar --screenshot shots/check.png
```

---

## Repository Structure

```text
.
├── .github/workflows/         # GitHub Actions multi-OS installer build
├── Cargo.toml                 # Rust crate manifest & platform dependencies
├── PACKAGING.md               # macOS, Windows, and Linux installer build guide
├── MECHANICS.md               # Documented thresholds, heuristics & formulas
├── mechanics.json             # Machine-readable mechanics specification
├── assets/                    # App icons (.icns, .ico, .png)
├── packaging/                 # Platform installer scripts
│   ├── build-all.sh           # Unified macOS + Windows + Linux packager
│   ├── macos/                 # .app bundle, .dmg, and .pkg builder
│   ├── windows/               # NSIS installer script & PowerShell builder
│   └── linux/                 # .desktop entry & Debian/tarball scripts
├── shots/                     # Verified UI screenshots across modules
└── src/
    ├── main.rs                # CLI argument parsing, window setup & entry point
    ├── app.rs                 # Main application loop, navigation & background jobs
    ├── state.rs               # Persistent settings, profiles & saved locations
    ├── sync.rs                # Cross-OS cloud/LAN sync & union-merge engine
    ├── theme.rs               # ArtCraft Light & Dark design system + custom charts
    ├── tools.rs               # Tool registry & module metadata
    ├── weather.rs             # Official NOAA/NWS & MET Norway forecast engine
    ├── weather_pro.rs         # Official radar/WMS tiles, SPC, NHC, AWC, SWPC & models
    ├── ui_weather.rs          # Weather Studio UI & Interactive radar controls
    ├── vault.rs               # Zero-knowledge AES-256-GCM Password Vault core
    ├── ui_vault.rs            # Password Vault, Health & Governance UI
    ├── monitor.rs             # Cross-platform CPU, RAM, disk, battery & net telemetry
    ├── sensors.rs             # Hardware thermal & sensor readers
    ├── tray.rs                # Persistent menu bar / tray live graph renderers
    ├── ui_menu.rs             # Interactive floating telemetry dropdown popovers
    ├── ui_monitor.rs          # System Monitor dashboard UI
    ├── scan.rs / scan2.rs     # System Junk, Clutter, Duplicates & Maintenance scanners
    ├── spacelens.rs           # Interactive disk-usage bubble-map layout
    ├── malware.rs             # Threat detection & signature scanner
    ├── apps.rs                # Uninstaller, leftovers, app reset & updater
    ├── browser.rs             # Browser tab & cache management
    ├── windows_mgr.rs         # Cross-platform Window Manager (snap, tile, switch)
    ├── capture_studio.rs      # Screenshot capture, annotation, OCR & color tools
    ├── net_audit.rs           # Live network connection monitor & rule firewall
    ├── dev_pkg.rs             # Package manager & developer environment utilities
    ├── tasks.rs               # Natural-language Tasks engine
    ├── reports.rs             # Printable hardware, battery & storage reports
    ├── stats.rs               # Cleanup history & time-saved analytics
    ├── fsutil.rs              # Safe filesystem helpers & cross-platform launchers
    └── ui_home.rs / ui_tool.rs / ui_power.rs / ui_more.rs  # Module & Settings views
```

---

## Contributing & Verification

1. Run `cargo test` to verify all unit tests pass (crypto round-trips, cross-OS sync merge, Mercator/WMS projection & cursor zoom math, atmospheric sounding indices, official agency parsers, and scanner heuristics).
2. Run `cargo build --release` to ensure a clean release compilation.
3. Use `neatcraft --screenshot shots/check.png` (or with `--page <view>`) to visually verify UI changes before opening a pull request.

---

## License

NeatCraft is released under the [MIT License](LICENSE).
