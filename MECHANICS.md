# Mechanics sheet

Values read from the original program (decompiled with the built-in lifter; Ghidra's
decompiler was unavailable) plus labels from its own English string tables. Rules the person
gave while the build was running are marked **person's rule**. Anything else that wasn't found
in the code is marked **estimated**.

## Smart Care (one pass, five scans)
| Rule | Value | Source |
|---|---|---|
| Scans in one pass | Cleanup (junk), Protection (threats), Performance (tasks + login items), Applications (vital updates), My Clutter (duplicate downloads + large files) | SmartCareModule strings `junkCleanup_*`, `protection_*`, `performance_*`, `applications_*`, `myClutter_*` |
| Flow | Scan → results ("Your tasks are ready to run") → Run → "Well done!" → Start Over | SmartCareModule `scan_results_title`, `run_results_title`, `start_over_button` |
| A module can be switched off in Settings; all off → alert | yes | `all_tasks_disabled_alert_*` |
| Malware depth inside Smart Care | Quick | **estimated** (one click should stay fast) |
| Reminder intervals | every 3 days / weekly / every 2 weeks / monthly | main binary strings `Settings_Notifications_SmartCareReminder_Option_*` (refs 0x1003f4bfc) |
| Default reminder | every 2 weeks | ScreenCleaningMode `settings_reminders_default_frequency` (**estimated** to be shared) |

## My Activity (dashboard)
Four cards: Local Storage Cleaned (System Junk / Applications / Personal Files), Total Time
Saved, Scanned for Malware (items scanned + threats found), Cloud Cleaned. Each card shows a
"this month" delta. (StatisticsDashboard strings.)

**Time saved per cleanup event** — StatisticsDashboard `sub_128c4` (0x128c4) with the
constants table in `sub_12cf4` (0x12cf4):

`seconds = ceil(base + per_item × items) × 60` for item tasks,
`seconds = ceil(base + per_item) × 60` for fixed tasks (trash, privacy, maintenance scripts).

| Category | base (min) | per item (min) | kind |
|---|---|---|---|
| System junk (caches & logs) | 9 | 1 | per item |
| Language files / Xcode junk | 4 | 1 | per item |
| Universal binaries | 15 | 3 | per item |
| Mail attachments | 1 | 3 | per item |
| Trash bins | 0 | 0.5 | fixed |
| AI junk / AI local models | 9 | 1 | per item |
| Malware removal | 29 | 1 | per item |
| Privacy items | 29 | 1 | fixed |
| Browsers cleaning | 1 | 2 | per item |
| App permissions | 1 | 1 | per item |
| Login items / background items | 1 | 1 | per item |
| Flush DNS, reindex Spotlight, repair permissions, speed up Mail, periodic scripts, thin snapshots, purgeable space | 9 | 1 | fixed |
| Free up RAM | 1 | 1 | fixed |
| Uninstall apps | 8 | 2 | per item |
| Update apps | 0 | 2 | per item |
| Leftovers | 5 | 5 | per item |
| Installers / Downloads | 0 | 0.5 | per item |
| Large & old files | 0 | 3 | per item |
| Duplicates | 0 | 2 | per item |
| Similar images | 0 | 3 | per item |
| Space Lens used | 0 | 5 | per item |
| Cloud cleanup (any service) | 0 | 3 | per item |

Total shown in hours = sum(seconds) / 3600 (0x803c). Hint under the card (0x7b0c):
hours < 1 → "going steady", 1 ≤ hours < 7 → "good progress", ≥ 7 → "solid win";
no time this month → "dipped" hint. The ring shows progress toward 7 h (same threshold).

## My Tools
Search box, "Favorites" section and "Other Tools"; each tool card has Open and a star to
save it (ToolboxModule strings `tools_section_header_*`, `favorite_save(d)`).

## Status levels and alerts (person's rules)
Nothing is colored good/bad by a hidden threshold except macOS's own memory pressure. Every
other warning is a rule the person can edit, snooze or delete (System Monitor → Rules).

