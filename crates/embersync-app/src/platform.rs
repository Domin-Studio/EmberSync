//! Windows helpers for the UI: single instance, service launch, start-with-Windows, opening URLs.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: PCWSTR = w!("EmberSync");

pub fn acquire_single_instance() -> bool {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let name = HSTRING::from(format!("Local\\EmberSync.UI.{user}"));
    unsafe {
        match CreateMutexW(None, true, &name) {
            Ok(h) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(h);
                    return false;
                }
                true // handle intentionally kept open for the process lifetime
            }
            Err(_) => true,
        }
    }
}

pub fn focus_existing_window() {
    unsafe {
        if let Ok(h) = FindWindowW(PCWSTR::null(), w!("EmberSync")) {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
    }
}

fn service_exe() -> Option<std::path::PathBuf> {
    Some(
        std::env::current_exe()
            .ok()?
            .with_file_name("embersync-service.exe"),
    )
}

/// Start the service if it is not reachable (it is single-instance, so this is always safe).
pub fn ensure_service_running() {
    if embersync_core::ipc::Client::connect(std::time::Duration::from_millis(300)).is_ok() {
        return;
    }
    if let Some(exe) = service_exe() {
        let _ = std::process::Command::new(exe).arg("--no-ui").spawn();
    }
}

pub fn restart_service() {
    if let Ok(mut c) = embersync_core::ipc::Client::connect(std::time::Duration::from_millis(500)) {
        let _ = c.call(&embersync_core::ipc::Request::Shutdown);
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
    ensure_service_running();
}

/// Open an https URL (already validated by the caller) or a local folder in the default handler.
pub fn open(target: &str) {
    let t = HSTRING::from(target);
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &t,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_url(url: &str) {
    if url.starts_with("https://") && !url.chars().any(char::is_whitespace) {
        open(url);
    }
}

pub fn open_folder(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    open(&path.display().to_string());
}

pub fn start_with_windows() -> bool {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_READ, &mut key).is_err() {
            return false;
        }
        let ok = RegQueryValueExW(key, RUN_VALUE, None, None, None, None).is_ok();
        let _ = RegCloseKey(key);
        ok
    }
}

/// Register/unregister the service (not the UI) to start at sign-in, per user, no admin needed.
pub fn set_start_with_windows(enabled: bool) -> Result<(), String> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key)
            .ok()
            .map_err(|e| e.to_string())?;
        let r = if enabled {
            let exe = service_exe().ok_or("cannot locate service")?;
            let cmd = format!("\"{}\" --no-ui", exe.display());
            let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(key, RUN_VALUE, None, REG_SZ, Some(bytes)).ok()
        } else {
            match RegDeleteValueW(key, RUN_VALUE).ok() {
                Err(e) if e.code() == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
                r => r,
            }
        };
        let _ = RegCloseKey(key);
        r.map_err(|e| e.to_string())
    }
}

/// Colour the native title bar to match the theme (Windows 11; harmless no-op on Windows 10).
pub fn style_title_bar(
    caption: eframe::egui::Color32,
    text: eframe::egui::Color32,
    border: eframe::egui::Color32,
    dark: bool,
) {
    use windows::Win32::Graphics::Dwm::*;
    let Ok(h) = (unsafe { FindWindowW(PCWSTR::null(), w!("EmberSync")) }) else {
        return;
    };
    let colorref = |c: eframe::egui::Color32| c.r() as u32 | (c.g() as u32) << 8 | (c.b() as u32) << 16;
    unsafe {
        let d: i32 = dark as i32;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &d as *const _ as _, 4);
        for (attr, c) in [
            (DWMWA_CAPTION_COLOR, caption),
            (DWMWA_TEXT_COLOR, text),
            (DWMWA_BORDER_COLOR, border),
        ] {
            let v = colorref(c);
            let _ = DwmSetWindowAttribute(h, attr, &v as *const _ as _, 4);
        }
    }
}

/// One-time RAM setup: start the helper with administrator rights (the single UAC prompt). It
/// installs PawnIO if needed, registers its logon task, then keeps running as the RAM helper.
pub fn start_smbus_setup(installer: &std::path::Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let helper = HSTRING::from(exe.with_file_name("embersync-smbus.exe").display().to_string());
    let mut args = format!("--setup \"{}\"", installer.display());
    if let Ok(h) = std::env::var("EMBERSYNC_HOME") {
        args.push_str(&format!(" --home \"{h}\""));
    }
    let args = HSTRING::from(args);
    // Runs on the background task thread (so the window stays responsive while the UAC prompt is
    // open); shell launches want COM initialised on the calling thread.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            &helper,
            &args,
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
        )
    };
    r.0 as isize > 32
}

pub fn smbus_helper_running() -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(embersync_core::ipc::smbus::pipe_name())
        .is_ok()
}

/// System-wide CPU times `(idle, total)` in 100 ns units (for a load % between two samples).
pub fn cpu_times() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    // Kernel time includes idle time.
    Some((ft(idle), ft(kernel) + ft(user)))
}

/// Physical memory `(load %, total bytes, available bytes)`.
pub fn memory() -> Option<(u32, u64, u64)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some((m.dwMemoryLoad, m.ullTotalPhys, m.ullAvailPhys))
}
