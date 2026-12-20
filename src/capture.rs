use crate::{Controls, Result};
use slint::ComponentHandle;
use std::{
    fs,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn capture(folder: &Path, area: bool, output: &str) -> Result<String> {
    if !folder.is_absolute() || !folder.is_dir() {
        return Err("Choose an existing folder".into());
    }
    let mut grim = Command::new("grim");
    if area {
        let selection = Command::new("slurp").stderr(Stdio::null()).output()?;
        let geometry = std::str::from_utf8(&selection.stdout)?.trim();
        if !selection.status.success() || geometry.is_empty() {
            return Ok("Selection cancelled".into());
        }
        grim.args(["-g", geometry]);
    } else {
        grim.args(["-o", output]);
    }
    let name = chrono::Local::now()
        .format("MicaRail-%Y%m%d-%H%M%S-%3f.png")
        .to_string();
    let path = folder.join(&name);
    let file = fs::OpenOptions::new()
        .create_new(true)
        .mode(0o600)
        .write(true)
        .open(&path)?;
    // Send PNG bytes directly to a new file, avoiding a full-size in-process copy.
    let result = grim
        .arg("-")
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(Stdio::null())
        .status();
    if !result.is_ok_and(|s| s.success()) || fs::metadata(&path)?.len() == 0 {
        let _ = fs::remove_file(path);
        return Err("Capture failed".into());
    }
    Ok(format!("Saved {name}"))
}

pub fn bind(window: &Controls, demo: bool) -> Result<()> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let pictures = home.join("Pictures");
    let folder = if pictures.is_dir() { pictures } else { home };
    window.set_folder(folder.to_string_lossy().as_ref().into());
    let layer = slintlu::window_for(window.window()).ok_or("Missing controls layer")?;
    let slintlu::SurfaceRole::Layer(role) = layer.role() else {
        return Err("Expected controls layer".into());
    };
    let output = slintlu::outputs()
        .into_iter()
        .find(|o| Some(o.id) == role.output)
        .ok_or("Missing capture output")?
        .name;
    let weak = window.as_weak();
    window.on_capture_opened(move |opened| {
        if let Some(window) = weak.upgrade()
            && let Some(layer) = slintlu::window_for(window.window())
        {
            let mut role = role.clone();
            role.keyboard = if opened {
                slintlu::KeyboardMode::OnDemand
            } else {
                slintlu::KeyboardMode::None
            };
            layer.set_role(slintlu::SurfaceRole::Layer(role));
        }
    });
    let weak = window.as_weak();
    window.on_capture(move |area, folder| {
        let Some(window) = weak.upgrade() else { return };
        if demo || window.get_capturing() {
            return;
        }
        let path = PathBuf::from(folder.as_str());
        if !path.is_absolute() || !path.is_dir() {
            window.set_capture_status("Choose an existing folder with an absolute path".into());
            return;
        }
        if window.hide().is_err() {
            window.set_capture_status("Could not hide controls".into());
            return;
        }
        window.set_capturing(true);
        let target = window.as_weak();
        let output = output.clone();
        let start = std::thread::Builder::new()
            .name("screen-capture".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(240));
                let message = capture(&path, area, &output)
                    .unwrap_or_else(|_| "Check grim, slurp and destination permissions".into());
                let _ = target.upgrade_in_event_loop(move |window| {
                    window.set_capturing(false);
                    window.set_capture_status(message.into());
                    if window.show().is_err() {
                        eprintln!("Could not restore controls");
                    }
                });
            });
        if start.is_err() {
            window.set_capturing(false);
            window.set_capture_status("Could not start capture".into());
            let _ = window.show();
        }
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn rejects_relative_destination_before_capture() {
        assert!(super::capture(std::path::Path::new("relative"), false, "").is_err());
    }
}
