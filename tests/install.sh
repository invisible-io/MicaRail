#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export MICARAIL_BIN_DIR="$tmp/install dir" PATH="$tmp:$PATH"
export FIXTURE=$tmp
cp install.sh Cargo.toml "$tmp"
cd "$tmp"
cat > curl <<'STUB'
#!/usr/bin/env bash
set -eu
case ${!#} in
    https://api.github.com/repos/invisible-io/MicaRail/releases\?per_page=100) cat "$FIXTURE/list" ;;
    https://github.com/invisible-io/MicaRail/releases/download/"$TAG"/micarail-linux-x86_64.sha256) cat "$FIXTURE/checksum" ;;
    https://github.com/invisible-io/MicaRail/releases/download/"$TAG"/micarail-linux-x86_64) cat "$FIXTURE/binary" ;;
    *) exit 22 ;;
esac
STUB
cat > cargo <<'STUB'
#!/usr/bin/env bash
set -eu
[[ $* == "build --target-dir $PWD/target --release --locked -j 1" ]]
mkdir -p target/release
echo source > target/release/micarail
STUB
chmod +x curl cargo
exe=$MICARAIL_BIN_DIR/micarail
fixture() {
    export TAG=$1
    echo "$TAG" > binary
    sha256sum binary | sed 's/  binary$/  micarail-linux-x86_64/' > checksum
    jq -n --arg tag "$TAG" '
        {tag_name:$tag, draft:false, prerelease:true, published_at:"2026-01-02",
         assets:[{name:"micarail-linux-x86_64",state:"uploaded"},
                 {name:"micarail-linux-x86_64.sha256",state:"uploaded"}]}
        | [., . + {tag_name:"v2.0.0",draft:true,published_at:"2026-01-03"},
              . + {tag_name:"v3.0.0",assets:[.assets[0]],published_at:"2026-01-04"},
              . + {tag_name:"v0.0.1",published_at:"2026-01-01"}]' > list
}
bash install.sh version | grep none
echo '[]' > list
if bash install.sh install; then exit 1; fi
fixture v0.1.0-beta
bash install.sh check | grep "$TAG"
[[ ! -e $exe ]]
bash install.sh install
cmp binary "$exe"
[[ -x $exe ]]
bash install.sh update | grep 'Already up to date'
fixture v0.1.1-beta
echo corrupt >> binary
if bash install.sh update; then exit 1; fi
bash install.sh version | grep '0.1.0-beta'
fixture v0.1.1-beta
bash install.sh update
cmp binary "$exe"
grep 'v0.1.0-beta' "$exe.previous"
echo changed >> "$exe"
bash install.sh version | grep unknown
bash install.sh build
grep source "$exe"
