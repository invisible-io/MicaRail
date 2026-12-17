//! Linux system readings. No compositor or UI dependencies.
use std::{
    fs,
    io::{self, BufRead},
    path::Path,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use crate::config::{Config, Widget};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Readings {
    pub cpu: Option<u8>,
    pub memory: Option<u8>,
    pub battery: Option<(u8, bool)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Cpu {
    busy: u64,
    idle: u64,
}

fn percent(part: u64, total: u64) -> Option<u8> {
    (total > 0 && part <= total)
        .then(|| ((u128::from(part) * 100 + u128::from(total) / 2) / u128::from(total)) as u8)
}

impl Cpu {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        if fields.next()? != "cpu" {
            return None;
        }
        // Guest time is already included in user and nice time.
        let mut ticks = [0u64; 8];
        for tick in &mut ticks {
            *tick = fields.next()?.parse().ok()?;
        }
        let [user, nice, system, idle, wait, irq, softirq, steal] = ticks;
        Some(Self {
            busy: [user, nice, system, irq, softirq, steal]
                .into_iter()
                .try_fold(0u64, u64::checked_add)?,
            idle: idle.checked_add(wait)?,
        })
    }

    fn usage(self, previous: Self) -> Option<u8> {
        let busy = self.busy.checked_sub(previous.busy)?;
        let idle = self.idle.checked_sub(previous.idle)?;
        percent(busy, busy.checked_add(idle)?)
    }
}

fn cpu() -> Option<Cpu> {
    let file = fs::File::open("/proc/stat").ok()?;
    Cpu::parse(&io::BufReader::new(file).lines().next()?.ok()?)
}

fn memory(info: &str) -> Option<u8> {
    let kib = |key| {
        info.lines().find_map(|line| {
            let mut fields = line.strip_prefix(key)?.split_whitespace();
            let value = fields.next()?.parse::<u64>().ok()?;
            (fields.next()? == "kB").then_some(value)
        })
    };
    let total = kib("MemTotal:")?;
    percent(total.checked_sub(kib("MemAvailable:")?)?, total)
}

fn battery(root: &Path) -> Option<(u8, bool)> {
    let mut supplies: Vec<_> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    supplies.sort();
    supplies.into_iter().find_map(|path| {
        let read = |key: &str| fs::read_to_string(path.join(key)).ok();
        if read("type")?.trim() != "Battery"
            || read("scope").is_some_and(|s| s.trim() == "Device")
            || read("present").is_some_and(|s| s.trim() == "0")
        {
            return None;
        }
        let level = read("capacity")?.trim().parse::<u8>().ok()?;
        (level <= 100).then(|| {
            (
                level,
                read("status").is_some_and(|s| s.trim() == "Charging"),
            )
        })
    })
}

// Dropping the sender wakes the sampler immediately, including while it waits for a battery refresh.
pub struct Monitor {
    _stop: mpsc::Sender<()>,
}

impl Monitor {
    pub fn start(c: &Config, send: impl Fn(Readings) + Send + 'static) -> io::Result<Self> {
        let (stop, receiver) = mpsc::channel();
        let cpu_enabled = c.enabled(Widget::Cpu);
        let memory_enabled = c.enabled(Widget::Memory);
        let battery_enabled = c.enabled(Widget::Battery);
        let interval = Duration::from_secs(if cpu_enabled || memory_enabled { 2 } else { 30 });
        thread::Builder::new()
            .name("system-readings".into())
            .spawn(move || {
                let mut last_cpu = None;
                let mut last_battery = None;
                let mut readings = Readings::default();
                let mut previous = None;
                loop {
                    if cpu_enabled {
                        let now = cpu();
                        readings.cpu = now.zip(last_cpu).and_then(|(a, b)| a.usage(b));
                        last_cpu = now;
                    }
                    if memory_enabled {
                        readings.memory = fs::read_to_string("/proc/meminfo")
                            .ok()
                            .and_then(|info| memory(&info));
                    }
                    if battery_enabled
                        && last_battery
                            .is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(30))
                    {
                        readings.battery = battery(Path::new("/sys/class/power_supply"));
                        last_battery = Some(Instant::now());
                    }
                    if previous != Some(readings) {
                        send(readings);
                        previous = Some(readings);
                    }
                    if receiver.recv_timeout(interval) != Err(RecvTimeoutError::Timeout) {
                        break;
                    }
                }
            })?;
        Ok(Self { _stop: stop })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_uses_deltas_and_excludes_guests() {
        let a = Cpu::parse("cpu  10 1 4 25 4 2 0 1 0 0").unwrap();
        let b = Cpu::parse("cpu  12 1 4 30 5 2 0 1 2 0").unwrap();
        assert_eq!(b.usage(a), Some(25));
        assert_eq!(a.usage(b), None);
        assert_eq!(a.usage(a), None);
        assert_eq!(Cpu::parse("cpu0 1 2 3 4 5 6 7 8"), None);
        assert_eq!(Cpu::parse("cpu 0 0 0"), None);
    }

    #[test]
    fn memory_counts_reclaimable_cache_as_available() {
        assert_eq!(
            memory("MemTotal: 1000 kB\nMemFree: 1 kB\nMemAvailable: 611 kB"),
            Some(39)
        );
        assert_eq!(memory("MemTotal: 0 kB\nMemAvailable: 0 kB"), None);
        assert_eq!(memory("MemTotal: 2 kB\nMemAvailable: 9 kB"), None);
        assert_eq!(memory("MemFree: 1 kB"), None);
    }

    #[test]
    fn power_supply_ignores_peripherals_and_missing_values() -> io::Result<()> {
        let dir = Path::new("target").join(format!("power-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        for name in ["A", "B"] {
            let path = dir.join(name);
            fs::create_dir(&path)?;
            fs::write(path.join("type"), "Battery\n")?;
            fs::write(path.join("capacity"), "83\n")?;
        }
        fs::write(dir.join("A/scope"), "Device\n")?;
        fs::write(dir.join("B/status"), "Charging\n")?;
        assert_eq!(battery(&dir), Some((83, true)));
        fs::write(dir.join("B/capacity"), "101\n")?;
        assert_eq!(battery(&dir), None);
        fs::remove_dir_all(dir)
    }
}
