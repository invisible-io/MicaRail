#!/usr/bin/env bash
set -euo pipefail

bin=${MICARAIL_BIN_DIR:-"$HOME/.local/bin"}
[[ $bin == /* ]] || { echo "Use an absolute MICARAIL_BIN_DIR." >&2; exit 1; }
exe=$bin/micarail
record=$bin/.micarail-version
repo=invisible-io/MicaRail
asset=micarail-linux-x86_64

installed() {
    local version revision digest
    if [[ ! -f $exe ]]; then
        echo "Installed: none"
    elif [[ -f $record ]] && read -r version revision digest < "$record" &&
         [[ $(sha256sum < "$exe") == "$digest  -" ]]; then
        echo "Installed: $version ($revision)"
    else
        echo "Installed: unknown version ($exe)"
    fi
}

fetch() {
    curl -fsSL --proto '=https' --retry 2 --connect-timeout 15 "$1"
}

release_tag() {
    fetch "https://api.github.com/repos/$repo/releases?per_page=100" |
        jq -er --arg asset "$asset" '
          map(select(.draft == false and (.tag_name | test("^v[0-9]+[.][0-9]+[.][0-9]+(-[a-zA-Z0-9.-]+)?$")))
              | select([.assets[] | select(.state == "uploaded") | .name]
                       | (index($asset) != null) and (index($asset + ".sha256") != null)))
          | max_by(.published_at) | .tag_name // error("No published Linux x86-64 build found")'
}

case ${1:-help} in
    help|-h|--help)
        echo "Usage: bash install.sh install|update|version|check|build"
        echo "install/update use GitHub Releases, including pre-releases."
        echo "version reports the local installation; check compares it with GitHub."
        echo "build compiles and installs the local checkout."
        exit ;;
    version|--version) installed; exit ;;
    build)
        cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
        version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml)
        [[ -n $version ]]
        revision=$(git rev-parse --verify HEAD 2>/dev/null || echo local)
        if ! git diff --quiet HEAD -- 2>/dev/null; then revision+=-modified; fi ;;
    install|check|update)
        [[ $(uname -sm) == 'Linux x86_64' ]] || {
            echo "No binary for this platform. Use the source build on Linux." >&2
            exit 1
        }
        current=$(installed)
        echo "$current"
        tag=$(release_tag)
        [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.-]+)?$ ]] || exit 1
        version=${tag#v}
        revision=release
        echo "GitHub Releases: $tag"
        if [[ $current == "Installed: $version (release)" ]]; then
            echo "Already up to date."
            exit
        fi
        if [[ $1 == check ]]; then exit; fi ;;
    *) echo "Unknown command. Run bash install.sh --help." >&2; exit 2 ;;
esac

mkdir -p -- "$bin"
if [[ -L $exe || ( -e $exe && ! -f $exe ) ]]; then
    echo "Expected a regular file at $exe." >&2
    exit 1
fi
stage=$(mktemp -d "$bin/.micarail.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
if [[ $1 == build ]]; then
    cargo build --target-dir "$PWD/target" --release --locked -j 1
    install -m 755 target/release/micarail "$stage/micarail"
else
    url="https://github.com/$repo/releases/download/$tag/$asset"
    fetch "$url.sha256" > "$stage/checksum"
    fetch "$url" > "$stage/micarail"
    digest=$(sha256sum < "$stage/micarail")
    if [[ $(cat "$stage/checksum") != "${digest%% *}  $asset" ]]; then
        echo "Release checksum mismatch. Installation stopped." >&2
        exit 1
    fi
    chmod 755 "$stage/micarail"
fi
digest=$(sha256sum < "$stage/micarail")
printf '%s %s %s\n' "$version" "$revision" "${digest%% *}" > "$stage/version"
if [[ -f $exe ]]; then
    cp -p -- "$exe" "$stage/previous"
    mv -fT -- "$stage/previous" "$exe.previous"
fi
mv -fT -- "$stage/micarail" "$exe"
mv -fT -- "$stage/version" "$record"
installed
echo "Run $exe --controls in Niri."
