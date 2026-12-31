<p align="center"><img src="assets/micarail.svg" width="84" alt=""></p>
<h1 align="center">MicaRail</h1>
<p align="center">Eine native Desktop-Shell für Niri, entwickelt mit Rust und Slint.</p>

<p align="center">
  <a href="https://github.com/invisible-io/MicaRail/releases"><img alt="Version 0.1.2-beta" src="https://img.shields.io/badge/Version-0.1.2--beta-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/niri-wm/niri"><img alt="Niri" src="https://img.shields.io/badge/Wayland-Niri-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/invisible-io/MicaRail/stargazers"><img alt="Stars on GitHub" src="https://img.shields.io/github/stars/invisible-io/MicaRail?label=Stars&amp;logo=github&amp;color=1684c2&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="LICENSE"><img alt="License AGPLv3" src="https://img.shields.io/badge/License-AGPLv3-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1684c2?logo=rust&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://slint.dev/"><img alt="Slint" src="https://img.shields.io/badge/Slint-1.18.1-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
</p>

<p align="center"><a href="README.md">English</a> · <b>Deutsch</b> · <a href="README.it.md">Italiano</a> · <a href="README.fr.md">Français</a> · <a href="README.es.md">Español</a> · <a href="README.ru.md">Русский</a></p>

<p align="center"><strong><a href="https://github.com/invisible-io/MicaRail/releases">↓ Download · Linux x86-64</a></strong> &nbsp; · &nbsp; <a href="docs/guide.md">Handbuch</a></p>

Wechsle die Arbeitsfläche über die Leiste, hefte Apps ans Dock und öffne den Kalender mit einem Klick auf die Uhr. Beim Stilwechsel bleiben deine Widgets an ihrem Platz.

## Screenshots

<p align="center">
<a href="docs/screenshots/lake.png"><img src="docs/screenshots/lake.png" width="15.8%" alt="See"></a>
<a href="docs/screenshots/summit.png"><img src="docs/screenshots/summit.png" width="15.8%" alt="Gipfel"></a>
<a href="docs/screenshots/sunset.png"><img src="docs/screenshots/sunset.png" width="15.8%" alt="Sonnenuntergang"></a>
<a href="docs/screenshots/daylight.png"><img src="docs/screenshots/daylight.png" width="15.8%" alt="Helles Design"></a>
<a href="docs/screenshots/snow.png"><img src="docs/screenshots/snow.png" width="15.8%" alt="Schnee"></a>
<a href="docs/screenshots/night.png"><img src="docs/screenshots/night.png" width="15.8%" alt="Nacht"></a>
</p>

## Installation

### 1. GitHub Releases · Linux x86-64

Lade die Programmdatei oder `install.sh` von [GitHub Releases](https://github.com/invisible-io/MicaRail/releases) herunter. Starte das Skript im Download-Ordner mit Bash, curl, jq und sha256sum. Es prüft die Prüfsumme und berücksichtigt Vorabversionen.

```sh
bash install.sh install
```

<details>
<summary>Manuelle Installation mit Programmdatei und Prüfsumme · <code>micarail-linux-x86_64</code> + <code>.sha256</code></summary>

```sh
sha256sum --check micarail-linux-x86_64.sha256 &&
  install -Dm755 micarail-linux-x86_64 "$HOME/.local/bin/micarail"
```

</details>

### 2. Aus dem Quellcode bauen

Unter Linux brauchst du Git, Bash, die stabile Rust-Version mit Cargo, einen Linker, pkg-config und die Entwicklungsbibliotheken für Wayland, xkbcommon, fontconfig und PAM.

```sh
git clone https://github.com/invisible-io/MicaRail.git
cd MicaRail
bash install.sh build
```

## Niri

Probiere MicaRail in einer Wayland-Sitzung mit layer-shell aus. Die Demo zeigt installierte Apps an, sperrt App-Starts und Energieaktionen und speichert Änderungen nur im Arbeitsspeicher.

```sh
~/.local/bin/micarail --demo --session --controls
```

Beende die Demo mit Strg+C. So steuerst du deine laufende Niri-Sitzung.

```sh
~/.local/bin/micarail --controls
```

## Version und Updates

- `bash install.sh version` — Installierte Version anzeigen
- `bash install.sh check` — Nach Updates suchen
- `bash install.sh update` — Neueste veröffentlichte Version installieren

Starte MicaRail nach dem Update neu. Die bisherige Programmdatei liegt unter `~/.local/bin/micarail.previous`.

## Inspiriert von

[Noctalia v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) · [serpantinum](https://github.com/ilyamiro/serpantinum) · [DarkShadowShell](https://github.com/shadowww-dev/DarkShadowShell)

## Lizenz

MicaRail steht unter der [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`).

---

[Handbuch](docs/guide.md) · [Autostart in Niri](docs/niri.kdl) · [Änderungsprotokoll](CHANGELOG.md) · [Mitwirken](CONTRIBUTING.md) · [Sicherheit](SECURITY.md)
