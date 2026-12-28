# MultiVPN

Keep several OpenVPN connections up at the same time on Windows. Each network's addresses go through its own tunnel, so you can work in all of them without switching profiles.

[Русская версия](README.ru.md)

| Dark theme | Light theme |
| --- | --- |
| ![Dark theme](docs/overview-dark.png) | ![Light theme](docs/overview-light.png) |

## Features

- Finds the profiles you already have in OpenVPN Connect and OpenVPN Community. You can also add `.ovpn` files, paste a profile as text or fill in the server details by hand, and remove any profile from the list.
- Any number of tunnels at once, with a warning when two of them lead to the same network.
- Reconnects on its own after an internet outage, a network change, sleep or an OpenVPN crash.
- A main screen you can arrange: move, collapse and hide panels. It fits small windows too.
- Live speed by network, latency comparison, weekly activity map, traffic and stability charts, and a history of drops with their reasons.
- A taskbar widget and a desktop widget with live speed and connection switches.
- Speed check: measures your internet line and points out what slows the VPN down: Wi-Fi band, TCP, an old cipher.
- Fast mode: when the server supports it, encryption runs in the OpenVPN kernel driver (DCO). Connecting takes about a second instead of several.
- Quick access: shortcuts to remote desktops, sites, shared folders and SSH in each network. A click connects the network and opens the item, and a dot shows whether the server responds.
- Network rules: connect or disconnect networks when the computer joins a given Wi-Fi or wired network.
- Global hotkeys for every network.
- Settings can be saved to a file and restored on another computer, with or without profiles. Passwords are never written to it.
- The taskbar widget shrinks when the taskbar gets crowded and never covers app icons.
- Starts with Windows, updates itself from GitHub Releases and shows what changed in each release.
- English, Ukrainian, Russian. Dark and light themes, with an optional glass look.

### Arranging the main screen

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/panels-light.png">
  <img src="docs/panels-dark.png" alt="Panels can be moved, collapsed and hidden">
</picture>

### Small window and desktop widget

<img src="docs/compact-dark.png" width="250" alt="Small window"> <img src="docs/compact-light.png" width="250" alt="Small window"> <img src="docs/widget-dark.png" width="190" alt="Desktop widget"> <img src="docs/widget-light.png" width="190" alt="Desktop widget">

## Install

1. Install [OpenVPN Community](https://openvpn.net/community-downloads/) 2.7 or newer. MultiVPN uses its engine and service. OpenVPN Connect alone is not enough: it can only hold one connection.
2. Download `MultiVPN_x.y.z_x64-setup.exe` from [Releases](https://github.com/EvhenKorolov/multivpn/releases/latest) and run it. It installs for the current user, without an administrator prompt.

The OpenVPN service only starts tunnels for members of the Administrators or "OpenVPN Administrators" group.

The installer has no code signing certificate, so Windows SmartScreen may warn you: "More info", then "Run anyway". Updates are verified with the project's own signature key.

## Privacy

There is no telemetry. The only request the app makes on its own is the update check at github.com, which can be turned off in Settings. The speed check downloads and uploads test data through speed.cloudflare.com, and only when you press its button. Server countries are looked up in a built-in database. Passwords are kept in Windows Credential Manager, and only if you ask for that.

## How it works

A technical article on running several tunnels at once, the protocol and routing: [docs/technical.md](docs/technical.md).

## Build

Needs Rust (MSVC) and Node.js, which is used only to run the Tauri CLI.

```powershell
npx @tauri-apps/cli@2 dev
cargo test --lib
```

`tools/release.ps1` builds, signs and publishes a release. The signing key is not in the repository.

## Credits

IP country data: [NRO via ip-location-db](https://github.com/sapics/ip-location-db) (CC BY 4.0). Map: Natural Earth.

MIT license. This project is not affiliated with OpenVPN Inc.
