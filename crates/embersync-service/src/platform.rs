//! Windows integration: single instance, tray icon, and event-driven OS notifications
//! (device arrival/removal, session lock, foreground application). Nothing here polls.

use crate::Cmd;
use embersync_core::ipc::{Request, Response};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::Sender;
use windows::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const WM_TRAY: u32 = WM_APP + 1;
const WM_QUIT_REQUEST: u32 = WM_APP + 2;
const TIMER_RESCAN: usize = 1;
const ID_OPEN: usize = 1;
const ID_QUIT: usize = 2;
const ID_RESCAN: usize = 3;
const ID_BRIGHT_BASE: usize = 50;
const ID_PROFILE_BASE: usize = 100;

static TX: OnceLock<Sender<Cmd>> = OnceLock::new();
static HWND_TRAY: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
static mut PROFILE_IDS: Vec<String> = Vec::new();

pub fn acquire_single_instance() -> bool {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let name = HSTRING::from(format!("Local\\EmberSync.Service.{user}"));
    unsafe {
        match CreateMutexW(None, true, &name) {
            Ok(h) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(h);
                    return false;
                }
                let _ = h; // intentionally never closed: held for the process lifetime
                true
            }
            Err(_) => true,
        }
    }
}

/// (working set, private bytes) of this process.
pub fn memory_usage() -> (u64, u64) {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            c.cb,
        )
        .as_bool()
        {
            (c.WorkingSetSize as u64, c.PrivateUsage as u64)
        } else {
            (0, 0)
        }
    }
}

pub fn request_quit() {
    let h = HWND_TRAY.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), WM_QUIT_REQUEST, WPARAM(0), LPARAM(0));
        }
    }
}

fn request(req: Request) -> Option<Response> {
    let tx = TX.get()?;
    let (rtx, rrx) = std::sync::mpsc::channel();
    tx.send(Cmd::Req(req, rtx)).ok()?;
    rrx.recv_timeout(std::time::Duration::from_secs(3)).ok()
}

pub fn open_ui() {
    let Ok(exe) = std::env::current_exe() else { return };
    let ui = exe.with_file_name("embersync.exe");
    if let Err(e) = std::process::Command::new(&ui).spawn() {
        tracing::warn!(path = %ui.display(), error = %e, "could not launch UI");
    }
}

fn make_icon() -> HICON {
    let size = 32u32;
    let rgba = embersync_core::brand::icon_rgba(size);
    let bgra: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let and_mask = vec![0u8; (size * size / 8) as usize];
    unsafe {
        let hinst = GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0));
        CreateIcon(
            hinst,
            size as i32,
            size as i32,
            1,
            32,
            and_mask.as_ptr(),
            bgra.as_ptr(),
        )
        .unwrap_or_default()
    }
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: make_icon(),
        ..Default::default()
    };
    let tip: Vec<u16> = "EmberSync".encode_utf16().collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

