<p align="center"><img src="assets/micarail.svg" width="84" alt=""></p>
<h1 align="center">MicaRail</h1>
<p align="center">Оболочка рабочего стола для Niri на Rust и Slint.</p>

<p align="center">
  <a href="https://github.com/invisible-io/MicaRail/releases"><img alt="Version 0.1.2-beta" src="https://img.shields.io/badge/Version-0.1.2--beta-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/niri-wm/niri"><img alt="Niri" src="https://img.shields.io/badge/Wayland-Niri-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://github.com/invisible-io/MicaRail/stargazers"><img alt="Stars on GitHub" src="https://img.shields.io/github/stars/invisible-io/MicaRail?label=Stars&amp;logo=github&amp;color=1684c2&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="LICENSE"><img alt="License AGPLv3" src="https://img.shields.io/badge/License-AGPLv3-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1684c2?logo=rust&amp;style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
  <a href="https://slint.dev/"><img alt="Slint" src="https://img.shields.io/badge/Slint-1.18.1-1684c2?style=flat&amp;labelColor=153755&amp;logoColor=84dcff"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README.de.md">Deutsch</a> · <a href="README.it.md">Italiano</a> · <a href="README.fr.md">Français</a> · <a href="README.es.md">Español</a> · <b>Русский</b></p>

<p align="center"><strong><a href="https://github.com/invisible-io/MicaRail/releases">↓ Скачать · Linux x86-64</a></strong> &nbsp; · &nbsp; <a href="docs/guide.md">Руководство</a></p>

Переключай рабочие пространства на панели, закрепляй приложения в доке и открывай календарь нажатием на часы. При смене стиля виджеты остаются на своих местах.

## Скриншоты

<p align="center">
<a href="docs/screenshots/lake.png"><img src="docs/screenshots/lake.png" width="15.8%" alt="Озеро"></a>
<a href="docs/screenshots/summit.png"><img src="docs/screenshots/summit.png" width="15.8%" alt="Вершина"></a>
<a href="docs/screenshots/sunset.png"><img src="docs/screenshots/sunset.png" width="15.8%" alt="Закат"></a>
<a href="docs/screenshots/daylight.png"><img src="docs/screenshots/daylight.png" width="15.8%" alt="Светлая тема"></a>
<a href="docs/screenshots/snow.png"><img src="docs/screenshots/snow.png" width="15.8%" alt="Снег"></a>
<a href="docs/screenshots/night.png"><img src="docs/screenshots/night.png" width="15.8%" alt="Ночь"></a>
</p>

## Установка

### 1. GitHub Releases · Linux x86-64

Скачай готовый бинарник или сохрани `install.sh` из [GitHub Releases](https://github.com/invisible-io/MicaRail/releases). Запусти скрипт в папке загрузок. Понадобятся Bash, curl, jq и sha256sum. Скрипт проверяет контрольную сумму и учитывает предварительные релизы.

```sh
bash install.sh install
```

<details>
<summary>Ручная установка из бинарника и файла контрольной суммы · <code>micarail-linux-x86_64</code> + <code>.sha256</code></summary>

```sh
sha256sum --check micarail-linux-x86_64.sha256 &&
  install -Dm755 micarail-linux-x86_64 "$HOME/.local/bin/micarail"
```

</details>

### 2. Сборка из исходников

Для Linux понадобятся Git, Bash, стабильная версия Rust с Cargo, компоновщик, pkg-config и библиотеки разработки Wayland, xkbcommon, fontconfig и PAM.

```sh
git clone https://github.com/invisible-io/MicaRail.git
cd MicaRail
bash install.sh build
```

## Niri

Попробуй MicaRail в сеансе Wayland с поддержкой layer-shell. В деморежиме видны установленные приложения, запуск приложений и управление питанием отключены, а изменения хранятся в памяти.

```sh
~/.local/bin/micarail --demo --session --controls
```

Закрой деморежим сочетанием Ctrl+C. Чтобы управлять реальным сеансом Niri, выполни следующую команду.

```sh
~/.local/bin/micarail --controls
```

## Версия и обновления

- `bash install.sh version` — Показать установленную версию
- `bash install.sh check` — Проверить обновления
- `bash install.sh update` — Установить последнюю опубликованную сборку

После обновления перезапусти MicaRail. Предыдущий бинарник сохраняется в `~/.local/bin/micarail.previous`.

## Источники вдохновения

[Noctalia v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) · [serpantinum](https://github.com/ilyamiro/serpantinum) · [DarkShadowShell](https://github.com/shadowww-dev/DarkShadowShell)

## Лицензия

MicaRail распространяется по лицензии [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`).

---

[Руководство](docs/guide.md) · [Автозапуск в Niri](docs/niri.kdl) · [История изменений](CHANGELOG.md) · [Участие в разработке](CONTRIBUTING.md) · [Безопасность](SECURITY.md)
