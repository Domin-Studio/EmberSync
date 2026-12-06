//! `embersync-smbus.exe` — elevated helper for RAM lighting and motherboard sensors.
//!
//! Set up once by the EmberSync UI with administrator rights (one UAC prompt), then started at
//! logon by a scheduled task. It:
//! 1. opens the signed PawnIO driver and loads the official `SmbusPIIX4` module (PawnIO verifies
//!    the module's signature in the kernel);
//! 2. identifies Crucial Ballistix controllers with reads only, then confirms them;
//! 3. serves a tiny pipe protocol (`List`, `SetColors` for identified sticks only) to the normal,
//!    unprivileged EmberSync service. Raw SMBus access is never exposed;
//! 4. reads motherboard fan speeds and temperatures through PawnIO's `LpcIO` module, read-only
//!    (see `embersync_hw::superio`), and serves them as `Sensors`;
//! 5. exits by itself when the EmberSync service is no longer running.
#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(windows)]
mod imp {
    use embersync_core::device::SupportLevel;
    use embersync_core::fans::{FanMode, FanSetting};
    use embersync_core::ipc::smbus::{Request, Response, Stick};
    use embersync_core::ipc::{read_frame, write_frame};
    use embersync_core::paths;
    use embersync_hw::Driver;
    use embersync_hw::drivers::crucial::{CrucialStick, confirm, identify};
    use embersync_hw::pawnio::{LPC_MODULE, PawnIoLpc, PawnIoSmbus, SMBUS_MODULE};
    use embersync_hw::smbus::GuardedSmbus;
    use embersync_hw::superio::{self, Chip, Guarded};
    use std::collections::BTreeMap;
    use std::os::windows::io::FromRawHandle;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::*;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    use windows::core::{HSTRING, w};

    type Bus = PawnIoSmbus;

