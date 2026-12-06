//! Screen ambience capture: DXGI Desktop Duplication of the primary output.
//!
//! Cost control: the GPU downsamples the frame (GenerateMips) and the CPU only reads a tiny mip
//! level (≈64 px wide). If the screen does not change, `AcquireNextFrame` times out and no work is
//! done. Capture is capped at 30 fps.

use super::ScreenData;
use embersync_core::Rgb;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

const TARGET_WIDTH: u32 = 64;
const FRAME_INTERVAL: Duration = Duration::from_millis(33);

pub fn run(shared: Arc<Mutex<ScreenData>>, stop: Arc<AtomicBool>) -> Result<(), String> {
    let mut failures = 0;
    while !stop.load(Ordering::Relaxed) {
        match unsafe { session(&shared, &stop) } {
            Ok(()) => return Ok(()),
            Err(e) => {
                // ACCESS_LOST (resolution change, UAC/secure desktop) → recreate after a pause.
                failures += 1;
                if failures > 20 {
                    return Err(e.to_string());
                }
                tracing::debug!(error = %e, "screen capture restarting");
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    Ok(())
}

unsafe fn session(shared: &Arc<Mutex<ScreenData>>, stop: &Arc<AtomicBool>) -> windows::core::Result<()> {
    unsafe {
        let mut device = None;
        let mut ctx = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )?;
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let ctx = ctx.ok_or_else(windows::core::Error::empty)?;
        let dxgi: IDXGIDevice = device.cast()?;
        let output: IDXGIOutput1 = dxgi.GetAdapter()?.EnumOutputs(0)?.cast()?;
        let dup = output.DuplicateOutput(&device)?;
        let desc = dup.GetDesc();
        let (w, h) = (desc.ModeDesc.Width, desc.ModeDesc.Height);

        // Pick the mip level whose width is closest to TARGET_WIDTH.
        let mut level = 0u32;
        while (w >> (level + 1)) >= TARGET_WIDTH && level < 12 {
            level += 1;
        }
        let (mw, mh) = ((w >> level).max(1), (h >> level).max(1));

        let mut mip_tex = None;
        device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: level + 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
            },
            None,
            Some(&mut mip_tex),
        )?;
        let mip_tex = mip_tex.ok_or_else(windows::core::Error::empty)?;
        let mut srv = None;
        device.CreateShaderResourceView(&mip_tex, None, Some(&mut srv))?;
        let srv = srv.ok_or_else(windows::core::Error::empty)?;
        let mut staging = None;
        device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: mw,
                Height: mh,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            },
            None,
            Some(&mut staging),
        )?;
        let staging = staging.ok_or_else(windows::core::Error::empty)?;

        let mut pixels = Vec::with_capacity((mw * mh) as usize);
        while !stop.load(Ordering::Relaxed) {
            let start = Instant::now();
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            match dup.AcquireNextFrame(100, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue, // nothing changed
                Err(e) => return Err(e),
            }
            if info.LastPresentTime != 0 {
                if let Some(res) = res {
                    let tex: ID3D11Texture2D = res.cast()?;
                    ctx.CopySubresourceRegion(&mip_tex, 0, 0, 0, 0, &tex, 0, None);
                    ctx.GenerateMips(&srv);
                    ctx.CopySubresourceRegion(&staging, 0, 0, 0, 0, &mip_tex, level, None);
                    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                    ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                    pixels.clear();
                    for y in 0..mh as usize {
                        let row = (mapped.pData as *const u8).add(y * mapped.RowPitch as usize);
                        for x in 0..mw as usize {
                            let p = row.add(x * 4);
                            pixels.push(Rgb::new(*p.add(2), *p.add(1), *p));
                        }
                    }
                    ctx.Unmap(&staging, 0);
                    let mut s = shared.lock().unwrap();
                    s.width = mw as u16;
                    s.height = mh as u16;
                    std::mem::swap(&mut s.pixels, &mut pixels);
                }
            }
            dup.ReleaseFrame()?;
            if let Some(rest) = FRAME_INTERVAL.checked_sub(start.elapsed()) {
                std::thread::sleep(rest);
            }
        }
    }
    Ok(())
}
