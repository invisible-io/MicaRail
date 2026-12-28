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
    pub frequency_khz: Option<u64>,
    pub temperature_mc: Option<i32>,
    pub memory: Option<Memory>,
    pub battery: Option<Battery>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Memory {
    pub usage: u8,
    pub used_kib: u64,
    pub available_kib: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Charging,
    Discharging,
    Full,
    Idle,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
    pub level: u8,
    pub status: Status,
    pub health: Option<u8>,
    pub microwatts: Option<u64>,
    pub seconds: Option<u64>,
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

fn number(path: &Path) -> Option<i64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn average(values: impl Iterator<Item = u64>) -> Option<u64> {
    let (sum, count) = values
        .filter(|&v| v > 0)
        .fold((0u128, 0), |(sum, n), v| (sum + u128::from(v), n + 1));
    sum.checked_div(count).map(|v| v as u64)
}

fn frequency(root: &Path, cpuinfo: &Path) -> Option<u64> {
    let policies = fs::read_dir(root).into_iter().flatten().flatten();
    average(policies.filter_map(|entry| {
        let khz = number(&entry.path().join("scaling_cur_freq"))?;
        u64::try_from(khz).ok()
    }))
    .or_else(|| {
        let info = fs::read_to_string(cpuinfo).ok()?;
        average(info.lines().filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.trim() != "cpu MHz" {
                return None;
            }
            let mhz = value.trim().parse::<f64>().ok()?;
            mhz.is_finite().then(|| (mhz * 1000.).round() as u64)
        }))
    })
}

// Only CPU-specific sensors qualify. Other thermal zones can be a GPU or a battery.
fn temperature(hwmon: &Path, thermal: &Path) -> Option<i32> {
    let read = |path: &Path| {
        number(path)
            .filter(|v| (-50_000..=150_000).contains(v))
            .map(|v| v as i32)
    };
    fs::read_dir(hwmon)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = fs::read_to_string(path.join("name")).ok()?;
            match name.trim() {
                "k10temp"
                    if fs::read_to_string(path.join("temp2_label"))
                        .is_ok_and(|s| s.trim() == "Tdie") =>
                {
                    read(&path.join("temp2_input")).or_else(|| read(&path.join("temp1_input")))
                }
                "coretemp" | "k10temp" | "zenpower" | "cpu_thermal" => {
                    read(&path.join("temp1_input"))
                }
                _ => None,
            }
        })
        .max()
        .or_else(|| {
            fs::read_dir(thermal)
                .ok()?
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    let kind = fs::read_to_string(path.join("type")).ok()?;
                    match kind.trim() {
                        "x86_pkg_temp" | "cpu-thermal" | "cpu_thermal" | "cpu" => {
                            read(&path.join("temp"))
                        }
                        _ => None,
                    }
                })
                .max()
        })
}

fn memory(info: &str) -> Option<Memory> {
    let kib = |key| {
        info.lines().find_map(|line| {
            let mut fields = line.strip_prefix(key)?.split_whitespace();
            let value = fields.next()?.parse::<u64>().ok()?;
            (fields.next()? == "kB").then_some(value)
        })
    };
    let total = kib("MemTotal:")?;
    let available_kib = kib("MemAvailable:")?;
    let used_kib = total.checked_sub(available_kib)?;
    Some(Memory {
        usage: percent(used_kib, total)?,
        used_kib,
        available_kib,
    })
}

