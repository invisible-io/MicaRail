//! A one-shot inventory for the About page. No host names, serials or profile paths.
use crate::{Editor, Settings, SystemInfo};
use slint::ComponentHandle;
use std::{fs::File, io::Read};

const MAX_ATTRIBUTE: u64 = 128 * 1024;
fn read(path: &str) -> String {
    let mut value = String::new();
    if let Ok(file) = File::open(path) {
        let _ = file.take(MAX_ATTRIBUTE).read_to_string(&mut value);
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

// Distinguish repeated core numbers on different CPU packages. Anonymous
// cores (e.g. on ARM) cannot be counted reliably from logical processors.
fn cores(cpu: &str) -> String {
    if cpu.len() as u64 >= MAX_ATTRIBUTE {
        return String::new();
    }
    let ids = cpu
        .split("\n\n")
        .filter_map(|block| {
            Some((
                field(block, "physical id", ':')?,
                field(block, "core id", ':')?,
            ))
        })
        .collect::<std::collections::HashSet<_>>();
    if ids.is_empty() {
        String::new()
    } else {
        ids.len().to_string()
    }
}

#[derive(Default)]
struct Adapter {
    model: String,
    pci: String,
    driver: String,
    vram: String,
}

fn pci_name<'a>(database: &'a str, id: &str) -> Option<&'a str> {
    let (vendor, device) = id.split_once(':')?;
    let mut matched = false;
    for line in database.lines() {
        if line.starts_with('#') || line.is_empty() || line.starts_with("\t\t") {
            continue;
        }
        let Some((key, name)) = line.trim_start().split_once(char::is_whitespace) else {
            continue;
        };
        if !line.starts_with('\t') {
            if matched {
                break;
            }
            matched = key.eq_ignore_ascii_case(vendor);
        } else if matched && key.eq_ignore_ascii_case(device) {
            return Some(name.trim()).filter(|s| !s.is_empty());
        }
    }
    None
}

fn pci_database() -> String {
    for path in [
        "/usr/share/hwdata/pci.ids",
        "/usr/share/misc/pci.ids",
        "/usr/share/pci.ids",
    ] {
        let mut bytes = Vec::new();
        if let Ok(file) = File::open(path)
            && file.take(8 * 1024 * 1024).read_to_end(&mut bytes).is_ok()
            && !bytes.is_empty()
        {
            return String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    String::new()
}

fn adapter(info: &str, product: &str, bytes: &str, database: &str) -> Adapter {
    let pci = field(info, "PCI_ID", '=').unwrap_or_default();
    let model = if product.trim().is_empty() {
        pci_name(database, pci).unwrap_or_default()
    } else {
        product.trim()
    };
    Adapter {
        pci: pci.into(),
        model: model.into(),
        driver: field(info, "DRIVER", '=').unwrap_or_default().into(),
        vram: bytes
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| format!("{:.1} GiB", n as f64 / 1_073_741_824.))
            .unwrap_or_default(),
    }
}

fn graphics() -> Vec<Adapter> {
    // A card can be present without an active DRM driver (hybrid graphics).
    // Deduplicate by device path, not PCI ID: two cards can be identical.
    let mut devices = std::collections::BTreeSet::new();
    if let Ok(entries) = std::fs::read_dir("/sys/bus/pci/devices") {
        for entry in entries.flatten() {
            if let Ok(path) = entry.path().canonicalize()
                && read(&format!("{}/class", path.display())).starts_with("0x03")
            {
                devices.insert(path);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .and_then(|s| s.strip_prefix("card"))
                .is_some_and(|n| n.parse::<u32>().is_ok())
                && let Ok(path) = entry.path().join("device").canonicalize()
            {
                devices.insert(path);
            }
        }
    }
    let database = pci_database();
    devices
        .iter()
        .map(|path| {
            let attribute = |name| read(&format!("{}/{name}", path.display()));
            adapter(
                &attribute("uevent"),
                &attribute("product_name"),
                &attribute("mem_info_vram_total"),
                &database,
            )
        })
        .collect()
}

#[derive(Default)]
struct Inventory {
    os: String,
    kernel: String,
    compositor: String,
    model: String,
    cpu: String,
    threads: String,
    graphics: Vec<Adapter>,
    cores: String,
    board: String,
    available: String,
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
            cores: cores(&cpu),
            board: read("/sys/class/dmi/id/board_name").trim().into(),
            available: memory(&mem, "MemAvailable"),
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
            cores: self.cores.into(),
            board: self.board.into(),
            available: self.available.into(),
            graphics: slint::ModelRc::new(slint::VecModel::from(
                self.graphics
                    .into_iter()
                    .map(|gpu| crate::GraphicsCard {
                        model: gpu.model.into(),
                        driver: gpu.driver.into(),
                        pci: gpu.pci.into(),
                        vram: gpu.vram.into(),
                    })
                    .collect::<Vec<_>>(),
            )),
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
    fn resolves_models_within_the_right_vendor_and_preserves_unknown_cards() {
        let ids = "aaaa  One\n\t1234  Wrong\nbbbb  Two\n\t0000  Other\n\t\t1234  subsystem\n\t1234  Model B [Example GPU]\ncccc  Three\n\t5678  Another";
        let gpu = adapter("DRIVER=sample\nPCI_ID=BBBB:1234", "", "4294967296\n", ids);
        assert_eq!(gpu.model, "Model B [Example GPU]");
        assert_eq!(gpu.driver, "sample");
        assert_eq!(gpu.vram, "4.0 GiB");
        assert_eq!(pci_name(ids, "bbbb:5678"), None);
        let unknown = adapter("PCI_ID=bbbb:FFFF", "", "0", ids);
        assert_eq!(unknown.pci, "bbbb:FFFF");
        assert!(unknown.model.is_empty() && unknown.driver.is_empty() && unknown.vram.is_empty());
        assert_eq!(adapter("", "Integrated\n", "bad", "").model, "Integrated");
    }

    #[test]
    fn counts_physical_cores_without_counting_siblings_twice() {
        let core = "physical id: 0\ncore id: 2";
        assert_eq!(
            cores(&format!("{core}\n\n{core}\n\nphysical id: 1\ncore id: 2")),
            "2"
        );
        assert!(cores("processor: 0").is_empty());
    }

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
