//! A one-shot inventory for the About page. No host names, serials or profile paths.
use crate::{Editor, Settings, SystemInfo};
use slint::ComponentHandle;
use std::{fs::File, io::Read};

fn read(path: &str) -> String {
    let mut value = String::new();
    if let Ok(file) = File::open(path) {
        let _ = file.take(128 * 1024).read_to_string(&mut value);
    }
    value
}

fn field<'a>(input: &'a str, key: &str, delimiter: char) -> Option<&'a str> {
    input.lines().find_map(|line| {
        let (name, value) = line.split_once(delimiter)?;
        let value = value.trim().trim_matches(['"', '\'']);
        (name.trim() == key && !value.is_empty()).then_some(value)
    })
}

fn memory(input: &str, key: &str) -> String {
    field(input, key, ':')
        .and_then(|v| v.strip_suffix(" kB"))
        .and_then(|v| v.parse::<u64>().ok())
        .map(|kb| format!("{:.1} GiB", kb as f64 / 1_048_576.0))
        .unwrap_or_default()
}

fn graphics() -> String {
    let mut devices = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(card) = name.to_str().filter(|s| {
                s.strip_prefix("card")
                    .is_some_and(|n| n.parse::<u32>().is_ok())
            }) else {
                continue;
            };
            let info = read(&format!("/sys/class/drm/{card}/device/uevent"));
            if let Some(driver) = field(&info, "DRIVER", '=') {
                let pci = field(&info, "PCI_ID", '=');
                devices
                    .push(pci.map_or_else(|| driver.to_owned(), |id| format!("{driver} ({id})")));
            }
        }
    }
    devices.sort();
    devices.join(", ")
}

#[derive(Default)]
struct Inventory {
    os: String,
    kernel: String,
    compositor: String,
    model: String,
    cpu: String,
    threads: String,
    graphics: String,
    memory: String,
    swap: String,
}

impl Inventory {
    fn collect(demo: bool) -> Self {
        let mut release = read("/etc/os-release");
        if release.is_empty() {
            release = read("/usr/lib/os-release");
        }
        let cpu = read("/proc/cpuinfo");
        let mem = read("/proc/meminfo");
        let vendor = read("/sys/class/dmi/id/sys_vendor");
        let model = read("/sys/class/dmi/id/product_name");
        Self {
            os: field(&release, "PRETTY_NAME", '=')
                .or_else(|| field(&release, "NAME", '='))
                .unwrap_or_default()
                .into(),
            kernel: read("/proc/sys/kernel/osrelease").trim().into(),
            compositor: if demo {
                String::new()
            } else {
                crate::ipc::version().unwrap_or_default()
            },
            model: format!("{} {}", vendor.trim(), model.trim()).trim().into(),
            cpu: field(&cpu, "model name", ':')
                .or_else(|| field(&cpu, "Hardware", ':'))
                .unwrap_or_default()
                .into(),
            threads: std::thread::available_parallelism()
                .map(|n| n.to_string())
                .unwrap_or_default(),
            graphics: graphics(),
            memory: memory(&mem, "MemTotal"),
            swap: memory(&mem, "SwapTotal"),
        }
    }

    fn present(self, output: String) -> SystemInfo {
        SystemInfo {
            os: self.os.into(),
            kernel: self.kernel.into(),
            architecture: std::env::consts::ARCH.into(),
            compositor: self.compositor.into(),
            model: self.model.into(),
            cpu: self.cpu.into(),
            threads: self.threads.into(),
            graphics: self.graphics.into(),
            memory: self.memory.into(),
            swap: self.swap.into(),
            output: output.into(),
        }
    }
}

pub fn bind(window: &Settings, output: String) {
    let target = window.as_weak();
    window.global::<Editor>().on_load_system(move || {
        let Some(window) = target.upgrade() else {
            return;
        };
        let view = window.global::<Editor>();
        if view.get_reading() || view.get_loaded() {
            return;
        }
        view.set_reading(true);
        let demo = window.global::<crate::Theme>().get_simulated();
        let reply = target.clone();
        let output = output.clone();
        if std::thread::Builder::new()
            .name("system-info".into())
            .spawn(move || {
                let info = Inventory::collect(demo);
                let _ = reply.upgrade_in_event_loop(move |window| {
                    let view = window.global::<Editor>();
                    view.set_system(info.present(output));
                    view.set_loaded(true);
                    view.set_reading(false);
                });
            })
            .is_err()
        {
            view.set_reading(false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inventory_handles_quoted_names_and_missing_or_invalid_readings() {
        assert_eq!(
            field(
                "NAME=Example\nPRETTY_NAME=\"Example OS 4\"",
                "PRETTY_NAME",
                '='
            ),
            Some("Example OS 4")
        );
        assert_eq!(
            field(
                "model name\t: Sample CPU\nserial: private",
                "model name",
                ':'
            ),
            Some("Sample CPU")
        );
        assert_eq!(memory("MemTotal:    8388608 kB", "MemTotal"), "8.0 GiB");
        assert_eq!(memory("SwapTotal: 0 kB", "SwapTotal"), "0.0 GiB");
        assert!(memory("MemTotal: bad", "MemTotal").is_empty());
        assert!(memory("", "SwapTotal").is_empty());
    }
}
