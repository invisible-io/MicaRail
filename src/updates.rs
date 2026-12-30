//! User-initiated checks for the same published builds as install.sh.
use crate::{Editor, Settings, Theme, UpdateState};
use semver::Version;
use serde::Deserialize;
use slint::ComponentHandle;
use std::process::{Command, Stdio};

const RELEASES: &str = "https://github.com/invisible-io/MicaRail/releases";
const API: &str = "https://api.github.com/repos/invisible-io/MicaRail/releases?per_page=100";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
}

fn latest(data: &[u8]) -> Result<Option<Version>, ()> {
    let releases: Vec<Release> = serde_json::from_slice(data).map_err(|_| ())?;
    let mut latest = None;
    for release in releases {
        let Some(date) = release.published_at else {
            continue;
        };
        let uploaded = |name| {
            release
                .assets
                .iter()
                .any(|a| a.state == "uploaded" && a.name == name)
        };
        if release.draft
            || !uploaded("micarail-linux-x86_64")
            || !uploaded("micarail-linux-x86_64.sha256")
        {
            continue;
        }
        let Some(tag) = release.tag_name.strip_prefix('v') else {
            continue;
        };
        if tag.len() > 64 || tag.contains('+') {
            continue;
        }
        if let Ok(version) = Version::parse(tag) {
            latest = latest.max(Some((date, version)));
        }
    }
    Ok(latest.map(|(_, version)| version))
}

fn check() -> Result<Option<Version>, ()> {
    let response = Command::new("curl")
        .args([
            "-q",
            "-fs",
            "--max-time",
            "12",
            "--max-filesize",
            "8388608",
            API,
        ])
        .output()
        .map_err(|_| ())?;
    if !response.status.success() {
        return Err(());
    }
    latest(&response.stdout)
}

fn result(release: Result<Option<Version>, ()>) -> (UpdateState, String) {
    match (release, Version::parse(env!("CARGO_PKG_VERSION"))) {
        (Ok(Some(version)), Ok(local)) if version.cmp_precedence(&local).is_gt() => {
            (UpdateState::Available, version.to_string())
        }
        (Ok(Some(_)), Ok(_)) => (UpdateState::Current, String::new()),
        (Ok(None), _) => (UpdateState::Empty, String::new()),
        _ => (UpdateState::Failed, String::new()),
    }
}

pub fn bind(window: &Settings) {
    let target = window.as_weak();
    window.global::<Editor>().on_check_updates(move || {
        let Some(window) = target.upgrade() else {
            return;
        };
        let editor = window.global::<Editor>();
        if window.global::<Theme>().get_simulated()
            || matches!(
                editor.get_update_state(),
                UpdateState::Checking | UpdateState::Opening
            )
        {
            return;
        }
        editor.set_release_version(Default::default());
        editor.set_update_state(UpdateState::Checking);
        let reply = target.clone();
        if std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let (state, version) = result(check());
                let _ = reply.upgrade_in_event_loop(move |window| {
                    let editor = window.global::<Editor>();
                    editor.set_release_version(version.into());
                    editor.set_update_state(state);
                });
            })
            .is_err()
        {
            editor.set_update_state(UpdateState::Failed);
        }
    });
    let target = window.as_weak();
    window.global::<Editor>().on_open_releases(move || {
        let Some(window) = target.upgrade() else {
            return;
        };
        let editor = window.global::<Editor>();
        if window.global::<Theme>().get_simulated()
            || !matches!(
                editor.get_update_state(),
                UpdateState::Available | UpdateState::OpenFailed
            )
        {
            return;
        }
        editor.set_update_state(UpdateState::Opening);
        let reply = target.clone();
        if std::thread::Builder::new()
            .name("open-releases".into())
            .spawn(move || {
                let opened = Command::new("xdg-open")
                    .arg(RELEASES)
                    .stdin(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                let _ = reply.upgrade_in_event_loop(move |window| {
                    window.global::<Editor>().set_update_state(if opened {
                        UpdateState::Available
                    } else {
                        UpdateState::OpenFailed
                    });
                });
            })
            .is_err()
        {
            editor.set_update_state(UpdateState::OpenFailed);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn published_builds_include_betas_and_require_both_assets() {
        let build = json!({"tag_name":"v1.2.3-beta.1","draft":false,"published_at":"2026-01-02",
            "assets":[{"name":"micarail-linux-x86_64","state":"uploaded"},
                      {"name":"micarail-linux-x86_64.sha256","state":"uploaded"}]});
        let mut draft = build.clone();
        draft["draft"] = json!(true);
        let mut partial = build.clone();
        partial["assets"][1]["state"] = json!("new");
        let mut older = build.clone();
        older["published_at"] = json!("2026-01-01");
        older["tag_name"] = json!("v1.2.2");
        assert_eq!(
            latest(&serde_json::to_vec(&[&draft, &partial]).unwrap()),
            Ok(None)
        );
        let data = serde_json::to_vec(&[build, older, draft, partial]).unwrap();
        assert_eq!(
            latest(&data),
            Ok(Some(Version::parse("1.2.3-beta.1").unwrap()))
        );
    }

    #[test]
    fn distinguishes_errors_empty_lists_and_version_precedence() {
        assert_eq!(result(latest(b"{}")).0, UpdateState::Failed);
        assert_eq!(result(latest(b"[]")).0, UpdateState::Empty);
        let mut local = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert_eq!(result(Ok(Some(local.clone()))).0, UpdateState::Current);
        local.patch += 1;
        assert_eq!(result(Ok(Some(local))).0, UpdateState::Available);
    }
}
