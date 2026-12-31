//! User-initiated checks and installation of published Linux builds.
use crate::{
    Editor, Settings, Theme, UpdateState,
    update_install::{self, Failure, Phase},
};
use semver::Version;
use serde::Deserialize;
use slint::ComponentHandle;
use std::{
    process::{Command, Stdio},
    sync::Mutex,
};

const RELEASES: &str = "https://github.com/invisible-io/MicaRail/releases";
const API: &str = "https://api.github.com/repos/invisible-io/MicaRail/releases";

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

fn release_version(release: &Release) -> Option<Version> {
    let uploaded = |name| {
        release
            .assets
            .iter()
            .any(|a| a.state == "uploaded" && a.name == name)
    };
    if release.draft
        || release.published_at.is_none()
        || !uploaded(update_install::ASSET)
        || !uploaded("micarail-linux-x86_64.sha256")
    {
        return None;
    }
    let tag = release.tag_name.strip_prefix('v')?;
    if tag.len() > 64 || tag.contains('+') {
        return None;
    }
    Version::parse(tag).ok()
}

fn latest(data: &[u8]) -> Result<Option<Version>, ()> {
    let releases: Vec<Release> = serde_json::from_slice(data).map_err(|_| ())?;
    Ok(releases
        .iter()
        .filter_map(release_version)
        .max_by(Version::cmp_precedence))
}

fn check() -> Result<Option<Version>, ()> {
    let mut response = Vec::new();
    update_install::download(
        &format!("{API}?per_page=100"),
        8 * 1024 * 1024,
        12,
        &mut response,
    )
    .map_err(|_| ())?;
    latest(&response)
}

fn verify_release(version: &Version) -> Result<(), Failure> {
    if !update_install::newer(version) {
        return Err(Failure::Version);
    }
    let mut response = Vec::new();
    update_install::download(
        &format!("{API}/tags/v{version}"),
        8 * 1024 * 1024,
        20,
        &mut response,
    )?;
    let release: Release = serde_json::from_slice(&response).map_err(|_| Failure::Version)?;
    if release_version(&release).as_ref() != Some(version) {
        return Err(Failure::Version);
    }
    Ok(())
}

fn result(release: Result<Option<Version>, ()>) -> (UpdateState, String) {
    match (release, Version::parse(crate::VERSION)) {
        (Ok(Some(version)), Ok(local)) if version.cmp_precedence(&local).is_gt() => {
            (UpdateState::Available, version.to_string())
        }
        (Ok(Some(_)), Ok(_)) => (UpdateState::Current, String::new()),
        (Ok(None), _) => (UpdateState::Empty, String::new()),
        _ => (UpdateState::Failed, String::new()),
    }
}

#[derive(Clone)]
struct InstallStatus {
    state: UpdateState,
    version: String,
    detail: &'static str,
}

// This lifetime belongs to the process, not to an individual settings window.
static INSTALL: Mutex<Option<InstallStatus>> = Mutex::new(None);

fn installing(state: UpdateState) -> bool {
    matches!(
        state,
        UpdateState::Downloading | UpdateState::Verifying | UpdateState::Installing
    )
}

fn blocked(status: &Option<InstallStatus>) -> bool {
    status
        .as_ref()
        .is_some_and(|s| installing(s.state) || s.state == UpdateState::Installed)
}

