<p align="center"><img src="assets/micarail.svg" width="84" alt=""></p>
<h1 align="center">MicaRail</h1>
<p align="center">Una shell desktop nativa per Niri, scritta in Rust e Slint.</p>

<p align="center">
  <a href="https://github.com/invisible-io/MicaRail/releases"><img alt="Version 0.1.3-beta" src="https://img.shields.io/badge/Version-0.1.3--beta-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/niri-wm/niri"><img alt="Niri" src="https://img.shields.io/badge/Wayland-Niri-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/invisible-io/MicaRail/stargazers"><img alt="Stars on GitHub" src="https://img.shields.io/github/stars/invisible-io/MicaRail?label=Stars&amp;logo=github&amp;color=1684c2&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="LICENSE"><img alt="License AGPLv3" src="https://img.shields.io/badge/License-AGPLv3-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1684c2?logo=rust&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://slint.dev/"><img alt="Slint" src="https://img.shields.io/badge/Slint-1.18.1-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README.de.md">Deutsch</a> · <b>Italiano</b> · <a href="README.fr.md">Français</a> · <a href="README.es.md">Español</a> · <a href="README.ru.md">Русский</a></p>

<p align="center"><strong><a href="https://github.com/invisible-io/MicaRail/releases">↓ Scarica · Linux x86-64</a></strong> &nbsp; · &nbsp; <a href="docs/guide.md">Guida</a></p>

Cambia area di lavoro dal pannello, fissa le app nel Dock e apri il calendario con un clic sull’orologio. Quando cambi stile, i widget restano al loro posto.

## Schermate

<p align="center">
<a href="docs/screenshots/lake.png"><img src="docs/screenshots/lake.png" width="15.8%" alt="Lago"></a>
<a href="docs/screenshots/summit.png"><img src="docs/screenshots/summit.png" width="15.8%" alt="Vetta"></a>
<a href="docs/screenshots/sunset.png"><img src="docs/screenshots/sunset.png" width="15.8%" alt="Tramonto"></a>
<a href="docs/screenshots/daylight.png"><img src="docs/screenshots/daylight.png" width="15.8%" alt="Tema chiaro"></a>
<a href="docs/screenshots/snow.png"><img src="docs/screenshots/snow.png" width="15.8%" alt="Neve"></a>
<a href="docs/screenshots/night.png"><img src="docs/screenshots/night.png" width="15.8%" alt="Notte"></a>
</p>

## Installazione

### 1. GitHub Releases · Linux x86-64

Scarica l’eseguibile o salva `install.sh` da [GitHub Releases](https://github.com/invisible-io/MicaRail/releases). Esegui lo script nella cartella dei download con Bash, curl, jq e sha256sum. Lo script verifica il checksum e include le versioni preliminari.

```sh
bash install.sh install
```

<details>
<summary>Installazione manuale con eseguibile e checksum · <code>micarail-linux-x86_64</code> + <code>.sha256</code></summary>

```sh
sha256sum --check micarail-linux-x86_64.sha256 &&
  install -Dm755 micarail-linux-x86_64 "$HOME/.local/bin/micarail"
```

</details>

### 2. Compilazione dai sorgenti

Su Linux servono Git, Bash, la versione stabile di Rust con Cargo, un linker, pkg-config e le librerie di sviluppo per Wayland, xkbcommon, fontconfig e PAM.

```sh
git clone https://github.com/invisible-io/MicaRail.git
cd MicaRail
bash install.sh build
```

## Niri

Prova MicaRail in una sessione Wayland con layer-shell. La demo mostra le app installate, disattiva l’avvio delle app e i comandi di alimentazione e conserva le modifiche solo in memoria.

```sh
~/.local/bin/micarail --demo --session --controls
```

Chiudi la demo con Ctrl+C. Per controllare la sessione Niri in uso, esegui questo comando.

```sh
~/.local/bin/micarail --controls
```

## Versione e aggiornamenti

- `bash install.sh version` — Mostra la versione installata
- `bash install.sh check` — Controlla gli aggiornamenti
- `bash install.sh update` — Installa l’ultima versione pubblicata

Riavvia MicaRail dopo l’aggiornamento. L’eseguibile precedente si trova in `~/.local/bin/micarail.previous`.

## Fonti di ispirazione

[Noctalia v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) · [serpantinum](https://github.com/ilyamiro/serpantinum) · [DarkShadowShell](https://github.com/shadowww-dev/DarkShadowShell)

## Licenza

MicaRail è distribuito con licenza [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`).

---

[Guida](docs/guide.md) · [Avvio in Niri](docs/niri.kdl) · [Cronologia](CHANGELOG.md) · [Contribuire](CONTRIBUTING.md) · [Sicurezza](SECURITY.md)
