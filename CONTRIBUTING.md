# Contributing to MicaRail

Start with the [user guide](docs/guide.md) and [design notes](docs/design.md).
For a bug, include the commit, Niri version, output scale, steps, expected result
and what happened. Use a minimal profile with synthetic data. Report sensitive
issues through [SECURITY.md](SECURITY.md).

## Develop locally

Install the [build dependencies](README.md#2-build-from-source). From the repository root, run

```sh
cargo build --locked -j 1
./target/debug/micarail --demo --session --controls
```

Use a separate Wayland session with layer-shell. The demo lists local applications.
Keep personal information out of recordings and logs. With `--session`, changes
stay in memory. For persistence tests, pass a disposable copy to `--config`
instead. A profile can have calendar and photo files beside it.

Keep presentation in Slint and services, state and surface lifetimes in Rust.
Reuse theme and motion settings. Preserve existing profiles and widget order.
Include a regression test for a fix where practical.

## Update CHANGELOG.md

Use one top-level title. Each update has a bold level-two heading with
the target version, including the `v` prefix and any pre-release suffix.
When work begins after a release, add the next agreed version above the
previous release. Keep its heading when publishing. Leave older sections intact.

Within the current version, reuse today's date or add a new date above
earlier entries. Write one italicized English bullet per meaningful outcome
in the past tense. Separate entries with blank lines. For example,

```markdown
# **CHANGELOG**

## **v0.1.0-beta**

### Changes in 2026-12-30

- *Added a command to check the installed version.*
```

Group related commits into one entry and describe their effect for users.

## Verify and submit

Run the focused test first. For Rust or Slint changes, follow with

```sh
cargo fmt --check
cargo clippy --all-targets --locked -j 1 -- -D warnings
cargo test --locked -j 1
cargo build --locked -j 1
```

For documentation, check links, commands and all README translations.
For installer changes, run `bash tests/install.sh`.

Keep each commit focused. Use a short English imperative subject. Sign
with `git commit -S`. In the pull request, explain the change, list checks
and identify untested behavior. For UI work, include sanitized evidence at
real panel dimensions and check keyboard input, both themes and reduced motion.
Distinguish demo results from live Niri behavior.

## GPG signatures

Regular contributors must sign every commit with their own GPG key.
Add the public key to your GitHub account and keep the private key local.
In this clone, replace `YOUR_KEY_FINGERPRINT` with your signing key fingerprint.

```sh
git config --local gpg.format openpgp
git config --local user.signingkey YOUR_KEY_FINGERPRINT
git config --local commit.gpgsign true
git verify-commit HEAD
```

Run the verification command after making a signed commit. Check that GitHub
shows the signature as verified before requesting review.

## Release checklist

After updating the manifest, lockfile, badges and changelog, push the
corresponding signed version tag only when authorized. Linux CI checks that
the tag matches the package version and prepares a draft with the x86-64
binary, SHA-256 checksum and installer. Review the notes, dependency licenses
and source availability, test the assets on a clean system and confirm the
pre-release flag for beta builds before publishing manually.