fn status() -> Option<InstallStatus> {
    INSTALL.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn apply_status(editor: &Editor<'_>, status: &InstallStatus) {
    editor.set_release_version(status.version.as_str().into());
    editor.set_update_detail(status.detail.into());
    editor.set_update_state(status.state);
}

fn begin_install(slot: &Mutex<Option<InstallStatus>>, version: &Version) -> bool {
    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    if blocked(&guard) || !update_install::newer(version) {
        return false;
    }
    *guard = Some(InstallStatus {
        state: UpdateState::Downloading,
        version: version.to_string(),
        detail: "Checking the selected release…",
    });
    true
}

fn publish(version: &Version, state: UpdateState, detail: &'static str) {
    let next = InstallStatus {
        state,
        version: version.to_string(),
        detail,
    };
    *INSTALL.lock().unwrap_or_else(|e| e.into_inner()) = Some(next.clone());
    let _ = slint::invoke_from_event_loop(move || {
        crate::with_app(|app| {
            if let Some(dialog) = &app.dialog {
                apply_status(&dialog.settings().global::<Editor>(), &next);
            } else if next.state == UpdateState::Installed {
                app.notices.message(
                    "Update installed",
                    "Restart MicaRail to use the new version.",
                )?;
            } else if next.state == UpdateState::InstallFailed {
                app.notices.message("Update failed", next.detail)?;
            }
            Ok(())
        })
    });
}

pub fn bind(window: &Settings) {
    let editor = window.global::<Editor>();
    editor.set_can_install_update(update_install::installed_path().is_ok());
    if let Some(current) = status() {
        apply_status(&editor, &current);
    }
    let target = window.as_weak();
    editor.on_check_updates(move || {
        let Some(window) = target.upgrade() else {
            return;
        };
        let editor = window.global::<Editor>();
        if window.global::<Theme>().get_simulated()
            || blocked(&status())
            || matches!(
                editor.get_update_state(),
                UpdateState::Checking | UpdateState::Opening
            )
        {
            return;
        }
        editor.set_release_version(Default::default());
        editor.set_update_detail(Default::default());
        editor.set_update_state(UpdateState::Checking);
        let reply = target.clone();
        if std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let (state, version) = result(check());
                let _ = reply.upgrade_in_event_loop(move |window| {
                    if blocked(&status()) {
                        return;
                    }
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
    editor.on_install_update(move || {
        let Some(window) = target.upgrade() else {
            return;
        };
        let editor = window.global::<Editor>();
        if window.global::<Theme>().get_simulated()
            || !editor.get_can_install_update()
            || !matches!(
                editor.get_update_state(),
                UpdateState::Available | UpdateState::InstallFailed
            )
        {
            return;
        }
        let Ok(version) = Version::parse(&editor.get_release_version()) else {
            return;
        };
        if !begin_install(&INSTALL, &version) {
            return;
        }
        if let Some(next) = status() {
            apply_status(&editor, &next);
        }
        let requested = version.clone();
        let task = std::thread::Builder::new()
            .name("release-install".into())
            .spawn(move || {
                let outcome = verify_release(&requested).and_then(|_| {
                    update_install::install(&requested, |phase| {
                        let (state, detail) = match phase {
                            Phase::Downloading => {
                                (UpdateState::Downloading, "Downloading release…")
                            }
                            Phase::Verifying => {
                                (UpdateState::Verifying, "Verifying SHA-256 and version…")
                            }
                            Phase::Installing => (UpdateState::Installing, "Installing update…"),
                        };
                        publish(&requested, state, detail);
                    })
                });
                match outcome {
                    Ok(()) => publish(
                        &requested,
                        UpdateState::Installed,
                        "Restart MicaRail to use the new version.",
                    ),
                    Err(error) => publish(&requested, UpdateState::InstallFailed, error.message()),
                }
            });
        if task.is_err() {
            publish(
                &version,
                UpdateState::InstallFailed,
                Failure::Storage.message(),
            );
        }
    });

    let target = window.as_weak();
    editor.on_open_releases(move || {
        let Some(window) = target.upgrade() else {
            return;
        };
        let editor = window.global::<Editor>();
        if window.global::<Theme>().get_simulated()
            || blocked(&status())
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
                    if blocked(&status()) {
                        return;
                    }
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
        let mut local = Version::parse(crate::VERSION).unwrap();
        assert_eq!(result(Ok(Some(local.clone()))).0, UpdateState::Current);
        local.patch += 1;
        assert_eq!(result(Ok(Some(local))).0, UpdateState::Available);
    }
    #[test]
    fn install_gate_blocks_duplicate_requests_and_requires_a_newer_version() {
        let slot = Mutex::new(None);
        let version = Version::parse("9.0.0-beta").unwrap();
        assert!(begin_install(&slot, &version));
        assert!(!begin_install(&slot, &version));
        *slot.lock().unwrap() = Some(InstallStatus {
            state: UpdateState::Installed,
            version: version.to_string(),
            detail: "",
        });
        assert!(!begin_install(&slot, &version));
        *slot.lock().unwrap() = None;
        assert!(!begin_install(
            &slot,
            &Version::parse(crate::VERSION).unwrap()
        ));
    }
}
