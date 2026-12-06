//! `embersync-smbus.exe` — elevated helper for RAM lighting.
//!
//! Started by the EmberSync UI with administrator rights (UAC prompt) only when the user turns on
//! RAM lighting. It:
//! 1. opens the signed PawnIO driver and loads the official `SmbusPIIX4` module (PawnIO verifies
//!    the module's signature in the kernel);
//! 2. identifies Crucial Ballistix controllers with reads only, then confirms them;
//! 3. serves a tiny pipe protocol (`List`, `SetColors` for identified sticks only) to the normal,
//!    unprivileged EmberSync service. Raw SMBus access is never exposed;
//! 4. exits by itself when the EmberSync service is no longer running.
#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(windows)]
mod imp {
    use embersync_core::device::SupportLevel;
    use embersync_core::ipc::smbus::{Request, Response, Stick};
    use embersync_core::ipc::{read_frame, write_frame};
    use embersync_core::paths;
    use embersync_hw::Driver;
    use embersync_hw::drivers::crucial::{CrucialStick, confirm, identify};
    use embersync_hw::pawnio::{PawnIoSmbus, SMBUS_MODULE};
    use embersync_hw::smbus::GuardedSmbus;
    use std::collections::BTreeMap;
    use std::os::windows::io::FromRawHandle;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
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
        let args: Vec<String> = std::env::args().collect();
        if let Some(h) = args
            .iter()
            .position(|a| a == "--home")
            .and_then(|i| args.get(i + 1))
        {
            // SAFETY: single-threaded at this point.
            unsafe { std::env::set_var("EMBERSYNC_HOME", h) };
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
        let module_path = paths::data_dir().join("pawnio").join(SMBUS_MODULE);
        let module = match std::fs::read(&module_path) {
            Ok(m) => m,
            Err(e) => {
                tracing::error!(path = %module_path.display(), error = %e, "SMBus module missing");
                return;
            }
        };
        let bus = match PawnIoSmbus::new(&module) {
            Ok(b) => b,
            Err(e) => {
                tracing::error!(error = %e, "PawnIO unavailable");
                return;
            }
        };
        let mut guarded = GuardedSmbus::new(bus);
        let found = identify(&mut guarded);
        tracing::info!(?found, "addresses with the Micron signature (read-only check)");
        let mut sticks_info = Vec::new();
        let shared = Arc::new(Mutex::new(guarded));
        let mut sticks: BTreeMap<u8, CrucialStick<Bus>> = BTreeMap::new();
        for (slot, addr) in found.into_iter().enumerate() {
            let confirmed = confirm(&mut shared.lock().unwrap(), addr);
            match confirmed {
                Ok(version) => {
                    tracing::info!(addr, %version, "Crucial Ballistix controller confirmed");
                    sticks_info.push(Stick {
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

        // Exit when EmberSync is gone (checked every 10 s; no other activity while idle).
        std::thread::spawn(|| {
            let mut misses = 0;
            loop {
                std::thread::sleep(Duration::from_secs(10));
                misses = if service_running() { 0 } else { misses + 1 };
                if misses >= 2 {
                    tracing::info!("EmberSync service stopped; exiting");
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
        loop {
            let h = unsafe {
                CreateNamedPipeW(
                    &name,
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    1,
                    4096,
                    4096,
                    0,
                    Some(&sa),
                )
            };
            if h.is_invalid() {
                tracing::error!("CreateNamedPipe failed");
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
            serve(HANDLE(h.0), &sticks_info, &mut sticks);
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

    fn serve(h: HANDLE, info: &[Stick], sticks: &mut BTreeMap<u8, CrucialStick<Bus>>) {
        // SAFETY: we own the connected pipe handle; File closes it on drop.
        let mut pipe = unsafe { std::fs::File::from_raw_handle(h.0) };
        loop {
            let req: Request = match read_frame(&mut pipe) {
                Ok(r) => r,
                Err(_) => return,
            };
            let resp = match req {
                Request::List => Response::Sticks {
                    sticks: info.to_vec(),
                },
                Request::SetColors { addr, colors } => match sticks.get_mut(&addr) {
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
