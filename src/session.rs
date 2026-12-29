use crate::{Controls, SessionAction};
use slint::ComponentHandle;
use std::process::Command;

fn system_request(args: &[&str]) -> bool {
    Command::new("systemctl")
        .arg("--no-ask-password")
        .args(args)
        .status()
        .is_ok_and(|status| status.success())
}

fn logind_lock() -> bool {
    if !Command::new("loginctl")
        .args(["--no-ask-password", "lock-session"])
        .status()
        .is_ok_and(|status| status.success())
    {
        return false;
    }
    // logind can accept the signal even when no locker is listening.
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if Command::new("loginctl")
            .args(["show-session", "self", "-p", "LockedHint", "--value"])
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"yes")
        {
            return true;
        }
    }
    false
}

// swaylock detaches only after the compositor confirms the lock. Never
// substitute an ordinary layer or ask the shell to authenticate a password.
pub fn lock_screen() -> crate::Result<()> {
    use std::{fs, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf};
    let dir =
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("Missing runtime directory")?);
    if !dir.is_absolute() {
        return Err("Invalid runtime directory".into());
    }
    let path = dir.join(format!("micarail-lock-{}.png", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)?;
    let result = file
        .write_all(include_bytes!("../assets/inlet.png"))
        .and_then(|()| {
            Command::new("swaylock")
                .args([
                    "--config",
                    "/dev/null",
                    "--daemonize",
                    "--ignore-empty-password",
                    "--show-keyboard-layout",
                    "--indicator-caps-lock",
                    "--color",
                    "08172e",
                    "--inside-color",
                    "0e2036f7",
                    "--ring-color",
                    "93d9ff",
                    "--key-hl-color",
                    "ffceaa",
                    "--ring-ver-color",
                    "93d9ff",
                    "--inside-ver-color",
                    "122432",
                    "--ring-wrong-color",
                    "ff876e",
                    "--inside-wrong-color",
                    "402034",
                    "--text-color",
                    "f0f8ff",
                    "--text-ver-color",
                    "f0f8ff",
                    "--text-wrong-color",
                    "ffdfd0",
                    "--line-uses-inside",
                    "--indicator-radius",
                    "82",
                    "--indicator-thickness",
                    "5",
                    "--image",
                ])
                .arg(&path)
                .status()
        });
    let _ = fs::remove_file(path);
    if !result?.success() {
        return Err("swaylock did not confirm the lock".into());
    }
    Ok(())
}

fn perform(action: SessionAction) -> bool {
    match action {
        SessionAction::Suspend => system_request(&["suspend"]),
        SessionAction::Reboot => system_request(&["reboot"]),
        SessionAction::Poweroff => system_request(&["poweroff"]),
        SessionAction::Firmware => system_request(&["--firmware-setup", "reboot"]),
        SessionAction::Lock => logind_lock() || lock_screen().is_ok(),
        SessionAction::Logout => crate::ipc::quit_session().is_ok(),
    }
}

pub fn bind(window: &Controls, demo: bool) {
    if demo {
        window.set_power_message("Demo mode · power actions are disabled".into());
    }
    let weak = window.as_weak();
    window.on_power(move |action| {
        let Some(window) = weak.upgrade() else { return };
        if demo {
            window.set_power_message("Demo only · no command sent".into());
            return;
        }
        if window.get_power_busy() {
            return;
        }
        window.set_power_error(Default::default());
        window.set_power_busy(true);
        let target = window.as_weak();
        let worker = std::thread::Builder::new()
            .name("session-action".into())
            .spawn(move || {
                let success = perform(action);
                let _ = target.upgrade_in_event_loop(move |window| {
                    window.set_power_busy(false);
                    if success {
                        window.invoke_dismiss();
                    } else {
                        let error = match action {
                            SessionAction::Lock => "Lock not confirmed. Check your screen locker.",
                            SessionAction::Logout => "Could not end the Niri session.",
                            SessionAction::Firmware => "Check UEFI support and permissions.",
                            _ => "Request failed. Check systemd and permissions.",
                        };
                        window.set_power_error(error.into());
                    }
                });
            });
        if worker.is_err() {
            window.set_power_busy(false);
            window.set_power_error("Could not send request".into());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };

    #[test]
    fn power_requires_confirmation_and_demo_stays_inert() {
        let window = crate::popup::test_window();
        let menu = Controls::new().unwrap();
        bind(&menu, true);
        let centered = std::rc::Rc::new(std::cell::Cell::new(false));
        let flag = centered.clone();
        menu.on_center_sheet(move |active| flag.set(active));
        menu.show().unwrap();
        window.set_size(LogicalSize::new(400., 400.));
        let click = |x, y| {
            let position = LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        };
        let initial = menu.get_power_message();
        click(220., 48.);
        slint::platform::update_timers_and_animations();
        assert!(centered.get());
        window.set_size(LogicalSize::new(488., 360.));
        window.dispatch_event(WindowEvent::KeyPressed { text: "2".into() });
        assert_eq!(menu.get_pending_power(), 1);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        });
        click(400., 140.);
        assert_eq!(menu.get_pending_power(), 2);
        click(400., 140.);
        assert_eq!(menu.get_power_message(), initial);
        click(200., 200.);
        assert_eq!(menu.get_power_message(), initial);
        click(365., 310.);
        assert_eq!(menu.get_power_message(), "Demo only · no command sent");
        menu.set_power_open(false);
        slint::platform::update_timers_and_animations();
        assert!(!centered.get());
    }
}

#[test]
fn review_each_power_action() {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let menu = Controls::new().unwrap();
    bind(&menu, true);
    let mut config = crate::Config::parse(crate::config::DEFAULT).unwrap();
    config.motion = false;
    config.locale = crate::clock::Locale::Ru;
    config.apply_colors(menu.global::<crate::Theme>());
    menu.set_power_open(true);
    menu.set_time("22:08".into());
    menu.show().unwrap();
    window.set_size(LogicalSize::new(488., 360.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let recorded = calls.clone();
    menu.on_power(move |action| recorded.borrow_mut().push(action));
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    let actions = [
        SessionAction::Suspend,
        SessionAction::Reboot,
        SessionAction::Poweroff,
        SessionAction::Lock,
        SessionAction::Logout,
        SessionAction::Firmware,
    ];
    for (i, action) in actions.into_iter().enumerate() {
        let x = 89. + (i % 3) as f32 * 155.;
        let y = 110. + (i / 3) as f32 * 111.;
        window.dispatch_event(WindowEvent::KeyPressed {
            text: (i + 1).to_string().into(),
        });
        assert_eq!(menu.get_pending_power(), i as i32);
        window.dispatch_event(WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        });
        assert_eq!(menu.get_pending_power(), -1);
        click(x, y);
        click(x, y);
        assert!(calls.borrow().is_empty());
        click(365., 310.);
        assert_eq!(*calls.borrow(), [action]);
        calls.borrow_mut().clear();
        menu.set_power_busy(true);
        click(365., 310.);
        assert!(calls.borrow().is_empty());
        menu.set_power_busy(false);
        menu.set_power_error("Could not send request".into());
        click(120., 310.);
        slint::platform::update_timers_and_animations();
        assert!(menu.get_power_error().is_empty());
        assert_eq!(menu.get_pending_power(), -1);
    }
}
