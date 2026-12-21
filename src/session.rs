use crate::{Controls, SessionAction};
use slint::ComponentHandle;

fn command(action: SessionAction) -> &'static str {
    match action {
        SessionAction::Suspend => "suspend",
        SessionAction::Reboot => "reboot",
        SessionAction::Poweroff => "poweroff",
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
        window.set_power_busy(true);
        let target = window.as_weak();
        let worker = std::thread::Builder::new()
            .name("session-action".into())
            .spawn(move || {
                let success = std::process::Command::new("systemctl")
                    .args(["--no-ask-password", command(action)])
                    .status()
                    .is_ok_and(|status| status.success());
                let _ = target.upgrade_in_event_loop(move |window| {
                    window.set_power_busy(false);
                    if success {
                        window.invoke_dismiss();
                    } else {
                        window.set_power_message(
                            "Request failed. Check systemd and permissions.".into(),
                        );
                    }
                });
            });
        if worker.is_err() {
            window.set_power_busy(false);
            window.set_power_message("Could not send request".into());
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
        click(244., 48.);
        slint::platform::update_timers_and_animations();
        assert!(centered.get());
        window.set_size(LogicalSize::new(488., 272.));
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
        click(72., 219.);
        assert_eq!(menu.get_power_message(), "Demo only · no command sent");
        menu.set_power_open(false);
        slint::platform::update_timers_and_animations();
        assert!(!centered.get());
    }
}
