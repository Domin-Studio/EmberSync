//! Named-pipe server. Local-only (remote clients rejected), per-user pipe name, length-prefixed JSON.

use crate::Cmd;
use embersync_core::ipc::{FrameError, Request, Response, pipe_name, read_frame, write_frame};
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::*;
use windows::core::HSTRING;

const MAX_CLIENTS: usize = 8;
static CLIENTS: AtomicUsize = AtomicUsize::new(0);

pub fn spawn(tx: Sender<Cmd>) {
    let _ = std::thread::Builder::new()
        .name("ipc-accept".into())
        .stack_size(128 * 1024)
        .spawn(move || accept_loop(tx));
}

fn accept_loop(tx: Sender<Cmd>) {
    let name = HSTRING::from(pipe_name());
    let mut first = true;
    loop {
        let flags = if first {
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            PIPE_ACCESS_DUPLEX
        };
        let handle = unsafe {
            CreateNamedPipeW(
                &name,
                flags,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                None, // default DACL: only this user, SYSTEM and admins get write access
            )
        };
        if handle.is_invalid() {
            let err = windows::core::Error::from_thread();
            tracing::error!(error = %err, pipe = %name, "CreateNamedPipe failed");
            std::thread::sleep(std::time::Duration::from_secs(5));
            continue;
        }
        first = false;
        let connected = unsafe { ConnectNamedPipe(handle, None) };
        if let Err(e) = connected
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
            continue;
        }
        if CLIENTS.load(Ordering::Relaxed) >= MAX_CLIENTS {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
            continue;
        }
        let tx = tx.clone();
        let raw = handle.0 as usize;
        CLIENTS.fetch_add(1, Ordering::Relaxed);
        let spawned = std::thread::Builder::new()
            .name("ipc-client".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                serve(HANDLE(raw as _), tx);
                CLIENTS.fetch_sub(1, Ordering::Relaxed);
            });
        if spawned.is_err() {
            CLIENTS.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

fn serve(handle: HANDLE, tx: Sender<Cmd>) {
    // SAFETY: we own this pipe handle; File closes it on drop.
    let mut pipe = unsafe { std::fs::File::from_raw_handle(handle.0) };
    loop {
        let req: Request = match read_frame(&mut pipe) {
            Ok(r) => r,
            Err(FrameError::Json(e)) => {
                let _ = write_frame(
                    &mut pipe,
                    &Response::Error {
                        message: format!("bad request: {e}"),
                    },
                );
                continue;
            }
            Err(_) => break, // client went away
        };
        let (rtx, rrx) = std::sync::mpsc::channel();
        if tx.send(Cmd::Req(req, rtx)).is_err() {
            break;
        }
        let Ok(resp) = rrx.recv() else { break };
        if write_frame(&mut pipe, &resp).is_err() {
            break;
        }
    }
}
