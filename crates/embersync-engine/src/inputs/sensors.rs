//! System sensors without kernel drivers:
//! - CPU load: `GetSystemTimes` deltas.
//! - Memory load: `GlobalMemoryStatusEx`.
//! - Temperature: the `\Thermal Zone Information(*)\Temperature` performance counter (ACPI thermal
//!   zones). Many desktop boards expose no zone or a static value; per-core CPU temperatures need
//!   MSR access through a kernel driver. When the elevated helper is running, the motherboard
//!   chip's CPU temperature (PECI/CPUTIN, see `hwmon`) is used instead.
//!
//! Sampled once per second, only while a sensor-driven effect is active.

use super::SensorData;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::w;

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

struct Thermal {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    buf: Vec<u8>,
}

impl Thermal {
    unsafe fn open() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut counter = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(
                query,
                w!(r"\Thermal Zone Information(*)\Temperature"),
                0,
                &mut counter,
            ) != 0
            {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
            Some(Self {
                query,
                counter,
                buf: Vec::new(),
            })
        }
    }

    unsafe fn read(&mut self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let r = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if r != PDH_MORE_DATA || size == 0 {
                return None;
            }
            self.buf.resize(size as usize, 0);
            let items = self.buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items))
                != 0
            {
                return None;
            }
            let mut max: Option<f32> = None;
            for i in 0..count as usize {
                let item = &*items.add(i);
                if item.FmtValue.CStatus == 0 {
                    let kelvin = item.FmtValue.Anonymous.doubleValue;
                    let c = (kelvin - 273.15) as f32;
                    if (-20.0..150.0).contains(&c) {
                        max = Some(max.map_or(c, |m| m.max(c)));
                    }
                }
            }
            max
        }
    }
}

impl Drop for Thermal {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

pub fn run(shared: Arc<Mutex<SensorData>>, stop: Arc<AtomicBool>) -> Result<(), String> {
    let mut thermal = unsafe { Thermal::open() };
    let mut prev: Option<(u64, u64)> = None;
    while !stop.load(Ordering::Relaxed) {
        let (mut idle, mut kernel, mut user) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let cpu = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }
            .ok()
            .and_then(|_| {
                let (i, total) = (ft(idle), ft(kernel) + ft(user)); // kernel time includes idle
                let r = prev.and_then(|(pi, pt)| {
                    let dt = total.saturating_sub(pt);
                    (dt > 0).then(|| 100.0 * (1.0 - (i.saturating_sub(pi)) as f32 / dt as f32))
                });
                prev = Some((i, total));
                r
            });
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mem_load = unsafe { GlobalMemoryStatusEx(&mut mem) }
            .ok()
            .map(|_| mem.dwMemoryLoad as f32);
        // Prefer the motherboard chip's CPU sensor (via the elevated helper); fall back to ACPI.
        crate::hwmon::demand();
        let temp =
            crate::hwmon::cpu_temperature().or_else(|| thermal.as_mut().and_then(|t| unsafe { t.read() }));
        {
            let mut s = shared.lock().unwrap();
            if cpu.is_some() {
                s.cpu_load = cpu;
            }
            s.mem_load = mem_load;
            s.cpu_temp = temp;
        }
        for _ in 0..10 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    if thermal.is_none() {
        tracing::info!("no ACPI thermal zone counter available");
    }
    Ok(())
}
