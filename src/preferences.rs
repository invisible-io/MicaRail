use crate::{Result, config::Config};
use std::{
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};
use toml_edit::DocumentMut;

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
        for (key, value) in toml::Table::try_from(next)? {
            if original.get(&key) == Some(&value) {
                continue;
            }
            let mut item = changes[&key].clone();
            if let Some(old) = document.get(&key).and_then(|i| i.as_value()) {
                *item.as_value_mut().unwrap().decor_mut() = old.decor().clone();
            }
            document[&key] = item;
        }
        let text = document.to_string();
        if Config::parse(&text)? != *next {
            return Err("Cannot round-trip settings".into());
        }
        Ok(text)
    }

    /// Persist only the favorites. Palette changes from quick controls stay session-local.
    pub fn save_pins(&mut self, path: Option<&Path>, pins: Vec<String>) -> Result<()> {
        let mut saved = Config::parse(&self.source)?;
        saved.pinned_apps = pins.clone();
        let mut live = self.config.clone();
        live.pinned_apps = pins;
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