fn add_tray(hwnd: HWND) {
    unsafe {
        let nid = tray_data(hwnd);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn show_menu(hwnd: HWND) {
    let state = match request(Request::GetState) {
        Some(Response::State { state }) => Some(state),
        _ => None,
    };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING | MF_DEFAULT, ID_OPEN, w!("Open EmberSync"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        #[allow(static_mut_refs)]
        if let Some(st) = &state {
            let sub = CreatePopupMenu().unwrap_or_default();
            PROFILE_IDS.clear();
            for (i, p) in st.profiles.iter().enumerate().take(40) {
                let flags = if p.id == st.active_profile {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                let _ = AppendMenuW(sub, flags, ID_PROFILE_BASE + i, &HSTRING::from(p.name.as_str()));
                PROFILE_IDS.push(p.id.clone());
            }
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Profile"));
            let bsub = CreatePopupMenu().unwrap_or_default();
            for (i, b) in [100u8, 75, 50, 25, 0].iter().enumerate() {
                let label = if *b == 0 {
                    "Off".to_string()
                } else {
                    format!("{b}%")
                };
                let flags = if st.lighting.brightness == *b {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                let _ = AppendMenuW(bsub, flags, ID_BRIGHT_BASE + i, &HSTRING::from(label));
            }
            let _ = AppendMenuW(menu, MF_POPUP, bsub.0 as usize, w!("Brightness"));
        }
        let _ = AppendMenuW(menu, MF_STRING, ID_RESCAN, w!("Rescan devices"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit EmberSync"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if Some(&msg) == TASKBAR_CREATED.get() {
            add_tray(hwnd); // Explorer restarted
            return LRESULT(0);
        }
        match msg {
            WM_TRAY => {
                match (lp.0 as u32) & 0xFFFF {
                    WM_LBUTTONUP => open_ui(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let id = wp.0 & 0xFFFF;
                match id {
                    ID_OPEN => open_ui(),
                    ID_QUIT => {
                        let _ = DestroyWindow(hwnd);
                    }
                    ID_RESCAN => {
                        if let Some(tx) = TX.get() {
                            let _ = tx.send(Cmd::Scan);
                        }
                    }
                    i if (ID_BRIGHT_BASE..ID_BRIGHT_BASE + 5).contains(&i) => {
                        let b = [100u8, 75, 50, 25, 0][i - ID_BRIGHT_BASE];
                        request(Request::SetBrightness { brightness: b });
                    }
                    i if i >= ID_PROFILE_BASE => {
                        #[allow(static_mut_refs)]
                        if let Some(id) = PROFILE_IDS.get(i - ID_PROFILE_BASE).cloned() {
                            request(Request::ActivateProfile { id });
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_DEVICECHANGE => {
                // Debounce bursts of arrival/removal messages into one scan.
                SetTimer(Some(hwnd), TIMER_RESCAN, 700, None);
                LRESULT(1)
            }
            WM_TIMER if wp.0 == TIMER_RESCAN => {
                let _ = KillTimer(Some(hwnd), TIMER_RESCAN);
                if let Some(tx) = TX.get() {
                    let _ = tx.send(Cmd::Scan);
                }
                LRESULT(0)
            }
            WM_WTSSESSION_CHANGE => {
                let locked = match wp.0 as u32 {
                    WTS_SESSION_LOCK => Some(true),
                    WTS_SESSION_UNLOCK => Some(false),
                    _ => None,
                };
                if let (Some(l), Some(tx)) = (locked, TX.get()) {
                    let _ = tx.send(Cmd::Locked(l));
                }
                LRESULT(0)
            }
            WM_QUIT_REQUEST => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

unsafe extern "system" fn on_foreground(
    _: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return;
        }
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return;
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            proc,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(proc);
        if ok {
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let exe = path.rsplit('\\').next().unwrap_or("").to_string();
            if let Some(tx) = TX.get() {
                let _ = tx.send(Cmd::Foreground(exe));
            }
        }
    }
}

/// Runs the tray message loop on the calling thread until the user quits.
pub fn run_tray(tx: Sender<Cmd>, launch_ui: bool) {
    let _ = TX.set(tx);
    unsafe {
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let hinst = GetModuleHandleW(None).map(|h| HINSTANCE(h.0)).unwrap_or_default();
        let class = w!("EmberSyncServiceWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // A hidden top-level window (never shown): receives tray callbacks and device broadcasts.
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("EmberSync Service"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        ) else {
            tracing::error!("could not create service window");
            return;
        };
        HWND_TRAY.store(hwnd.0 as isize, Ordering::Relaxed);
        add_tray(hwnd);

        // HID arrival/removal notifications.
        let mut filter = windows::Win32::UI::WindowsAndMessaging::DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
            dbcc_classguid: GUID_DEVINTERFACE_HID,
            ..Default::default()
        };
        let _ = RegisterDeviceNotificationW(
            HANDLE(hwnd.0),
            &mut filter as *mut _ as *const _,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        let _ = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        if launch_ui {
            open_ui();
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
