# NeatCraft

NeatCraft is one desktop app for looking after your computer: cleanup, a live system monitor, a password vault, window and screenshot tools, and a weather studio that uses official government sources. Download it for [macOS, Windows or Linux](https://github.com/raymondmonaco/NeatCraft/releases/latest). There is no account to create, and nothing leaves your computer unless a feature needs to fetch data.

<p align="center">
  <a href="https://github.com/raymondmonaco/NeatCraft/releases/latest">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/readme/hero-dark.webp">
      <source media="(prefers-color-scheme: light)" srcset=".github/readme/hero-light.webp">
      <img src=".github/readme/hero-light.webp" alt="NeatCraft Smart Care home screen: storage, system load, protection and time-saved cards above live CPU, memory and network charts" width="100%">
    </picture>
  </a>
</p>

## What you get

- **Smart Care**: one pass that runs the junk, malware, performance, app update and duplicate-download scans together.
- **Cleanup and storage**: system junk, mail attachments and trash bins; a Space Lens bubble map of what fills your disk; duplicates, similar images, large and old files.
- **Protection**: a layered malware scanner (signatures, placement and signing rules, a small scoring model, and script emulation), privacy-trace cleanup and an app-permissions audit.
- **Applications**: a full uninstaller, leftover finder, app reset, installer cleanup, and a package manager view for Homebrew, winget, dpkg, rpm and pacman.
- **System Monitor**: CPU, GPU, memory, disks, network, sensors and battery, plus live graphs in the menu bar or system tray.
- **Password Vault**: logins with built-in two-factor codes, passkeys and SSH keys, cards, identities, notes and files, all encrypted on your computer.
- **Power tools**: window snapping and tiling, a capture studio with annotation, redaction and a color picker, quick tasks, Network Guard and printable hardware reports.
- **Weather Studio**: forecasts, radar, satellite, alerts and models from NOAA, the National Weather Service, MET Norway, Environment Canada and NASA, plus a live flight map.
- **Intel**: a live world map with 18 layers, from earthquakes, storms, fires and news to ships, aircraft, satellites, traffic cameras, wind and rain. Replay the last 24 hours, read a briefing of what matters, see what is near anything you pick, and get a notice when something happens in a place you watch.

## New in 0.2.0

### Live Flights

Weather has a live flight map. Search by flight, tail number or airport, filter by altitude, and pick a plane to see its route, height, speed and aircraft.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/readme/flights-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset=".github/readme/flights-light.webp">
    <img src=".github/readme/flights-light.webp" alt="Live Flights map over western Europe with 473 aircraft in view and a British Airways flight from London to Munich selected" width="100%">
  </picture>
</p>

### Intel

A live world map with 18 layers. The briefing lists what matters now, and the time bar replays the last 24 hours.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/readme/intel-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset=".github/readme/intel-light.webp">
    <img src=".github/readme/intel-light.webp" alt="Intel world map with earthquakes, fires, news, weather alerts, satellites, undersea cables and the night side, beside a ranked briefing" width="100%">
  </picture>
</p>

Wind, rain and aurora:

<p align="center">
  <img src=".github/readme/intel-weather.webp" alt="Intel map showing moving wind lines, rain seen from space and the aurora" width="100%">
</p>

Road cameras and aircraft over London:

<p align="center">
  <img src=".github/readme/intel-cameras.webp" alt="Intel map of London with road cameras and aircraft, beside a wall of current camera pictures" width="100%">
</p>

### Updates that ask first

NeatCraft tells you when a new version is out and installs it only if you say yes. Version 0.1.0 can't do this, so install 0.2.0 yourself once.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/readme/update-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset=".github/readme/update-light.webp">
    <img src=".github/readme/update-light.webp" alt="A window saying a new NeatCraft version is available, with Skip This Version, Not Now and Download and Update" width="70%">
  </picture>
</p>

### Also new

- **At home on each system.** macOS, Windows and Linux each get their own wording, shortcuts and folders.
- **Easier to read and use.** Clearer text, keyboard control on every page, names for screen readers, a text size setting and Reduce Motion.
- **Safer.** A stronger password vault, stricter checks before anything is removed, and checked downloads.

## Tools

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/readme/tools-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset=".github/readme/tools-light.webp">
    <img src=".github/readme/tools-light.webp" alt="System Monitor overview beside the Password Vault setup screen" width="100%">
  </picture>
</p>

| Area | Open with | What it does |
| --- | --- | --- |
| Smart Care | `--page smartcare` | One-click checkup, with storage, protection and time-saved totals |
| System Monitor | `--page monitor` | Tabs for CPU, GPU, memory, disks, network, sensors, battery, weather, stargazing, rules and the menu bar |
| Password Vault | `--page vault` | Encrypted vault with a Master Password and Secret Key, or Passwordless login with a device key |
| Weather Studio | `--page weather` | Dashboard, radar and satellite, live flights, alerts, models and soundings, aviation and space weather |
| Intel | `--page intel` | Live world map. `--page intel:quakes,ships@60.1,24.9,7` opens it with those layers at that latitude, longitude and zoom |
| My Tools | `--page tools` | Every tool in one list. Star the ones you use most |
| Cleanup, Protection, Performance, Applications, My Clutter | `--page cleanup` and so on | The scanners and their results |

Every page also opens from the sidebar. NeatCraft can run commands without opening a window, such as `--cmd snap:left`, `--cmd capture:area` and `--cmd report`. It can also read a secret from the vault with `--secret nc://Vault/Item/field`.

<p align="center">
  <img src=".github/readme/weather.webp" alt="Weather Studio radar with the official layers drawer, zoom controls and scale bar" width="100%">
</p>

## How it works

- **App.** One native Rust binary built on [`eframe`/`egui`](https://github.com/emilk/egui). The main loop, navigation and background jobs are in [`src/app.rs`](src/app.rs). Every page is drawn by a `ui_*.rs` file, and [`src/theme.rs`](src/theme.rs) holds the light and dark themes and the charts.
- **Vault.** [`src/vault.rs`](src/vault.rs) encrypts with AES-256-GCM, using a key derived by PBKDF2-HMAC-SHA256 at 600,000 rounds from your Master Password and a 128-bit Secret Key (both through [`ring`](https://github.com/briansmith/ring)). Unlocking with your device uses the macOS Keychain and Touch ID, Windows DPAPI, or Linux Secret Service (`secret-tool`). Breach checks send only the first five characters of a password's SHA-1 hash to the [Have I Been Pwned](https://haveibeenpwned.com/API/v3#PwnedPasswords) range API.
- **Malware scanner.** [`src/malware.rs`](src/malware.rs) combines SHA-256 signatures, rules about where a program lives and how it starts, a hand-tuned logistic score and "on paper" emulation of scripts. The thresholds and weights are documented in [MECHANICS.md](MECHANICS.md) and [`mechanics.json`](mechanics.json).
- **Weather.** [`src/weather.rs`](src/weather.rs) uses `api.weather.gov` for US forecasts and `api.met.no` everywhere else. [`src/weather_pro.rs`](src/weather_pro.rs) adds radar and satellite map layers from NOAA, Environment Canada and NASA GIBS, plus SPC outlooks, NHC hurricanes, aviation METAR and TAF reports, and space weather.
- **Live flights.** [`src/flights.rs`](src/flights.rs) reads aircraft positions from [adsb.lol](https://adsb.lol), a volunteer receiver network that shares its data under the [ODbL](https://opendatacommons.org/licenses/odbl/). It only does so while the page is open, and it sends the area on your map and any flight you search for. Usual routes and the names in [`assets/flights`](assets/flights) come from the public-domain [Virtual Radar Server standing data](https://github.com/vradarserver/standing-data). [`src/ui_flights.rs`](src/ui_flights.rs) draws the page. `--page weather:flights:SWA123` opens a flight directly.
- **Map.** [`src/map_view.rs`](src/map_view.rs) is a map that any page can use. Its Night and Day styles are drawn on your computer from public-domain [Natural Earth](https://www.naturalearthdata.com) and [OurAirports](https://ourairports.com/data/) data in [`assets/map`](assets/map), so they work offline.
- **Intel.** Every source is free and needs no key, and each layer names its own. [`src/intel.rs`](src/intel.rs) reads earthquakes from the USGS and satellite orbits from [CelesTrak](https://celestrak.org), then works out satellite positions and the night side on your computer. [`src/intel_feeds.rs`](src/intel_feeds.rs) reads military aircraft from [adsb.lol](https://adsb.lol) (ODbL), ships around Finland and road cameras from [Fintraffic / digitraffic.fi](https://www.digitraffic.fi/en/) (CC BY 4.0), more cameras from TfL (Powered by TfL Open Data) and Caltrans, disasters from GDACS and NASA EONET, fires from NASA FIRMS, alerts from the US National Weather Service, space weather from NOAA and news events from the [GDELT Project](https://www.gdeltproject.org). Rain comes from NASA GIBS and, over the US, NOAA radar. [`src/intel_wind.rs`](src/intel_wind.rs) reads wind straight from NOAA's GFS model. Undersea cables come with the app, from [OpenStreetMap](https://www.openstreetmap.org/copyright), and so do power plants, spaceports and naval bases, from Wikidata.
- **Monitor and tray.** [`src/monitor.rs`](src/monitor.rs) reads system stats through [`sysinfo`](https://github.com/GuillaumeGomez/sysinfo), with the platform readers in [`src/sensors.rs`](src/sensors.rs). [`src/tray.rs`](src/tray.rs) draws the menu bar graphs.
- **Network Guard.** [`src/net_audit.rs`](src/net_audit.rs) lists each process's open connections using the system's own tools. Your allow and block rules raise alerts, but they don't block traffic.
- **Sync.** [`src/sync.rs`](src/sync.rs) finds a shared folder (iCloud Drive, OneDrive, Dropbox, Google Drive, Nextcloud, Syncthing or one you pick). It merges saved places, tasks, rules, battery history and settings both ways. The vault syncs as its encrypted file.
- **Updates.** [`src/updater.rs`](src/updater.rs) asks GitHub for the newest release at launch and once a day, then asks you before it downloads anything. It picks the installer that matches your copy (macOS app, Windows setup or portable, `.deb`, AppImage or tarball), checks its SHA-256, and installs it when you agree to restart. You can turn the automatic check off in Settings.
- **Releases.** [`.github/workflows/release.yml`](.github/workflows/release.yml) builds the macOS, Windows and Linux installers with the scripts in [`packaging/`](packaging). When all three succeed, it publishes them as a GitHub Release with SHA-256 checksums. See [PACKAGING.md](PACKAGING.md).

Built with Rust (2021 edition), egui 0.31, ring, ureq and rustls.

## Build from source

```bash
cargo run                 # run a debug build
cargo build --release     # optimized binary in target/release/
cargo test                # run the unit tests
bash packaging/build-all.sh   # build installers into dist/
```

You need the stable Rust toolchain. On Linux, also install the GTK and xcb development packages listed in the workflow.

## Status and roadmap

NeatCraft was designed on macOS first. Windows and Linux builds run, but some features rely on macOS: Touch ID unlock, Browser Care, app reset and permissions. Each system gets its own names, shortcuts, folders and scans: all of those words live in [`src/platform.rs`](src/platform.rs), and a test keeps them out of the interface files. Text recognition in captures uses Apple Vision on macOS and Tesseract on Windows and Linux.

Not built yet:

- **Signed installers.** The apps aren't signed or notarized, so macOS and Windows show a warning on first launch. The [release notes](packaging/RELEASE_NOTES.md) explain how to open the app.
- **Intel Mac builds.** The macOS release runs only on Apple silicon.
- **Email breach monitoring.** The Dark Web monitor stores up to five addresses and counts your saved logins that use them. It doesn't yet query a breach database.
- **Blocking in Network Guard.** Rules only raise alerts for now.

## Contributing

Issues and pull requests are welcome. Before opening a pull request, run `cargo test` and `cargo build --release`. To check a UI change, save a screenshot without opening a window, for example `neatcraft --page vault --theme dark --screenshot check.png`.

To add a tool, register it in [`src/tools.rs`](src/tools.rs), draw its page in one of the `ui_*.rs` files, and give it a key so `--page` can open it.

## License

[MIT](LICENSE), except the undersea cable data in [`assets/intel`](assets/intel), which is © OpenStreetMap contributors under the [ODbL](https://opendatacommons.org/licenses/odbl/1-0/), and the passphrase word list in [`assets/eff_large_wordlist.txt`](assets/eff_large_wordlist.txt), which is by the [Electronic Frontier Foundation](https://www.eff.org/dice) under [CC BY 3.0 US](https://creativecommons.org/licenses/by/3.0/us/). Built by [@raymondmonaco](https://github.com/raymondmonaco).
