use slintlu::{
    dbus::power::Power,
    system::{Backlight, backlight},
};
use std::{fs, path::Path};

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

    pub fn level(self) -> (i32, i32) {
        let Some(light) = self.read() else {
            return (-1, 0);
        };
        match self {
            Self::Display => ((light.level() * 100.).round() as i32, 100),
            Self::Keyboard => (light.brightness as i32, light.max_brightness as i32),
        }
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
            Power::connect()
                .and_then(|p| p.set_brightness(subsystem, &device.name, value))
                .is_ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
