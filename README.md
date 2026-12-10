# Soplos systemd-boot Editor 3.0

![Version](https://img.shields.io/badge/version-3.0.0-blue)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-green)
![Platform](https://img.shields.io/badge/platform-Linux-lightgrey)
![Tauri](https://img.shields.io/badge/Tauri-2-orange)
![Rust](https://img.shields.io/badge/Rust-1.80+-orange)
![Svelte](https://img.shields.io/badge/Svelte-4-red)

Graphical editor for systemd-boot on Soplos Linux (Xfce, Plasma and GNOME editions).

## Screenshots

| | |
|---|---|
| ![General](src-tauri/resources/screenshots/screenshot01.png) **General**: default entry, timeout, text size and menu | ![Kernel parameters](src-tauri/resources/screenshots/screenshot02.png) **Kernel parameters**: the whole command line |
| ![Boot entries](src-tauri/resources/screenshots/screenshot03.png) **Boot entries**: the installed kernels and your own entries | |

## Features

- **Default entry**: a fixed entry, the newest kernel or the one chosen last time.
- **Menu settings**: timeout, text size, other operating systems, firmware setup entry and editing at boot.
- **Kernel parameters**: written to `/etc/kernel/cmdline` and to the entries of the installed kernels.
- **Boot entries**: every entry file; your own can be added and removed.
- **Secure Boot**: only text files are changed. Kernels and boot loader are never copied or modified, so their signatures stay. A new entry naming an unsigned binary is refused.
- **Copy before changes**: before the first change of a session the program offers to save a copy of the settings wherever you choose.
- **Notes**: a short explanation of each page and setting (Notes button or Ctrl+I).
- **Apply all**: changes wait in a bar at the bottom and are made together with a single password.

systemd-boot has no themes, so there is no appearance page.

## Requirements

`systemd-boot` and `pkexec`. `sbsigntool` is recommended, to check the signature of new entries.

## Installation

```bash
sudo apt install soplos-systemd-boot-editor
```

## Where it writes

| Path | Content |
|---|---|
| `<ESP>/loader/loader.conf` | Timeout, default entry and menu settings |
| `<ESP>/loader/entries/` | The `options` line of the kernel entries, and your own `soplos-custom-*.conf` |
| `/etc/kernel/cmdline` | Kernel parameters |

Changing the default entry also clears the one kept by the firmware (`bootctl set-default ""`), which would otherwise win.

## Architecture

A Tauri 2 application: a Rust backend and a Svelte 4 + Tailwind CSS frontend.

Every change runs through a single Polkit-gated helper (`src-tauri/src/commands/privileged.rs`). The window sends a list of named operations; the helper accepts only that closed list and checks every value again as root, never through a shell. Files are written to a temporary file and renamed over the old one. The window itself never runs as root.

The boot partition is usually readable only by root: the program then asks for the password once to show the entries. On a system that does not boot with systemd-boot it says so and touches nothing.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| F1 | Open About dialog |
| Ctrl+I | Show or hide the notes |
| Ctrl+Q | Quit application |
| Ctrl+Tab | Next section |
| Ctrl+Shift+Tab | Previous section |

## Languages

English, Español, Deutsch, Français, Italiano, Português, Română and Русский. It starts in the system language and falls back to English.

## Building

```bash
npm install
npm run tauri dev      # development
./package.sh           # builds the .deb and moves it to ~/Descargas/SoplosApps
```

## License

Copyright © 2026 Sergi Perich <info@soploslinux.com>. Published under the GPL-3.0-or-later license. See `LICENSE`.
