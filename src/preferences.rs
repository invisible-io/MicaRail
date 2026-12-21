use crate::{Result, config::Config};
use std::{
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use toml_edit::DocumentMut;

pub fn default_profile() -> Result<PathBuf> {
    let dir = config_root(
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
    )
    .ok_or("Set XDG_CONFIG_HOME or HOME, or use --config FILE or --session")?;
    initialize(&dir.join("micarail"))
}

fn config_root(xdg: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg.filter(|p| p.is_absolute())
        .or_else(|| home.filter(|p| p.is_absolute()).map(|p| p.join(".config")))
}

fn initialize(directory: &Path) -> Result<PathBuf> {
    fs::create_dir_all(directory)?;
    let path = directory.join("config.toml");
    if path.try_exists()? {
        return Ok(path);
    }
    // Publish a complete file without replacing a profile created by another instance.
    let temp = directory.join(format!(".initial-{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(crate::config::DEFAULT.as_bytes())?;
        file.sync_all()?;
        match fs::hard_link(&temp, &path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            other => other,
        }
    })();
    fs::remove_file(temp)?;
    result?;
    Ok(path)
}

pub struct Preferences {
    pub config: Config,
    source: String,
}

impl Preferences {
    pub fn load(path: Option<&Path>) -> Result<Self> {
        let source = match path {
            Some(path) => fs::read_to_string(path)?,
            None => crate::config::DEFAULT.to_owned(),
        };
        Ok(Self {
            config: Config::parse(&source)?,
            source,
        })
    }

    fn edited(&self, next: &Config) -> Result<String> {
        next.validate()?;
        let mut document = self.source.parse::<DocumentMut>()?;
        let original = toml::Table::try_from(Config::parse(&self.source)?)?;
        let changes = toml::to_string(next)?.parse::<DocumentMut>()?;
        let updated = toml::Table::try_from(next)?;
        for key in original.keys().filter(|key| !updated.contains_key(*key)) {
            document.remove(key);
        }
        for (key, value) in updated {
            if original.get(&key) == Some(&value) {
                continue;
            }
            let mut item = changes[&key].clone();
            if let Some(old) = document.get(&key).and_then(|i| i.as_value())
                && let Some(new) = item.as_value_mut()
            {
                *new.decor_mut() = old.decor().clone();
            }
            document[&key] = item;
        }
        let text = document.to_string();
        if Config::parse(&text)? != *next {
            return Err("Cannot round-trip settings".into());
        }
        Ok(text)
    }

    pub fn save_city(
        &mut self,
        path: Option<&Path>,
        city: String,
        place: Option<crate::weather::Place>,
    ) -> Result<()> {
        self.save_field(path, |config| {
            // The active city lives in weather_place for compatibility with older profiles.
            if let Some(old) = &config.weather_place
                && !city.is_empty()
                && old.name_matches(&config.weather_city)
                && !config.saved_cities.contains(old)
            {
                config.saved_cities.insert(0, old.clone());
            }
            config.saved_cities.retain(|p| {
                Some(p) != place.as_ref()
                    && !(city.is_empty() && Some(p) == config.weather_place.as_ref())
            });
            config.weather_city.clone_from(&city);
            config.weather_place.clone_from(&place);
        })
    }

    /// Persist only the favorites. Palette changes from quick controls stay session-local.
    pub fn save_pins(&mut self, path: Option<&Path>, pins: Vec<String>) -> Result<()> {
        self.save_field(path, |config| config.pinned_apps.clone_from(&pins))
    }

    fn save_field(&mut self, path: Option<&Path>, update: impl Fn(&mut Config)) -> Result<()> {
        let mut saved = Config::parse(&self.source)?;
        update(&mut saved);
        let mut live = self.config.clone();
        update(&mut live);
        self.save(path, saved)?;
        self.config = live;
        Ok(())
    }

    pub fn save(&mut self, path: Option<&Path>, next: Config) -> Result<()> {
        let text = self.edited(&next)?;
        if let Some(path) = path {
            let metadata = fs::symlink_metadata(path)?;
            if !metadata.is_file() || metadata.permissions().readonly() {
                return Err("Choose a writable regular TOML file".into());
            }
            let temp = path.with_file_name(format!(".micarail-{}.tmp", std::process::id()));
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(metadata.permissions().mode() & 0o777)
                .open(&temp)?;
            let mut write = || -> Result<()> {
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
                if fs::read_to_string(path)? != self.source {
                    return Err("File changed. Cancel and reload before saving.".into());
                }
                fs::rename(&temp, path)?;
                Ok(())
            };
            if let Err(e) = write() {
                let _ = fs::remove_file(temp);
                return Err(e);
            }
        }
        self.source = text;
        self.config = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_profile_uses_absolute_xdg_and_preserves_existing_content() -> Result<()> {
        let home = std::env::current_dir()?.join(format!("target/config-{}", std::process::id()));
        let xdg = home.join("xdg");
        assert_eq!(config_root(Some(xdg.clone()), None), Some(xdg.clone()));
        assert_eq!(
            config_root(Some("relative".into()), Some(home.clone())),
            Some(home.join(".config"))
        );
        assert!(config_root(None, None).is_none());
        let path = initialize(&xdg)?;
        let mut prefs = Preferences::load(Some(&path))?;
        let mut changed = prefs.config.clone();
        changed.light = true;
        prefs.save(Some(&path), changed.clone())?;
        assert_eq!(Preferences::load(Some(&initialize(&xdg)?))?.config, changed);
        fs::remove_dir_all(home)?;
        Ok(())
    }

    #[test]
    fn weather_does_not_save_unrelated_live_changes() -> Result<()> {
        let mut prefs = Preferences::load(None)?;
        prefs.config.light = true;
        prefs.save_city(None, "İstanbul".into(), None)?;
        let stored = Config::parse(&prefs.source)?;
        assert_eq!(stored.weather_city, "İstanbul");
        assert!(!stored.light && prefs.config.light);
        assert!(prefs.save_city(None, "a".repeat(81), None).is_err());
        assert_eq!(prefs.config.weather_city, stored.weather_city);
        prefs.save_city(None, String::new(), None)?;
        assert!(Config::parse(&prefs.source)?.weather_city.is_empty());
        Ok(())
    }

    #[test]
    fn saving_pins_keeps_the_session_palette_out_of_the_file() -> Result<()> {
        let mut prefs = Preferences::load(None)?;
        prefs.config.light = true;
        prefs.save_pins(None, vec!["editor.desktop".into()])?;
        let disk = Config::parse(&prefs.source)?;
        assert_eq!(disk.pinned_apps, ["editor.desktop"]);
        assert!(prefs.config.light && !disk.light);
        assert!(
            prefs
                .save_pins(None, vec!["../bad.desktop".into()])
                .is_err()
        );
        assert_eq!(prefs.config.pinned_apps, disk.pinned_apps);
        Ok(())
    }
    #[test]
    fn save_preserves_comments_and_rejects_external_changes() -> Result<()> {
        let path =
            std::env::current_dir()?.join(format!("target/test-{}.toml", std::process::id()));
        fs::create_dir_all(path.parent().unwrap())?;
        let source = crate::config::DEFAULT.replace("height = 40", "height = 40 # logical pixels");
        fs::File::create_new(&path)?.write_all(source.as_bytes())?;
        let mut prefs = Preferences::load(Some(&path))?;
        // Quick controls have already changed the in-memory palette.
        prefs.config.light = true;
        let mut next = prefs.config.clone();
        next.height = 46;
        next.twelve_hour = true;
        prefs.save(Some(&path), next.clone())?;
        assert!(fs::read_to_string(&path)?.contains("46 # logical pixels"));
        assert_eq!(Preferences::load(Some(&path))?.config, next);
        fs::write(&path, "external edit")?;
        next.height = 48;
        assert!(prefs.save(Some(&path), next).is_err());
        assert_eq!(prefs.config.height, 46);
        assert_eq!(fs::read_to_string(&path)?, "external edit");
        fs::remove_file(path)?;
        Ok(())
    }
}
