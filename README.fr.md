<p align="center"><img src="assets/micarail.svg" width="84" alt=""></p>
<h1 align="center">MicaRail</h1>
<p align="center">Une interface de bureau native pour Niri, écrite en Rust et Slint.</p>

<p align="center">
  <a href="https://github.com/invisible-io/MicaRail/releases"><img alt="Version 0.1.2-beta" src="https://img.shields.io/badge/Version-0.1.2--beta-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/niri-wm/niri"><img alt="Niri" src="https://img.shields.io/badge/Wayland-Niri-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/invisible-io/MicaRail/stargazers"><img alt="Stars on GitHub" src="https://img.shields.io/github/stars/invisible-io/MicaRail?label=Stars&amp;logo=github&amp;color=1684c2&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="LICENSE"><img alt="License AGPLv3" src="https://img.shields.io/badge/License-AGPLv3-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1684c2?logo=rust&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://slint.dev/"><img alt="Slint" src="https://img.shields.io/badge/Slint-1.18.1-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README.de.md">Deutsch</a> · <a href="README.it.md">Italiano</a> · <b>Français</b> · <a href="README.es.md">Español</a> · <a href="README.ru.md">Русский</a></p>

<p align="center"><strong><a href="https://github.com/invisible-io/MicaRail/releases">↓ Télécharger · Linux x86-64</a></strong> &nbsp; · &nbsp; <a href="docs/guide.md">Guide</a></p>

Changez d’espace de travail depuis la barre, épinglez des applications au Dock et ouvrez le calendrier en cliquant sur l’horloge. Les widgets restent en place quand vous changez de style.

## Captures d’écran

<p align="center">
<a href="docs/screenshots/lake.png"><img src="docs/screenshots/lake.png" width="15.8%" alt="Lac"></a>
<a href="docs/screenshots/summit.png"><img src="docs/screenshots/summit.png" width="15.8%" alt="Sommet"></a>
<a href="docs/screenshots/sunset.png"><img src="docs/screenshots/sunset.png" width="15.8%" alt="Coucher de soleil"></a>
<a href="docs/screenshots/daylight.png"><img src="docs/screenshots/daylight.png" width="15.8%" alt="Thème clair"></a>
<a href="docs/screenshots/snow.png"><img src="docs/screenshots/snow.png" width="15.8%" alt="Neige"></a>
<a href="docs/screenshots/night.png"><img src="docs/screenshots/night.png" width="15.8%" alt="Nuit"></a>
</p>

## Installation

### 1. GitHub Releases · Linux x86-64

Téléchargez le binaire ou enregistrez `install.sh` depuis [GitHub Releases](https://github.com/invisible-io/MicaRail/releases). Exécutez le script dans le dossier de téléchargement avec Bash, curl, jq et sha256sum. Il vérifie la somme de contrôle et inclut les préversions.

```sh
bash install.sh install
```

<details>
<summary>Installation manuelle avec le binaire et la somme de contrôle · <code>micarail-linux-x86_64</code> + <code>.sha256</code></summary>

```sh
sha256sum --check micarail-linux-x86_64.sha256 &&
  install -Dm755 micarail-linux-x86_64 "$HOME/.local/bin/micarail"
```

</details>

### 2. Compiler depuis les sources

Sous Linux, installez Git, Bash, la version stable de Rust avec Cargo, un éditeur de liens, pkg-config et les bibliothèques de développement de Wayland, xkbcommon, fontconfig et PAM.

```sh
git clone https://github.com/invisible-io/MicaRail.git
cd MicaRail
bash install.sh build
```

## Niri

Essayez MicaRail dans une session Wayland avec layer-shell. La démo affiche les applications installées, désactive leur lancement et les commandes d’alimentation et conserve les modifications en mémoire uniquement.

```sh
~/.local/bin/micarail --demo --session --controls
```

Quittez la démo avec Ctrl+C. Pour piloter votre session Niri, lancez la commande suivante.

```sh
~/.local/bin/micarail --controls
```

## Version et mises à jour

- `bash install.sh version` — Afficher la version installée
- `bash install.sh check` — Rechercher une mise à jour
- `bash install.sh update` — Installer la dernière version publiée

Redémarrez MicaRail après la mise à jour. L’ancien exécutable est conservé dans `~/.local/bin/micarail.previous`.

## Sources d’inspiration

[Noctalia v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) · [serpantinum](https://github.com/ilyamiro/serpantinum) · [DarkShadowShell](https://github.com/shadowww-dev/DarkShadowShell)

## Licence

MicaRail est distribué sous licence [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`).

---

[Guide](docs/guide.md) · [Démarrage sous Niri](docs/niri.kdl) · [Historique](CHANGELOG.md) · [Contribuer](CONTRIBUTING.md) · [Sécurité](SECURITY.md)