| Rule | Value | Source |
|---|---|---|
| Low disk | rule: startup disk free below 10 % (they can switch to GB, e.g. below 50 GB) | **person's rule** (custom rules, e.g. <50 GB or <10 %) |
| Heavy RAM | macOS memory pressure shown green / yellow / red (kern.memorystatus_vm_pressure_level 1 / 2 / 4) plus a rule: memory used above 80 % for 30 s | **person's rule** |
| Temperatures | raw readings, no built-in warning colors; the person adds rules and fan curves | **person's rule** |
| Battery health | from IOKit (AppleSmartBattery): Service Recommended below 80 % of design capacity; cycles and mAh shown | **person's rule** (also matches the original's "retains up to 80 %" tooltip) |
| High CPU | rule: above 90 % for 120 s | **estimated** |
| Dropped connection | rule: offline for 10 s (TCP to 1.1.1.1:443, then 8.8.8.8:53) | **estimated** |
| Public IP change, daylight-saving change this week, daily weather report | event rules | person's request; timings **estimated** |
| Rule check | every 1 s; sustain and cooldown per rule | **estimated** |
| Snooze choices | 1 hour, until tomorrow, 1 day, 3 days, 1 week, forever | original menu strings `Issue_Alert_Ignore_Option_*` (1 hour added) |
| Uptime note | more than 1 week | `Monitor_Detailed_CPU_Uptime_Description_Warning` |

## Menu bar monitor
| Rule | Value | Source |
|---|---|---|
| Panels | CPU, Memory, Storage, Battery, Network, Connected devices (original); plus GPU, Sensors, Weather, Clock, Wi-Fi name | Menu app strings `Monitor_*`; extras are person's request |
| Modes | Combined (one item) or separate items; value only, label + value, stacked label over value, small graph; per-item color and order | person's request |
| Refresh | every 1 s (slow details every 10 s) | **estimated** |

**Free up RAM** — PerformanceService `+[CMRAMCleaner _cleanMemoryWithCancellationBlock:]`
(0xdca0–0xdf50): fills blocks of 256 MiB (`valloc 0x10000000`) with random bytes, at most 80
blocks, checking the RAM report after each block, then releases them so macOS drops
inactive/cached pages. This rebuild uses the same block size but stops at 85 % of what is
reclaimable or when pressure reaches yellow (**estimated** safety margin).

## Screen Cleaning Mode
| Rule | Value | Source |
|---|---|---|
| Countdown | 120 s | ScreenCleaningMode 0x1c3e0 (`mov w8,#0x78` stored as countdown duration) |
| Countdown format | `%02d:%02d` (minutes = s/60, seconds = s%60) | 0x122c8 |
| Exit | ⌘ + Esc (Esc alone is ignored) | strings "the way out is Cmd+Esc", "Escape reached the session without Command, ignoring it" |
| Hold before exit | 0.5 s | string "ending the session in half a second" |
| Reminder default | every 2 weeks | `settings_reminders_default_frequency` |

## Cleanup
| Rule | Value | Source |
|---|---|---|
| System Junk | user and system caches and logs, unused .lproj language folders, unused universal-binary slices (lipo, then re-sign), old document versions, broken login items, corrupt preference files (plutil -lint), Xcode DerivedData / Archives / old device support / simulator caches | **person's rule** (pattern list) |
| Quick junk (inside Smart Care) | caches, logs and Xcode only | **estimated** |
| Mail attachments | downloaded attachments in Mail's container | original strings; locations **estimated** |
| Trash | every Trash (home, connected drives, app trashes) | original strings |

## My Clutter
| Rule | Value | Source |
|---|---|---|
| Large & Old floor | 50 MB | **person's rule** |
| Size groups | Huge over 1 GB · Average 500 MB–1 GB · Small 50–500 MB | **person's rule** (the original's tooltip said 100 MB–1 GB) |
| Age groups | last week · over a week · over a month · over 6 months · at least a year | `laof_filter_by_access_date_*` |
| Pre-selection | never | **person's rule** |
| Downloads | disk images and installers (dmg, pkg, mpkg, iso); archives (zip, rar, 7z, tar, gz…), pre-selected only when the extracted folder sits next to them; unfinished downloads (crdownload, download, part); duplicate downloads | **person's rule** (pattern list) |
| Duplicates | same size, then same SHA-256 | **estimated** |
| Similar images | 9×8 difference hash, Hamming distance ≤ 6 | **estimated** |
| AI clutter | ~/.claude shell snapshots / telemetry / caches, ~/.codex cache, ~/.gemini caches, devtools MCP caches, opencode logs, old Claude CLI versions (newest kept), cursor-agent, Claude logs, Ollama / LM Studio / Hugging Face models | AIToolScanning + LocalModelScanning strings |
| Space Lens | folders read 4 levels deep at first (deeper on click), 28 bubbles per level, sized by √bytes | **estimated** |

## Performance
| Rule | Value | Source |
|---|---|---|
| Maintenance tasks | Free Up RAM, Free Up Purgeable Space, Flush DNS Cache, Speed Up Mail, Reindex Spotlight, Repair Disk Permissions, Run Periodic Scripts | PerformanceModule strings |
| Task suggested again after | 7 days | **estimated** |
| Time Machine snapshots | local snapshots from `tmutil listlocalsnapshots /` | original strings; command **estimated** |