fn battery(root: &Path) -> Option<Battery> {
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
        if level > 100 {
            return None;
        }
        let status = match read("status").as_deref().map(str::trim) {
            Some("Charging") => Status::Charging,
            Some("Discharging") => Status::Discharging,
            Some("Full") => Status::Full,
            Some("Not charging") => Status::Idle,
            _ => Status::Unknown,
        };
        let value = |key: &str| u64::try_from(number(&path.join(key))?).ok();
        let rate = |key: &str| Some(number(&path.join(key))?.unsigned_abs()).filter(|&v| v > 0);
        // Compare like units. A new pack can slightly exceed its design rating.
        let health = |full, design| {
            let capacity = value(full).filter(|&v| v > 0)?;
            let rated = value(design)?;
            percent(capacity.min(rated), rated)
        };
        let current = rate("current_now");
        let microwatts = rate("power_now").or_else(|| {
            current?
                .checked_mul(value("voltage_now")?)?
                .checked_div(1_000_000)
                .filter(|&v| v > 0)
        });
        // Prefer the driver's estimate. Pair µWh with µW and µAh with µA.
        let estimate = |now, full, rate: Option<u64>| {
            let remaining = match status {
                Status::Charging => value(full)?.checked_sub(value(now)?)?,
                Status::Discharging => value(now)?,
                _ => return None,
            };
            remaining
                .checked_mul(3600)?
                .checked_div(rate?)
                .filter(|&v| v > 0)
        };
        let seconds = match status {
            Status::Charging => value("time_to_full_now")
                .filter(|&v| v > 0)
                .or_else(|| value("time_to_full_avg")),
            Status::Discharging => value("time_to_empty_now")
                .filter(|&v| v > 0)
                .or_else(|| value("time_to_empty_avg")),
            _ => None,
        }
        .filter(|&v| v > 0)
        .or_else(|| estimate("energy_now", "energy_full", microwatts))
        .or_else(|| estimate("charge_now", "charge_full", current));
        Some(Battery {
            level,
            status,
            health: health("energy_full", "energy_full_design")
                .or_else(|| health("charge_full", "charge_full_design")),
            microwatts,
            seconds,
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
                        readings.frequency_khz = frequency(
                            Path::new("/sys/devices/system/cpu/cpufreq"),
                            Path::new("/proc/cpuinfo"),
                        );
                        readings.temperature_mc = temperature(
                            Path::new("/sys/class/hwmon"),
                            Path::new("/sys/class/thermal"),
                        );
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
    fn cpu_details_ignore_other_devices_and_use_fallbacks() -> io::Result<()> {
        let dir = Path::new("target").join(format!("sensor-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let info = dir.join("cpuinfo");
        fs::write(
            &info,
            "cpu MHz : 2250.250\ncpu MHz : bad\ncpu MHz : 2750.750",
        )?;
        assert_eq!(frequency(&dir, &info), Some(2_500_500));
        for (name, value) in [("policy0", "1800000"), ("policy1", "3000000")] {
            let path = dir.join(name);
            fs::create_dir(&path)?;
            fs::write(path.join("scaling_cur_freq"), value)?;
        }
        assert_eq!(frequency(&dir, &info), Some(2_400_000));
        let sensor = dir.join("hwmon0");
        fs::create_dir(&sensor)?;
        fs::write(sensor.join("name"), "amdgpu")?;
        fs::write(sensor.join("temp1_input"), "87000")?;
        assert_eq!(temperature(&dir, &dir), None);
        fs::write(sensor.join("type"), "x86_pkg_temp")?;
        fs::write(sensor.join("temp"), "54000")?;
        assert_eq!(temperature(&dir, &dir), Some(54000));
        fs::write(sensor.join("name"), "k10temp")?;
        fs::write(sensor.join("temp2_label"), "Tdie")?;
        fs::write(sensor.join("temp2_input"), "62750")?;
        assert_eq!(temperature(&dir, &dir), Some(62750));
        fs::remove_dir_all(dir)
    }

    #[test]
    fn memory_counts_reclaimable_cache_as_available() {
        assert_eq!(
            memory("MemTotal: 1000 kB\nMemFree: 1 kB\nMemAvailable: 611 kB"),
            Some(Memory {
                usage: 39,
                used_kib: 389,
                available_kib: 611
            })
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
        let b = dir.join("B");
        let reading = battery(&dir).unwrap();
        assert_eq!((reading.level, reading.status), (83, Status::Charging));
        assert_eq!(reading.seconds, None);
        assert_eq!(reading.health, None);
        fs::write(b.join("charge_full"), "3700000")?;
        fs::write(b.join("charge_full_design"), "4000000")?;
        assert_eq!(battery(&dir).unwrap().health, Some(93));
        fs::write(b.join("energy_full_design"), "62500000")?;
        fs::write(b.join("energy_now"), "41500000")?;
        fs::write(b.join("energy_full"), "50000000")?;
        fs::write(b.join("power_now"), "17000000")?;
        assert_eq!(battery(&dir).unwrap().seconds, Some(1800));
        assert_eq!(battery(&dir).unwrap().health, Some(80));
        fs::write(b.join("energy_full_design"), "0")?;
        assert_eq!(battery(&dir).unwrap().health, Some(93));
        fs::write(b.join("time_to_full_now"), "1700")?;
        assert_eq!(battery(&dir).unwrap().seconds, Some(1700));
        fs::write(b.join("power_now"), "0")?;
        fs::write(b.join("current_now"), "-2000000")?;
        fs::write(b.join("voltage_now"), "12000000")?;
        fs::write(b.join("status"), "Discharging")?;
        let reading = battery(&dir).unwrap();
        assert_eq!(reading.microwatts, Some(24_000_000));
        assert_eq!(reading.seconds, Some(6225));
        fs::write(b.join("voltage_now"), "0")?;
        fs::write(b.join("charge_now"), "3000000")?;
        assert_eq!(battery(&dir).unwrap().seconds, Some(5400));
        fs::write(b.join("status"), "Full")?;
        assert_eq!(battery(&dir).unwrap().seconds, None);
        fs::write(dir.join("B/capacity"), "101\n")?;
        assert_eq!(battery(&dir), None);
        fs::remove_dir_all(dir)
    }
}
