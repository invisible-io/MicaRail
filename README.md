<p align="center"><img src="assets/micarail.svg" width="84" alt=""></p>
<h1 align="center">MicaRail</h1>
<p align="center">A native desktop shell for Niri, built with Rust and Slint.</p>

<p align="center">
  <a href="https://github.com/invisible-io/MicaRail/releases"><img alt="Version 0.1.3-beta" src="https://img.shields.io/badge/Version-0.1.3--beta-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/niri-wm/niri"><img alt="Niri" src="https://img.shields.io/badge/Wayland-Niri-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/invisible-io/MicaRail/stargazers"><img alt="Stars on GitHub" src="https://img.shields.io/github/stars/invisible-io/MicaRail?label=Stars&amp;logo=github&amp;color=1684c2&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="LICENSE"><img alt="License AGPLv3" src="https://img.shields.io/badge/License-AGPLv3-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1684c2?logo=rust&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://slint.dev/"><img alt="Slint" src="https://img.shields.io/badge/Slint-1.18.1-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
</p>

<p align="center"><b>English</b> · <a href="README.de.md">Deutsch</a> · <a href="README.it.md">Italiano</a> · <a href="README.fr.md">Français</a> · <a href="README.es.md">Español</a> · <a href="README.ru.md">Русский</a></p>

<p align="center"><strong><a href="https://github.com/invisible-io/MicaRail/releases">↓ Download · Linux x86-64</a></strong> &nbsp; · &nbsp; <a href="docs/guide.md">User guide</a></p>

Switch workspaces from the panel, pin apps to the Dock and open the calendar with a click on the clock. Change styles while keeping your widgets in place.

## Screenshot

<p align="center">
<a href="docs/screenshots/lake.png"><img src="docs/screenshots/lake.png" width="15.8%" alt="Lake"></a>
<a href="docs/screenshots/summit.png"><img src="docs/screenshots/summit.png" width="15.8%" alt="Peak"></a>
<a href="docs/screenshots/sunset.png"><img src="docs/screenshots/sunset.png" width="15.8%" alt="Sunset"></a>
<a href="docs/screenshots/daylight.png"><img src="docs/screenshots/daylight.png" width="15.8%" alt="Light theme"></a>
<a href="docs/screenshots/snow.png"><img src="docs/screenshots/snow.png" width="15.8%" alt="Snow"></a>
<a href="docs/screenshots/night.png"><img src="docs/screenshots/night.png" width="15.8%" alt="Night"></a>
</p>

## Install

### 1. GitHub Releases · Linux x86-64

Download the binary or save `install.sh` from [GitHub Releases](https://github.com/invisible-io/MicaRail/releases). Run the script in your download directory with Bash, curl, jq and sha256sum. It verifies the download and includes pre-releases.

```sh
bash install.sh install
```

<details>
<summary>Manual installation with the binary and checksum · <code>micarail-linux-x86_64</code> + <code>.sha256</code></summary>

```sh
sha256sum --check micarail-linux-x86_64.sha256 &&
  install -Dm755 micarail-linux-x86_64 "$HOME/.local/bin/micarail"
```

</details>

### 2. Build from source

On Linux, install Git, Bash, stable Rust with Cargo, a linker, pkg-config and development libraries for Wayland, xkbcommon, fontconfig and PAM.

```sh
git clone https://github.com/invisible-io/MicaRail.git
cd MicaRail
bash install.sh build
```

## Niri

Try it in a Wayland session with layer-shell. The demo lists local apps, disables launch and power actions, and keeps edits in memory.

```sh
~/.local/bin/micarail --demo --session --controls
```

Close the demo with Ctrl+C. For real controls in Niri, run the following command.

```sh
~/.local/bin/micarail --controls
```

## Manage your installation

- `bash install.sh version` — Show the installed version
- `bash install.sh check` — Check for a release
- `bash install.sh update` — Install the latest published build

Restart MicaRail after updating. The previous binary is saved as `~/.local/bin/micarail.previous`.

## Inspired by

[Noctalia v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) · [serpantinum](https://github.com/ilyamiro/serpantinum) · [DarkShadowShell](https://github.com/shadowww-dev/DarkShadowShell)

## License

MicaRail is licensed under the [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`).

---

[User guide](docs/guide.md) · [Niri startup](docs/niri.kdl) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)