## Protection — layered malware engine (person's rule)
A file is judged by up to four layers; a sure verdict from signatures or heuristics stops early, otherwise the highest score wins.

1. **Exact signatures** — SHA-256 of the file against a known-bad list, then byte patterns.
2. **Heuristic rules** — known adware family names in launch agents, apps and extensions; hidden executables; programs run from temporary folders; launch items pointing at missing or hidden programs.
3. **Machine-learning model** — logistic score `1/(1+e^-z)`, `z = -4.2 + 1.3·unsigned + 1.2·hidden + 1.4·in temp folder + 1.0·persists at login + 1.1·packed (entropy > 7.2) + 0.9·random-looking name + 0.3·tiny + Σ suspicious strings (capped at 2.6)`. Threat at ≥ 0.85, "worth a look" at ≥ 0.60.
4. **Behavioral emulation** — scripts are run in a tiny pretend shell (never executed): base64 layers are decoded and the trace is checked for download-and-run, piping into a shell, persistence writes, Gatekeeper bypass (`xattr -d com.apple.quarantine`), and hiding.

| Mode | Scope | Depth |
|---|---|---|
| Quick | launch agents and daemons, login items, running processes, browser extensions, cron | signatures + heuristics; first 256 KB read; files up to 20 MB hashed |
| Normal | Quick + Downloads, /Users/Shared, /private/tmp, Application Support, Applications | + model on every file; + emulation on files that persist, sit in temp folders or are hidden |
| Deep | Normal + whole home folder, ~/Library and /Library | all four layers on every file; first 1 MB read; files up to 200 MB hashed |

All weights and thresholds are **estimated** (no detection data was copied).

## Applications
| Rule | Value | Source |
|---|---|---|
| Uninstaller "not opened" group | not opened in 180 days (Spotlight last-used date) | **estimated** |
| Leftovers | files named for a vendor that has no installed app, older than 30 days | **estimated** |
| Updater sources | Sparkle appcasts, Homebrew casks, App Store lookup by bundle id | **estimated** |
| Sparkle update safety | download, check the code signature and the same Team ID, swap, old copy to Trash | **estimated** |

## Cloud, Email and Browser
| Rule | Value | Source |
|---|---|---|
| Cloud "large" | over 10 MB stored on this Mac | **estimated** |
| Cloud "old" | not opened for 90 days | **estimated** |
| Free up locally | `brctl evict` (iCloud) / `fileproviderctl evict` (others) | **estimated** |
| Gmail groups | Promotions, Social, Updates, Forums, older than a year, larger than 10 MB, unread for 3 months | **estimated** |
| Gmail sign-in | IMAP over TLS with an app password kept in the Keychain | **estimated** |
| Browser Care | duplicate tabs (pre-selected), 5+ tabs from one site, other open tabs | **estimated** |

## System monitor extras (person's request; original design)
| Rule | Value | Source |
|---|---|---|
| History length | 120 samples (2 minutes) | **estimated** |
| CPU | per-core usage and history, efficiency and performance cores in separate colors (first `hw.perflevel1.logicalcpu` cores are efficiency), load averages, uptime, frequency, top apps | person's request |
| GPU | load from IOAccelerator, memory in use, temperature; frequency needs admin and is not read | person's request; **smaller version decided** |
| Network | bandwidth history, top apps (nettop), private and public IP, router, Wi-Fi name, VPN on when a utun interface has an address, country of the public IP, latency | person's request |
| Sensors | temperatures, voltages and currents from the HID sensor service, fans and system power from the SMC | person's request |
| Fan profiles | temperature → fan % curves, shown against the current temperature; never applied to the fans | **smaller version decided** |
| Weather | Open-Meteo (no account): current, 48 hours, 7 days; refreshed every 30 min | **estimated** |
| Stargazing seeing (1–5) | 5 minus one each for jet-stream wind > 60, > 100, > 150 km/h and surface wind > 20 km/h | **estimated** |
| Stargazing transparency (1–5) | from humidity, visibility and high cloud | **estimated** |
| Moon | synodic month 29.530588853 days from a known new moon | astronomical constant |
| Sunrise/sunset | NOAA approximation, sun 0.833° below the horizon | astronomical formula |
| Calendar | built-in events, 7- or 14-day rolling view | **smaller version decided** |
| World clocks | any city via place search; custom names; sunrise/sunset and moon phase | person's request |