    fn service_running() -> bool {
        let user: String = std::env::var("USERNAME")
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        let name = HSTRING::from(format!("Local\\EmberSync.Service.{user}"));
        match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name) } {
            Ok(h) => {
                unsafe {
                    let _ = CloseHandle(h);
                }
                true
            }
            Err(_) => false,
        }
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().collect();
        if let Some(h) = args
            .iter()
            .position(|a| a == "--home")
            .and_then(|i| args.get(i + 1))
        {
            // SAFETY: single-threaded at this point.
            unsafe { std::env::set_var("EMBERSYNC_HOME", h) };
        }
        // After `--home`, so the log lands next to the service's logs.
        let log_dir = paths::logs_dir();
        let _ = std::fs::create_dir_all(&log_dir);
        if let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join("smbus.log"))
        {
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(f))
                .init();
        }
        if let Some(i) = args.iter().position(|a| a == "--setup") {
            match setup(args.get(i + 1).map(String::as_str)) {
                Ok(()) => tracing::info!("one-time RAM lighting setup complete"),
                Err(e) => {
                    tracing::error!(error = %e, "RAM lighting setup failed");
                    return;
                }
            }
        }
        let pawnio_dir = paths::data_dir().join("pawnio");
        let ram = open_ram(&pawnio_dir.join(SMBUS_MODULE));
        let sensors = open_sensors(&pawnio_dir.join(LPC_MODULE));
        if ram.is_none() && sensors.is_err() {
            tracing::error!("neither RAM lighting nor sensors are available; exiting");
            return;
        }
        let (info, sticks) = ram.unwrap_or_default();
        let state = Arc::new(State {
            info,
            sticks: Mutex::new(sticks),
            sensors: Mutex::new(sensors),
            fans: Mutex::new(FanCtl::default()),
        });
        // Best effort: a panic anywhere hands the fans back before the process dies.
        static FOR_PANIC: std::sync::OnceLock<Arc<State>> = std::sync::OnceLock::new();
        let _ = FOR_PANIC.set(state.clone());
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(s) = FOR_PANIC.get()
                && let Ok(mut sensors) = s.sensors.try_lock()
                && let Ok((g, _)) = &mut *sensors
            {
                let _ = superio::restore_all(g);
            }
            tracing::error!(%info, "helper panicked");
            default_hook(info);
        }));
        // Fan control loop: idle unless a fan is set.
        let st = state.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let mut fans = st.fans.lock().unwrap();
                if !fans.settings.is_empty() || fans.lease_until.is_some() {
                    fan_tick(&st, &mut fans);
                }
            }
        });

        // Exit when EmberSync is gone (checked every 10 s; no other activity while idle).
        let st = state.clone();
        std::thread::spawn(move || {
            let mut misses = 0;
            loop {
                std::thread::sleep(Duration::from_secs(10));
                misses = if service_running() { 0 } else { misses + 1 };
                if misses >= 2 {
                    tracing::info!("EmberSync service stopped; exiting");
                    restore_fans(&st);
                    std::process::exit(0);
                }
            }
        });

        // Pipe: SYSTEM + Administrators full, interactive users read/write, medium integrity label
        // so the unelevated service can connect. Remote clients rejected.
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let sddl = w!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)S:(ML;;NW;;;ME)");
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, SDDL_REVISION_1, &mut sd, None)
        }
        .is_err()
        {
            tracing::error!("could not build pipe security descriptor");
            return;
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        let name = HSTRING::from(embersync_core::ipc::smbus::pipe_name());
        let mut first = true;
        loop {
            // The first instance must be ours (refuse if another process already created the name).
            let flags = if first {
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                PIPE_ACCESS_DUPLEX
            };
            let h = unsafe {
                CreateNamedPipeW(
                    &name,
                    flags,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    MAX_CLIENTS,
                    4096,
                    4096,
                    0,
                    Some(&sa),
                )
            };
            if h.is_invalid() {
                if first {
                    tracing::error!("the helper pipe already exists (another instance?); exiting");
                    return;
                }
                tracing::warn!("all helper connections busy");
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            if let Err(e) = unsafe { ConnectNamedPipe(h, None) }
                && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
            {
                unsafe {
                    let _ = CloseHandle(h);
                }
                continue;
            }
            first = false;
            // SAFETY: we own the connected pipe handle; File closes it on drop.
            let pipe = unsafe { std::fs::File::from_raw_handle(h.0) };
            let state = state.clone();
            std::thread::spawn(move || serve(pipe, &state));
        }
        #[allow(unreachable_code)]
        unsafe {
            let _ = LocalFree(Some(HLOCAL(sd.0)));
        }
    }

    /// One-time elevated setup: install the signed PawnIO driver silently (if missing) and register
    /// the logon task that starts this helper with highest privileges, so later starts need no prompt.
    fn setup(installer: Option<&str>) -> Result<(), String> {
        use embersync_hw::pawnio::{HELPER_TASK, INSTALLER_SHA256, PawnIoStatus, status};
        use sha2::{Digest, Sha256};
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if status() == PawnIoStatus::NotInstalled {
            let src = installer.ok_or("no installer given")?;
            // Read once into memory, verify, and write our own copy to a location ordinary
            // processes can't modify, so the file we run is the file we checked.
            let bytes = std::fs::read(src).map_err(|e| format!("read installer: {e}"))?;
            let hash: String = Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            if hash != INSTALLER_SHA256 {
                return Err("PawnIO installer checksum mismatch; not running it".into());
            }
            let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
            let safe = std::path::Path::new(&windir)
                .join("Temp")
                .join(format!("EmberSync-PawnIO-{}.exe", std::process::id()));
            std::fs::write(&safe, &bytes).map_err(|e| format!("stage installer: {e}"))?;
            let st = std::process::Command::new(&safe)
                .args(["-install", "-silent"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("run installer: {e}"));
            let _ = std::fs::remove_file(&safe);
            if !st?.success() {
                return Err("PawnIO installer reported failure".into());
            }
            tracing::info!("PawnIO installed");
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let user = std::env::var("USERNAME").map_err(|e| e.to_string())?;
        let domain = std::env::var("USERDOMAIN").unwrap_or_default();
        let ru = if domain.is_empty() {
            user
        } else {
            format!("{domain}\\{user}")
        };
        let st = std::process::Command::new("schtasks.exe")
            .args([
                "/Create",
                "/F",
                "/TN",
                HELPER_TASK,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/IT",
                "/RU",
                &ru,
                "/TR",
            ])
            .arg(match std::env::var("EMBERSYNC_HOME") {
                Ok(h) => format!("\"{}\" --home \"{h}\"", exe.display()),
                Err(_) => format!("\"{}\"", exe.display()),
            })
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("schtasks: {e}"))?;
        if !st.success() {
            return Err("could not register the RAM helper task".into());
        }
        Ok(())
    }

    /// Concurrent clients: the RAM lighting connection plus sensor polling (and a spare).
    const MAX_CLIENTS: u32 = 4;

    const NOT_DOWNLOADED: &str = "sensor module not downloaded yet";

    type Sensors = Result<(Guarded<PawnIoLpc>, Chip), String>;

    struct State {
        info: Vec<Stick>,
        sticks: Mutex<BTreeMap<u8, CrucialStick<Bus>>>,
        sensors: Mutex<Sensors>,
        /// Lock order: `fans` before `sensors`.
        fans: Mutex<FanCtl>,
    }

    /// Owner-approved fan control (see docs/hardware/compatibility.md). Safety rules:
    /// minimum duty per fan (`superio::min_duty_pct`, enforced again by the write guard), every
    /// controlled fan to 100 % at `EMERGENCY_C`, BIOS control restored when a fan is set back to
    /// BIOS, when the service stops refreshing the 15 s lease, when the helper exits, and on panic.
    #[derive(Default)]
    struct FanCtl {
        settings: Vec<FanSetting>,
        lease_until: Option<Instant>,
        applied: [Option<u8>; 7],
    }

    const FAN_LEASE: Duration = Duration::from_secs(15);

    /// Apply the fan settings once (on every `SetFans` and every second while any fan is set).
    fn fan_tick(state: &State, fans: &mut FanCtl) {
        let mut sensors = state.sensors.lock().unwrap();
        let Ok((g, chip)) = &mut *sensors else { return };
        if fans.lease_until.is_some_and(|t| Instant::now() > t) {
            tracing::warn!(
                "fan control lease expired (service not responding): handing fans back to the BIOS"
            );
            fans.settings.clear();
            fans.lease_until = None;
        }
        let wanted = |i: usize| {
            fans.settings
                .iter()
                .any(|s| superio::fan_index(&s.fan) == Some(i) && s.mode != FanMode::Bios)
        };
        for (i, on) in superio::controlled(g).into_iter().enumerate() {
            if on && !wanted(i) {
                match superio::restore_fan(g, i) {
                    Ok(()) => tracing::info!(fan = i, "fan handed back to the BIOS"),
                    Err(e) => tracing::error!(fan = i, error = %e, "could not restore BIOS fan control"),
                }
                fans.applied[i] = None;
            }
        }
        if fans.settings.is_empty() {
            return;
        }
        let cpu = superio::read(g, chip).ok().and_then(|s| {
            ["CPU", "CPU socket"]
                .iter()
                .find_map(|n| s.temps.iter().find(|t| t.name == *n).map(|t| t.celsius))
        });
        let emergency = cpu.is_some_and(|t| t >= embersync_core::fans::EMERGENCY_C);
        for s in &fans.settings {
            let Some(i) = superio::fan_index(&s.fan) else {
                continue;
            };
            let Some(target) = s.mode.duty_for(cpu) else {
                continue;
            };
            let mut target = if emergency {
                100
            } else {
                target.clamp(superio::min_duty_pct(i), 100)
            };
            // Ramp down gently (3 % per second), up immediately.
            if let Some(prev) = fans.applied[i]
                && target < prev
                && !emergency
            {
                target = target.max(prev.saturating_sub(3));
            }
            if fans.applied[i] != Some(target) {
                match superio::set_fan_duty(g, i, target) {
                    Ok(applied) => fans.applied[i] = Some(applied),
                    Err(e) => tracing::error!(fan = i, error = %e, "fan duty write failed"),
                }
            }
        }
    }

    /// Hand every controlled fan back to the BIOS (exit, panic).
    fn restore_fans(state: &State) {
        if let Ok(mut s) = state.sensors.lock()
            && let Ok((g, _)) = &mut *s
            && superio::controlled(g).iter().any(|c| *c)
        {
            match superio::restore_all(g) {
                Ok(()) => tracing::info!("all fans handed back to the BIOS"),
                Err(e) => tracing::error!(error = %e, "could not restore BIOS fan control"),
            }
        }
    }

    /// Open the SMBus, identify and confirm Crucial Ballistix sticks. `None` if PawnIO/module missing.
    fn open_ram(module_path: &std::path::Path) -> Option<(Vec<Stick>, BTreeMap<u8, CrucialStick<Bus>>)> {
        let module = std::fs::read(module_path)
            .map_err(|e| tracing::warn!(path = %module_path.display(), error = %e, "SMBus module missing"))
            .ok()?;
        let bus = PawnIoSmbus::new(&module)
            .map_err(|e| tracing::warn!(error = %e, "SMBus unavailable"))
            .ok()?;
        let mut guarded = GuardedSmbus::new(bus);
        let found = identify(&mut guarded);
        tracing::info!(?found, "addresses with the Micron signature (read-only check)");
        let mut info = Vec::new();
        let shared = Arc::new(Mutex::new(guarded));
        let mut sticks = BTreeMap::new();
        for (slot, addr) in found.into_iter().enumerate() {
            let confirmed = confirm(&mut shared.lock().unwrap(), addr);
            match confirmed {
                Ok(version) => {
                    tracing::info!(addr, %version, "Crucial Ballistix controller confirmed");
                    info.push(Stick {
                        addr,
                        version: version.clone(),
                    });
                    sticks.insert(
                        addr,
                        CrucialStick::new(shared.clone(), addr, slot, version, SupportLevel::Experimental),
                    );
                }
                Err(e) => tracing::warn!(addr, error = %e, "not confirmed; left untouched"),
            }
        }
        Some((info, sticks))
    }

    /// Open the Super I/O chip for read-only monitoring; the error explains why it isn't available.
    fn open_sensors(module_path: &std::path::Path) -> Sensors {
        let module = std::fs::read(module_path).map_err(|_| NOT_DOWNLOADED.to_string())?;
        let bus = PawnIoLpc::new(&module).map_err(|e| e.to_string())?;
        let mut g = Guarded::new(bus);
        let chip = superio::detect(&mut g).map_err(|e| {
            tracing::warn!(error = %e, "motherboard sensors unavailable");
            e.to_string()
        })?;
        tracing::info!(
            chip = chip.name,
            id = format!("0x{:04X}", chip.id),
            base = format!("0x{:04X}", chip.base),
            "Super I/O found"
        );
        match superio::read(&mut g, &chip) {
            Ok(s) => tracing::info!(?s, "first sensor reading"),
            Err(e) => tracing::warn!(error = %e, "first sensor reading failed"),
        }
        if let Ok(raw) = superio::temperature_registers(&mut g) {
            let raw: Vec<String> = raw.iter().map(|(r, v)| format!("{r:03X}={v:02X}")).collect();
            tracing::info!(raw = raw.join(" "), "temperature registers");
        }
        if let Ok(direct) = superio::direct_rpm_registers(&mut g) {
            tracing::info!(?direct, "cross-check: direct RPM registers 0x4C0..");
        }
        Ok((g, chip))
    }

    fn serve(mut pipe: std::fs::File, state: &State) {
        loop {
            let req: Request = match read_frame(&mut pipe) {
                Ok(r) => r,
                Err(_) => return,
            };
            let resp = match req {
                Request::List => Response::Sticks {
                    sticks: state.info.clone(),
                },
                Request::SetColors { addr, colors } => match state.sticks.lock().unwrap().get_mut(&addr) {
                    Some(s) => match s.set_colors(&colors) {
                        Ok(()) => Response::Ok,
                        Err(e) => Response::Error {
                            message: e.to_string(),
                        },
                    },
                    None => Response::Error {
                        message: format!("0x{addr:02X} is not an identified RAM controller"),
                    },
                },
                Request::SetFans { fans } => {
                    // Check availability and release the sensor lock before taking `fans` (lock order).
                    let unavailable = state.sensors.lock().unwrap().as_ref().err().cloned();
                    if let Some(message) = unavailable {
                        Response::Error {
                            message: format!("fan control unavailable: {message}"),
                        }
                    } else {
                        let mut ctl = state.fans.lock().unwrap();
                        ctl.lease_until = (!fans.is_empty()).then(|| Instant::now() + FAN_LEASE);
                        if ctl.settings != fans {
                            tracing::info!(?fans, "fan settings");
                        }
                        ctl.settings = fans;
                        fan_tick(state, &mut ctl);
                        Response::Ok
                    }
                }
                Request::Sensors => match &mut *state.sensors.lock().unwrap() {
                    // The UI fetches the module in the background; pick it up once it arrives.
                    s @ Err(_) if s.as_ref().err().is_some_and(|m| m == NOT_DOWNLOADED) => {
                        *s = open_sensors(&paths::data_dir().join("pawnio").join(LPC_MODULE));
                        match s {
                            Ok((g, chip)) => superio::read(g, chip)
                                .map(|sensors| Response::Sensors { sensors })
                                .unwrap_or_else(|e| Response::Error {
                                    message: e.to_string(),
                                }),
                            Err(message) => Response::Error {
                                message: message.clone(),
                            },
                        }
                    }
                    Ok((g, chip)) => match superio::read(g, chip) {
                        Ok(sensors) => Response::Sensors { sensors },
                        Err(e) => Response::Error {
                            message: e.to_string(),
                        },
                    },
                    Err(message) => Response::Error {
                        message: message.clone(),
                    },
                },
            };
            if write_frame(&mut pipe, &resp).is_err() {
                return;
            }
        }
    }
}

fn main() {
    #[cfg(windows)]
    imp::main();
}
