use slintlu::{
    dbus::power::Power,
    system::{Backlight, backlight},
};
use std::{fs, path::Path, sync::Mutex};

// Some LED drivers keep returning the old brightness after logind accepted a
// write. Keep that selection across media page lifetimes, scoped to this LED.
struct Selection {
    before: Backlight,
    value: u32,
}

static KEYBOARD: Mutex<Option<Selection>> = Mutex::new(None);

fn reconcile(selected: &mut Option<Selection>, reading: Option<Backlight>) -> (i32, i32, bool) {
    let Some(led) = reading else {
        *selected = None;
        return (-1, 0, false);
    };
    if let Some(s) = selected
        && s.before.name == led.name
        && s.before.max_brightness == led.max_brightness
        && s.before.brightness == led.brightness
        && led.brightness != s.value
    {
        return (s.value as i32, led.max_brightness as i32, true);
    }
    // A confirmed request or a different hardware reading (including zero)
    // takes precedence, as does a replacement keyboard.
    *selected = None;
    (led.brightness as i32, led.max_brightness as i32, false)
}

pub fn keyboard_level() -> (i32, i32, bool) {
    let mut selected = KEYBOARD.lock().unwrap_or_else(|e| e.into_inner());
    reconcile(&mut selected, Light::Keyboard.read())
}

#[derive(Clone, Copy, Debug)]
pub enum Light {
    Display,
    Keyboard,
}

fn keyboard(root: &Path) -> Option<Backlight> {
    let mut entries: Vec<_> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    entries.into_iter().find_map(|dir| {
        let name = dir.file_name()?.to_str()?;
        if name.rsplit(':').next() != Some("kbd_backlight") {
            return None;
        }
        let read = |field: &str| {
            fs::read_to_string(dir.join(field))
                .ok()?
                .trim()
                .parse::<u32>()
                .ok()
        };
        let max_brightness = read("max_brightness")?;
        let brightness = read("brightness")?;
        (max_brightness > 0 && max_brightness <= i32::MAX as u32 && brightness <= max_brightness)
            .then(|| Backlight {
                name: name.into(),
                brightness,
                max_brightness,
            })
    })
}

impl Light {
    fn read(self) -> Option<Backlight> {
        match self {
            Self::Display => backlight(),
            Self::Keyboard => keyboard(Path::new("/sys/class/leds")),
        }
    }

    pub fn display_level() -> i32 {
        Self::Display
            .read()
            .map_or(-1, |light| (light.level() * 100.).round() as i32)
    }

    fn target(self, device: &Backlight, n: i32) -> (&'static str, u32) {
        match self {
            Self::Display => ("backlight", device.raw_for(n.clamp(1, 100) as f32 / 100.)),
            Self::Keyboard => ("leds", n.max(0).unsigned_abs().min(device.max_brightness)),
        }
    }

    pub fn set(self, n: i32) -> bool {
        self.read().is_some_and(|device| {
            let (subsystem, value) = self.target(&device, n);
            let accepted = Power::connect()
                .and_then(|p| p.set_brightness(subsystem, &device.name, value))
                .is_ok();
            if accepted && matches!(self, Self::Keyboard) {
                *KEYBOARD.lock().unwrap_or_else(|e| e.into_inner()) = Some(Selection {
                    before: device,
                    value,
                });
            }
            accepted
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn led(brightness: u32) -> Backlight {
        Backlight {
            name: "test::kbd_backlight".into(),
            brightness,
            max_brightness: 3,
        }
    }

    #[test]
    fn accepted_keyboard_steps_survive_stale_reads_until_the_device_changes() {
        for value in 1..=3 {
            let mut selected = Some(Selection {
                before: led(0),
                value,
            });
            for _ in 0..3 {
                assert_eq!(
                    reconcile(&mut selected, Some(led(0))),
                    (value as i32, 3, true)
                );
            }
            assert_eq!(
                reconcile(&mut selected, Some(led(value))),
                (value as i32, 3, false)
            );
            assert_eq!(reconcile(&mut selected, Some(led(0))), (0, 3, false));
        }
        let mut selected = Some(Selection {
            before: led(2),
            value: 0,
        });
        assert_eq!(reconcile(&mut selected, Some(led(2))), (0, 3, true));
        assert_eq!(reconcile(&mut selected, Some(led(1))), (1, 3, false));
    }

    #[test]
    fn selections_do_not_follow_a_replacement_or_disconnected_device() {
        let mut selected = Some(Selection {
            before: led(0),
            value: 3,
        });
        let other = Backlight {
            name: "other".into(),
            ..led(0)
        };
        assert_eq!(reconcile(&mut selected, Some(other)), (0, 3, false));
        assert_eq!(reconcile(&mut selected, None), (-1, 0, false));
        assert!(selected.is_none());
    }
    #[test]
    fn only_a_keyboard_can_turn_off() {
        let light = Backlight {
            name: "test".into(),
            brightness: 2,
            max_brightness: 3,
        };
        assert_eq!(Light::Display.target(&light, 0), ("backlight", 1));
        assert_eq!(Light::Keyboard.target(&light, -1), ("leds", 0));
        assert_eq!(Light::Keyboard.target(&light, 100), ("leds", 3));
    }

    #[test]
    fn ignores_indicators_and_invalid_levels() {
        let base = std::env::current_dir()
            .unwrap()
            .join(format!("target/led-test-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        for (name, level) in [
            ("input::capslock", "1"),
            ("a::kbd_backlight", "8"),
            ("b::kbd_backlight", "0"),
        ] {
            let path = base.join(name);
            fs::create_dir(&path).unwrap();
            fs::write(path.join("brightness"), level).unwrap();
            fs::write(path.join("max_brightness"), "3").unwrap();
        }
        let device = keyboard(&base).unwrap();
        assert_eq!(device.name, "b::kbd_backlight");
        assert_eq!(device.brightness, 0);
        fs::remove_dir_all(base).unwrap();
    }
}
