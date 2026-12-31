<p align="center"><img src="assets/micarail.svg" width="84" alt=""></p>
<h1 align="center">MicaRail</h1>
<p align="center">Un entorno de escritorio nativo para Niri, escrito en Rust y Slint.</p>

<p align="center">
  <a href="https://github.com/invisible-io/MicaRail/releases"><img alt="Version 0.1.1-beta" src="https://img.shields.io/badge/Version-0.1.1--beta-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/niri-wm/niri"><img alt="Niri" src="https://img.shields.io/badge/Wayland-Niri-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/invisible-io/MicaRail/stargazers"><img alt="Stars on GitHub" src="https://img.shields.io/github/stars/invisible-io/MicaRail?label=Stars&amp;logo=github&amp;color=1684c2&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="LICENSE"><img alt="License AGPLv3" src="https://img.shields.io/badge/License-AGPLv3-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1684c2?logo=rust&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://slint.dev/"><img alt="Slint" src="https://img.shields.io/badge/Slint-1.18.1-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README.de.md">Deutsch</a> · <a href="README.it.md">Italiano</a> · <a href="README.fr.md">Français</a> · <b>Español</b> · <a href="README.ru.md">Русский</a></p>

<p align="center"><strong><a href="https://github.com/invisible-io/MicaRail/releases">↓ Descargar · Linux x86-64</a></strong> &nbsp; · &nbsp; <a href="docs/guide.md">Guía</a></p>

Cambia de espacio de trabajo desde el panel, fija aplicaciones en el Dock y abre el calendario con un clic en el reloj. Al cambiar de estilo, los widgets conservan su posición.

## Capturas de pantalla

<p align="center">
<a href="docs/screenshots/lake.png"><img src="docs/screenshots/lake.png" width="15.8%" alt="Lago"></a>
<a href="docs/screenshots/summit.png"><img src="docs/screenshots/summit.png" width="15.8%" alt="Cumbre"></a>
<a href="docs/screenshots/sunset.png"><img src="docs/screenshots/sunset.png" width="15.8%" alt="Atardecer"></a>
<a href="docs/screenshots/daylight.png"><img src="docs/screenshots/daylight.png" width="15.8%" alt="Tema claro"></a>
<a href="docs/screenshots/snow.png"><img src="docs/screenshots/snow.png" width="15.8%" alt="Nieve"></a>
<a href="docs/screenshots/night.png"><img src="docs/screenshots/night.png" width="15.8%" alt="Noche"></a>
</p>

## Instalación

### 1. GitHub Releases · Linux x86-64

Descarga el ejecutable o guarda `install.sh` desde [GitHub Releases](https://github.com/invisible-io/MicaRail/releases). Ejecuta el script en la carpeta de descargas con Bash, curl, jq y sha256sum. El script comprueba la suma de verificación e incluye versiones preliminares.

```sh
bash install.sh install
```

<details>
<summary>Instalación manual con el ejecutable y la suma de verificación · <code>micarail-linux-x86_64</code> + <code>.sha256</code></summary>

```sh
sha256sum --check micarail-linux-x86_64.sha256 &&
  install -Dm755 micarail-linux-x86_64 "$HOME/.local/bin/micarail"
```

</details>

### 2. Compilar desde el código fuente

En Linux necesitas Git, Bash, la versión estable de Rust con Cargo, un enlazador, pkg-config y las bibliotecas de desarrollo de Wayland, xkbcommon, fontconfig y PAM.

```sh
git clone https://github.com/invisible-io/MicaRail.git
cd MicaRail
bash install.sh build
```

## Niri

Prueba MicaRail en una sesión de Wayland con layer-shell. La demo muestra las aplicaciones instaladas, desactiva su lanzamiento y los controles de energía y guarda los cambios solo en memoria.

```sh
~/.local/bin/micarail --demo --session --controls
```

Cierra la demo con Ctrl+C. Para controlar tu sesión de Niri, ejecuta este comando.

```sh
~/.local/bin/micarail --controls
```

## Versión y actualizaciones

- `bash install.sh version` — Mostrar la versión instalada
- `bash install.sh check` — Buscar actualizaciones
- `bash install.sh update` — Instalar la última versión publicada

Reinicia MicaRail tras actualizar. El ejecutable anterior se guarda en `~/.local/bin/micarail.previous`.

## Fuentes de inspiración

[Noctalia v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) · [serpantinum](https://github.com/ilyamiro/serpantinum) · [DarkShadowShell](https://github.com/shadowww-dev/DarkShadowShell)

## Licencia

MicaRail se distribuye bajo la licencia [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`).

---

[Guía](docs/guide.md) · [Inicio en Niri](docs/niri.kdl) · [Historial](CHANGELOG.md) · [Contribuir](CONTRIBUTING.md) · [Seguridad](SECURITY.md)
